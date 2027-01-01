# AGENTS.md — Woffices Docs

Instrucciones para agentes que trabajen en este repositorio. La documentación de
producto y diseño vive en `docs/woffices-docs/`; este archivo resume lo que un
cambio de código debe respetar.

## 1. Producto

Woffices Docs es una biblioteca documental **local-first** para Windows 10/11
x64. El MVP es gratuito, sin cuenta, sin nube, sin telemetría y sin red
obligatoria. Los PDFs se referencian en su sitio: la app no los copia ni los
sube a ningún servidor.

La interfaz está en español y se prepara para i18n es/en. El prototipo de
`docs/woffices-docs/diseno/prototipo/` es el **contrato visual**, no una base de
código: no se copia HTML/CSS/JS a la aplicación.

## 2. Fuente de verdad

Antes de implementar una funcionalidad, lee el documento correspondiente:

| Tema | Documento |
| :--- | :--- |
| Visión y alcance | `docs/woffices-docs/00-vision.md` |
| Requisitos y presupuestos | `docs/woffices-docs/01-requisitos.md` |
| Arquitectura, hilos, FFI | `docs/woffices-docs/02-arquitectura.md` |
| Diseño detallado y flujos | `docs/woffices-docs/03-diseno-detallado.md` |
| UI, tokens y atajos | `docs/woffices-docs/04-ui-ux.md` |
| Datos, esquema y configuración | `docs/woffices-docs/05-datos-y-configuracion.md` |
| Calidad y pruebas | `docs/woffices-docs/06-calidad.md` |
| Distribución | `docs/woffices-docs/07-distribucion.md` |
| Riesgos | `docs/woffices-docs/08-riesgos.md` |
| Roadmap y gates | `docs/woffices-docs/09-roadmap.md` |
| Apariencia y tokens | `docs/woffices-docs/diseno/estudio-apariencia.md` |
| Pantallas y criterios | `docs/woffices-docs/diseno/vistas.md` |
| Decisiones | `docs/woffices-docs/adr/README.md` |

Si el código y el diseño discrepan, no cambies el diseño en silencio: registra
la decisión en un ADR o abre una nota en la documentación.

## 3. Skill rust-skills

Este proyecto se desarrolla con la skill **rust-skills** instalada en
`.opencode/skills/rust-skills/`. Es obligatoria al escribir, revisar o
refactorizar Rust y `Cargo.toml`.

Flujo:

1. Consulta `SKILL.md` y localiza la tarea en su tabla de categorías.
2. Abre las reglas concretas que apliquen (`own-`, `err-`, `api-`, `perf-`,
   `proj-`, `lint-`, `doc-`, etc.).
3. Aplica las reglas. Si dos chocan, gana la categoría de mayor impacto:
   CRITICAL > HIGH > MEDIUM > LOW.
4. En una revisión, reporta cada hallazgo con su id de regla y la corrección.
5. No añadas `#[allow(...)]` para silenciar una regla sin justificarlo en un
   comentario o en el ADR correspondiente.

Las reglas tienen prioridad sobre las preferencias personales, salvo que el
diseño del producto exija lo contrario; en ese caso, documenta el motivo.

### 3.1 Skills locales del proyecto (`.agents/skills/`)

Además de `rust-skills`, el entorno local incluye skills específicas (ignoradas en `.gitignore:14`, no versionadas en el repositorio) que se activan según el tipo de tarea:

| Skill | Cuándo usarla |
| :--- | :--- |
| `impeccable` | Diseño, revisión visual y pulido de interfaz. |
| `egui-perf-check` | CPU en reposo, scroll (`ScrollSpring`), animaciones, tooltips o cachés GPU. |
| `a11y-i18n-audit` | Paridad `es`/`en`, contraste WCAG, foco `Tab`, iconos Phosphor y popovers/modales. |
| `pdf-edit-safety` | `woffices-pdf-edit`, `editor_ui`, anotaciones, redacción, colores inline o guardado seguro. |
| `woffices-release` | Bump de versión, gate de CI, `build-release.ps1`, MSI/ZIP y `pdfium.dll` SHA-256. |

## 4. Workspace y fronteras

