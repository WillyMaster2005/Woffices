# 08 — Riesgos

## 1. Metodología

- **Probabilidad:** A (alta), M (media), B (baja).
- **Impacto:** A (alto: pérdida de datos, crash sistémico o bloqueo de release), M (medio: funcionalidad degradada), B (bajo: cosmético).
- **Prioridad:** `P×I` → **Crítica** (A/A), **Alta** (A/M o M/A), **Media** (resto con alguna A/M), **Baja** (B/B).
- Revisión semanal durante el diseño y al cierre de cada hito.
- Un riesgo con disparador cumplido genera una decisión (ADR) o un cambio de plan, no solo una nota.

## 2. Registro de riesgos

| ID | Riesgo | P | I | Mitigación | Disparador | Dueño |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| R-01 | PDFium (C++) se cuelga o corrompe memoria con un PDF hostil | M | A | **Mitigado parcialmente (ADR-0021):** PDFium aislado en proceso hijo `--pdf-worker` con Job Object, límite de memoria, reinicio ante fallo y versión fijada con SHA-256 | Crash reproducible o p95 de render inestable | Ingeniería |
| R-02 | El worker PDFium único serializa render y extracción | A | M | **Mitigado (ADR-0021):** pool separado para tareas en segundo plano, impresión dedicada y prioridades con coalescencia | Render p95 > 50 ms durante ingesta | Ingeniería |
| R-03 | Índice Tantivy y catálogo `redb` se desincronizan | M | A | Estado `ready` solo tras commit, reconciliación, reconstrucción desde `texts.redb` (ADR-0011/0014) | Documentos `ready` que no aparecen en búsqueda | Ingeniería |
| R-04 | UI con jank o consumo alto con 50k–100k documentos | M | A | Virtualización, modo lista, benchmarks de frame, caché persistente de portadas en disco y tope LRU de 400 texturas en GPU | < 55 fps en scroll o RSS > 500 MB | Ingeniería |
| R-05 | PDFs escaneados sin texto quedan invisibles para la búsqueda | M | M | **Mitigado (ADR-0022):** detección de «Sin texto», filtro y **OCR local opcional** (`woffices-ocr`: `Windows.Media.Ocr` + Tesseract aislado) con copia buscable `3 Tr` | > 10 % de documentos sin texto sin procesar en pruebas con usuarios | Producto |
| R-06 | Deriva de alcance hacia suite ofimática o nube | A | A | No-objetivos explícitos, gate reviews por hito, backlog congelado | Nueva funcionalidad fuera de "encontrar, organizar, leer" | Producto |
| R-07 | Soporte multiplataforma se intenta tarde y rompe la arquitectura | M | M | `cfg` y adaptadores desde M1, CI matrix desde el inicio, PDFium por plataforma | Código de Windows filtrado en `core`/UI | Ingeniería |
| R-08 | Incumplimiento de licencias (PDFium, `lz4_flex`, fuentes) | B | A | `cargo-deny`, `THIRD_PARTY_LICENSES.md`, revisión legal antes de 1.0 | Dependencia nueva con licencia dudosa | Ingeniería |
| R-09 | Watcher/reconciliación saturan I/O en unidades de red o OneDrive | M | M | Excluir rutas de red por defecto, debounce, reconciliación manual, límites de walk | CPU/disco al 100 % al arrancar | Ingeniería |
| R-10 | Fuga de rutas o títulos en logs/diagnóstico | M | B | Redacción, `--diagnose` sin contenido, revisión de plantillas de log | Ruta de usuario visible en un log | Ingeniería |
| R-11 | Dependencia de una sola persona (bus factor) | M | A | ADRs, docs de diseño, pruebas, CI reproducible, revisiones cruzadas | Una persona bloqueada > 1 semana | Gestión |
| R-12 | Reconstrucción de índice demasiado lenta | M | M | `texts.redb` evita re-extraer; índice temporal + swap; benchmark de 50k/100k (`index_rebuild_texts` 10k sintéticos en `229 ms`) | Rebuild > 10 min | Ingeniería |
| R-13 | `texts.redb` crece más de lo presupuestado | M | M | **LZ4** (ADR-0014), límite por página, métrica de tamaño, opción `store_text = false` | > 15 % del corpus | Ingeniería |
| R-14 | Actualización de PDFium rompe render o extracción | M | M | Versión fijada, checksum, suite de fixtures, actualización en PR separado | Cambio de checksums o tests rojos | Ingeniería |
| R-15 | Actualización sin firma o manipulada | B | A | Manifiesto minisign, SHA256, HTTPS, verificación antes de descargar | Firma inválida o hash distinto | Ingeniería |
| R-16 | Regresiones de accesibilidad | M | M | Pruebas de contraste, teclado y AccessKit; revisión en DoD | Auditoría con lector de pantalla falla | Producto |
| R-17 | i18n añadida al final y cadenas embebidas | B | B | Recursos Fluent desde M1, lint de cadenas | Texto hardcodeado en revisión | Ingeniería |
| R-18 | Rendimiento pobre en HDD o equipos de 4 GB | M | M | Presupuestos, caché acotada, modo lista, pruebas en VM lenta | Arranque > 3 s o OOM | Ingeniería |
| R-19 | El usuario percibe que la app "secuestra" sus PDFs | B | M | Referencia en sitio, avisos claros, quitar del catálogo ≠ borrar | Queja en onboarding o soporte | Producto |
| R-20 | Una dependencia rompe MSRV o la build de Windows | M | B | `rust-toolchain.toml`, job de MSRV, lockfile, `cargo-deny` | CI de MSRV rojo | Ingeniería |
| R-21 | El modelo gratuito no sostiene el mantenimiento a largo plazo | M | M | Sin servidores ni coste por usuario; licencia abierta que permite fork; releases sin SLA; mantenimiento por hitos | Falta de tiempo para revisiones o parches de seguridad | Gestión |

