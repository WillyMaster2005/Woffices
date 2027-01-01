# 03 — Diseño detallado

## 1. Tipos del dominio (`woffices-core`)

```rust
use std::path::PathBuf;
use time::OffsetDateTime;
use uuid::Uuid;

/// Identidad estable de un documento. No cambia si el archivo se mueve.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub struct DocumentId(pub Uuid); // UUID v7: ordenable por tiempo

/// BLAKE3 del contenido del archivo.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ContentHash(pub [u8; 32]);

#[derive(Clone, Debug)]
pub struct Document {
    pub id: DocumentId,
    pub path: PathBuf,            // ruta canónica
    pub hash: ContentHash,
    pub title: String,
    pub author: Option<String>,
    pub page_count: u32,
    pub size_bytes: u64,
    pub file_mtime: OffsetDateTime,
    pub added_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
    pub last_opened_at: Option<OffsetDateTime>,
    pub status: DocumentStatus,
    pub pages_done: u32,
    pub favorite: bool,
    pub duplicate_of: Option<DocumentId>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DocumentStatus {
    Pending,
    Extracting,
    Ready,
    Failed,
    Missing,
    Stale,
}

#[derive(Clone, Debug)]
pub struct ReadingState {
    pub page: u32,
    pub scroll_offset: f32,
    pub zoom: f32,
    pub updated_at: OffsetDateTime,
}

#[derive(Clone, Debug)]
pub struct Tag {
    pub id: TagId,
    pub name: String,             // 1..=32 caracteres, único sin distinguir mayúsculas
    pub color: TagColor,          // #RRGGBB validado
}
```

**Decisiones de representación**

- **UUID v7** como `TEXT` en `redb`: ordenable, sin coordinación y estable ante movimientos.
- **Tiempo** con `time` + `serde` + `formatting`; en `redb` se guarda RFC 3339 UTC (`2026-12-06T10:15:30Z`).
- **Rutas** canónicas (`std::fs::canonicalize`) en `path`; la ruta original se conserva solo para mostrar.
- **`ContentHash`** se serializa como hex de 64 caracteres.
- Ningún tipo de `core` depende de egui, `redb` ni PDFium.

## 2. Máquina de estados del documento

```mermaid
stateDiagram-v2
    [*] --> Pending: descubierto
    Pending --> Extracting: worker toma el trabajo
    Pending --> Ready: duplicado (hereda metadatos)
    Extracting --> Ready: texto + índice OK
    Extracting --> Failed: error de PDFium / IO
    Failed --> Pending: reintento manual
    Ready --> Stale: mtime/size cambió
    Stale --> Extracting: re-extracción
    Ready --> Missing: archivo borrado
    Stale --> Missing: archivo borrado
    Missing --> Ready: reencuentro por hash
    Missing --> [*]: purga manual
    Ready --> [*]: eliminado del catálogo
```

Invariantes:

- `Ready` implica `page_count > 0`, `pages_done == page_count`, documento indexado **o** `duplicate_of` apuntando a un primario `Ready` indexado, y texto persistido en `texts.db` (o re-extraíble si `store_text = false`).
- `Extracting` implica trabajo encolado o en curso; `pages_done` es reanudable.
- `Missing` conserva etiquetas, favorito y progreso.
- `Failed` guarda un `FailureKind` legible; no se reintenta automáticamente más de una vez por sesión.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    Unreadable,      // IO / permisos
    CorruptPdf,      // PDFium no puede abrir
    Encrypted,       // requiere contraseña (no soportado en MVP)
    TooLarge,        // > 2 GB o > 10 000 páginas
    IndexRejected,   // Tantivy rechazó el documento
}
```

## 3. Puertos (hexagonal)

```rust
pub trait CatalogPort: Send + Sync {
    fn upsert(&self, doc: &Document) -> Result<(), StoreError>;
    fn update_status(&self, id: DocumentId, status: DocumentStatus, pages_done: u32) -> Result<(), StoreError>;
    fn get(&self, id: DocumentId) -> Result<Option<Document>, StoreError>;
    fn by_path(&self, path: &std::path::Path) -> Result<Option<Document>, StoreError>;
    fn by_hash(&self, hash: &ContentHash) -> Result<Vec<Document>, StoreError>;
    fn mark_missing(&self, ids: &[DocumentId]) -> Result<(), StoreError>;
    fn reattach(&self, id: DocumentId, new_path: &std::path::Path) -> Result<(), StoreError>;
    fn save_reading_state(&self, id: DocumentId, state: &ReadingState) -> Result<(), StoreError>;
    fn set_favorite(&self, id: DocumentId, value: bool) -> Result<(), StoreError>;
    fn tags_for(&self, id: DocumentId) -> Result<Vec<Tag>, StoreError>;
    fn set_tags(&self, id: DocumentId, add: &[TagId], remove: &[TagId]) -> Result<(), StoreError>;
}

