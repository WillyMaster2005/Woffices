# Registro de decisiones de arquitectura (ADR)

Una ADR por decisión estructural. Formato: contexto, decisión, consecuencias y alternativas. Estado inicial: **propuesta** hasta el gate G0; después, **aceptada**.

| ADR | Decisión | Estado |
| :--- | :--- | :--- |
| [0001](#adr-0001--ui-nativa-con-eguieframe) | UI nativa con `egui`/`eframe` | Aceptada |
| [0002](#adr-0002--pdfium-como-motor-pdf) | PDFium como motor PDF | Aceptada |
| [0003](#adr-0003--tantivy-para-búsqueda-full-text) | Tantivy para búsqueda full-text | Aceptada |
| [0004](#adr-0004--sqlite-para-el-catálogo) | SQLite para el catálogo | Reemplazada por [0011](0011-catalogo-redb-m1.md) (temporal) |
| [0005](#adr-0005--referencia-en-sitio) | Referencia en sitio | Aceptada |
| [0006](#adr-0006--hilos-dedicados-sin-runtime-async) | Hilos dedicados, sin runtime async | Aceptada |
| [0007](#adr-0007--worker-pdfium-único-en-proceso) | Worker PDFium único en proceso | Reemplazada por [0021](0021-aislamiento-pdfium-proceso-hijo.md) |
| [0008](#adr-0008--local-first-sin-red-por-defecto) | Local-first, sin red por defecto | Aceptada |
| [0009](#adr-0009--workspace-hexagonal-de-crates) | Workspace hexagonal de crates | Aceptada |
| [0010](#adr-0010--texto-en-sqlite-índice-en-tantivy) | Texto en SQLite, índice en Tantivy | Reemplazada por [0014](0014-busqueda-tantivy-texts-redb-m2.md) |
| [0011](0011-catalogo-redb-m1.md) | Catálogo M1 con redb (desviación temporal de SQLite) | Aceptada (temporal) |
| [0012](0012-convenciones-tipo-laravel-en-rust.md) | Convenciones tipo Laravel dentro del workspace Rust | Aceptada |
| [0013](0013-fondo-mica-opcional.md) | Fondo Mica en Windows 11 | Rechazada |
| [0014](0014-busqueda-tantivy-texts-redb-m2.md) | Búsqueda full-text con Tantivy y `texts.redb` en Rust puro | Aceptada |
| [0015](0015-estadisticas-locales-lectura.md) | Estadísticas locales de lectura (`reading_stats`, esquema v4) | Aceptada |
| [0016](0016-edicion-overlay-pdf.md) | Edición de PDF por capas (overlay), bloques, anotaciones, páginas y redacción acotada | Aceptada (Fases 0–5 WIP) |
| [0017](0017-seleccion-objetos-y-extraccion-imagenes.md) | Selección visual de objetos/imágenes y extracción de imágenes | Propuesta |
| [0018](0018-asociacion-pdf-opt-in.md) | Asociación opt-in de `.pdf` en Windows sin robar el predeterminado | Aceptada |
| [0019](0019-notificaciones-nativas-windows.md) | Notificaciones nativas de Windows (`AUMID` `Woffices.Docs` y `woffices-docs://`) | Aceptada |
| [0020](0020-impresion-nativa-gdi-pdfium.md) | Impresión nativa Windows GDI mediante `FPDF_RenderPage` en `woffices-pdf` | Aceptada |
| [0021](0021-aislamiento-pdfium-proceso-hijo.md) | Aislamiento de PDFium en proceso hijo (`--pdf-worker`) | Aceptada |
| [0022](0022-ocr-local-opcional.md) | OCR local opcional (`woffices-ocr`: `Windows.Media.Ocr` + Tesseract externo) | Aceptada |
| [0023](0023-vista-dividida-lector.md) | Vista dividida del lector (mismo PDF o segundo `--pdf-worker` perezoso) | Aceptada |
| [0024](0024-modo-libro-lector.md) | Modo libro (*Hojear*) con pliegos centrados, portada suelta y lomo editorial | Aceptada |
| [0025](0025-pestanas-fijadas-sesiones-estudio.md) | Pestañas fijadas compactas y sesiones de estudio locales (`study-sessions.json`) | Aceptada |

---

## ADR-0001 — UI nativa con `egui`/`eframe`

**Estado:** Aceptada · **Fecha:** 2026-12-06

**Contexto:** el visor actual ya usa `egui`/`eframe` y funciona con buen rendimiento y bajo consumo. El producto necesita una UI densa, rápido desarrollo, tema oscuro calibrado y ninguna dependencia de un navegador embebido.

**Decisión:** construir la interfaz con `egui` 0.29 + `eframe` sobre `winit`, con un design system propio y AccessKit para accesibilidad.

**Consecuencias**

- Positivas: reutilización directa del lector y del sistema visual; binario pequeño; sin WebView ni actualizaciones de motor web; render inmediato y control total del frame.
- Negativas: menos widgets nativos; snapshots de UI requieren `egui_kittest`; integración con el shell de Windows es manual (menús, drag & drop, asociaciones); el ecosistema es más pequeño que el web.
- Riesgos: cambios de API entre versiones menores de egui; se fija la versión y se actualiza por PR aislado.

**Alternativas:** Tauri + web (más peso, WebView y superficie de ataque), Slint (licencia comercial en algunos casos), Iced (ecosistema más joven), WinUI 3 (C#/C++, pierde Rust y la reutilización).

---

## ADR-0002 — PDFium como motor PDF

**Estado:** Aceptada · **Fecha:** 2026-12-06

**Contexto:** se necesita render fiel, extracción de texto y metadatos de PDFs arbitrarios, con buen rendimiento y licencia compatible. El repositorio ya integra PDFium vía `pdfium-render`.

**Decisión:** usar PDFium (`pdfium-render` 0.8 con feature `sync`) como único motor PDF para render y extracción. Binario x64 fijado por versión y checksum; `unsafe` confinado a `woffices-pdf`; sin ejecución de JavaScript de PDF.

**Consecuencias**

- Positivas: calidad de render probada, extracción de texto madura, licencia BSD-3, rendimiento bueno, camino conocido.
- Negativas: código C++ fuera de Rust; binario por plataforma; superficie de ataque ante PDFs maliciosos; dependencia de actualizaciones de Chromium/PDFium.
- Mitigaciones: fuzzing, límites, contención de pánicos, versión fijada, proceso aislado como plan B ([ADR-0007](#adr-0007--worker-pdfium-único-en-proceso)).
- Distribución: `pdfium.dll` junto al ejecutable o extracción con checksum ([07 — Distribución](../07-distribucion.md)).

**Alternativas:** `pdf-rs`/`pom` (Rust puro, cobertura incompleta), MuPDF (AGPL), Poppler (GPL), renderizado externo por proceso (más latencia y dependencia del sistema).

---

## ADR-0003 — Tantivy para búsqueda full-text

**Estado:** Aceptada · **Fecha:** 2026-12-06

**Contexto:** la propuesta de valor exige búsqueda por contenido en 50 000–100 000 documentos, incremental, local, con ranking, filtros y apertura en la página de la coincidencia.

**Decisión:** usar Tantivy como índice full-text, con **una entrada por página**, campos `doc_id`, `page`, `title`, `body`, `tags`, `added_at`, BM25 y filtros. El cuerpo no se almacena en el índice; los snippets se construyen desde `texts.db` ([ADR-0010](#adr-0010--texto-en-sqlite-índice-en-tantivy)).

**Consecuencias**

- Positivas: motor Rust maduro, rápido, con ranking BM25, facets y stemming (incluido español); índice en disco con commits; sin servidor.
- Negativas: esquema rígido y migraciones por reconstrucción; más documentos que PDFs (uno por página); agrupación y snippets son responsabilidad nuestra; el índice debe mantenerse sincronizado con el catálogo.
- Mitigaciones: `begin_rebuild` con swap atómico, reconstrucción desde `texts.db`, reconciliación y estado `degraded`.

**Alternativas:** SQLite FTS5 (más simple, ranking y facets más pobres; plan B si Tantivy no cumple), Meilisearch (servidor externo, descartado), Lucene (JVM, descartado).

---

## ADR-0004 — SQLite para el catálogo

**Estado:** Reemplazada por [ADR-0011](0011-catalogo-redb-m1.md) (desviación temporal) · **Fecha:** 2026-12-06

**Contexto:** se necesitan metadatos consultables, transacciones, integridad referencial, migraciones y funcionamiento sin servidor. El volumen es de hasta 100 000 documentos.

**Decisión:** usar SQLite con `rusqlite` (feature `bundled`) en dos bases: `catalog.db` (metadatos) y `texts.db` (texto por página). WAL, `synchronous=NORMAL`, un hilo escritor y un pool de dos lectores.

**Consecuencias**

- Positivas: embebido, sin instalación, dominio público, transacciones ACID, WAL para lecturas concurrentes, fácil copia y diagnóstico, ecosistema maduro.
- Negativas: un solo escritor; SQL manual y migraciones propias; `rusqlite` no es `Sync` (se encapsula); el tamaño de `texts.db` puede crecer.
- Mitigaciones: escritor único en su hilo, transacciones por lote, `quick_check` al arrancar, exportación y reconstrucción.

**Alternativas:** `sled`/`redb` (KV sin SQL ni integridad referencial), archivos JSON (sin transacciones ni consultas), DuckDB (analítica, no OLTP ligero).

---

## ADR-0005 — Referencia en sitio

**Estado:** Aceptada · **Fecha:** 2026-12-06

**Contexto:** los usuarios ya tienen sus PDFs organizados y esperan que la app no los duplique ni los mueva. Una biblioteca gestionada simplifica la integridad pero duplica almacenamiento y rompe la expectativa.

**Decisión:** la app **referencia** los archivos en su ubicación original. Guarda ruta canónica, ruta legible y hash BLAKE3. No copia, no mueve y no borra archivos salvo una acción explícita "Borrar archivo" con confirmación.

**Consecuencias**

- Positivas: cero duplicación, el usuario mantiene el control, la app es fácil de desinstalar, la privacidad es clara.
- Negativas: los archivos pueden moverse, renombrarse o borrarse; se necesita watcher y reconciliación; el progreso y las etiquetas deben sobrevivir por hash; unidades desconectadas generan estados `missing`.
- Mitigaciones: reconciliación por hash, promoción de duplicados, estados visibles y acciones de reintento.
- Extensión futura: "biblioteca gestionada" opcional, sin cambiar el modelo (campo de política por raíz).

**Alternativas:** copiar todo a una carpeta propia (iTunes-style), híbrido con enlaces simbólicos (frágil en Windows), base de datos con blobs (descartado).

---

## ADR-0006 — Hilos dedicados, sin runtime async

**Estado:** Aceptada · **Fecha:** 2026-12-06

**Contexto:** la app es de escritorio, sin red en el MVP, con trabajos bloqueantes (FFI de PDFium, SQLite, Tantivy) y una UI de frame inmediato que no puede esperar.

**Decisión:** concurrencia explícita con hilos del sistema y canales `crossbeam-channel`. Sin Tokio ni runtime async. Los servicios se comunican por `Command`/`Event` y por canales de petición/respuesta.

**Consecuencias**

- Positivas: modelo mental simple, apagado determinista, sin `Send`/`Sync` de futures, perfilado directo, menos dependencias.
- Negativas: gestión manual de hilos y backpressure; si aparece red (actualizaciones, sync) habrá que aislar async en un crate o usar un cliente bloqueante (`ureq`).
- Reglas: ningún hilo hace trabajo pesado en el hilo de UI; los canales tienen política de descarte explícita para progreso.

**Alternativas:** Tokio (sobrecarga y complejidad innecesaria para el MVP), `async-std`/`smol` (mismo problema), actores con `ractor` (dependencia adicional).

---

## ADR-0007 — Worker PDFium único en proceso

**Estado:** Reemplazada por [ADR-0021](0021-aislamiento-pdfium-proceso-hijo.md) · **Fecha:** 2026-12-06

**Contexto:** PDFium no es thread-safe y `pdfium-render` con `sync` serializa el acceso global. Render y extracción compiten por el mismo recurso, pero la UI debe mantenerse fluida.

**Decisión:** un solo hilo propietario de la instancia PDFium y del documento abierto, con cola de prioridad (render > miniatura > extracción) y envejecimiento para evitar inanición. La extracción es preemptible **entre páginas** y persiste `pages_done`.

**Consecuencias**

- Positivas: seguridad de hilos garantizada, sin carreras de FFI, comportamiento predecible, una sola DLL cargada.
- Negativas: la ingesta compite con la lectura; el rendimiento de extracción en lote está limitado por un hilo; un pánico de PDFium afecta al worker (se recrea).
- Disparador para cambiar: render p95 > 50 ms durante ingesta, o un crash reproducible de PDFium. Plan B: `woffices-pdf-worker.exe` con pool de procesos y límite de memoria.
- El puerto `PdfService` permite el cambio sin tocar dominio ni UI.

**Alternativas:** una instancia PDFium por hilo (no soportado de forma segura), proceso por documento (latencia de arranque), desactivar render durante la ingesta (mala UX).

---

## ADR-0008 — Local-first, sin red por defecto

**Estado:** Aceptada · **Fecha:** 2026-12-06

**Contexto:** el público objetivo trabaja con documentación sensible y espera que sus archivos no salgan del equipo. La confianza es parte de la propuesta de valor.

**Decisión:** ninguna función esencial usa red y **no hay telemetría**. La comprobación de actualizaciones es opt-in. El diagnóstico es local y se comparte manualmente. La telemetría no se implementa ni se activa por defecto.

**Consecuencias**

- Positivas: privacidad demostrable, funciona sin conexión, superficie de ataque mínima, sin cuenta ni servidor que mantener.
- Negativas: no hay sincronización ni recuperación en la nube; las actualizaciones dependen de una comprobación manual/opt-in; el soporte depende del usuario para enviar diagnóstico.
- Reglas: cualquier funcionalidad futura que use red debe ser explícita, revocable y documentada; se prohíben SDK de analítica por defecto.

**Alternativas:** cuenta y nube (cambia el modelo de confianza), telemetría de cualquier tipo (rechazada por el público), sin actualizaciones (inseguro).

---

## ADR-0009 — Workspace hexagonal de crates

**Estado:** Aceptada · **Fecha:** 2026-12-06

**Contexto:** el visor actual es un crate único donde UI, motor y estado conviven. El nuevo producto añade catálogo, búsqueda, ingesta y configuración; mezclar todo dificultaría pruebas y portabilidad.

**Decisión:** workspace con `woffices-core` (dominio y puertos), adaptadores (`pdf`, `store`, `search`, `import`, `ui`) y `apps/woffices` como composición. Reglas de dependencia verificadas en CI.

**Consecuencias**

- Positivas: núcleo testeable sin GPU ni DLL; límites claros; `unsafe` confinado; compilación paralela; mocks sencillos; portabilidad.
- Negativas: más crates y boilerplate; curvas de importación; disciplina para no filtrar dependencias.
- Migración: mover el visor sin cambios de comportamiento, extraer `RasterImage`, introducir puertos y luego la biblioteca ([02 — Arquitectura](../02-arquitectura.md#10-migración-desde-visorpdf)).

**Alternativas:** crate único con módulos (más simple al inicio, se degrada), plugins dinámicos (complejidad innecesaria), microservicios (descartado).

---

## ADR-0010 — Texto en SQLite, índice en Tantivy

**Estado:** Reemplazada por [ADR-0014](0014-busqueda-tantivy-texts-redb-m2.md) · **Fecha:** 2026-12-06

**Contexto:** se necesitan snippets, apertura en la página de la coincidencia y reconstrucción del índice sin volver a abrir miles de PDFs. Almacenar el cuerpo en Tantivy simplifica los snippets pero duplica texto y hace que una reconstrucción dependa de PDFium.

**Decisión:** guardar el texto normalizado por página, comprimido con zstd, en `texts.db`; indexar en Tantivy una entrada por página **sin almacenar** el cuerpo. Los snippets se construyen en `core` a partir de `texts.db`, y la reconstrucción del índice lee de `texts.db`.

**Consecuencias**

- Positivas: reconstrucción rápida sin PDFium; snippets y exportación de texto sin índice; índice más pequeño; una sola fuente de verdad del texto; recuperación ante corrupción del índice.
- Negativas: dos almacenes que mantener consistentes; espacio adicional (~2–4 % del corpus); snippet propio que probar; si `store_text = false`, se pierde la ventaja.
- Consistencia: al re-extraer se limpian las páginas del documento antes de escribir; al borrar un documento se eliminan sus páginas; la reconciliación detecta huérfanos.
- Alternativa si el espacio es problema: `store_text = false` y re-extracción en la reconstrucción.

**Alternativas:** cuerpo almacenado en Tantivy (snippets con `SnippetGenerator`, índice mayor, rebuild lento), texto solo en Tantivy (sin snippets sin índice), texto en archivos `.txt` (más inodos y gestión), no guardar texto (peor recuperación).

---

## Plantilla para nuevas ADR

```markdown
## ADR-00NN — Título

**Estado:** Propuesta | Aceptada | Reemplazada por ADR-XXXX · **Fecha:** AAAA-MM-DD

**Contexto:** qué problema y qué restricciones.

**Decisión:** qué se decide, en una frase verificable.

**Consecuencias:** positivas, negativas y mitigaciones.

**Alternativas:** qué se descartó y por qué.
```
