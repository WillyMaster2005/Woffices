# ADR-0021 — Aislamiento de PDFium en proceso hijo (`--pdf-worker`)

- **Estado:** Aceptada
- **Fecha:** 2026-12-28
- **Reemplaza:** [ADR-0007](README.md#adr-0007--worker-pdfium-único-en-proceso)

## Contexto

PDFium es código C++ enlazado dinámicamente mediante FFI. En el diseño anterior
(ADR-0007), la DLL se cargaba dentro del mismo proceso que la interfaz gráfica
(`woffices.exe`). Aunque los pánicos de Rust se contenían con `catch_unwind`, una
violación de acceso (`0xC0000005`), corrupción de heap (`0xC0000374`) o `abort()`
dentro de PDFium tumbaba toda la aplicación (UI, pestañas abiertas, borradores de
edición y acceso al catálogo/índice).

Además, mantener un único ejecutable simplifica el instalador MSI (`WiX`), el
paquete portable ZIP y las firmas/antivirus.

## Decisión

1. **Mismo binario con modo interno `--pdf-worker`.** `woffices.exe` se relanza
   a sí mismo con el argumento `--pdf-worker` (`CREATE_NO_WINDOW` en Windows).
   En ese modo **no** se inicializan `eframe`, `single_instance`, configuración,
   `redb`, Tantivy ni el manejador de crash de la GUI: solo se ejecuta
   `woffices_pdf::run_pdf_worker_stdio()`.
2. **El proceso principal no carga `pdfium.dll`.** `apps/woffices` usa
   `spawn_render_worker_process(...)` y nunca llama a `PdfEngine::init()`.
3. **Tres hijos aislados.**
   - **Interactivo** (arrancado al iniciar): `Open`, `Render`, `PageThumbnail`,
     `Text`, `PageObjects`, `DocumentAnnotations`, `ExtractImage`,
     `ExportRegion`, `Find`, `RenderPreviewPage`, `CloseDocument` (con cola
     priorizada y coalescencia de `Render`, `RenderPreviewPage` y `Find`).
   - **Segundo plano (pool elástico):** `Probe`, `ExtractText`, `Thumbnail`
     repartidos en `2..=min(núcleos/2, 4)` hijos perezosos de prioridad baja
     (se reutiliza el hijo caliente en cargas ligeras; cada uno se recicla tras
     `60 s` de inactividad).
   - **Impresión** (efímero bajo demanda): `PrintDocument` (se cierra tras
     `5 s` sin trabajo para no bloquear el lector ni retener RAM).
   Un fallo en indexación o impresión nunca interrumpe la lectura, y viceversa.
4. **Protocolo IPC binario enmarcado sin nuevas dependencias.**
   Cada trama sobre `stdin`/`stdout` usa:
   `[magic "WPF1" (4 B)][header_len u32 LE][payload_len u32 LE][JSON][payload binario]`.
   Los metadatos usan `serde_json`; los píxeles RGBA8 y bytes PDF en memoria
   viajan crudos en el payload binario (sin inflación JSON ni sobrecoste).
   Se aplican límites duros (`128 MiB` cabecera, `280 MiB` payload) y validación
   de tamaño RGBA (`width * height * 4`).
5. **Control y cancelación fuera de banda.** El supervisor envía mensajes de
   control `UpdateState` (generación, rango visible, búsqueda activa) y
   `CancelPrint` sin bloquearse esperando al hilo que ejecuta PDFium.
6. **Recuperación ante fallos y ciclo de vida.**
   - Si un hijo cae o cierra `stdout` inesperadamente, el lector sintetiza
     respuestas terminales de error para todas las peticiones en vuelo (la UI
     nunca queda colgada) y el supervisor relanza un hijo limpio en la siguiente
     solicitud, con espera defensiva (`500 ms`) si ocurren ≥ 3 crashes en `10 s`.
   - Al salir la app se envía `Shutdown`, con gracia de `400 ms` antes de
     `kill()`/`wait()`.
   - En Windows se asigna cada hijo a su propio **Job Object** con
     `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, `ActiveProcessLimit = 1` y tope de
     memoria (`2 GiB`) dentro de `woffices-pdf` (único crate autorizado a usar
     `unsafe`), el hijo suprime diálogos de error (`SetErrorMode`), el proceso
     `background` corre en `BELOW_NORMAL_PRIORITY_CLASS` y se recicla tras
     `60 s` de inactividad.
   - **Watchdog y reapertura silenciosa:** cada petición en vuelo tiene timeout
     por tipo (reiniciado con `PrintProgress` en impresión); ante cuelgue se
     mata y relanza el hijo. En el hijo interactivo, si cae o excede tiempo con
     un documento activo, el supervisor envía `SilentReopen` (tope de 2
     reaperturas consecutivas por PDF).
   - **Optimización IPC:** se reutiliza el buffer de cabecera JSON por hilo,
     `UpdateState` usa una trama binaria fija de `28 B` (`WPU1`), los payloads
     `>= 4 MiB` en Windows viajan por memoria compartida respaldada por pagefile
     (`WPS1` + liberación `WPR1`, con respaldo automático a `WPF1`) y se cachea
     `pdf_bytes` de `RenderPreviewPage` en el hijo por `(generation, revision)`.
   - **Endurecimiento del hijo:** además de `ActiveProcessLimit = 1`,
     `KILL_ON_JOB_CLOSE` y tope de `2 GiB`, el Job Object aplica restricciones
     UI básicas (`JOB_OBJECT_UILIMIT_*` sobre portapapeles, parámetros,
     pantalla, átomos globales, escritorio y cierre de sesión). Al arrancar
     `--pdf-worker`, antes de cargar PDFium, se activa
     `SetProcessMitigationPolicy(ProcessImageLoadPolicy)` con
     `NoRemoteImages | NoLowMandatoryLabelImages` y se desactivan privilegios
     opcionales del token (`AdjustTokenPrivileges(DisableAllPrivileges)`).
   - **Observabilidad:** contadores atómicos sin datos personales
     (`PdfWorkerStats` vía `pdf_worker_stats()`, con percentiles `p50`/`p95` de
     los últimos 256 renders) expuestos en `--diagnose`.
   - **Empaquetado de `pdfium.dll`:** por defecto viaja junto a `woffices.exe`
     (evita inflar el binario y cargar la DLL desde CWD); la incrustación en un
     solo archivo queda detrás de `--features embedded-pdfium`.

## Consecuencias

- **Positivas:** un crash de C++ en PDFium ya no tumba `woffices.exe`; verdadero
  paralelismo entre lectura e indexación en segundo plano; cero cambios en
  instalador MSI/ZIP ni dependencias externas nuevas.
- **Negativas:** sobrecoste menor por copia en pipe para imágenes grandes y
  arranque de un proceso hijo ligero (`CREATE_NO_WINDOW`).
- **Compatibilidad:** `spawn_render_worker` (en proceso) se conserva para
  pruebas unitarias internas.

## Alternativas descartadas

- **Binario separado `woffices-pdf-worker.exe`:** añade segundo ejecutable al
  MSI/ZIP/CI y riesgo de desincronización de versiones entre padre e hijo.
- **Mantener PDFium en proceso:** no protege frente a violaciones de acceso o
  corrupción de heap en C++.