pub struct PageText {
    pub page: u32,
    pub text: String,
}

pub trait TextStorePort: Send + Sync {
    fn clear_document(&self, id: DocumentId) -> Result<(), StoreError>;
    fn put_page(&self, id: DocumentId, page: u32, text: &str) -> Result<(), StoreError>;
    fn get_page(&self, id: DocumentId, page: u32) -> Result<Option<String>, StoreError>;
    fn for_each_page(&self, id: DocumentId, f: &mut dyn FnMut(PageText)) -> Result<(), StoreError>;
}

pub struct SearchHit {
    pub doc_id: DocumentId,
    pub page: u32,
    pub score: f32,
    pub matched_terms: Vec<String>,
}

pub trait SearchPort: Send + Sync {
    /// Indexa una entrada por página; `pages` se consume en streaming.
    fn index_document(&self, doc: &Document,
                      pages: &mut dyn Iterator<Item = PageText>) -> Result<(), SearchError>;
    fn remove_document(&self, id: DocumentId) -> Result<(), SearchError>;
    fn search(&self, request: &SearchRequest) -> Result<Vec<SearchHit>, SearchError>;
    fn begin_rebuild(&self) -> Result<Box<dyn RebuildSession>, SearchError>;
}

pub trait RebuildSession: Send {
    fn add(&mut self, doc: &Document,
           pages: &mut dyn Iterator<Item = PageText>) -> Result<(), SearchError>;
    fn finish(self: Box<Self>) -> Result<(), SearchError>;
    fn cancel(self: Box<Self>);
}

pub trait PdfService: Send + Sync {
    fn probe(&self, path: &std::path::Path) -> Result<PdfMetadata, PdfError>;
    /// Bloquea el hilo llamante, no el worker: el worker intercala render entre páginas.
    fn extract(&self, doc: DocumentId, path: &std::path::Path, cancel: &CancelToken,
               on_page: &mut dyn FnMut(PageText)) -> Result<ExtractSummary, PdfError>;
}
```

**Notas**

- Los puertos son **síncronos**: se ejecutan en hilos dedicados, no en el hilo de UI.
- `PdfService::extract` usa callbacks para no materializar un PDF entero en memoria; cada página se persiste en `TextStorePort` y se indexa en streaming.
- `SearchPort::begin_rebuild` devuelve una sesión que escribe un índice temporal y lo intercambia al hacer `finish`, sin acoplar `search` a `store` ni a `pdf`.
- En tests, `woffices-testkit` implementa `CatalogPort`/`SearchPort`/`TextStorePort`/`PdfService` en memoria o con fixtures.

## 4. Protocolo UI ↔ servicios

La UI solo conoce `Command` y `Event` (definidos en `core`).

```rust
pub enum Command {
    ImportPaths(Vec<PathBuf>),
    RescanLibrary,
    ImportFolder(PathBuf),
    Search { request_id: u64, query: SearchQuery },
    OpenDocument(DocumentId),
    SaveReadingState { id: DocumentId, state: ReadingState },
    SetFavorite { id: DocumentId, value: bool },
    SetTags { id: DocumentId, add: Vec<TagId>, remove: Vec<TagId> },
    RebuildIndex,
    Cancel { task: TaskId },
    Shutdown,
}

pub struct SearchPage {
    pub hits: Vec<SearchHit>,
    pub total_estimate: usize,
}

