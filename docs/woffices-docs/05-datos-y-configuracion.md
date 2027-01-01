# 05 — Datos y configuración

## 1. Directorios

Se resuelven las rutas mediante variables de entorno nativas (`LOCALAPPDATA` / `APPDATA`, con soporte de *override* vía `WOFFICES_DATA_DIR` y `WOFFICES_CONFIG` en `apps/woffices/src/paths.rs`).

| Tipo | Windows (por defecto) | Contenido |
| :--- | :--- | :--- |
| Configuración | `%APPDATA%\Woffices\Docs\config.toml` | Preferencias del usuario |
| Datos | `%LOCALAPPDATA%\Woffices\Docs\` | `catalog.redb`, `texts.redb`, `index/`, `runtime/`, `crashes/` |
| Caché | `%LOCALAPPDATA%\Woffices\Docs\cache\` | Miniaturas y temporales |
| Logs | `%LOCALAPPDATA%\Woffices\Docs\logs\` | Rotación diaria, 7 días |
| Bloqueo | `%LOCALAPPDATA%\Woffices\Docs\instance.lock` | Instancia única |

```text
%LOCALAPPDATA%\Woffices\Docs\
├── catalog.redb        # metadatos (redb, ADR-0011)
├── texts.redb          # texto extraído comprimido con LZ4 (redb, ADR-0014)
├── index\              # índice Tantivy
│   ├── meta.json
│   └── ...
├── cache\
│   └── thumbs\
│       ├── a3\
│       │   └── a3f9..._240x312.jpg   # JPEG q=85 indexado por BLAKE3 (LRU 512 MiB)
│       └── ...
├── logs\
│   └── woffices.2026-12-06.log
├── crashes\
│   └── crash-2027-01-01T10-15-30.log # hasta 10 informes redactados (std::panic::set_hook)
├── study-sessions.json # hasta 24 sesiones de estudio (ADR-0025)
├── custom-tags.txt     # etiquetas personalizadas creadas por el usuario
├── search-history.txt  # historial reciente de búsqueda
├── saved-searches.txt  # búsquedas guardadas
├── signatures\         # firmas PNG reutilizables del editor
├── instance-inbox\     # buzón de comandos `.cmd` entre instancias
└── instance.lock       # bloqueo File::try_lock de instancia única
```

**Override de rutas:** `WOFFICES_DATA_DIR` y `WOFFICES_CONFIG` permiten redirigir datos y configuración para diagnóstico, pruebas o ejecuciones aisladas (no existen actualmente `portable.flag` ni `--portable`).

**Instancia única:** archivo `instance.lock` (`File::try_lock`) y buzón `instance-inbox/` de archivos `.cmd` (`apps/woffices/src/single_instance.rs`). Si ya hay una instancia activa, la nueva deposita `OpenPath`/foco en el buzón y termina.

## 2. Catálogo (`catalog.redb`, diseño original SQLite)

> Nota: El esquema lógico de entidades se mantiene, pero el motor de persistencia pasó de SQLite (`catalog.db`) a **`redb` (`catalog.redb`, `SCHEMA_VERSION = 5`)** y **`texts.redb`** con **LZ4** (ver [ADR-0011](adr/0011-catalogo-redb-m1.md) y [ADR-0014](adr/0014-busqueda-tantivy-texts-redb-m2.md)). Los bloques SQL siguientes se conservan como referencia histórica del modelo relacional.

### 2.1 PRAGMAs de apertura

```sql
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;
PRAGMA busy_timeout = 5000;
PRAGMA temp_store = MEMORY;
PRAGMA mmap_size = 268435456;   -- 256 MiB
PRAGMA cache_size = -32768;     -- 32 MiB
```

### 2.2 Esquema (migración 0001)

```sql
-- Versión gestionada con PRAGMA user_version.

CREATE TABLE library_roots (
    id            INTEGER PRIMARY KEY,
    path          TEXT    NOT NULL UNIQUE,
    recursive     INTEGER NOT NULL DEFAULT 1,
    exclude_json  TEXT    NOT NULL DEFAULT '[]',
    created_at    TEXT    NOT NULL,
    last_scan_at  TEXT
);