## 3. Riesgos críticos y plan de contingencia

### R-01 / R-02 — PDFium

**Contingencia A (preferida):** mover extracción a `woffices-pdf-worker.exe` con un pool de 2–4 procesos, límite de memoria y reinicio por trabajo. El contrato `PdfService` ya lo permite; el cambio afecta a `woffices-pdf` y al wiring.

**Contingencia B:** fijar una versión anterior estable de PDFium y desactivar la extracción en lote hasta corregir.

**Contingencia C:** degradar la extracción a un modo "solo bajo demanda" (indexar al abrir) para mantener la app usable.

### R-06 — Deriva de alcance

Cualquier funcionalidad nueva entra por el embudo:

1. ¿Está en la visión ([00](00-vision.md))? Si no, se rechaza o se pospone a post-1.0.
2. ¿Tiene requisito con criterio de aceptación? Si no, no se estima.
3. ¿Cabe en el hito sin romper presupuestos? Si no, se intercambia por otra, no se añade.

### R-03 / R-12 — Índice

**Contingencia:** si Tantivy no cumple los presupuestos, se evalúa SQLite FTS5 como índice alternativo. El puerto `SearchPort` aísla el cambio; la UI no se toca. La decisión se toma con datos del spike de M0, no por preferencia.

### R-04 — UI

**Contingencia:** modo lista por defecto en bibliotecas > 20 000, paginación de resultados y reducción de miniaturas decodificadas. Si aun así no cumple, se limita la vista a 5 000 tarjetas con búsqueda/filtros como entrada principal.

## 4. Deuda técnica aceptada

