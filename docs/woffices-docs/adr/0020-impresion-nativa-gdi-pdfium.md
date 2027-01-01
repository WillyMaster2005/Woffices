# ADR-0020 — Impresión nativa Windows GDI mediante `FPDF_RenderPage`

**Estado:** Aceptada · **Fecha:** 2026-12-26

## Contexto

Los usuarios esperan poder imprimir documentos PDF (`Ctrl + P`) directamente
desde Woffices Docs. En Windows existen dos riesgos importantes:

1. **Verbo `"print"` de `ShellExecute`:** falla o entra en bucle si el usuario
   asocia `.pdf` a Woffices Docs ([ADR-0018](0018-asociacion-pdf-opt-in.md)), y
   no permite rango de páginas, copias, escala ni imprimir cambios sin guardar.
2. **Rasterizado completo a bitmap (300–600 DPI):** en documentos extensos
   genera picos altos de memoria (~33 MB por página A4 a 300 DPI, ~135 MB a
   600 DPI), colas de impresión muy pesadas y menor nitidez en texto pequeño o
   vectores.

Además, [AGENTS.md](../../../AGENTS.md) exige mantener `unsafe_code = "deny"` en
todo el workspace salvo en `woffices-pdf`, único crate autorizado a tocar FFI,
y sin añadir red, telemetría ni runtimes asíncronos.

## Decisión

Implementar la impresión nativa de Windows encapsulada en `woffices-pdf`
(`crates/woffices-pdf/src/print_win32.rs`) usando `FPDF_RenderPage` directo al
`HDC` del spooler GDI:

1. **Contratos puros en `woffices-core::print`:** `PrintJob`, `PrinterInfo`,
   `PrintOrientation`, `PrintScale`, `PrintPageRange` y `parse_page_ranges`
   (sin dependencias de plataforma ni de UI).
2. **Confinamiento de `unsafe` en `woffices-pdf`:** solo el módulo
   `print_win32` (bajo `#[cfg(target_os = "windows")]`) habilita
   `#[allow(unsafe_code)]`, con comentarios `// SAFETY:` en cada bloque
   `unsafe` y guardas RAII (`Drop`) para `HANDLE`, `HDC`, trabajo GDI,
   `FPDF_DOCUMENT` y `FPDF_PAGE`.
3. **Resolución de la DLL ya cargada:** se registra la ruta exacta de
   `pdfium.dll` al inicializar `PdfEngine` y `print_win32` resuelve los símbolos
   `FPDF_LoadMemDocument`, `FPDF_LoadPage`, `FPDF_GetPageWidthF`,
   `FPDF_GetPageHeightF`, `FPDF_RenderPage`, `FPDF_ClosePage` y
   `FPDF_CloseDocument` mediante `GetModuleHandleW` + `GetProcAddress`, sin
   cargar una segunda copia ni añadir dependencias nuevas a `Cargo.toml`.
4. **Serialización con PDFium:** las peticiones `RenderRequest::PrintDocument`
   se ejecutan dentro del hilo propietario `pdf-render-worker` para garantizar
   acceso exclusivo a PDFium, comprobando un `Arc<AtomicBool>` de cancelación
   entre cada página y emitiendo progreso (`RenderResponse::PrintProgress`).
5. **Diálogo propio en `egui` (`Ctrl + P`):** coherente con el tema
   claro/oscuro, i18n `es/en`, icono Phosphor `PRINTER` y `AccessKit`, con
   selector de impresora, páginas (todas / actual / rango), copias,
   orientación, escala e **Incluir cambios sin guardar** (aplicando `edit_draft`
   a un PDF temporal en `%TEMP%` que se elimina tras leer sus bytes).

## Consecuencias

- **Positivas:** salida vectorial nítida, consumo de RAM y spool mucho más
  bajos, soporte para impresoras físicas y *Microsoft Print to PDF*, cero
  dependencias externas nuevas y `unsafe` confinado en `woffices-pdf`.
- **Negativas:** algunos controladores antiguos pueden presentar artefactos con
  transparencias complejas en modo EMF/vectorial.
- **Mitigación / evolución futura (Fase 2):** dejar preparada una opción
  secundaria *"Imprimir como imagen (300 DPI)"*, doble cara (`duplex`),
  selección de bandeja vía `DocumentPropertiesW` y escala de grises.

## Alternativas

- **Verbo `"print"` de `ShellExecute`:** descartado por el riesgo de bucle con
  ADR-0018 y la falta de control sobre rango, copias y borradores sin guardar.
- **Rasterizado bitmap como único motor:** descartado como arquitectura base
  por peso de spool, memoria y nitidez inferior frente a `FPDF_RenderPage`.
- **Habilitar `pdfium_use_win32` + dependencia directa de `windows`:** se
  evitó en Fase 1 porque `pdfium-render` declara `windows = "0"` sin features y
  forzaría acoplamiento de versión; los externs Win32 mínimos (`winspool`,
  `gdi32`, `kernel32`) evitan dependencias nuevas.