pub enum Event {
    ImportProgress { done: u32, total: u32, current: Option<String> },
    ImportFinished { imported: u32, failed: u32, duplicates: u32 },
    DocumentUpdated(DocumentId),
    DocumentsRemoved(Vec<DocumentId>),
    SearchResults { request_id: u64, page: SearchPage },
    SearchFailed { request_id: u64, error: UserError },
    TaskFinished { task: TaskId, outcome: TaskOutcome },
    Toast(Toast),
}
```

**Reglas**

- La UI drena como máximo **200 eventos por frame** para no congelar el repintado; el resto queda para el siguiente.
- Los resultados de búsqueda llevan `request_id`; se descartan si no coincide con el último emitido.
- El progreso se **coalesce**: si hay varios `ImportProgress` pendientes, solo se aplica el último.
- Los errores nunca se descartan.

## 5. Máquinas de estado de ejecución

### 5.1 Trabajo de importación

```mermaid
stateDiagram-v2
    [*] --> Queued
    Queued --> Hashing
    Hashing --> Duplicate: hash ya existe
    Hashing --> Probing: nuevo
    Probing --> Extracting
    Extracting --> Indexing
    Indexing --> Done
    Hashing --> Failed
    Probing --> Failed
    Extracting --> Failed
    Indexing --> Failed
    Queued --> Cancelled: cancelación
    Duplicate --> [*]
    Done --> [*]
    Failed --> [*]
    Cancelled --> [*]
```

Cada transición persiste el estado en `redb` (ADR-0011) antes de continuar, de modo que un cierre inesperado no pierde el trabajo ya hecho.

### 5.2 Render del lector

```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> FastInFlight: página visible (gen = g)
    FastInFlight --> FastShown: raster rápido (g)
    FastShown --> SharpInFlight: 160 ms sin interacción
    SharpInFlight --> SharpShown: raster nítido (g)
    FastInFlight --> Idle: gen cambia
    SharpInFlight --> Idle: gen cambia
    SharpShown --> Idle: scroll/zoom (gen = g+1)
