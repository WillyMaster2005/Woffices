# Woffices Docs

Biblioteca y lector documental **local-first** para Windows 10/11 x64.
Woffices Docs referencia tus PDFs en su sitio: no los copia, no los sube y no
requiere cuenta, nube, red ni telemetría. La interfaz está disponible en
**español e inglés** en vivo.

> **Estado (`0.11.0`):** Beta funcional con hitos M1–M4 completados y base de
> M5 verificada (MSI, benchmarks a 50k docs, impresión nativa GDI, diagnóstico
> redactado y `AccessKit`). La **edición de PDF** sigue etiquetada como **WIP**
> (en desarrollo): usa **Guardar copia…** por defecto antes de sustituir un
> archivo original.

## Qué incluye

### Biblioteca y búsqueda
- Importación en segundo plano con hash **BLAKE3** (sin duplicados) y lectura
  de metadatos/portadas vía PDFium.
- Reconciliación automática al arrancar, periódica y por vigilancia en tiempo
  real (`notify`, solo con la app abierta; ignora rutas de red).
- Árbol de carpetas importadas, filtros combinables, etiquetas con acciones
  masivas, favoritos, estado leído/no leído y búsquedas guardadas.
- Gestión segura de archivos faltantes desde la biblioteca: **Reubicar
  archivo…** (conservando etiquetas y progreso), eliminación individual y
  **Quitar faltantes (N)** sin borrar archivos en disco.
- Extracción de texto y búsqueda **full-text** con **Tantivy** (p95 de
  `16.14 ms` con 50 000 documentos en release) y fragmentos resaltados.
- Respaldo portable JSON de metadatos y progreso.
- **Notificaciones nativas de Windows** para PDFs nuevos (toggle y botón
  **Probar** en **Ajustes → Biblioteca**). Con el MSI instalado usan la
  identidad `Woffices.Docs` y el protocolo `woffices-docs://` con botón
  **Abrir archivo** / **Abrir biblioteca**; en modo portátil usan respaldo de
  PowerShell.

### Lector y anotaciones
- Scroll continuo virtualizado, render progresivo en hilo propio de PDFium,
  pestañas múltiples, doble página y temas de hoja (original, oscuro suave,
  oscuro invertido y sepia).
- Panel lateral (`I`) con tres pestañas: **Índ./Capítulos**, **Páginas**
  (miniaturas, acciones y reordenamiento con arrastrar y soltar) y **Notas**
  (notas adhesivas `/Text` y resaltados/marcados guardados con filtros, salto a
  página, edición y borrado seguro).
- Impresión nativa Windows GDI (`Ctrl + P` en el lector o **Imprimir…** en la
  biblioteca, ADR-0020): rango de páginas, orientación, escala, doble cara,
  modo imagen 300 DPI, propiedades del controlador y ajustes persistidos en
  `config.toml` (validada con `Microsoft Print to PDF`).
- Exportar página actual como PNG, extraer rango de páginas y unir varios PDFs.
- **Edición de PDF (WIP):** cuadros de texto, imágenes PNG/JPEG, resaltado,
  notas adhesivas, operaciones de página y redacción acotada (incluye fuentes
  `Type0/CID` horizontales con `DescendantFonts`), con vista previa en vivo de
  1 página, 7 familias OFL embebidas, ribbon y menú contextual compactos de
  2 filas, estilos inline preservados (negrita, cursiva, subrayado, tachado,
  superíndice/subíndice, tracking `Tc`), justificado real (incl. `Type0/CID`),
  listas simples, brocha de formato, atajos `Ctrl+B/I/U`, diálogo de
  confirmación al cerrar con cambios pendientes y edición sin pérdida de
  imágenes existentes (`TransformImage` vía matriz `cm`: mover, redimensionar,
  rotar 90°, voltear H/V y reemplazar en el sitio sin alterar texto solapado).

### Privacidad, diagnóstico y accesibilidad
- Asociación opt-in de `.pdf` en Windows (sin modificar `UserChoice`).
- Diagnóstico local sin datos personales (`woffices --diagnose`) e informes
  locales redactados de pánicos en `<data_dir>/crashes/` (máximo 10 archivos,
  `%USERPROFILE%`/`%HOME%` enmascarado como `<home>`).
- Navegación por teclado con foco visible y etiquetas `AccessKit` en controles
  de lector, índice y ajustes.

## Guía rápida

1. **Instalar:** ejecuta `WofficesDocs-0.11.0-x64.msi` (instalación por usuario,
   sin privilegios de administrador) o abre `woffices.exe` en modo portable.
