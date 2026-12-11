# Woffices Docs

Biblioteca documental **local-first** para Windows 10/11 x64. Woffices Docs
referencia tus PDFs en su sitio: no los copia, no los sube y no necesita cuenta,
nube ni telemetría. La interfaz está en español y el diseño se prepara para
i18n es/en.

> Estado: M1 en curso. El lector nativo (PDFium + egui), el catálogo local con
> redb, la importación de carpetas en segundo plano y el shell de biblioteca ya
> funcionan. La extracción de texto, la búsqueda y la reconciliación están
> pendientes. Consulta el [roadmap](docs/woffices-docs/09-roadmap.md) y el
> [ADR-0011](docs/woffices-docs/adr/0011-catalogo-redb-m1.md) sobre el catálogo
> temporal.

## Características de la biblioteca

- Importación de carpetas con PDFs en un hilo propio: la UI no se bloquea.
- Hash BLAKE3 por contenido: los duplicados no se añaden dos veces.
- Metadatos (páginas, título y autor) leídos por PDFium en su worker.
- Retícula editorial virtualizada, vista de lista, filtros y búsqueda local.
- El catálogo vive en `%LOCALAPPDATA%\Woffices\Docs\catalog.redb`; los PDFs se
  referencian en su ruta original.

## Características del lector

- Lectura continua con virtualización: solo se rasterizan las hojas visibles.
- Render en un hilo propietario de PDFium; la UI nunca bloquea.
- Render progresivo: pasada rápida y, al detenerse, pasada nítida.
- Cuatro temas de hoja: claro, oscuro suave, oscuro invertido y sepia.
- Navegación por página, índice lateral, zoom con anclaje y drag-to-scroll.
- Apertura por selector nativo, drag & drop o argumento de línea de comandos.
- PDFium se embebe en el binario y se extrae a `%TEMP%` con un nombre único por
  versión.

## Estructura del workspace

```text
Cargo.toml                 # [workspace]
crates/
  woffices-core/           # dominio puro: tipos y errores. Sin egui/SQLite/PDFium
  woffices-pdf/            # PDFium: render, filtros y worker. Único con FFI
  woffices-ui/             # tema y componentes egui. Sin adaptadores ni std::fs
  woffices-store/          # catálogo local con redb (SQLite, ver ADR-0011)
  woffices-search/         # (M2) Tantivy
  woffices-import/         # recorrido, hash BLAKE3 y plan de importación
apps/
  woffices/                # binario: composición, estado y wiring
assets/                    # fuentes y licencias de terceros (cuando existan)
docs/woffices-docs/        # visión, arquitectura, UI, datos, calidad y ADR
```

Reglas de dependencia y convenciones completas en [AGENTS.md](AGENTS.md).

## Requisitos

- Toolchain estable de Rust (MSRV 1.100, edición 2024).
- `pdfium.dll` x64 en la raíz del workspace para desarrollo y tests.
- Windows 10/11 x64. No hay soporte de otras plataformas en el MVP.

## Comandos

```powershell
cargo run -p woffices -- sample.pdf
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
.\build-release.ps1
```

El ejecutable release se genera en `dist\woffices.exe`. El script usa un
sustituto de `dlltool` y `rust-lld` para que la toolchain `windows-gnu` compile
sin instalar MinGW.

## Atajos

| Atajo | Acción |
| :--- | :--- |
| `Esc` | Volver del lector a la biblioteca |
| `Ctrl + O` | En la biblioteca, importar una carpeta; en el lector, abrir un PDF |
| `Ctrl + +` / `Ctrl + -` | Zoom |
| `Ctrl + rueda` | Zoom continuo |
| `Ctrl + 0` | Zoom al 100 % |
| `←` / `→`, `RePág` / `AvPág` | Página anterior / siguiente |
| `Home` / `End` | Primera / última página |

## Documentación

La fuente de verdad vive en [`docs/woffices-docs/`](docs/woffices-docs/):

- [Visión](docs/woffices-docs/00-vision.md) y [requisitos](docs/woffices-docs/01-requisitos.md).
- [Arquitectura](docs/woffices-docs/02-arquitectura.md) y [diseño detallado](docs/woffices-docs/03-diseno-detallado.md).
- [UI/UX](docs/woffices-docs/04-ui-ux.md) y [datos](docs/woffices-docs/05-datos-y-configuracion.md).
- [Estudio de apariencia](docs/woffices-docs/diseno/estudio-apariencia.md) y [vistas](docs/woffices-docs/diseno/vistas.md).
- [Roadmap](docs/woffices-docs/09-roadmap.md) y [ADR](docs/woffices-docs/adr/README.md).

El prototipo de `docs/woffices-docs/diseno/prototipo/` es el contrato visual,
no una base de código.