```

Se reutiliza el comportamiento de VisorPDF: pasada rápida + pasada nítida, presupuesto de píxeles y cancelación por generación.

Al deslizar, el lienzo solo dibuja las hojas que tocan la ventana (con media ventana de margen): las demás reservan su espacio pero no se pintan. La hoja se sube a la GPU por franjas de 3 millones de píxeles, una por fotograma, para que ningún fotograma gaste más de unos 12 MB copiando una textura; una hoja de 12 M píxeles en un solo fotograma costaba unos 15 ms y se notaba como un tirón.

Cuando llega una pasada nueva (la nítida o una tras cambiar el zoom), la hoja anterior sigue en pantalla hasta que la nueva tiene todas sus franjas. Las franjas se guardan en el trabajo de subida y solo se publican al completarse: antes la primera franja borraba la hoja y esta quedaba en blanco unos fotogramas, que es el parpadeo que se veía.

El texto de cada hoja visible se extrae antes de que haga falta, con `page_text`. Arrastrar sobre una hoja elige el carácter más cercano al puntero en cada fotograma y guarda ancla y foco; `Ctrl+C` copia el rango y reconstruye espacios y saltos de línea con la separación de las cajas. Con el puntero en los 56 px del borde visible, el documento se desplaza solo hasta 840 px por segundo, sea cual sea la tasa de refresco, mientras el botón siga pulsado; la velocidad crece con la profundidad en la banda y el foco se recalcula cada fotograma, así que la selección crece sin soltar. Ancla y foco son puntos con página e índice, así que el arrastre puede cruzar hojas: el lienzo recuerda dónde empezó el gesto y busca la hoja bajo el puntero, y la copia recorre las hojas del rango, tomando enteras las intermedias. El doble clic toma la palabra del carácter pulsado (`word_at`) y el triple clic el renglón (`line_at`); ninguna de las dos cruza de renglón. `Ctrl+A` pone el ancla en el primer carácter y el foco al final del documento, sin conocer el último índice: el rango se recorta al copiar. Si al copiar falta el texto de alguna hoja, la app lo pide y deja la copia en espera; se escribe sola cuando llega la última hoja del rango. Las hojas se piden por tandas: como mucho 8 peticiones en vuelo, en orden, y cada respuesta deja entrar la siguiente. Así `Ctrl+A` en un documento de miles de hojas no deja al lector sin turno. El clic derecho abre un menú con «Copiar» y «Seleccionar todo»; al copiar aparece un aviso «Texto copiado» durante 2,2 s. La selección vive en `woffices-core` (`TextSelection`, `TextPoint`, `PageText`), así que el lienzo solo pinta cajas y la app solo decide el rango.

Al abrir, el motor no carga ninguna hoja: pide a PDFium solo las medidas con `FPDF_GetPageSizeByIndexF`. Así puede reservar el alto de todas las hojas antes de pintar la primera. Cargar cada hoja solo para medirla costaba 4,3 s en un PDF de 2000 hojas; ahora cuesta 80 ms.

Escalas de rasterizado, en píxeles por punto PDF: tanto la pasada rápida (`RENDER_SCALE`) como la nítida (`SHARP_SCALE`) usan **`1,0`** (resolución física 1:1 para ClearType/LCD en tema claro y rotaciones pares, `-75 %` píxeles/RAM/IPC frente a `2,0`), con tope de `6,5` y `16` millones de píxeles por página (`MAX_PIXELS_FAST`, `MAX_PIXELS_SHARP`). Por encima de `4 Mpx` (`TILE_ACTIVATE_PIXELS`, zooms altos `200%–400%`), el lector superpone *tiles* **`512×512`** a escala física 1:1 con caché LRU de `12 Mpx` (`~48 MB`) y capa base acotada (`TILE_BASE_MAX_PIXELS = 4 Mpx`). La caché adaptativa de hojas escala entre **`32` y `64` millones de píxeles** según viewport HiDPI (mínimo `MIN_CACHED_PAGES = 4`).

> **Evolución `0.16.0–0.18.0`:** el lector incorpora `ScrollSpring` (física de resorte), `zoom_with_keyboard = false` (evita escalar la UI global con `Ctrl +/-/0`), ancla exacta de zoom (`RowLayout::anchor_scroll_x` / `anchor_scroll_y` con acumulación `f64`, `item_spacing.y = 0.0` y recorte previo en `render_canvas`), vista dividida (`ADR-0023`), modo libro / hojear (`B`, `ADR-0024`), vista rápida (*Quick Look* con `Espacio` y precarga de `página + 1`), enlaces profundos `woffices-docs://`, pestañas fijadas y sesiones de estudio (`ADR-0025`).

### 5.3 Pestañas del lector

Una pestaña guarda solo su ruta y la posición de lectura (página, zoom y desplazamiento). Como el worker tiene un documento abierto a la vez, solo la pestaña activa conserva texturas, textos y búsqueda; al cambiar se guarda la posición de la actual, se tira todo eso y se abre el archivo de la destino con su posición. El máximo son 20 pestañas.

La barra de pestañas va debajo de la barra del lector. Cada pestaña muestra su nombre recortado y un botón de cerrar; la activa se distingue por fondo y subrayado, no solo por color. Un botón `+` a la derecha abre un PDF en una pestaña nueva. El componente vive en `woffices-ui::reader::tabs` y solo recibe títulos y rutas: no conoce archivos ni el estado del lector.

La lista se guarda en `[reader] open_tabs` y `active_tab` de `config.toml`. Al arrancar se cargan las rutas que aún existen, sin abrir ninguna: la app sigue en la biblioteca. `Ctrl+Tab` pasa a la siguiente pestaña y `Ctrl+W` cierra la activa; si era la última, vuelve a la biblioteca.

### 5.4 Consulta de búsqueda

| Estado | Entrada | Acción |
| :--- | :--- | :--- |
| `Idle` | texto cambia | programar debounce 220 ms |
| `Debouncing` | nuevo texto | reiniciar temporizador |
| `InFlight` | respuesta con `request_id` actual | mostrar resultados |
| `InFlight` | respuesta obsoleta | descartar |
| `Error` | reintento o nuevo texto | volver a `Debouncing` |