| Deuda | Motivo | Revisión |
| :--- | :--- | :--- |
| PDFium en proceso (ADR-0007) | **Cerrada en `0.14.0`:** sustituida por proceso hijo `--pdf-worker` (ADR-0021) | Cerrada |
| Sin OCR | **Cerrada en `0.15.0`:** OCR local opcional en `woffices-ocr` (ADR-0022) | Cerrada |
| Edición y anotaciones en WIP (ADR-0016) | Resaltado, subrayado, tachado, notas, firmas y utilidades existen; redacción compleja/Type3 sigue con aviso WIP | Antes de quitar etiqueta WIP |
| Instancia única | Evita conflictos de escritura; suficiente para el usuario objetivo | Si se pide multiventana |
| Sin cifrado en reposo | Los PDFs ya están en disco; el riesgo es del SO | Si se añade sincronización |
| Texto duplicado (`texts.redb` + términos Tantivy) | Reconstrucción y snippets sin depender del índice | Si R-13 se dispara |
| Windows-only en MVP | Foco y tiempo; arquitectura portable | Hito posterior a 1.0 |
| Firma Authenticode y actualizador firmado (R-15) | Pendiente de certificado / SignPath y manifiesto firmado | Antes de 1.0 (M5/M6) |

## 5. Preguntas abiertas

**Cerradas:**

| ID | Pregunta | Decisión | Fecha |
| :--- | :--- | :--- | :--- |
| Q-02 | ¿OCR en 1.0 o después? | **Implementado en `0.15.0` como opt-in local** (`Windows.Media.Ocr` + Tesseract externo, ADR-0022). | 2026-12-30 |
| Q-03 | ¿Anotaciones en 1.0? | **Implementadas en WIP** (resaltado, subrayado, tachado, notas adhesivas, firmas y exportación MD/JSON, ADR-0016). | 2026-12-29 |
| Q-05 | ¿Modelo de negocio? | **Gratuito**: sin cuenta, sin nube, sin telemetría ni versión de pago. Se sostiene con coste operativo casi nulo (sin servidores) y licencia abierta. | 2026-12-06 |
| Q-07 | ¿Multiventana o pestañas? | **Pestañas múltiples** en una ventana (instancia única). | 2026-12-28 |
| Q-10 | ¿Modo portable como opción de primera clase? | **Sí:** ZIP portable (junto con instalador MSI por usuario) y *override* de rutas vía `WOFFICES_DATA_DIR` / `WOFFICES_CONFIG` (`portable.flag`/`--portable` no implementados). | 2026-12-29 |

**Abiertas:**

| ID | Pregunta | Impacto | Necesita respuesta antes de |
| :--- | :--- | :--- | :--- |
| Q-01 | ¿Biblioteca gestionada (copiar archivos) como opción? | Modelo de datos y UX | Post-1.0 |
| Q-04 | ¿Sincronización opcional (carpeta de usuario)? | Privacidad, conflictos | Post-1.0 |
| Q-06 | ¿Nombre y marca registrados? | Publicación | Antes de 1.0 |
| Q-08 | ¿Otros formatos (DOCX, EPUB) en la biblioteca? | Extracción e índice | Post-1.0 |
| Q-09 | Política con archivos en la nube no disponibles localmente | Ingesta y errores | M5 |

## 6. Supuestos que, si fallan, cambian el plan

| Supuesto | Si falla |
| :--- | :--- |
| Tantivy cumple 80 ms p95 con 50k docs | Se replantea el índice (FTS5) o el tamaño de página |
| PDFium extrae texto razonable en la mayoría de PDFs | Se adelanta OCR o se comunica la limitación |
| egui virtualiza 50k tarjetas a 60 fps | Modo lista/paginación por defecto |
| `redb` soporta la concurrencia MVCC prevista | Se mantiene un escritor corto por lote o se revisa contención |
| El usuario acepta referencia en sitio | Se diseña importación gestionada como opción |
| 1–2 personas mantienen el ritmo | Se recorta alcance por hitos, no calidad |

## 7. Seguimiento

- Tabla viva en este documento; cada riesgo tiene un issue etiquetado `risk/<id>`.
- En cada gate review se actualizan P/I, mitigación y disparador.
- Un riesgo cerrado se conserva con estado `mitigado` y la evidencia (benchmark, prueba, release).