2. **Importar:** añade una o varias carpetas desde el recorrido inicial,
   **Ajustes → Biblioteca** o arrastrando carpetas/PDFs a la ventana.
3. **Buscar y abrir:** escribe en la barra de búsqueda o pulsa `Ctrl + K` para
   abrir la paleta de comandos.
4. **Editar con seguridad:** activa **Editar** en el lector, revisa la vista
   previa y guarda con **Guardar copia…** (recomendado mientras la edición
   siga en WIP).
5. **Diagnóstico:** si necesitas revisar el estado del catálogo o reportar un
   fallo, ejecuta `woffices --diagnose` (no expone rutas ni títulos).

## Atajos principales

| Atajo | Acción |
| :--- | :--- |
| `Ctrl + K` | Paleta de comandos |
| `F1` | Diálogo de atajos |
| `I` | Abrir/cerrar panel lateral (Capítulos / Páginas / Notas) |
| `Ctrl + P` | Imprimir documento (lector) |
| `Ctrl + F` | Buscar dentro del documento |
| `Esc` | Cerrar diálogo/panel o volver a la biblioteca |
| `Ctrl + O` | Importar carpeta (biblioteca) / abrir PDF (lector) |
| `Ctrl + +` / `Ctrl + -` / `Ctrl + 0` | Zoom / restablecer al 100 % |
| `D` | Vista a doble página |
| `←` / `→`, `RePág` / `AvPág` | Página anterior / siguiente |
| `Home` / `End` | Primera / última página |

## Estructura del workspace

```text
Cargo.toml                 # [workspace] (fuente única de versión)
crates/
  woffices-core/           # dominio puro: tipos y errores. Sin egui/redb/PDFium
  woffices-pdf/            # PDFium: render, filtros y worker. Único con unsafe/FFI
  woffices-pdf-edit/       # edición, anotaciones y páginas PDF (lopdf, Rust puro)
  woffices-ui/             # tema, i18n, AccessKit y componentes egui
  woffices-store/          # catálogo y textos locales con redb (ADR-0011/0014)
  woffices-search/         # índice full-text con Tantivy
  woffices-import/         # recorrido, hash BLAKE3, watcher y reconciliación
  woffices-testkit/        # fixtures deterministas, integración y benchmarks
apps/
  woffices/                # binario: composición, CLI, config, crash y plataforma
installer/                 # instalador MSI (WiX v5) por usuario
docs/woffices-docs/        # visión, arquitectura, UI, datos, calidad y ADRs
```

Reglas de dependencia y convenciones completas en [AGENTS.md](AGENTS.md).

## Requisitos y comandos

- Rust estable (MSRV `1.100`, edición `2024`).
- `pdfium.dll` x64 en la raíz del workspace para desarrollo y pruebas.
- Windows 10/11 x64. WiX `5.x` (`dotnet tool install --global wix`) si deseas
  empaquetar el MSI localmente.

```powershell
cargo run -p woffices -- sample.pdf
cargo run -p woffices -- --diagnose
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace -- --test-threads=1
cargo run -p woffices-testkit --example bench --release -- --full
.\build-release.ps1
.\build-msi.ps1 -BuildRelease
.\build-zip.ps1
```

Los artefactos se generan en `dist\woffices.exe` y
`dist\WofficesDocs-<version>-x64.msi`.

## Documentación

- [Guía de usuario](docs/woffices-docs/guia-usuario.md) (primeros pasos, privacidad, impresión y solución de problemas).
- [Visión](docs/woffices-docs/00-vision.md) y [requisitos](docs/woffices-docs/01-requisitos.md).
- [Arquitectura](docs/woffices-docs/02-arquitectura.md) y [diseño detallado](docs/woffices-docs/03-diseno-detallado.md).
- [UI/UX](docs/woffices-docs/04-ui-ux.md) y [datos](docs/woffices-docs/05-datos-y-configuracion.md).
- [Calidad](docs/woffices-docs/06-calidad.md) y [distribución](docs/woffices-docs/07-distribucion.md).
- [Roadmap](docs/woffices-docs/09-roadmap.md) y [ADRs](docs/woffices-docs/adr/README.md).

## Licencia

El código propio de Woffices Docs se distribuye bajo la licencia **MIT**
([LICENSE](LICENSE)). Los componentes de terceros y las fuentes tipográficas
embebidas conservan sus respectivas licencias (PDFium BSD-3-Clause y librerías
nativas en [licenses/](licenses/), fuentes SIL OFL 1.1 en
`assets/fonts/*-OFL.txt` y crates de Rust); consulta
[THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md) o **Ajustes → Acerca de →
Ver licencias de terceros** dentro de la aplicación.