La búsqueda en el documento usa 220 ms en vez de los 120 ms de la biblioteca: cada consulta recorre todas las hojas y en un PDF largo eso se nota. El worker comprueba un contador compartido (`search_generation`) cada 8 hojas y corta el recorrido cuando llega una búsqueda nueva, así que el texto viejo no gasta el turno entero.

## 6. Concurrencia y cancelación

- **Generación de render:** `AtomicU64` en el estado de la UI. Cada petición lleva la generación; el worker compara y descarta respuestas viejas. No se intenta cancelar una rasterización en curso (PDFium no es interrumpible); se descarta el resultado.
- **Cancelación de ingesta:** `CancelToken = Arc<AtomicBool>`. Se comprueba entre archivos y entre páginas de un mismo PDF.
- **Prioridad del worker PDFium:** cola de prioridad con envejecimiento:

| Prioridad | Trabajo | Envejecimiento |
| :--- | :--- | :--- |
| 0 | `Open`, `Close` | — |
| 1 | `RenderPage` (visible) | +1 cada 500 ms en cola |
| 2 | `Thumbnail` | +1 cada 2 s |
| 3 | `Probe`, `ExtractPage` | +1 cada 5 s |

Sin envejecimiento, una sesión de lectura intensa podría dejar la ingesta sin avanzar; el envejecimiento garantiza progreso.

- **Backpressure:** la cola de importación admite 10 000 entradas; al llenarse, la UI muestra "en cola" y el watcher agrupa eventos por ruta (último gana).
- **Escrituras:** el `StoreWriter` agrupa mutaciones en transacciones de hasta 200 filas o 250 ms.
- **Commits de Tantivy:** cada 500 documentos o 2 s, lo que ocurra primero; commit final en apagado.

## 7. Algoritmos

### 7.1 Hash y deduplicación

1. Validar extensión `.pdf` (case-insensitive) y tamaño ≤ 2 GB.
2. Leer en bloques de 1 MiB y alimentar BLAKE3; abortar si se cancela.
3. `by_hash(hash)`:
   - Sin coincidencias → documento primario.
   - Con coincidencias → insertar con `duplicate_of = primario` y **no** indexar el cuerpo (hereda la búsqueda del primario).
4. Si el primario se elimina, se promueve el duplicado más antiguo y se indexa.

### 7.2 Reconciliación

```text
para cada raíz configurada:
    recorrer con walkdir aplicando excludes
    para cada PDF:
        stat(size, mtime)
        fila = catalog.by_path(canonical)
        si no existe:            encolar importación
        si cambió size/mtime:    marcar Stale y re-extraer
        si fila.duplicate_of:    actualizar ruta del duplicado
    para cada fila del catálogo cuya ruta ya no existe:
        marcar Missing
para cada Missing:
    candidatos = archivos con el mismo hash detectados en el walk
    si hay exactamente 1:    reattach + Ready
    si hay >1:               mantener Missing y pedir confirmación en UI
```

La reconciliación completa se ejecuta al arrancar (en segundo plano) y cada 6 horas; el watcher cubre el intervalo con debounce de 2 s. Los eventos de red (`\\servidor`) se ignoran por defecto y se reconcilian solo manualmente, para evitar tormentas de I/O.

### 7.3 Extracción de texto

- Se extrae **página a página** con PDFium; cada página se persiste comprimida en `texts.db` (`TextStorePort::put_page`) y se acumula en un buffer de hasta 8 MB para indexar sin materializar el documento completo.
- Se normaliza: NFC, colapsar espacios, eliminar controles, preservar saltos de párrafo.
- Se detecta documento escaneado si el total de caracteres es < 100 o si > 90 % de páginas tienen < 20 caracteres.
- Se guarda `pages_done` tras cada página para reanudar; al re-extraer se limpian las páginas previas del documento.
- Límite por página: 1 MB de texto (protección contra PDFs maliciosos).

### 7.4 Parseo de consultas

Gramática mínima (MVP):

