# Changelog

Todos los cambios notables de **Woffices Docs** se documentan en este archivo.
El formato sigue [Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/) y el
versionado sigue [SemVer](https://semver.org/lang/es/). La fuente única de
verdad de la versión vive en `[workspace.package].version` dentro de `Cargo.toml`.

## [0.18.0] - 2027-01-01

> **Aviso importante (WIP):** La edición de PDF sigue **en desarrollo** y el resultado puede variar o fallar en algunos documentos complejos (especialmente fuentes `Type3`/`Type0` sin mapa, imágenes inline `BI..EI` o subconjuntos con glifos faltantes). Por defecto usa **Guardar copia…** y revisa el archivo resultante antes de sustituir el original.
>
> **Nota de impresión:** La impresión nativa Windows GDI se validó de extremo a extremo contra `Microsoft Print to PDF` (vectorial e imagen 300 DPI); aún no se ha probado en una impresora física.

### Añadido
- **modo libro (hojear)** (`ADR-0024`): visualización en pliego de dos páginas con opción de portada independiente, paso animado de hoja, HUD compacto y atajo `B` (`5755a50`)
- **enlaces profundos `woffices-docs://`**: copia de enlace exacto a documento y página (y desde notas/citas) para abrir directamente esa ubicación (`7fbf996`)
- **vista rápida (*Quick Look* con `Espacio`)**: previsualización instantánea desde **Biblioteca** con precarga de `página + 1`, navegación por teclado y salto discreto `Pág. N` (`7fbf996`, `746e1cf`)
- **pestañas fijadas y sesiones de estudio** (`ADR-0025`): fijar documentos de consulta al inicio de la barra superior y guardar/restaurar conjuntos de pestañas abiertas (`7fbf996`)
- **render por *tiles* en zoom alto (`200%–400%`)**: teselas `512×512` a escala física 1:1 con caché LRU (`12 Mpx`, ~48 MB) y capa base acotada (`1ec7139`)

### Cambiado y mejorado
- **optimización de biblioteca y lector (rondas 1–4)**: `duplicate_titles` y `tab_entries` cacheados, `hovered` guard, `render_palette_cached`, `ThumbLru` `O(log N)`, dedup exacto en `library_counts` y `duplicate_title_ids_slice`, `DocSlice<'a>` + `visible_indices`, caché `OnceCell` en `DocumentFilter::apply_refs` y `folder_contains_normalized` sin asignaciones (`7fbf996`, `746e1cf`, `1ec7139`)
- **pipeline de renderizado PDF**: `SHARP_SCALE = 1.0` (`-75 %` píxeles/RAM/IPC frente a `2.0x`), ClearType calibrado solo en tema claro y rotaciones pares, rotación nativa en PDFium, *pixel snapping* 1:1 y render directo `Sharp` en reposo (`746e1cf`, `912a21a`)
- **pulido de edición e interfaz**: bordes de bloques activos al entrar en edición, cabecera equilibrada, pestaña inicio persistente al cerrar documentos, copia contextual en **Favoritos** vacío y paridad `es`/`en` en búsqueda y tooltips no interactivos del lateral (`5755a50`, `7fbf996`)

### Corregido
- **franjas parciales, `F5` y zoom global de `egui`**: pintado unificado `paint_page_bands`, conservación del fotograma previo en `F5` hasta completar la diapositiva y `zoom_with_keyboard = false` para no escalar toda la interfaz con `Ctrl + +/-/0` (`746e1cf`, `9abb15c`)
- **estabilidad y ancla exacta al hacer zoom**: `CanvasDocument::zooming` pausa *pixel snapping* y teselas durante el zoom progresivo; `RowLayout::anchor_scroll_y` con acumulación `f64` e `item_spacing.y = 0.0` eliminan el salto vertical proporcional al número de página; `RowLayout::anchor_scroll_x` y el recorte previo en `render_canvas` eliminan la sacudida horizontal con touchpad (`1ec7139`, `87f6cf7`)

### Pruebas
- suite del workspace verificada: **502 passed, 0 failed, 1 ignored** (`scripts/check-boundaries.ps1` OK sobre 10 crates, `cargo fmt --all --check` OK y `cargo clippy --workspace --all-targets -- -D warnings` OK; SHA-256 de `pdfium.dll` verificado)

## [0.17.0] - 2026-12-31

> **Aviso importante (WIP):** La edición de PDF sigue **en desarrollo** y el resultado puede variar o fallar en algunos documentos complejos (especialmente fuentes `Type3`/`Type0` sin mapa, imágenes inline `BI..EI` o subconjuntos con glifos faltantes). Por defecto usa **Guardar copia…** y revisa el archivo resultante antes de sustituir el original.
>
> **Nota de impresión:** La impresión nativa Windows GDI se validó de extremo a extremo contra `Microsoft Print to PDF` (vectorial e imagen 300 DPI); aún no se ha probado en una impresora física.

### Añadido
- **barra de título sin marco y tira de pestañas estilo navegador**: ventana personalizada con `with_decorations(false)` en `woffices-ui/src/titlebar.rs` (arrastre, doble clic maximizar, bordes de redimensionado seguros sin invadir `×`), pestaña fija **`[W] Woffices`** con menú contextual rápido (Biblioteca, Buscar, Paleta, Importar, Reconciliar, Pausar/Reanudar ingesta, Ajustes, Atajos, Reabrir pestaña cerrada, Cerrar todas), redimensionado flexible de pestañas, desvanecimiento suave en desborde (`egui::Mesh` premultiplicado) y selector contador `n ⌄` con filtro autoenfocado y **Cerrar todas** (`76fea84`, `742591d`, `81e5167`)
- **reabrir pestaña cerrada (`Ctrl+Shift+T`) y reordenar por arrastre**: pila LIFO acotada en sesión (`MAX_CLOSED_TABS = 12`, restaurando página/zoom/scroll y persistiendo el orden en `config.toml`), atajo global en `F1` y arrastre horizontal con guía de inserción `2 px` y píldora flotante (`81e5167`)
- **vista dividida / comparación de PDFs (`ADR-0023`)**: dos paneles lado a lado para comparar dos PDFs o dos páginas del mismo documento, con scroll independiente o sincronizado, intercambio de paneles y exclusión limpia mientras el modo edición está activo (`a94d10f`, `755204c`)
- **rotación temporal de vista (`Ctrl+Shift+R`)**: giro en pasos de `90°` con botón visible en la barra del lector sin modificar el archivo en disco; restablece a `0°` al volver a **Biblioteca** o al entrar en edición y desactiva hit-test de texto/notas/imágenes mientras está rotada (`76fea84`, `81e5167`)

### Cambiado y mejorado
- **unificación visual Opción B en toda la app**: paneles laterales planos continuos sobre `Theme::bg_canvas()` con una única divisoria de `1 px` en **Biblioteca** (expandido y raíl colapsado), **Ajustes**, **Índice**, **Detalles** y **Búsqueda** (eliminando el último `SidePanel` flotante), divisor inferior en `library_status`, ocultado de contadores `0`, cabeceras en minúsculas y rondas 1–3 de pulido visual `impeccable` en popovers, selector de color propio y modales **Atajos (`F1`)** / **Licencias** (único botón `×` y `scroll_gutter`) (`d41148c`, `755204c`, `384f831`, `742591d`, `247110b`, `81e5167`)
- **motor de scroll unificado (`ScrollSpring`) y paridad `es`/`en`**: todos los `ScrollArea` comparten la misma física de inercia, `search.rs` aplica `clean_display_title`/`clean_display_author` y traduce cadenas pendientes en resultados/vista vacía, y `.gitattributes` clasifica docs, headers y skills para Linguist (`a8fae63`, `184dfc1`, `247110b`, `81e5167`)

### Corregido
- **cierre inesperado `0xC0000005` en PDFs con anotaciones `/AP`**: mitigado el UB de `pdfium-render 0.8.37` evitando consultar color sobre anotaciones con stream de apariencia (`76fea84`)
- **modo presentación y límite de pestañas**: corregidas las páginas en blanco al avanzar rápido con teclado y los avisos silenciosos al alcanzar `MAX_TABS = 20` (`184dfc1`, `76fea84`)
- **rotación y diálogo de atajos**: corregido el sombreado horizontal de portadas con imagen al rotar `90°`, oculto el HUD flotante bajo modales abiertos y separada la barra de scroll de las teclas en `F1` (`81e5167`)

### Pruebas
- suite del workspace verificada: **445 passed, 0 failed, 1 ignored** (`scripts/check-boundaries.ps1` OK sobre 10 crates, `cargo fmt --all --check` OK y `cargo clippy --workspace --all-targets -- -D warnings` OK; SHA-256 de `pdfium.dll` verificado)

## [0.16.0] - 2026-12-30

> Incluye también los cambios de `0.15.1` (no publicada como tag independiente).
>
> **Aviso importante (WIP):** La edición de PDF sigue **en desarrollo** y el resultado puede variar o fallar en algunos documentos complejos (especialmente fuentes `Type3`/`Type0` sin mapa, imágenes inline `BI..EI` o subconjuntos con glifos faltantes). Por defecto usa **Guardar copia…** y revisa el archivo resultante antes de sustituir el original.
>
> **Nota de impresión:** La impresión nativa Windows GDI se validó de extremo a extremo contra `Microsoft Print to PDF` (vectorial e imagen 300 DPI); aún no se ha probado en una impresora física.

### Añadido
- **modo presentación (`F5`)**: pantalla completa sin HUD en `woffices-ui/src/reader/presentation.rs` con escenario mate oscuro, ajuste **página completa** por defecto y **ancho de pantalla** (`F`), navegación limpia con flechas/`Espacio`/`RePág`/`AvPág`/`Inicio`/`Fin`/clic (20 % izquierdo retrocede, resto avanza o clic derecho)/rueda (enfriamiento de `160 ms`), precarga de la página siguiente a calidad `Sharp` sin alterar el zoom guardado, icono `PRESENTATION` en la barra del lector, entrada en `Ctrl + K` y atajos en `F1`; `F5` conserva la reconciliación fuera del lector (`41e5320`)
- **paspartú adaptativo para portadas y miniaturas apaisadas**: `fit_cover_rect` (`contain`, sin recortar ni deformar) en biblioteca (cuadrícula, lista y detalles), búsqueda y miniaturas del índice (`outline.rs`). En cuadrícula, las diapositivas se centran sobre un paspartú uniforme teñido con el color promedio real superior/inferior muestreado de la miniatura (`sample_edge_colors`, ignorando bordes de antialiasing), con 2 pliegues sutiles de mazo e icono discreto `PRESENTATION` adaptativo (`41e5320`)

### Cambiado y mejorado
- **RAM al volver a Biblioteca, fade del HUD y refresco condicional**: `release_inactive_reader_caches()` libera vistas, colas, miniaturas del índice y caché de vista previa limpia al salir del lector; el HUD ignora micro-movimientos ≤ 2 px y desvanece a ~30 Hz; `refresh_library()` solo se ejecuta si hubo cambios reales de página o estadísticas (`41e5320`)
- **evaluación de backend gráfico (`wgpu` vs `glow`)**: tras medir ambos en release sobre Intel UHD Graphics 620, se mantiene `glow` por defecto (menor RAM: `134–238 MB` privados frente a `282–455 MB` en `wgpu`, `-5,04 MB` de binario y compatibilidad total en Windows)

### Pruebas
- suite del workspace verificada: **411 passed, 0 failed, 1 ignored** (`scripts/check-boundaries.ps1` OK sobre 10 crates, `cargo fmt --all --check` OK y `cargo clippy --workspace --all-targets -- -D warnings` OK; incluye 4 tests de `reader::presentation`, 2 de `fit_cover_rect` y 2 de `sample_edge_colors`)

## [0.15.1] - 2026-12-30 (sin tag independiente; incluida en `0.16.0`)

> **Aviso importante (WIP):** La edición de PDF sigue **en desarrollo** y el resultado puede variar o fallar en algunos documentos complejos (especialmente fuentes `Type3`/`Type0` sin mapa, imágenes inline `BI..EI` o subconjuntos con glifos faltantes). Por defecto usa **Guardar copia…** y revisa el archivo resultante antes de sustituir el original.
>
> **Nota de impresión:** La impresión nativa Windows GDI se validó de extremo a extremo contra `Microsoft Print to PDF` (vectorial e imagen 300 DPI); aún no se ha probado en una impresora física.

### Añadido
- **caché persistente de portadas en disco**: `apps/woffices/src/thumb_cache.rs` almacena miniaturas JPEG `q=85` indexadas por hash `BLAKE3` en `<data_dir>/cache/thumbs/<xx>/<hash>_240x312.jpg` (escritura atómica, limpieza de corruptos y límite LRU de 512 MiB), con botón **Vaciar caché de portadas** en **Ajustes → Biblioteca** y resumen redactado en `--diagnose` (`7b89f46`)

### Cambiado y mejorado
- **modularización, errores tipados y fronteras**: `0` `#[allow(...)]` en producción, `0` `Result<T, String>` en todo el workspace, aislamiento de `win_sandbox.rs` en `woffices-pdf`, descomposición modular de `app/mod.rs`, `library/mod.rs` y `redact/mod.rs`, y paridad `es/en` completa en avisos/toasts (`7b89f46`)
- **rendimiento y memoria en catálogo, biblioteca y lector**: `DocumentFilter::apply_refs` (elimina la doble lectura de `redb`), `selected_flags` y `HashSet` en `grid.rs`/`list.rs`/`details.rs` (corrige escaneos `O(S×N)`), texturas GPU compartidas por `content_hash`, poda `prune_thumb_cache_now`, `opt-level = 2` en `image`/`blake3`/`tantivy`/`lopdf`, `Cow` + `contains_ci` en paleta y barra lateral, `panel_primary_button_icon` / `panel_action_row_icon` / `semantic_pill` sin `format!`, `rustc_hash::FxHashMap` en mapas internos calientes (reutilizando `rustc-hash 2.1.3` ya presente en `Cargo.lock`) y limpieza de asignaciones + paridad `es/en` en `settings.rs` y `search.rs` (`ac7ac3e`, `92086b3`)
- **documentación**: `README.md` y `README.en.md` actualizados a **10 crates** (incluyendo `woffices-ocr` en el diagrama Mermaid y estructura) y tabla de benchmarks `10k` en release (`92086b3`)

### Corregido y mejorado
- **CPU en reposo y arranque (`egui 0.29` / `woffices-import` / `epaint`)**:
  - eliminada la activación accidental de `options.repaint_on_widget_change = !animating_scroll` en `apps/woffices/src/app/mod.rs`, que dejaba `repaint_on_widget_change = true` (el valor por defecto de `egui 0.29` es `false`, `rerun#5018`) y provocaba bucles continuos a `16,6 ms` en Biblioteca y Lector incluso sin puntero dentro de la ventana
  - nuevos helpers `non_interactive_hover_text` y `show_non_interactive_tooltip_ui` en `woffices-ui/src/theme.rs` (`Order::Tooltip`, `interactable(false)`, `movable(false)`), aplicados a tarjetas/filas de biblioteca (`grid.rs`, `list.rs`), `header.rs`, `tabs.rs`, `search.rs`, `settings.rs`, `close_icon_button` y notas adhesivas del lector (`screens.rs`), corrigiendo el bucle tooltip-hover en ventanas estrechas a `144 DPI`
  - `woffices-import::scan_pdf_files_with_known` y `CompiledExclude`: reutilizan `content_hash` cuando coinciden ruta canónica, tamaño y `mtime`, usan `entry.file_type()` sin `stat` redundantes y precompilan exclusiones con búferes reutilizables (baja la CPU de arranque con ~43 900 archivos de ~20 s a ~0 % en reposo)
  - `epaint` con `opt-level = 2` en perfil `dev` (subida de franjas `2448×1159` de ~190 ms a 6–14 ms) y `ColorImage::from_rgba_premultiplied` para páginas y miniaturas opacas
  - `ThumbCacheWorker::try_recv` ahora devuelve `Result<_, TryRecvError>` y `drain_thumb_cache` limpia `pending_disk_thumbnails` si el hilo se desconecta

### Pruebas
- suite del workspace verificada: **403 passed, 0 failed, 1 ignored** (`scripts/check-boundaries.ps1` OK sobre 10 crates, `cargo fmt --all --check` OK y `cargo clippy --workspace --all-targets -- -D warnings` OK; incluye `narrow_hidpi_card_hover_tooltip_settles_without_loop` y `scan_pdf_files_with_known_reuses_hash_only_when_size_and_mtime_match`)

## [0.15.0] - 2026-12-30

> **Aviso importante (WIP):** La edición de PDF sigue **en desarrollo** y el resultado puede variar o fallar en algunos documentos complejos (especialmente fuentes `Type3`/`Type0` sin mapa, imágenes inline `BI..EI` o subconjuntos con glifos faltantes). Por defecto usa **Guardar copia…** y revisa el archivo resultante antes de sustituir el original.
>
> **Nota de impresión:** La impresión nativa Windows GDI se validó de extremo a extremo contra `Microsoft Print to PDF` (vectorial e imagen 300 DPI); aún no se ha probado en una impresora física.

### Añadido
- **OCR local opcional (`ADR-0022`)**: nuevo crate `woffices-ocr` (`0` `unsafe`) con `Windows.Media.Ocr` nativo de Windows 10/11 (sin peso extra) y soporte opcional para Tesseract en proceso hijo aislado, renderizado `Gray8` con mejora de contraste, cola en segundo plano (pausar/reanudar/cancelar), ajustes en **Ajustes → Índice**, diagnóstico en `--diagnose` e invalidación automática al cambiar `content_hash` (`3e5409e`)
- **OCR en lectura, edición y búsqueda + copia buscable (`3 Tr`)**: persistencia de coordenadas `OcrWord` en `texts.redb`, inyección en lector/editor/`Ctrl + F` (con ruta rápida para documentos 100 % OCR y fusión híbrida), pastilla **OCR** con tooltip, **Exportar texto** habilitado para OCR cortos y **Guardar copia con OCR…** que incrusta una capa de texto invisible `3 Tr` (`3e5409e`)
- **diálogos modales unificados**: primitivas `modal_dialog`, `modal_body`, `modal_footer`, `modal_callout` y botones semánticos en `woffices-ui/src/theme.rs` (velo atenuado, cabecera con icono Phosphor, `Escape` seguro frente a popups abiertos y contraste WCAG verificado en *Obsidiana*, *Noche cálida* y *Papel claro*); migradas las 15 ventanas `egui::Window::new` (`3e5409e`)
- **presentación y transparencia**: capturas reales y badge de Rustyard en `README.md`/`README.en.md`, y sección declarando el uso de IA asistida durante el desarrollo (`3a37782`, `dd8c2f8`, `515380b`)

### Corregido y mejorado
- **reapertura de pestaña activa desde Biblioteca**: `switch_to_tab` y `open_in_new_tab` ahora vuelven a `Screen::Reader` aunque el PDF ya fuera la pestaña activa (`3e5409e`)
- **exportación de texto completo**: corregido `text.text_between(0, usize::MAX)` a `text.chars.len() - 1` en `export_document_text_dialog`, que devolvía cadena vacía (`3e5409e`)

### Pruebas
- suite del workspace verificada: **390 passed, 0 failed, 1 ignored** (incluye `modal_dialog_renders_and_respects_escape_and_open_popups`, `woffices-ocr`, `OcrWord` y capa `3 Tr`)

## [0.14.0] - 2026-12-29

> **Aviso importante (WIP):** La edición de PDF sigue **en desarrollo** y el resultado puede variar o fallar en algunos documentos complejos (especialmente fuentes `Type3`/`Type0` sin mapa, imágenes inline `BI..EI` o subconjuntos con glifos faltantes). Por defecto usa **Guardar copia…** y revisa el archivo resultante antes de sustituir el original.
>
> **Nota de impresión:** La impresión nativa Windows GDI se validó de extremo a extremo contra `Microsoft Print to PDF` (vectorial e imagen 300 DPI); aún no se ha probado en una impresora física.

### Añadido
- **aislamiento de PDFium en proceso hijo** (`woffices-pdf`) y optimizaciones del lector, rotación libre para cuadros de texto/fotos/objetos y tipografía **Moderna** por defecto (`5cfcda9`)
- **lectura activa y navegación**: historial de saltos (`Alt + ←` / `Alt + →`) por pestaña, marcadores personales persistentes (`redb` v5, `Ctrl + B`, pestaña **Marc.** con renombrado inline) (`40a9b31`)
- **marcado `/Underline` y `/StrikeOut` + exportación**: citas de texto extraídas en **Notas** y exportación de anotaciones y de texto completo a **Markdown** y **JSON** (`40a9b31`)
- **precisión en el editor PDF**: guías magnéticas (`Alt` desactiva), inspector numérico `X/Y/W/H/°` y orden Z, multiselección con marquesina, **firma rápida reutilizable** (dibujo libre o PNG) y utilidades offline (**PDF desde imágenes**, **marca de agua**, **numeración de páginas** y **compresión JPEG**) (`40a9b31`)
- **organización de biblioteca**: resolución guiada de **duplicados** por `BLAKE3` (con envío opcional a la Papelera tras confirmación), botón `+` y persistencia en **ETIQUETAS** (`custom-tags.txt`, sin límite de 20) y **Listas de lectura** ordenadas sobre la tabla `collections` (orden manual `↑`/`↓` e insignias `#1..`, progreso agregado, **Continuar lista**, **Abrir en pestañas**, **Unir en PDF** y respaldo portable JSON) (`40a9b31`)

### Corregido y mejorado
- **paleta de comandos `Ctrl + K`**: altura compacta y posición centrada sin tapar la barra de búsqueda ni las pestañas del lector, barra de scroll visible (`floating = false`), seguimiento automático con flechas `↑`/`↓` sin conflicto con el cursor quieto y reseteo al filtrar (`40a9b31`)
- **scroll de la rueda dentro del lector**: `capture_canvas_wheel` ahora respeta `reader_modal_open()` y los paneles fuera del lienzo para no borrar `smooth_scroll_delta` cuando `Ctrl + K`, diálogos, pestañas o el índice están activos (`40a9b31`)

### Pruebas
- suite del workspace verificada: **376 passed, 0 failed, 1 ignored**, incluyendo pruebas para migración `redb` v5, marcadores, marcado `/Underline`/`/StrikeOut`, guías magnéticas, firmas, utilidades PDF, exportación de citas/texto MD/JSON, paleta `Ctrl + K` con scroll y flechas, creación de etiquetas y **Listas de lectura** con respaldo JSON

## [0.13.0] - 2026-12-28

> **Aviso importante (WIP):** La edición de PDF sigue **en desarrollo** y el resultado puede variar o fallar en algunos documentos complejos (especialmente fuentes `Type3`/`Type0` sin mapa, imágenes inline `BI..EI` o subconjuntos con glifos faltantes). Por defecto usa **Guardar copia…** y revisa el archivo resultante antes de sustituir el original.
>
> **Nota de impresión:** La impresión nativa Windows GDI se validó de extremo a extremo contra `Microsoft Print to PDF` (vectorial e imagen 300 DPI); aún no se ha probado en una impresora física.

### Añadido
- **tema `Noche cálida` (`UiTheme::WarmDark`) y tipografía editorial (`UiFont`)**: alterna entre *Editorial* (`Lora`, `Open Sans`, `JetBrains Mono`) y *Sistema*, con tarjetas de vista previa de paleta en **Ajustes**, menú rápido de apariencia en la biblioteca y 4 entradas explícitas en la paleta de comandos (`Ctrl K`) (`f8ca210`)
- **capas para imágenes existentes (`ImageLayer`)**: `TransformImage` sustituye `detached: bool` por `OriginalSlot`, `BehindText` (por defecto) y `Front`, liberando las imágenes movidas o redimensionadas de su máscara de recorte (`W n` / `Form XObject`) sin ocultar el texto original; menú contextual con sección **CAPA** (`e09c9de`)
- **aplanado de anotaciones y endurecimiento `ADR-0016`**: nuevas APIs `flatten_annotations` / `flatten_annotations_overwrite` (conservando `/Widget` y `/Link`) y comprobaciones conservadoras para fuentes `Type3` y `Type0` (`Identity-V` / sin `DescendantFonts`) bajo redacción (`e09c9de`)

### Corregido y mejorado
- **detección de fuentes monoespaciadas mal marcadas** (`engine.rs`): reconoce fuentes como `BIIIXA+Supply-Light/Medium` cuyos descriptores PDF declaran `Serif` sin `FixedPitch` a partir de la uniformidad real de avances `width / font_size`, evitando el salto visual a Times New Roman al editar (`21d0ebc`)
- **separación de viñetas y pesos distintos** (`group_page_text_blocks`): `TextStyle` expone `font_weight` y `font_id`; se separan bloques al iniciar con viñeta (`•`, `·`, `- `, etc.) o al cambiar de fuente/peso dominante (p. ej. `Supply-Medium 500` vs `Supply-Light 300`), agrupando correctamente las continuaciones sangradas (`e09c9de`, `21d0ebc`)
- **vista previa incremental por página** (`preview_page_fingerprints`, `preview_failed_pages`): invalida solo las páginas modificadas, encadena todas las páginas pendientes y reprograma la vista previa al cerrar un cuadro sin cambios (`21d0ebc`)
- **desbloqueo del popover `Cambios`**: usa un `egui::Id` estable y se cierra explícitamente al vaciar el borrador o salir del modo edición, evitando que `any_popup_open()` bloquee los clics del lienzo (`21d0ebc`)
- **pulido visual y navegación**: sombras y brillos superiores unificados (`paint_top_highlight`), fade-in/out de avisos, barras de scroll flotantes rediseñadas (corregido el contraste del pulgar activo en modo claro), `scroll_gutter` en paneles laterales, barra de pestañas del lector con rueda horizontal y flechas `<` / `>`, cinta de edición equilibrada (`Deshacer`/`Rehacer` y `Bordes` en fila 1, pastilla *Sin cambios*, *Editar texto*) y portada renovada de `README.md` (`3228130`, `f8ca210`, `21d0ebc`)

### Pruebas
- suite del workspace verificada: **317 passed, 0 failed, 1 ignored**, incluyendo pruebas para `ImageLayer::BehindText`, `Type3`/`Type0` bajo redacción, `flatten_annotations`, contraste del scroll activo, detección monoespaciada por métrica, huella por página, separación de viñetas/pesos y cierre seguro del popover `Cambios`

## [0.12.0] - 2026-12-26

> **Aviso importante (WIP):** La edición de PDF sigue **en desarrollo** y el resultado puede variar o fallar en algunos documentos complejos (especialmente fuentes `Type3`/`Type0` sin mapa, imágenes inline `BI..EI` o subconjuntos con glifos faltantes). Por defecto usa **Guardar copia…** y revisa el archivo resultante antes de sustituir el original.
>
> **Nota de impresión:** La impresión nativa Windows GDI se validó de extremo a extremo contra `Microsoft Print to PDF` (vectorial e imagen 300 DPI); aún no se ha probado en una impresora física.

### Añadido
- **aviso de contenido de riesgo en edición PDF**: la cinta muestra una pastilla discreta no bloqueante (con tooltip detallado) cuando la página actual o sus `Form XObjects` anidados usan fuentes `Type3`, imágenes inline (`BI`/`ID`/`EI`) o fuentes `Type0` sin `/ToUnicode` (`16cebc4`, `8399856`)
- **diagnóstico exportable (`--diagnose --out <archivo.txt>`)** con escritura atómica manteniendo rutas redactadas (`<home>`), y nueva **guía de usuario** (`docs/woffices-docs/guia-usuario.md`) (`68720ea`)
- **paquete ZIP portable (`build-zip.ps1`)** con `woffices.exe`, `LICENSE`, `THIRD_PARTY_LICENSES.md`, `licenses\` y `licenses\fonts\`, checksum `.sha256` en GitHub Release y job `licenses` (`cargo-deny-action@v2`) en CI (`5c0ca5f`)
- **script de fronteras arquitectónicas** (`scripts/check-boundaries.ps1`) en CI y script reproducible `scripts/generate-third-party-licenses.ps1` (`7031783`, `3658b47`)

### Corregido y mejorado
- **contraste de bordes discontinuos en modo edición** adaptado al tema de la hoja (`Light` / `Sepia` / `DarkSoft` / `DarkInverted`) en lugar del tema de la UI, incluso en modo oscuro sobre papel claro/sepia (`canvas.rs`)
- **fiabilidad y `rust-skills`**: eliminados los guardados/commits silenciosos (`save_config_or_notify`, `save_reading_state`, `index.commit`, `texts.put_document`, `catalog.upsert_document`, `index.index_document`, `save_search_list`), invalidación de `page_risk_cache`, extracción de `pdfium.dll` a `%LOCALAPPDATA%\Woffices\Docs\runtime\pdfium-<ver>-<hash>\` con verificación de tamaño y FNV-1a, lints `unwrap_used`/`expect_used`/`panic` en `deny` + `undocumented_unsafe_blocks` en `warn`, y migración de los `#[allow(...)]` restantes a `#[expect(..., reason = "...")]` (`8399856`, `3658b47`)
- **modularización y errores tipados**: `library` dividido en `mod.rs`/`sidebar.rs`/`details.rs`/`tests.rs`, `responses.rs` + `OverlaysState`, `tests.rs` extraídos de `pdf-edit`, `redact` y `edit`, y `CodecError`/`RewriteError`/`ConfigSaveError` con `thiserror` (`d7a9d65`, `e9e77c3`, `0897dff`, `e918584`)
- **documentación sincronizada**: `01-requisitos.md`, `02-arquitectura.md`, `03-diseno-detallado.md`, `05-datos-y-configuracion.md` y `09-roadmap.md` actualizados a `redb` + `LZ4`, `runtime\` y `[print]` (`8e4ad0e`, `5fa9ec1`)

### Pruebas y benchmarks
- test automatizado de reconciliación M4 (`reconciliation_reattaches_one_hundred_moved_files_preserving_tags_and_progress`): mueve 100 PDFs y verifica que se conservan `id`, `content_hash`, etiquetas y estado de lectura (`bf2ba75`)
- benchmark M6 en release con **100 000 documentos** (`bench.exe --full --docs 100000`): `search_index = 30 806 docs/s`, `search_query_p95 = 32.49 ms` (objetivo `<= 80.00 ms`, PASS) (`bf2ba75`)
- benchmark M2 en release (`bench.exe --quick`): `index_rebuild_texts (10000)` desde `texts.redb` (documentos sintéticos de 2 páginas, sin abrir PDFs) = `229.05 ms` (objetivo `<= 5 min`, PASS) (`5fa9ec1`)
- tests unitarios añadidos para `render_licenses_dialog` (`overlays.rs`), persistencia no por defecto de `[print]` (`config.rs`), `Form XObjects` anidados (`risks.rs`) y contraste de bordes en hojas (`canvas.rs`)

## [0.11.0] - 2026-12-26

> **Aviso importante (WIP):** La edición de PDF sigue **en desarrollo** y el resultado puede variar o fallar en algunos documentos complejos (especialmente fuentes `Type3`/`Type0` sin mapa, imágenes inline `BI..EI` o subconjuntos con glifos faltantes). Por defecto usa **Guardar copia…** y revisa el archivo resultante antes de sustituir el original.
>
> **Nota de impresión:** La impresión nativa Windows GDI se validó de extremo a extremo contra `Microsoft Print to PDF` (vectorial e imagen 300 DPI); aún no se ha probado en una impresora física.

### Añadido
- **impresión nativa Windows GDI con PDFium (`ADR-0020`, `Ctrl + P`)**: diálogo de impresión en el lector (incl. **Incluir cambios sin guardar (WIP)**), soporte de rango de páginas, orientación, escala, copias, **doble cara** (`Simplex` / borde largo / borde corto), **modo imagen 300 DPI** (`StretchDIBits`) y **Propiedades del controlador** (`DocumentPropertiesW`), sin dependencias nuevas (`7751057`, `35c8d3b`)
- **impresión desde la biblioteca (`Imprimir…`)** en el panel de detalles y menú contextual para documentos `Ready` con páginas disponibles, y **persistencia de `[print]`** en `config.toml` (`last_printer`, `orientation`, `scale`, `duplex`, `as_image`) (`8a775ca`)
- **reordenar páginas con arrastrar y soltar** en la pestaña **Páginas** del panel lateral del lector, con línea indicadora de acento, tooltip flotante y cancelación con `Esc` (`8ce3041`)
- **cumplimiento legal y visor de licencias embebido**: `LICENSE` raíz corregido a MIT de Woffices (`Copyright (c) 2026 Woffices`), `licenses/pdfium-binaries.txt`, inventario `THIRD_PARTY_LICENSES.md` (19 nativos, 7 fuentes SIL OFL 1.1 y 323 crates de Rust en Windows x64), `deny.toml`, `installer/license-es.rtf` actualizado, empaquetado de `licenses\` y `licenses\fonts\` en el MSI, checksums `.sha256` en GitHub Release y modal **Ajustes → Acerca de → Ver licencias de terceros** (`3ca4bb7`)

### Corregido y mejorado
- eliminados los 9 `#[allow(clippy::too_many_arguments)]` restantes en `woffices-core`, `woffices-pdf-edit` y `woffices-ui` (`0` en todo el workspace) (`8a775ca`)
- sincronización de `README.md` y `docs/woffices-docs/07-distribucion.md` con la licencia `MIT`, el stack actual y las 7 fuentes OFL 1.1 embebidas (`3ca4bb7`)

## [0.10.0] - 2026-12-26

> **Aviso importante (WIP):** La edición de PDF sigue **en desarrollo** y el resultado puede variar o fallar en algunos documentos complejos (especialmente fuentes `Type3`/`Type0` sin mapa, imágenes inline `BI..EI` o subconjuntos con glifos faltantes). Por defecto usa **Guardar copia…** y revisa el archivo resultante antes de sustituir el original.

### Añadido
- **7 familias OFL embebidas** en el selector de fuentes del editor (`Open Sans`, `Montserrat`, `Lora`, `Roboto`, `Poppins`, `Merriweather`, `JetBrains Mono`) y estilos inline por selección (`302cc92`)
- **ribbon editorial fija de 2 filas** y **menú contextual compacto de 2 filas** para cuadros de texto, con subrayado, tachado, justificado real (`Tw` y `word-by-word` para `Type0/CID`), superíndice/subíndice, tracking (`Tc`), listas simples, brocha de formato, limpiar formato y atajos `Ctrl+B/I/U` (`05a7d99`, `26c6277`)
- **edición sin pérdida de imágenes existentes (`TransformImage`)**: reescritura de matriz `cm` (incl. `Form XObjects` anidados), rotación 90°, espejo horizontal/vertical (`FLIP_HORIZONTAL`/`FLIP_VERTICAL`) y **Reemplazar imagen…** en el sitio (`WofImgN`) sin afectar texto solapado; el aviso de solapamiento queda solo para el borrado definitivo (`05a7d99`, `bbc3dbe`)
- **limpieza y reubicación de archivos faltantes** en biblioteca: **Quitar de la biblioteca**, **Quitar faltantes (N)** (sin borrar archivos en disco) y **Reubicar archivo…** conservando etiquetas y progreso de lectura (`05a7d99`, `bbc3dbe`)
- **`.gitattributes`** para normalizar fin de línea (`eol=lf` por defecto, `eol=crlf` en scripts Windows) y sincronización de `README.md` y `09-roadmap.md` (`d59d86a`)

### Corregido y mejorado
- preservación de estilos inline (negrita, cursiva, decoración, script, `font_hint`) al cerrar/guardar cuadros de texto, métricas reales en pantalla y resaltado inclusivo (`142fae9`, `05a7d99`)
- selector compacto **`A`** de color de texto (8 colores rápidos + **Otro** RGB), filas equilibradas y atajos alineados al ancho real del menú contextual (`26c6277`)
- refactorización modular: `editor_ui.rs` dividido en 6 submódulos, `app/mod.rs` reducido de `8 956` a `5 840` líneas, deduplicación de toggles de formato y eliminación de los 5 `#[allow(clippy::too_many_arguments)]` en `woffices-ui/src/reader` (`16 → 11` en el workspace) (`26c6277`)

## [0.9.0] - 2026-12-25

> **Aviso importante (WIP):** La edición de PDF sigue **en desarrollo** y el resultado puede variar o fallar en algunos documentos complejos (especialmente fuentes `Type3`/`Type0` sin mapa o subconjuntos con glifos faltantes). Por defecto usa **Guardar copia…** y revisa el archivo resultante antes de sustituir el original.

### Añadido
- pestaña lateral **Notas** en el lector (`outline.rs`) con lectura de todo el documento (`/Text`, `/Highlight`, `/Underline`, `/StrikeOut`), filtros **Todas / Notas / Marcas**, salto a página, edición en popup y borrado seguro en copia nueva o `.bak` (`05434c1`)
- handler local de informes de fallo redactados en `<data_dir>/crashes/crash-*.log` (máximo 10 archivos, sin red, `%USERPROFILE%`/`%HOME%` enmascarado como `<home>`) y recuento en `--diagnose` (`a31fcfe`)
- etiquetas `AccessKit` (`widget_info`) en botones solo-icono, barra/HUD del lector, tarjetas de anotación y controles de ajustes (`toggle` bilingüe y `accent_picker`), además de anillos de foco visibles en acciones de página y anotaciones
- documentación actualizada: `README.md` como guía breve de usuario, `AGENTS.md`, `ADR-0016` y nuevo `ADR-0019` (`05434c1`)

### Corregido
- orden de capas (`z-order`) y aislamiento de foco/`Escape` entre el cuadro de texto editable activo y las ventanas modales de nota/operación (`05434c1`)
- endurecimiento de `woffices-pdf-edit`: comentarios y bytes no UTF-8 en `/ToUnicode`, rangos `bfrange` hasta `1 024`, `raw_two_byte` para `Type0` sin mapa, sub-arreglos `/W` indirectos y redacción glifo a glifo en fuentes `Type0/CID` horizontales con `DescendantFonts` (`05434c1`)
- privacidad en `--diagnose`: `toml::de::Error::message()` evita filtrar líneas fuente con rutas personales, `redact()` quita prefijos `\\?\` y respeta límites de separador, `redact_text()` enmascara rutas en avisos y se añaden tamaños de `texts.redb` e `index/` (`9644791`)

### Benchmarks M5 (release, `bench.exe`)
- `blake3_hash (100 MB)`: `1 434–1 610 MB/s` (objetivo `>= 400 MB/s`)
- `snippet_100kb (p95)`: `11.9–25.0 µs` (objetivo `<= 1.00 ms`)
- `catalog_filter_10k (p95)`: `20.19–20.83 ms` (objetivo `<= 30.00 ms`)
- `catalog_insert_batch (1000->10k)`: `173.62–178.34 ms` (objetivo `<= 2.00 s`)
- `search_query_p95`: `3.51 ms` (`10k` docs) · `16.14 ms` (`50k` docs, objetivo `<= 80.00 ms`)

## [0.8.1] - 2026-12-25

> **Nota (WIP):** La edición de PDF continúa **en desarrollo** y el resultado puede variar o fallar en algunos documentos complejos. Por defecto usa **Guardar copia…** antes de reemplazar el archivo original.

### Añadido
- lectura de notas adhesivas guardadas (`/Annot /Text`) desde PDFium con ventana emergente, copia y cierre (`8059228`)
- extraer rango de páginas y unir varios PDFs desde `woffices-pdf-edit` y la paleta de comandos (`8059228`)
- notificaciones nativas de Windows para PDFs nuevos detectados (`[ingest].notify_new_pdfs`) con botón **Probar** en **Ajustes → Biblioteca** (`8059228`)
- identidad `AUMID` propia (`Woffices.Docs`), icono en el toast y protocolo `woffices-docs://` con botón **Abrir archivo** / **Abrir biblioteca** en el instalador MSI (`2c6dd0c`)

### Corregido
- compatibilidad con Windows PowerShell 5.1 al enviar toasts WinRT eliminando `Register-ObjectEvent` (`INVALID_REGISTRATION`) y cobertura para detecciones del vigilante de carpetas (`8059228`)

## [0.8.0] - 2026-12-25

> **Aviso importante (WIP):** La edición de PDF está **en desarrollo** y el resultado puede variar o fallar en algunos documentos (especialmente PDFs complejos, fuentes `Type3`/`Type0` o subconjuntos con glifos faltantes). Por defecto usa **Guardar copia…** y revisa el archivo resultante antes de sustituir el original.

### Añadido
- pulir edición WIP, resaltador interactivo, agrupación por párrafos, vista previa y diálogo de cierre seguro (`8274f83`)
- editor por bloques, anotaciones PDF (`/Highlight`, `/Text`), operaciones de página y respaldo `.bak` (`dd31f8e`)
- completar fase 3 con vista previa en vivo de PDFium (`38d775c`)
- completar fase 2 con codificación, `TJ`, `Form XObjects` y fix de trailer (`cc101c3`)
- completar fase 1 con editor en línea, estilos e imágenes PNG (`617c338`)
- completar fase 0 con barra de edición, vista limpia e i18n (`7bb90e9`)

### Rendimiento y refactor
- vista previa de 1 página, refactor de `app` y fix de fuentes subset (`bac14ec`)

## [0.7.1] - 2026-12-25

### Corregido
- corregir glifo de búsqueda, traducir tooltips, añadir Ctrl+A y menú en resultados (`c3cf8be`)

## [0.7.0] - 2026-12-25

### Añadido
- mostrar hash BLAKE3 copiable y pulir traducciones es/en (`85bfb78`)
- añadir acciones masivas y gestión de etiquetas (`75775fd`)
- añadir árbol de carpetas importadas estilo explorador (`a4a2f46`)
- completar traducción en atajos, primeros pasos y resúmenes (`18a7fd1`)
- añadir soporte español/inglés en vivo y corregir ID duplicado (`2ab2170`)
- pausar y reanudar la ingesta en segundo plano (`427c9d6`)

### Rendimiento y refactor
- optimizar inserciones por lote y extractos de 100 KB (`887ccc1`)

### Documentación y mantenimiento
- test(testkit): añadir fixtures deterministas, integración y benchmarks (`4d068fc`)

## [0.6.0] - 2026-12-25

### Añadido
- añadir respaldo portable JSON con confirmación visual (`0a1d233`)
- añadir estado leído y no leído persistente (`cf1bd61`)

### Corregido
- aplicar filtros estructurados en consultas sin texto y mixtas (`2a3ce61`)

## [0.5.0] - 2026-12-25

### Añadido
- exportar la página actual como imagen PNG (`106ce5c`)
- añadir búsquedas guardadas y editor de exclusiones (`2e51e71`)
- unificar filtro de biblioteca con búsqueda profunda y atajos (`d0e4a98`)
- aplicar filtros exclude y añadir historial de búsquedas (`95afc9d`)
- editar metadatos, abrir con otra app y reintentar fallidos (`7984dba`)
- añadir vigilancia de carpetas en tiempo real con debounce (`f9e325f`)
- conectar densidad, vista inicial y tema Sistema al enfocar (`7ade9bf`)

### Corregido
- recortar regiones en puntos PDF sin escalar (`18b0612`)

## [0.4.3] - 2026-12-25

### Añadido
- activar selector Sistema/Oscuro/Claro y endurecer diseño responsive (`d157f3f`)
- añadir presets de acento editorial con Tinta por defecto (`9fdc1d4`)

### Corregido
- adaptar sombreado de Tinta al color de la hoja (`c2b2566`)

## [0.4.2] - 2026-12-24

### Corregido
- mantener tamaño compacto y orden del selector Cuadrícula/Lista (`ba56165`)

### Documentación y mantenimiento
- docs(changelog): marcar v0.4.1 como cancelada (`7cd3104`)

## [0.4.1] - 2026-12-24 (cancelada)

> Versión cancelada antes de su publicación por una regresión crítica en la cabecera de la biblioteca (selector `Cuadrícula | Lista` estirado), corregida en `0.4.2`.

### Añadido
- impedir segunda instancia y reenviar PDFs a la ventana activa (`bfd5e01`)

### Corregido
- corregir orden invertido del selector Cuadrícula/Lista (`36c6a2e`)

## [0.4.0] - 2026-12-24

### Añadido
- Edición por capas, redacción y tipos de edición en `woffices-pdf-edit` (`36f9a5b`).
- Integración de edición en el lector, asociación opt-in de `.pdf` con Windows y motor de scroll fluido (`9a7fb4d`).
- Instaladores por usuario MSI (WiX) e Inno Setup con icono dedicado `.pdf` (`350404f`).
- Panel de índice flotante redondeado, menú contextual en pestañas (`Cerrar`, `Cerrar otras`, `Mostrar en el Explorador`) y alineación del menú `+` (`511e893`).
- Paneles flotantes unificados en Biblioteca, Búsqueda y Ajustes, cabecera alineada (`34 px` / `24 px`), desplegable de orden propio, controles `segmented`/`toggle` animado/`Slider`, confirmación destructiva de estadísticas y fila `Copiar ruta` con aviso temporal (`eb93fca`, `2d7f979`).

### Interfaz y estilo
- Escala armónica de radios (`4 / 8 / 10 / 14 / 18 / 999 px`), barras de desplazamiento flotantes delgadas y recorte redondeado de portadas (`44adccf`).
- Paleta oscura obsidiana calibrada cercana al negro, primitivos compartidos en `theme.rs` y pruebas de contraste WCAG ampliadas en claro y oscuro (`1cbc81c`).

### Corregido
- Eliminadas las líneas horizontales entre franjas del PDF causadas por *feathering* de `RectShape` (`7b6ccaa`).
- Corregido el incrustado de icono y metadatos en `windows-gnu` usando `rc.exe` + `cvtres.exe` sin avisos de compilación (`a11c23d`).
- Añadidos estados de carga y error en el lector y retirada la sala vacía sin uso (`187c305`).
- Evitado el descarte de `RenderResponse::Opened` por cambio HiDPI al abrir un PDF directamente desde CLI o Explorador (`30bdc97`).

### Documentación
- Actualización de documentación y registro de decisiones ADR 0014–0018 (`adc1fbc`).

## [0.3.0]
Ver etiqueta [`v0.3.0`](https://github.com/WillyMaster2005/Woffices/releases/tag/v0.3.0).

## [0.2.0]
Ver etiqueta [`v0.2.0`](https://github.com/WillyMaster2005/Woffices/releases/tag/v0.2.0).

## [0.1.0]
Ver etiqueta [`v0.1.0`](https://github.com/WillyMaster2005/Woffices/releases/tag/v0.1.0).
