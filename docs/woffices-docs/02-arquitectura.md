# 02 — Arquitectura

## 1. Principios

1. **Núcleo puro y aislado.** `woffices-core` no conoce egui, `redb`, Tantivy ni PDFium. Define tipos, puertos y reglas.
2. **Un escritor por recurso.** `redb` garantiza un único escritor transaccional; Tantivy un `IndexWriter`; PDFium un worker propietario.
3. **La UI nunca bloquea.** Toda operación potencialmente lenta se ejecuta fuera del hilo de egui y se entrega por eventos.
4. **Fallo contenido.** Un PDF corrupto, un índice dañado o un pánico del worker no deben tumbar la aplicación.
5. **Presupuestos medibles.** Cada capa tiene latencia y memoria objetivo ([01 — Requisitos](01-requisitos.md#21-rendimiento-perf)).
6. **Portable por diseño.** Las dependencias de plataforma se aíslan tras `cfg` y adaptadores; PDFium se sustituye por binario en cada SO.

## 2. Contexto (C4 nivel 1)

```mermaid
flowchart LR
    U[Usuario] -->|importa, busca, lee| W[Woffices Docs]
    W -->|lee y referencia| FS[(Sistema de archivos<br/>PDFs del usuario)]
    W -->|persiste catálogo e índice| DATA[(Datos locales<br/>redb + Tantivy)]
    W -.->|solo opt-in| UPD[Servidor de actualizaciones]
    W -.->|solo opt-in| TEL[Telemetría de fallos]
```

Sin red obligatoria. Las flechas punteadas están desactivadas por defecto.

## 3. Contenedores (C4 nivel 2)

```mermaid
flowchart TB
    subgraph PROC[Proceso woffices.exe]
        UI[UI egui<br/>hilo principal]
        APP[AppService<br/>composición + enrutado]
        CORE[woffices-core<br/>tipos + puertos]
        IMP[ImportCoordinator<br/>descubrir + hash]
        PDF[PdfWorker<br/>PDFium]
        STORE[StoreWorker<br/>redb writer]
        SEARCH[SearchWorker<br/>Tantivy reader]
        IDX[IndexWriter<br/>Tantivy writer]
        WATCH[Watcher<br/>notify]
    end

    FS[(PDFs)] --- IMP
    IMP -->|metadata/texto| PDF
    IMP -->|upsert| STORE
    IMP -->|indexar| IDX
    WATCH -->|eventos| IMP
    STORE --- DB[(catalog.redb + texts.redb)]
    IDX --- IX[(index/)]
    SEARCH --- IX
    UI <-->|Command/Event| APP
    APP --> STORE
    APP --> SEARCH
    APP --> PDF
    CORE -.->|contratos| UI
    CORE -.->|contratos| APP
    PDF -->|raster + texto| UI
```

**Contenedor opcional post-MVP:** `woffices-pdf-worker.exe`, un proceso hijo por lote de extracción, para aislar fallos de PDFium y permitir paralelismo real. El puerto `PdfService` está diseñado para intercambiar implementación sin tocar el dominio ([ADR-0007](adr/README.md#adr-0007--worker-pdfium-único-en-proceso)).

## 4. Componentes (C4 nivel 3): workspace de crates

```text
woffices/
├── Cargo.toml                 # [workspace]
├── crates/
│   ├── woffices-core/         # dominio, puertos, comandos, errores
│   ├── woffices-pdf/          # PDFium: render, texto, metadatos (unsafe)
│   ├── woffices-pdf-edit/     # edición/anotaciones/páginas PDF (lopdf, Rust puro)
│   ├── woffices-store/        # redb: catálogo y textos LZ4 (ADR-0011/0014)
│   ├── woffices-search/       # Tantivy: esquema, indexado, consultas
│   ├── woffices-import/       # descubrimiento, hash, dedup, reconciliación
│   ├── woffices-ui/           # egui: tema, componentes, vistas biblioteca/lector
│   └── woffices-testkit/      # fixtures, PDFs sintéticos, helpers
├── apps/
│   └── woffices/              # binario, configuración, wiring, CLI
├── docs/woffices-docs/        # esta etapa de diseño
└── assets/                    # iconos, fuentes, licencias de terceros
```

| Crate | Responsabilidad | Depende de |
| :--- | :--- | :--- |
| `woffices-core` | Entidades, value objects, puertos, comandos/eventos, errores de dominio | `serde`, `uuid`, `time`, `thiserror` |
| `woffices-pdf` | Envolver PDFium, rasterizar, extraer texto/metadatos, filtros de color | `woffices-core`, `pdfium-render`, `image` |
| `woffices-store` | Catálogo y textos locales con `redb` + `LZ4`, migraciones (ADR-0011/0014) | `woffices-core`, `redb`, `lz4_flex` |
| `woffices-search` | Esquema Tantivy, indexado, parser de consultas, snippets | `woffices-core`, `tantivy` |
| `woffices-import` | Walk, hash BLAKE3, dedup, cola de ingesta, reconciliación | `woffices-core`, `blake3`, `walkdir`, `notify`, `globset` |
| `woffices-ui` | Vistas, widgets, tema, lector, virtualización | `woffices-core`, `egui`, `eframe` |
| `woffices-testkit` | Fixtures deterministas y utilidades de test | `woffices-core` |
| `woffices` (app) | Composición, config, logging, CLI, ciclo de vida | todos |

**Reglas de dependencia (verificadas en CI con un script sobre `cargo metadata`):**

- `core` no depende de ningún otro crate interno.
- `store`, `search`, `pdf`, `import` no dependen entre sí; solo de `core`.
- `ui` no depende de adaptadores ni de `std::fs`; recibe datos y envía comandos.
- Solo `app` conoce todas las implementaciones y las inyecta.
- `unsafe` solo permitido en `woffices-pdf`.

## 5. Modelo de ejecución

| Hilo | Propietario de | Entrada | Salida | Regla |
| :--- | :--- | :--- | :--- | :--- |
| **UI (main)** | Estado de egui, texturas | `Event` (poll) | `Command` | Nunca espera I/O ni FFI |
| **ImportCoordinator** | Cola de ingesta, walker | `ImportRequest` | Progreso, altas | Hash y metadatos en streaming |
| **PdfWorker** | Instancia PDFium, documento abierto | `PdfRequest` | `PdfResponse` | Prioridad: render > miniatura > texto |
| **StoreWriter** | Conexiones de escritura de `catalog.db` y `texts.db` | `StoreMutation` | Confirmación | Una transacción por lote |
| **StoreReader** | Pool de 2 conexiones de lectura | `StoreQuery` | Filas | Solo consultas indexadas; < 10 ms |
| **SearchWorker** | `IndexReader`/`Searcher` | `SearchRequest` | `SearchPage` | Nunca escribe el índice |
| **IndexWriter** | `IndexWriter` | `IndexMutation` | Commit | Commit cada 500 docs o 2 s |
| **Watcher** | `notify::RecommendedWatcher` | Eventos del SO | `FsEvent` | Debounce de 2 s |
| **Logger** | `tracing-appender` | Eventos de log | Archivo rotado | No bloquea |

**Canales:** `crossbeam-channel` por su select y rendimiento. Comandos UI→servicios sin límite (el usuario no puede inundar más que su propia interacción); eventos servicio→UI con buffer acotado y política de descarte para progreso (se conserva el último estado) y sin descarte para errores.

**Sin runtime async.** No hay Tokio: la concurrencia es explícita con hilos y canales, lo que simplifica el ciclo de vida, el apagado y el perfilado ([ADR-0006](adr/README.md#adr-0006--hilos-dedicados-sin-runtime-async)).

### 5.1 Apagado ordenado

1. UI envía `Shutdown`.
2. ImportCoordinator deja de aceptar trabajos y termina el documento en curso.
3. PdfWorker cierra el documento y libera PDFium.
4. IndexWriter hace `commit()` final.
5. StoreWriter confirma y cierra `redb` (`catalog.redb` / `texts.redb`).
6. Se vacía el logger.

Si el cierre supera 3 s, se confirma la transacción pendiente y se fuerza la salida sin corromper datos (transacciones copy-on-write de `redb` + commit atómico de Tantivy).

### 5.2 Recuperación de workers

- **PdfWorker:** si una llamada a PDFium entra en pánico, el worker captura con `catch_unwind`, marca el documento como `failed`, destruye y recrea la instancia PDFium y continúa. Si el pánico es del proceso (violación de acceso), el proceso muere; el arranque siguiente detecta el documento en `extracting` y lo reintenta una vez.
- **IndexWriter:** si el commit falla, se conserva el lote en memoria, se reintenta una vez y, si persiste, se marca el índice como `degraded` y se ofrece reconstrucción.
- **Watcher:** si el backend falla, se degrada a reconciliación periódica cada 10 minutos.

## 6. Flujos

### 6.1 Importación

```mermaid
sequenceDiagram
    participant UI
    participant IMP as ImportCoordinator
    participant PDF as PdfWorker
    participant TXT as TextStore
    participant DB as StoreWriter
    participant IDX as IndexWriter

    UI->>IMP: ImportPaths([carpeta])
    IMP->>IMP: walk + filtros + canonicalizar
    loop por archivo
        IMP->>IMP: hash BLAKE3 (streaming)
        IMP->>DB: upsert documento (pending)
        IMP->>PDF: Probe(path)
        PDF-->>IMP: metadatos + páginas
        IMP->>DB: update metadata (extracting)
        IMP->>PDF: Extract(doc_id, path)
        PDF-->>IMP: PageText (stream)
        IMP->>TXT: put_page (LZ4)
        IMP->>IDX: index_document(páginas) [si no es duplicado]
        IMP->>DB: update (ready)
        IMP-->>UI: ImportProgress
    end
    IDX->>IDX: commit por lote
    IMP-->>UI: ImportFinished
```

La extracción de un documento es **preemptible entre páginas**: el worker atiende primero las peticiones de render del lector y retoma la extracción después. El estado `pages_done` se persiste para reanudar.

### 6.2 Búsqueda

```mermaid
sequenceDiagram
    participant UI
    participant SW as SearchWorker
    participant IX as Tantivy
    participant DB as StoreReader

    UI->>UI: debounce 120 ms
    UI->>SW: Search { request_id, query }
    SW->>IX: parse + search top 200
    IX-->>SW: doc_ids + score + snippet
    SW->>DB: hidratar metadatos (ids)
    DB-->>SW: filas
    SW-->>UI: SearchPage { request_id }
    UI->>UI: descartar si request_id < último
```

La UI descarta respuestas obsoletas por `request_id`. La consulta nunca se ejecuta en el hilo de UI.

### 6.3 Apertura y render

```mermaid
sequenceDiagram
    participant UI
    participant PDF as PdfWorker

    UI->>PDF: Open { path, generation }
    PDF-->>UI: Opened { pages, generation }
    UI->>PDF: RenderPage { page 0, scale 1.0, fast, generation }
    PDF-->>UI: Raster { page 0, generation }
    UI->>UI: subir textura y pintar
    UI->>PDF: RenderPage { page 0, scale 1.5, sharp, generation }
    PDF-->>UI: Raster { page 0, generation }
```

Al cambiar de documento, zoom o tema se incrementa `generation`; el worker descarta toda respuesta con generación anterior.

## 7. Frontera FFI y `unsafe`

- `pdfium-render` con feature `sync` (serializa el acceso a la biblioteca).
- La instancia `Pdfium` se crea **una vez** en el hilo del worker y nunca se comparte.
- Todo `unsafe` vive en `woffices-pdf`; cada bloque lleva un comentario `// SAFETY:` que justifica invariantes.
- Los buffers raster se copian a `RasterImage { width, height, stride, format, pixels: Vec<u8> }`, propiedad de Rust. La UI decide el formato de textura.
- Los documentos se cierran explícitamente; un `Drop` defensivo libera si algo falla.
- No se ejecuta JavaScript de PDF: se usan APIs de render y texto, no de formularios ni scripts.
- Límites duros: 2 GB por archivo, 10 000 páginas, raster máximo 8192 px por lado.

## 8. Modelo de errores

| Capa | Tipo | Ejemplo | Consumidor |
| :--- | :--- | :--- | :--- |
| Dominio | `CoreError` (`thiserror`) | `DocumentNotFound`, `InvalidQuery` | UI y servicios |
| Adaptador | `PdfError`, `StoreError`, `SearchError` | `CorruptPdf`, `Sqlite`, `IndexLocked` | Import/app |
| Aplicación | `anyhow::Error` con contexto | `import folder failed` | Log + mensaje al usuario |

Reglas:

- Sin `unwrap`/`expect` en rutas de producción (Clippy `unwrap_used` como `warn`, revisión manual).
- Los errores de dominio son enums `#[non_exhaustive]` con variantes accionables.
- La UI recibe `UserError { title, detail, action: Option<Action> }`; el detalle técnico va al log.
- Un error de un documento no aborta el lote: se registra, se marca `failed` y se continúa.
- Los errores incluyen un `error_id` corto para correlacionar log y pantalla.

## 9. Observabilidad

- `tracing` con spans: `import.document`, `pdf.extract`, `pdf.render`, `search.query`, `store.tx`.
- Niveles: `info` para ciclo de vida, `debug` para lotes, `trace` para FFI (solo builds de diagnóstico).
- Métricas locales en memoria (ring buffer): latencias p50/p95, docs indexados, bytes de caché.
- `--diagnose` genera un ZIP con versión, configuración redactada, últimos logs y volcado de métricas. Sin contenido de documentos ni rutas completas.
- Cero envío de red salvo consentimiento explícito.

## 10. Migración desde VisorPDF

El repositorio actual contiene un visor funcional de un solo crate. La migración preserva comportamiento y pruebas:

| Origen actual | Destino |
| :--- | :--- |
| `src/engine.rs` | `crates/woffices-pdf/src/worker.rs` + `raster.rs` |
| `src/color_filter.rs` | `crates/woffices-pdf/src/filters.rs` (puro, sin egui) |
| `src/theme.rs` | `crates/woffices-ui/src/theme.rs` |
| `src/ui/canvas.rs` | `crates/woffices-ui/src/reader/canvas.rs` |
| `src/ui/toolbar.rs` | `crates/woffices-ui/src/reader/toolbar.rs` |
| `src/ui/sidebar.rs` | `crates/woffices-ui/src/reader/outline.rs` |
| `src/ui/empty_state.rs` | `crates/woffices-ui/src/reader/empty.rs` |
| `src/app.rs` | `crates/woffices-ui/src/reader/mod.rs` + `apps/woffices` |
| `src/main.rs` | `apps/woffices/src/main.rs` |

Pasos:

1. Crear el workspace y mover código **sin cambios de comportamiento**; los tests deben seguir pasando.
2. Extraer `RasterImage` para eliminar el acoplamiento del motor con `egui::ColorImage`.
3. Introducir `woffices-core` (tipos y puertos) y adaptar el motor como implementación de `PdfService`.
4. Construir la UI de biblioteca y el servicio de aplicación.
5. Mantener el modo "abrir archivo directo" para no perder la utilidad del visor durante la transición.

Criterio de migración completada: el binario `woffices` abre un PDF por CLI con la misma calidad y rendimiento que `VisorPDF`, y las pruebas de render/filtros se ejecutan en el nuevo workspace.

## 11. Decisiones abiertas

| Tema | Estado | Disparador para decidir |
| :--- | :--- | :--- |
| Aislamiento de PDFium en proceso hijo | Implementado ([ADR-0021](adr/0021-aislamiento-pdfium-proceso-hijo.md)) | Supervisores interactivo y en segundo plano con `--pdf-worker` |
| Pool de lectura SQLite | 2 conexiones | Contención medida en `store.query` > 2 ms p95 |
| Almacenar texto también en SQLite | No (ADR-0010) | Reconstrucción de índice demasiado lenta o necesidad de exportar texto |
| Crates de i18n | `fluent-bundle` | Si el coste de integración supera el beneficio, `rust-i18n` |
| Empaquetado MSI | `cargo-wix` | Si falla en CI, WiX directo o MSIX |