```text
query   := term*
term    := phrase | filter | word
phrase  := '"' [^"]+ '"'
filter  := ("tag" | "is" | "after" | "before" | "path") ":" value
value   := '"' [^"]* '"' | [^\s]+
word    := [^\s:]+
```

Reglas:

- Longitud máxima de consulta: 256 caracteres; máximo 16 términos.
- `tag:x` → filtro exacto sobre el campo `tags`.
- `is:favorite|unread|read|missing|failed` → filtro de estado.
- `after:`/`before:` → fecha ISO `YYYY-MM-DD`; error visible si es inválida.
- Comillas sin cerrar → se tratan como texto literal y se muestra ayuda contextual.
- El parser vive en `woffices-search`; devuelve `Result<SearchQuery, QueryError>` con posición del error.

### 7.5 Ranking, agrupación y snippets

- Tantivy indexa **una entrada por página**; `SearchPort::search` recupera hasta 1 000 aciertos de página y los agrupa por `doc_id`, conservando la puntuación máxima y la página del mejor acierto.
- BM25 de Tantivy con boosts: `title^3`, `tags^2`, `body^1`.
- Desempate: `last_opened_at` descendente y luego `added_at` descendente (datos que aporta `catalog.db`).
- La consulta devuelve `SearchHit { doc_id, page, score, matched_terms }`; el snippet se construye después.
- Snippets con `core::snippet::build(text, terms, 240)`: función pura que localiza el primer término, centra una ventana de 240 caracteres y devuelve `before`/`matched`/`after`. La UI los pinta como `LayoutJob`, **nunca** interpreta HTML.
- Los términos se normalizan igual que el texto (minúsculas, NFC); si no hay coincidencia textual (por ejemplo, una consulta que solo usa filtros), no se muestra snippet.
- Si la consulta solo tiene filtros, se ordena por fecha de alta.

### 7.6 Miniaturas y caché

| Caché | Ubicación | Límite | Invalidación |
| :--- | :--- | :--- | :--- |
| Miniaturas en disco | `cache/thumbs/{hash[0..2]}/{hash}_240x312.jpg` (JPEG q=85) | 512 MiB LRU | cambio de hash |
| Miniaturas decodificadas | RAM (egui textures) | 128 MB / 512 entradas | cambio de tema |
| Páginas del lector | RAM (texturas) | 6 páginas (±2) | zoom, tema, documento |
| Documento PDFium | RAM | 1 documento | abrir otro |
| Última búsqueda | RAM | 1 página | nueva consulta |

Escritura atómica de miniaturas: archivo temporal en el mismo directorio + `rename`; si falla, se registra y se sirve un marcador de posición.

### 7.7 Edición por capas (overlay)

La edición no reescribe el contenido original del PDF (ADR-0016). El flujo es:

1. El menú contextual del lector convierte el punto de pantalla en puntos PDF
   de la hoja bajo el puntero (usando los rectángulos devueltos por el canvas).
2. «Cubrir selección» agrupa los caracteres seleccionados por renglón y crea
   `CoverRect`; «Añadir texto…» abre un diálogo y crea `AddText`.
3. `EditDraft` guarda las operaciones en memoria y permite deshacer/rehacer
   (`Ctrl+Z` / `Ctrl+Y` o `Ctrl+Shift+Z`). La vista previa se pinta con egui
   sobre la hoja; no se re-renderiza el PDF.
4. «Guardar copia editada…» pide destino con «Guardar como». `woffices-pdf-edit`
   aplica las operaciones, escribe un temporal en la misma carpeta y lo renombra
   de forma atómica. Rechaza destino igual al origen; el archivo original nunca
   se modifica.
5. «Cubrir selección» es **ocultación visual**, no redacción segura: el texto
   original sigue en el stream. «Redactar selección» crea `RedactRect`, que al
   guardar reescribe el contenido de la página y elimina glifos, imágenes
   completamente cubiertas y anotaciones bajo el área. La vista previa usa
   relleno rojo translúcido, doble trazo y la etiqueta `REDACCIÓN` (color, texto
   y forma). Si el área toca imágenes parciales, Form XObjects, imágenes en
   línea, fuentes Type3 o widgets, el guardado falla con `UnsupportedRedaction`
   y no se escribe la copia: nunca se entrega una redacción insegura.