CREATE TABLE documents (
    id             TEXT    PRIMARY KEY,           -- UUID v7
    path           TEXT    NOT NULL,              -- ruta canónica
    display_path   TEXT    NOT NULL,              -- ruta legible original
    root_id        INTEGER REFERENCES library_roots(id) ON DELETE SET NULL,
    content_hash   TEXT    NOT NULL,              -- BLAKE3 hex (64)
    title          TEXT    NOT NULL,
    author         TEXT,
    page_count     INTEGER NOT NULL DEFAULT 0,
    size_bytes     INTEGER NOT NULL,
    mtime_unix     INTEGER NOT NULL,
    added_at       TEXT    NOT NULL,              -- RFC 3339 UTC
    updated_at     TEXT    NOT NULL,
    last_opened_at TEXT,
    status         TEXT    NOT NULL CHECK (status IN
                       ('pending','extracting','ready','failed','missing','stale')),
    pages_done     INTEGER NOT NULL DEFAULT 0,
    failure        TEXT,                          -- FailureKind serializado
    favorite       INTEGER NOT NULL DEFAULT 0 CHECK (favorite IN (0,1)),
    duplicate_of   TEXT    REFERENCES documents(id) ON DELETE SET NULL,
    text_chars     INTEGER NOT NULL DEFAULT 0,
    scanned        INTEGER NOT NULL DEFAULT 0 CHECK (scanned IN (0,1))
);

CREATE UNIQUE INDEX ux_documents_path       ON documents(path);
CREATE INDEX        ix_documents_hash       ON documents(content_hash);
CREATE INDEX        ix_documents_status     ON documents(status);
CREATE INDEX        ix_documents_added      ON documents(added_at DESC);
CREATE INDEX        ix_documents_opened     ON documents(last_opened_at DESC);
CREATE INDEX        ix_documents_root       ON documents(root_id);

CREATE TABLE reading_state (
    document_id   TEXT    PRIMARY KEY REFERENCES documents(id) ON DELETE CASCADE,
    page          INTEGER NOT NULL DEFAULT 0,
    scroll_offset REAL    NOT NULL DEFAULT 0.0,
    zoom          REAL    NOT NULL DEFAULT 1.0,
    updated_at    TEXT    NOT NULL
);

-- Esquema v4 (ADR-0015): estadísticas locales de lectura.
CREATE TABLE reading_stats (
    document_id   TEXT    PRIMARY KEY REFERENCES documents(id) ON DELETE CASCADE,
    seconds_read  INTEGER NOT NULL DEFAULT 0,          -- segundos acumulados con la ventana enfocada
    pages_seen    BLOB    NOT NULL DEFAULT X''         -- mapa de bits: 1 bit por página (base 0)
);

CREATE TABLE tags (
    id         TEXT PRIMARY KEY,                  -- UUID v7
    name       TEXT NOT NULL,
    color      TEXT NOT NULL CHECK (length(color) = 7 AND color LIKE '#%'),
    created_at TEXT NOT NULL
);

CREATE UNIQUE INDEX ux_tags_name ON tags(lower(name));

CREATE TABLE document_tags (
    document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    tag_id      TEXT NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    created_at  TEXT NOT NULL,
    PRIMARY KEY (document_id, tag_id)
);

CREATE INDEX ix_document_tags_tag ON document_tags(tag_id);