```text
Cargo.toml                 # [workspace]
crates/
  woffices-core/           # dominio puro: tipos y errores. Sin egui/redb/PDFium
  woffices-pdf/            # PDFium: render, filtros, worker e impresión GDI. Único con FFI
  woffices-ui/             # tema, i18n, AccessKit y componentes egui. Sin adaptadores ni std::fs
  woffices-store/          # catálogo y textos locales con redb + LZ4 (ADR-0011/0014)
  woffices-search/         # índice full-text por página con Tantivy
  woffices-import/         # recorrido, hash BLAKE3, watcher y plan de importación
  woffices-pdf-edit/       # edición/anotaciones/páginas PDF (lopdf, Rust puro)
  woffices-ocr/            # OCR local opcional (Windows.Media.Ocr / Tesseract aislado, ADR-0022)
  woffices-testkit/        # fixtures deterministas, integración y benchmarks
apps/
  woffices/                # binario: composición, estado y wiring
assets/                    # fuentes SIL OFL 1.1, logo, capturas e iconos
```

Reglas de dependencia:

- `woffices-core` no depende de ningún otro crate interno.
- `woffices-pdf`, `woffices-pdf-edit`, `woffices-ocr`, `woffices-store`,
  `woffices-search` y `woffices-import` dependen solo de `woffices-core`; no
  dependen entre sí.
- `woffices-ui` depende de `woffices-core`, `egui`, `egui-phosphor`, `image` y
  `rustc-hash`; no lee archivos ni conoce adaptadores.
- Solo `apps/woffices` conoce todas las implementaciones.
- `unsafe` solo puede aparecer en `woffices-pdf`, con un comentario `// SAFETY:`
  que justifique cada invariante. El lint `unsafe_code` está en `deny` en el
  workspace; si hace falta una excepción, se limita a ese crate y se documenta.

## 5. Convenciones de Rust

- Edición 2024, MSRV 1.100 (declarada en `[workspace.package]`).
- Errores de dominio y de adaptador con `thiserror`; nada de `Result<T, String>`
  en APIs nuevas. `anyhow` solo en la capa de aplicación, si aporta contexto.
- Sin `unwrap()`/`expect()` en rutas de producción. En tests están permitidos y
  se habilitan con `cfg_attr(test, allow(...))`.
- No clones para esquivar el borrow checker. Prefiere préstamos, `&str`, `&[T]`
  e `impl Trait` cuando la API lo permita.
- Nada de `Box<dyn Trait>` si `impl Trait` o un enum resuelven el problema.
- Los canales y hilos son explícitos; no se introduce un runtime async.
- Un documento, una instancia de PDFium y un escritor por recurso.
- Los tipos públicos llevan `///`; los módulos explican su responsabilidad.
- Los nombres de código van en inglés; los textos de UI, en español.

## 6. Interfaz y diseño

- Tokens y valores en `crates/woffices-ui/src/theme.rs`, alineados con
  `docs/woffices-docs/diseno/estudio-apariencia.md`.
- No hay emojis en la interfaz. Los iconos son del juego Phosphor (peso
  Regular, licencia MIT) de `egui-phosphor`, expuestos en `crate::icons`; no se
  mezclan familias ni se dibujan a mano.
- Sin gradientes decorativos, glassmorphism, halos de color, imágenes externas
  ni tarjetas dentro de tarjetas.
- `ACCENT` (`#3b82f6`) es para foco, selección y enlaces; nunca lleva texto
  blanco. `ACCENT_FILL` (`#2563eb`) es para el relleno de acciones primarias.
- Todo estado se comunica con color **y** texto **y** forma, no solo con color.
- El foco visible es obligatorio; `Tab` mueve el foco y `I` abre el índice del
  lector.
- Los textos deben poder extraerse a recursos es/en; evita concatenaciones
  difíciles de traducir.

