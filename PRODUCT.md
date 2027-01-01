# Especificación de producto: Woffices Docs (`v0.18.0`)

Resumen ejecutivo alineado con [README.md](README.md) y la documentación detallada en [docs/woffices-docs/00-vision.md](docs/woffices-docs/00-vision.md).

## 1. Propósito y audiencia

Woffices Docs es una biblioteca, lector y editor (WIP) documental **local-first** para Windows 10/11 x64. Referencia los PDFs en su ubicación original (sin copiarlos ni subirlos) y opera sin cuenta, nube, telemetría ni red obligatoria.

- **Lectura prolongada sin fricción:** scroll continuo con física de resorte (`ScrollSpring`), modo libro (`B`), presentación (`F5`), vista dividida (`Ctrl + \`) y 4 temas de hoja.
- **Organización rápida de colecciones grandes:** búsqueda full-text (`Tantivy` + `texts.redb` con `LZ4`), OCR local opcional (`woffices-ocr`), etiquetas, listas de lectura ordenadas, duplicados `BLAKE3`, vista rápida (*Quick Look* con `Espacio`), pestañas fijadas, sesiones de estudio y enlaces profundos `woffices-docs://`.
- **Privacidad y seguridad por defecto:** `0` `.unwrap()`/`.expect()`/`panic!` en producción, `unsafe` confinado exclusivamente a `woffices-pdf` y diagnósticos/crash reports con rutas redactadas (`<home>`).

## 2. Arquitectura y rendimiento

- **Workspace hexagonal de 10 crates** (`woffices-core`, `woffices-pdf`, `woffices-pdf-edit`, `woffices-ocr`, `woffices-ui`, `woffices-store`, `woffices-search`, `woffices-import`, `woffices-testkit` y `apps/woffices`), edición Rust `2024`, MSRV `1.100`, licencia `MIT`.
- **PDFium aislado en proceso hijo (`--pdf-worker`, `ADR-0021`):** un PDF corrupto no tumba la UI ni corrompe el catálogo.
- **Render progresivo y nítido:** `RENDER_SCALE = 1.0`, `SHARP_SCALE = 1.0`, `MAX_PIXELS_FAST = 6_500_000`, `MAX_PIXELS_SHARP = 16_000_000`, resolución máxima `8192 px`, ClearType calibrado en tema claro/rotaciones pares, rotación nativa en PDFium, *pixel snapping* 1:1 y render por *tiles* `512×512` desde `4 Mpx` (`TILE_ACTIVATE_PIXELS`, caché LRU `12 Mpx`).
- **Caché adaptativa de hojas:** `32–64 Mpx` según viewport HiDPI con mínimo de `MIN_CACHED_PAGES = 4` alrededor de la vista; portadas persistidas en disco como JPEG `q=85` (`<data_dir>/cache/thumbs/<xx>/<hash>_240x312.jpg`, LRU 512 MiB).
- **Zoom estable:** ancla exacta vertical y horizontal (`RowLayout::anchor_scroll_y` / `anchor_scroll_x`), recorte previo en `render_canvas` y `zoom_with_keyboard = false` para no escalar la UI global.

## 3. Empaquetado y plataforma

- **Objetivo principal:** Windows 10/11 x64 (`MSI` por usuario, `ZIP` portable y `woffices.exe`).
- **Distribución de PDFium:** por defecto `pdfium.dll` viaja junto a `woffices.exe`; el modo de archivo único es opt-in con `--features embedded-pdfium` (extrae a `%LOCALAPPDATA%\Woffices\Docs\runtime\` con respaldo en `%TEMP%`).
- La capa de UI (`egui`/`eframe`) y el dominio puro permiten portabilidad futura aportando el binario PDFium y adaptadores de plataforma correspondientes.