CREATE TABLE saved_searches (
    id         TEXT PRIMARY KEY,
    name       TEXT NOT NULL UNIQUE,
    query      TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE app_meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

-- Metadatos de versión del catálogo (además de PRAGMA user_version):
INSERT INTO app_meta(key, value) VALUES ('schema', '1');
INSERT INTO app_meta(key, value) VALUES ('created_by', 'woffices');
```

`display_path` conserva la ruta tal como la escribió el usuario (por ejemplo, con una unidad mapeada) para mostrarla; `path` canónica es la identidad operativa.

**Esquema v5 (`crates/woffices-store/src/schema.rs`).** Además de `documents`, `documents_by_path`, `reading_state`, `reading_stats` (ADR-0015) y `meta`, `catalog.redb` incluye hoy las tablas **`user_bookmarks`** (marcadores personales por página) y **`collections`** (listas de lectura ordenadas). En `redb` no hay borrado en cascada, así que al borrar un documento el código limpia explícitamente sus filas asociadas (`reading_stats`, marcadores y referencias).

La ruta canónica se guarda sin el prefijo verbatim de Windows (`\\?\`):
`std::fs::canonicalize` lo añade, pero no aporta nada al usuario y rompe la
comparación con una ruta escrita a mano. Quitarlo no pierde la
canonicalización, que ya resolvió enlaces y `..` antes de guardar
(`woffices_core::strip_verbatim_prefix`, ADR-0012 punto 8).

### 2.3 Consultas principales

| Operación | Consulta | Índice |
| :--- | :--- | :--- |
| Hidratar una página de búsqueda | `SELECT … FROM documents WHERE id IN (…)` | PK |
| Recientes | `ORDER BY last_opened_at DESC LIMIT ?` | `ix_documents_opened` |
| Por estado | `WHERE status = ?` | `ix_documents_status` |
| Por etiqueta | `JOIN document_tags` | `ix_document_tags_tag` |
| Por hash | `WHERE content_hash = ?` | `ix_documents_hash` |
| Por ruta | `WHERE path = ?` | `ux_documents_path` |

Nunca se hace `LIKE '%…%'` sobre el título: la búsqueda de texto vive en Tantivy.

## 3. Texto extraído (`texts.redb`, compresión LZ4)

Se guarda el texto normalizado por página, comprimido con **LZ4** (`lz4_flex`, Rust puro; originalmente se evaluó zstd), para:

- generar snippets sin depender del índice;
- reconstruir Tantivy sin volver a abrir los PDFs;
- exportar el texto si el usuario lo pide.

```sql
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA busy_timeout = 5000;

CREATE TABLE page_texts (
    document_id TEXT    NOT NULL,
    page        INTEGER NOT NULL,
    char_count  INTEGER NOT NULL,
    data        BLOB    NOT NULL,              -- UTF-8 comprimido con LZ4 en texts.redb (antes zstd en borrador)
    PRIMARY KEY (document_id, page)
) WITHOUT ROWID;

CREATE TABLE text_stats (
    document_id      TEXT PRIMARY KEY,
    pages_with_text  INTEGER NOT NULL,
    total_chars      INTEGER NOT NULL,
    scanned          INTEGER NOT NULL DEFAULT 0,
    updated_at       TEXT NOT NULL
);
```

- Tamaño estimado: 2–4 % del corpus original comprimido (25 GB de texto → ~10 GB para 500 GB de PDFs).
- `texts.redb` puede deshabilitarse con `ingest.store_text = false`; en ese caso la reconstrucción del índice vuelve a extraer de los PDFs y se avisa en la UI.
- La escritura de páginas ocurre en el hilo del `StoreWriter` (misma cola que el catálogo, archivo `texts.redb` separado) para no competir con la extracción.

## 4. Índice Tantivy (`index/`)

### 4.1 Esquema

Se indexa **una entrada por página** para poder abrir el documento en la coincidencia.

```rust
use tantivy::schema::*;

let mut b = Schema::builder();
b.add_text_field("doc_id", STRING | STORED);     // UUID
b.add_u64_field("page", INDEXED | STORED | FAST); // 0-based
b.add_text_field("title", TEXT);                  // indexado, no almacenado
b.add_text_field("body", TEXT);                   // texto de la página
b.add_text_field("tags", TEXT);                   // nombres de etiquetas
b.add_date_field("added_at", DateOptions::default()
    .set_fast().set_precision(Precision::Seconds));
let schema = b.build();
```

- `title` se indexa en todas las páginas para que una coincidencia de título sea encontrable; el grupo elige la página 0 en empate.
- `body` **no** se almacena: el snippet se construye desde `texts.redb`.
- Tokenizador por defecto para `title`/`body` (Unicode, minúsculas); `tags` con tokenizador `raw` además de texto.
- `doc_id` con tokenizador `raw`; se usa para agrupar.

### 4.2 Escritura

- Un solo `IndexWriter` en su hilo.
- Commit cada **500 documentos** o **2 s**, lo que ocurra primero; `reader.reload()` tras cada commit.
- `index_document` es idempotente: `delete_term(doc_id)` + `add_document` por página.
- Si un commit falla, se reintenta una vez; si vuelve a fallar, el índice pasa a `degraded` y se ofrece reconstrucción.

### 4.3 Búsqueda y agrupación

1. Tantivy devuelve hasta **1 000 aciertos de página** (`TopDocs`).
2. `woffices-search` agrupa por `doc_id` conservando la puntuación máxima y la página del mejor acierto.
3. La capa de aplicación hidrata metadatos, ordena por puntuación con desempate por `last_opened_at`/`added_at` y recorta a `search.page_size` (200).
4. Devuelve `SearchHit { doc_id, page, score, matched_terms }`; después se construyen snippets leyendo `texts.redb`.

### 4.4 Reconstrucción

```text
Rebuild:
  1. crear índice temporal index.rebuild.<timestamp>/
  2. para cada documento ready en catalog.redb:
       leer páginas de texts.redb (o re-extraer si no hay texto)
       indexar
  3. commit final + swap atómico de directorios
  4. si falla, borrar el temporal y conservar el índice anterior
```

La UI muestra progreso y permite cancelar. El índice anterior se conserva hasta el swap.

## 5. Configuración (`config.toml`)

```toml
# Woffices Docs — configuración de usuario
version = 1

[library]
# Rutas absolutas; se admite ~ y %VARS%.
roots = ["C:\\Users\\ana\\Documents"]
exclude = ["**/.git/**", "**/node_modules/**", "**/$RECYCLE.BIN/**"]
follow_symlinks = false
scan_on_startup = true
rescan_interval_minutes = 360
ignore_network_paths = true

[ui]
theme = "system"          # system | dark | warmdark | light
accent = "ink"            # ink | cobalt | sage | amber
density = "comfortable"   # comfortable | compact
language = "es"           # es | en | system
page_theme = "dark-soft"          # original | dark-soft | dark-invert | sepia
font = "modern"                   # modern | editorial | system
reduce_motion = false             # reduce animaciones de scroll/transición
preserve_images_in_dark = true    # conserva colores de fotos/capturas en modos oscuros
preserve_images_in_sepia = false  # conserva colores de fotos/capturas en modo sepia
start_view = "recent"

[search]
debounce_ms = 120
page_size = 200
max_page_hits = 1000
include_duplicates = false

[ingest]
max_file_mb = 2048
max_pages = 10000
store_text = true
thumbnails = true
watch = true
paused = false
notify_new_pdfs = true

[ocr]
engine = "windows"        # windows | tesseract | disabled
language = "es"           # idioma OCR preferido
tesseract_path = ""       # opcional si engine = "tesseract"
dpi = 200
auto_queue_scanned = false

[reader]
default_zoom = "fit-width"  # fit-width | fit-page | numeric
restore_position = true
open_tabs = []             # rutas de las pestañas abiertas, máximo 20
pinned_tabs = []           # subconjunto fijado al inicio de la barra superior (ADR-0025)
active_tab = 0             # índice de la pestaña activa

[print]
last_printer = ""          # última impresora elegida (vacío = predeterminada)
orientation = "auto"       # auto | portrait | landscape
scale = "fit-to-page"      # fit-to-page | actual-size
duplex = "simplex"         # simplex | long-edge | short-edge
as_image = false           # true = rasterizar a 300 DPI vía StretchDIBits

[privacy]
# No hay telemetría. La clave se conserva por compatibilidad y siempre es false.
telemetry = false
update_check = false

[advanced]
log_level = "info"        # error | warn | info | debug | trace
pdfium_path = ""          # vacío = junto al ejecutable o extraído
```

**Reglas**

- El archivo se valida con `serde` + `toml`; un valor inválido se corrige al valor por defecto y se registra un aviso visible en Ajustes.
- Los cambios de `ui` y `search` se aplican en caliente; los de `library` disparan reconciliación.
- La configuración se escribe de forma atómica (temporal + rename) y se conserva una copia `config.toml.bak`.
- `version` permite migraciones de formato; si es mayor que la soportada, la app arranca en modo solo lectura con aviso.
- `reader.open_tabs` guarda las rutas de las pestañas abiertas y `reader.active_tab` cuál estaba activa. El máximo son 20 rutas; una lista más larga se recorta con aviso. Al arrancar se descartan las rutas que ya no existen y no se abre ningún documento: la app sigue en la biblioteca.

## 6. Migraciones

| Almacén | Mecanismo | Política |
| :--- | :--- | :--- |
| `catalog.redb` (ADR-0011) | `meta.schema_version` con pasos `Migration { version, apply }` (ADR-0012) | Solo hacia adelante; transacción por migración. Versión actual: **5** (v4 añade `reading_stats`, v5 añade `user_bookmarks` y `collections`) |
| `texts.redb` (ADR-0014) | Clave de versión en `redb` (`LZ4` + `OcrWord`) | Igual; se puede borrar y regenerar |
| Tantivy | `schema_version` en `app_meta` | Si no coincide, reconstrucción automática |
| `config.toml` | Campo `version` + `serde(default)` | Migración en memoria y reescritura |

- Si la app encuentra una base de datos con versión **mayor** que la soportada, no la modifica: muestra "Esta biblioteca fue creada por una versión más reciente" y ofrece salir o abrir en solo lectura.
- Antes de migrar, se copia `catalog.db` a `catalog.db.pre-vN` (se conserva la última copia).
- Los scripts viven en `crates/woffices-store/migrations/` y se incluyen con `include_str!`.

## 7. Exportación, copia y restauración

| Operación | Contenido | Formato |
| :--- | :--- | :--- |
| Exportar catálogo | Documentos, etiquetas, favoritos, progreso, raíces | JSON versionado (`woffices.catalog.v1.json`) |
| Exportar texto | Texto por página de un documento | `.txt` por página o JSON |
| Copia completa | `catalog.redb`, `texts.redb`, `config.toml` (app cerrada) | Carpeta o ZIP |
| Restaurar | Validar versión, remapear rutas, reconciliar | Igual que exportar |

- La exportación **no** incluye los PDFs; el usuario conserva sus archivos.
- Al restaurar en otro equipo, las rutas que no existan se marcan `missing` y se ofrece reasignar raíces.
- El índice Tantivy no se copia: se reconstruye.

## 8. Privacidad y seguridad de los datos

- **Sin red por defecto.** Ninguna operación del MVP abre un socket salvo la comprobación de actualizaciones opt-in.
- **Logs redactados:** `%USERPROFILE%` se sustituye por `<home>`; en nivel `info` no se registran títulos ni rutas completas, solo IDs.
- **Diagnóstico:** `--diagnose` excluye contenido de documentos, rutas de usuario y texto; incluye versiones, configuración redactada, métricas y últimos logs.
- **Cifrado en reposo:** no en el MVP (los PDFs ya están en el disco del usuario). Se evalúa DPAPI para tokens de actualización, no para la biblioteca.
- **Permisos:** los datos se crean con herencia del perfil; el instalador es por usuario, sin administrador.
- **Borrado:** quitar un documento del catálogo no borra el archivo; la UI lo dice explícitamente. "Borrar archivo" es una acción separada, con confirmación y a la papelera del sistema.

## 9. Retención y mantenimiento

| Recurso | Retención |
| :--- | :--- |
| Logs | 7 días o 10 MB, lo que primero ocurra |
| Informes de fallo (`crashes/`) | 10 más recientes (`crash-*.log`) |
| Miniaturas (`cache/thumbs/`) | LRU de 512 MB |
| `catalog.redb.pre-vN` | 1 copia |
| Índice temporal de reconstrucción | Se borra al cancelar o al arrancar |
| Texto de documentos eliminados | Se borra con el documento (cascada manual) |

Mantenimiento automático al arrancar (en segundo plano):

1. Apertura ACID y verificación de versión de esquema en `catalog.redb` y `texts.redb`.
2. Limpieza de huérfanos: `page_texts` sin documento, miniaturas sin hash, entradas de índice sin documento.
3. Poda de `cache/thumbs/` al presupuesto LRU de 512 MiB.
4. Validación de integridad de sesiones/etiquetas sin tocar archivos en disco.

## 10. Bloqueo, concurrencia y recuperación

- **`redb` MVCC** permite lecturas concurrentes sin bloquearse con el único escritor transaccional.
- **Instancia única:** si otra instancia mantiene `instance.lock`, la nueva deposita su orden `.cmd` en `instance-inbox/` y termina.
- **Cierre inesperado:** al arrancar se detecta `documents.status = 'extracting'` con `pages_done > 0`; se reencola la extracción desde la última página persistida.
- **Contención de escritura:** `redb` serializa transacciones cortas; ante error de bloqueo, la UI avisa y reintenta con backoff.
- **Índice corrupto:** Tantivy falla al abrir → se renombra a `index.broken.<timestamp>/`, se crea uno vacío y se lanza reconstrucción desde `texts.redb`.

## 11. Estimaciones de tamaño

| Elemento | 10 000 docs | 100 000 docs |
| :--- | :--- | :--- |
| `catalog.redb` | ~15 MB | ~150 MB |
| `texts.redb` (LZ4) | ~1 GB | ~10 GB |
| `index/` | ~2 GB | ~20 GB |
| Miniaturas (JPEG q=85) | ~0,3 GB | ~3 GB (LRU 512 MB en disco) |
| Arranque en frío | ≤ 500 ms | ≤ 800 ms |

Los valores son objetivos de diseño y se validan en los spikes de M0.