## 7. Comandos

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p woffices -- sample.pdf
.\build-release.ps1
```

Requisitos locales: toolchain estable de Rust y `pdfium.dll` x64 en la raíz del
workspace (por defecto viaja junto a `woffices.exe` y se empaqueta en `dist\`,
ZIP y MSI/Inno; el modo un solo archivo es opt-in con `--features embedded-pdfium`,
que extrae a `%LOCALAPPDATA%\Woffices\Docs\runtime\` con respaldo en `%TEMP%`).

## 8. Estado de la migración

- [x] Workspace hexagonal creado.
- [x] `woffices-core` con tipos y errores de dominio.
- [x] `woffices-pdf` con motor, filtros y worker migrados.
- [x] `woffices-ui` con tema y componentes del lector.
- [x] `apps/woffices` con el binario y el estado actual del lector.
- [x] `cargo fmt`, `cargo clippy -D warnings` y `cargo test --workspace` verdes.
- [x] `woffices-store` (redb, ADR-0011), `woffices-import` y el shell de
  biblioteca (M1).
- [x] Importación en segundo plano con hashing BLAKE3 y sonda de metadatos.
- [x] Reconciliación de rutas y detección de archivos movidos (M1):
  `woffices-import::plan_reconcile` cruza el recorrido de `[library].roots` con
  el catálogo; altas, cambios de contenido, faltante, reenlazado por hash y
  obsoleto se aplican al arrancar y cada `rescan_interval_minutes`
  (RF-BIB-06, UC-06).
- [x] Extracción de texto y búsqueda por contenido (M2).
- [x] Panel de detalles y selección múltiple en la biblioteca.
- [x] Vista de búsqueda por título y autor, con ámbitos y previsualización.
- [x] Recorrido de primeros pasos, ajustes persistentes, paleta de comandos y
  diálogo de atajos; `config.toml` se guarda de forma atómica.
- [x] Sustituir el tema provisional del lector por la biblioteca editorial del
  prototipo (M1).
- [x] Congelar tokens y añadir pruebas de contraste (M1).
- [x] Asociación opt-in de `.pdf` en Windows sin modificar `UserChoice`
  (ADR-0018).
- [x] Respaldo portable JSON, i18n español/inglés en vivo, árbol de carpetas
  importadas y acciones masivas de etiquetas.
- [x] Edición de PDF WIP (Fases 0–5, ADR-0016): `woffices-pdf-edit` (`lopdf`),
  editor por bloques, vista previa PDFium de 1 página, resaltado/subrayado/tachado,
  notas adhesivas con panel lateral **Notas** (lectura, edición y borrado seguro),
  firmas reutilizables, rotación libre, guías magnéticas, `TransformImage`/`ImageLayer`,
  utilidades offline, operaciones/extracción/unión de páginas, aplanado de
  anotaciones y endurecimiento de `Type0/CID` + `/ToUnicode` + redacción acotada.
- [x] Notificaciones nativas de Windows para PDFs nuevos (ADR-0019): toggle y
  botón **Probar** en **Ajustes → Biblioteca**, `AUMID` `Woffices.Docs` y
  protocolo `woffices-docs://` registrados en el instalador MSI (`HKCU`), con
  respaldo PowerShell en ejecución portátil/debug.
- [x] Aislamiento de PDFium en proceso hijo `--pdf-worker` (ADR-0021) e
  impresión nativa Windows GDI (ADR-0020).
- [x] OCR local opcional (`woffices-ocr`, ADR-0022): `Windows.Media.Ocr` nativo
  y Tesseract externo aislado, cola pausable/cancelable, persistencia `OcrWord`
  en `texts.redb`, integración con lector/editor/`Ctrl+F` y exportación PDF
  buscable (`3 Tr`).
- [x] Diálogos modales unificados en `crates/woffices-ui/src/theme.rs`
  (`modal_dialog`, `modal_body`, `modal_footer`, `modal_callout` y botones
  semánticos) aplicados a los **16** diálogos modales (0 `egui::Window::new`).
- [x] Caché persistente en disco de portadas (`apps/woffices/src/thumb_cache.rs`,
  `<data_dir>/cache/thumbs/<xx>/<hash>_240x312.jpg`, JPEG q=85, LRU 512 MiB) +
  rango visible `O(visibles)`, `thumbnail_ids` cacheado, tope LRU de 400
  texturas en GPU, sugerencias top-4 en `O(N)` y conteo de duplicados en memoria.
- [x] `v0.16.0–v0.18.0`: modo presentación (`F5`) y paspartú adaptativo para
  portadas apaisadas; barra de título sin marco (`30 px`) con pestañas estilo
  navegador (`Ctrl+Shift+T`, reordenar por arrastre, selector `n ⌄`), unificación
  visual Opción B y `ScrollSpring`; vista dividida (`ADR-0023`); rotación nativa
  en PDFium (`Ctrl+Shift+R`); modo libro / hojear (`B`, `ADR-0024`); vista rápida
  (*Quick Look* con `Espacio`); enlaces profundos `woffices-docs://`; pestañas
  fijadas y sesiones de estudio (`ADR-0025`); render por *tiles* `512×512` en
  zoom alto (`200%–400%`), `SHARP_SCALE = 1.0`, *pixel snapping* 1:1,
  `zoom_with_keyboard = false`, ancla exacta de zoom (vertical y horizontal) y
  rondas 1–4 de rendimiento en biblioteca y lector.

## 9. Definición de terminado

Un cambio está terminado cuando:

1. Compila en Windows para el target x64.
2. `cargo fmt --all --check` pasa.
3. `cargo clippy --workspace --all-targets -- -D warnings` pasa.
4. `cargo test --workspace` pasa.
5. Las reglas de rust-skills aplicables están aplicadas o justificadas.
6. La documentación o el ADR reflejan cualquier decisión nueva.
7. No se ha añadido red, telemetría ni una dependencia de plataforma fuera del
   adaptador correspondiente.