6. El texto nuevo usa Helvetica PDF; no se promete copiar la fuente del
   documento.

La inserción de imagen (`InsertImage`, con alpha mediante `SMask`), la
transformación nativa de imágenes existentes (`TransformImage` sobre `cm`/`Do`)
y el aplanado opcional en backend (`flatten_annotations`, preservando `/Widget`
y `/Link`) ya están implementados en `woffices-pdf-edit`. El alcance y los
límites actuales de la redacción (incluidos `Type3`, `Type0` `Identity-V` / sin
`DescendantFonts` e imágenes en línea `BI`) se detallan en
[ADR-0016](adr/0016-edicion-overlay-pdf.md).

## 8. Reglas de validación

| Campo | Regla |
| :--- | :--- |
| Ruta | Absoluta y canónica; extensión `.pdf`; sin enlaces simbólicos que escapen de la raíz |
| Tamaño | ≤ 2 GB |
| Páginas | 1..=10 000 |
| Título | 1..=512 caracteres; si falta, nombre del archivo sin extensión |
| Autor | ≤ 256 caracteres |
| Etiqueta | 1..=32 caracteres; única sin distinguir mayúsculas; color `#RRGGBB` |
| Consulta | ≤ 256 caracteres; ≤ 16 términos |
| Progreso | `page < page_count`; `0.25 ≤ zoom ≤ 8.0`; `scroll_offset ≥ 0` |
| Texto por página | ≤ 1 MB tras normalizar |

## 9. Inyección de dependencias y composición

`apps/woffices` construye el grafo una sola vez:

```rust
let (cmd_tx, cmd_rx) = std::sync::mpsc::channel();
let (evt_tx, evt_rx) = std::sync::mpsc::channel();

let store = StoreService::open(&paths.db)?;          // hilo escritor + pool lectura
let search = SearchService::open(&paths.index)?;      // reader + writer
let pdf = PdfWorker::spawn(&paths.pdfium_dll, eprintln_logger)?;
let import = ImportService::new(store.clone(), search.clone(), pdf.clone(), evt_tx.clone());
let app = AppService::new(store, search, pdf, import, evt_tx.clone());

std::thread::spawn(move || app.run(cmd_rx));          // enrutador de comandos
run_ui(evt_rx, cmd_tx);                               // hilo principal egui
```

- Los servicios son `Clone` (Arc interno) y `Send + Sync`.
- El enrutador de comandos no ejecuta trabajo pesado: despacha a los hilos correspondientes.
- `run_ui` no conoce implementaciones concretas; solo el trait de fachada y los canales.

## 10. Estrategia de pruebas del diseño

| Nivel | Qué cubre |
| :--- | :--- |
| Unitario | Value objects, parser de consultas, normalización de texto, snippets, filtros de color |
| Propiedades | Parser (round-trip de términos), normalización (idempotencia), rutas, snippet (nunca corta un carácter UTF-8) |
| Integración | Importación con PDFs fixture + `redb` temporal + Tantivy temporal |
| Contrato | `CatalogPort`/`SearchPort`/`PdfService` contra implementaciones reales y mocks |
| UI | `egui_kittest` para flujos de biblioteca y lector |
| Fuzzing | Wrapper de extracción, parser de consultas, normalizador |
| Rendimiento | `criterion` con corpus sintético de 50 000 documentos |

Los detalles y umbrales están en [06 — Calidad](06-calidad.md).

## 11. Riesgos de diseño y mitigaciones

| Riesgo | Mitigación en diseño |
| :--- | :--- |
| Contención del worker PDFium | Prioridades + envejecimiento; trigger para proceso hijo |
| Índice y catálogo desincronizados | Estado `Ready` solo tras commit; reconciliación y reconstrucción |
| Pérdida de progreso al cerrar | Persistencia por transición y por página |
| Duplicados que confunden | `duplicate_of`, agrupación visual y promoción al borrar |
| PDFs escaneados invisibles | Detección de "sin texto" y aviso explícito |
| Consultas costosas | Límites de términos, top 200 y timeout de 2 s en el worker |
