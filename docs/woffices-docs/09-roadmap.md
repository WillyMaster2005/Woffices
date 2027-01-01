# 09 — Roadmap

## 1. Enfoque

- Plan por **hitos verificables**, no por fechas rígidas. Cada hito termina con una demo y criterios de salida medibles.
- Estimación en **semanas ideales** para 1–2 personas (1,5 FTE efectivos, con 20 % reservado a defectos y soporte).
- Sprints de 2 semanas; el alcance se recorta por hito, nunca la calidad ni los presupuestos.
- Dependencias externas mínimas: PDFium fijado y un runner de Windows para empaquetar.

**Duración estimada total: 18–22 semanas (4,5–5,5 meses).** Con una sola persona a tiempo completo: 6–7 meses.

## 2. Resumen de hitos

| Hito | Nombre | Semanas | Depende de | Resultado |
| :--- | :--- | :--- | :--- | :--- |
| **M0** | Diseño y spikes | 2–3 | — | Decisiones validadas y backlog de M1 |
| **M1** | Fundación y catálogo | 3 | M0 | Importar y listar PDFs |
| **M2** | Extracción y búsqueda | 3 | M1 | Buscar por contenido |
| **M3** | Lector integrado | 2–3 | M2 | Leer sin salir de la app |
| **M4** | Organización y reconciliación | 2–3 | M1, M3 | Etiquetas, favoritos, archivos movidos |
| **M5** | Beta y distribución | 3 | M3, M4 | Beta instalable y firmada |
| **M6** | 1.0 | 2–3 | M5 | Release estable |

### Estado actual (`0.18.0` al 2027-01-01)

| Hito | Estado | Notas verificadas |
| :--- | :--- | :--- |
| **M0** | Base completada | Paquete documental y ADR-0001..0025 registrados (con `redb` + `LZ4` vía ADR-0011/0014 en lugar de SQLite + `zstd`, OCR local opcional vía ADR-0022, vista dividida vía ADR-0023, modo libro vía ADR-0024 y pestañas fijadas/sesiones de estudio vía ADR-0025). |
| **M1** | Completado | Workspace hexagonal (10 crates), `unsafe_code = "deny"` (excepción solo en `woffices-pdf`), catálogo `redb`, `woffices-import` con `BLAKE3`, grid virtualizado, caché persistente de portadas en disco (JPEG `q=85`, LRU 512 MiB), texturas GPU compartidas por `content_hash` y paspartú adaptativo para portadas apaisadas. |
| **M2** | Completado | Extracción de texto, `texts.redb` comprimido con `LZ4`, índice `Tantivy` por página, snippets resaltados y **OCR local opcional** (`woffices-ocr`, `Windows.Media.Ocr` / Tesseract aislado, `OcrWord` en lector/editor/`Ctrl+F` y copia PDF buscable `3 Tr` vía ADR-0022). |
| **M3** | Completado | Proceso hijo PDFium, barra de título sin marco con pestañas estilo navegador (fijadas y sesiones de estudio vía ADR-0025, reordenar por arrastre, `Ctrl+Shift+T`, selector contador `n ⌄`), paneles planos Opción B unificados, scroll unificado `ScrollSpring`, **modo libro** (hojear pliegos con portada independiente, ADR-0024), **vista rápida (*Quick Look*)**, **enlaces profundos `woffices-docs://`**, **vista dividida / comparación** (ADR-0023), **rotación temporal de vista (`Ctrl+Shift+R`)** nativa en PDFium, **render por *tiles* en zoom alto (`200%–400%`)**, `SHARP_SCALE = 1.0` + *pixel snapping* 1:1 y ancla exacta de zoom (vertical y horizontal), **modo presentación (`F5`)** sin HUD (página completa / ancho con `F`), historial de saltos (`Alt+←/→`), marcadores personales (`Ctrl+B`), doble página, 4 temas de hoja, tipografía **Moderna** por defecto + tema `Noche cálida`, miniaturas con arrastrar y soltar y proporción real, índice, panel de notas (con `/Underline`, `/StrikeOut`, citas y exportación MD/JSON), búsqueda interna e impresión nativa GDI (ADR-0020, validada con `Microsoft Print to PDF`). |
| **M4** | Completado | Etiquetas con `+` (`custom-tags.txt`) y acciones masivas, **Listas de lectura** ordenadas (`collections` en `redb` v5, progreso, **Continuar lista**, **Abrir en pestañas**, **Unir en PDF** y respaldo JSON), resolución guiada de duplicados `BLAKE3`, favoritos, estado leído, watcher `notify` (ignora red), reconciliación por hash y borrado seguro de faltantes del catálogo. |
| **M5** | En progreso | **Listo:** benchmark 50k (p95 `16.14 ms`), `AccessKit` + foco visible, i18n `es/en`, onboarding, MSI por usuario, ZIP portable, asociación `.pdf` opt-in, notificaciones nativas (`AUMID`), `--diagnose` sin fugas y crash reports redactados. **Pendiente:** firma Authenticode, actualización opt-in con manifiesto firmado y beta cerrada (10–20 usuarios). |
| **M6** | Pendiente | **Listo:** benchmark a 100 000 documentos (`search_query_p95 = 32.49 ms` <= 80 ms, `30 806 docs/s`). **Pendiente:** cierre de beta, firma y checklist final de `1.0`. |
| **Transversal** | WIP | Edición de PDF integrada en `woffices-pdf-edit` (ADR-0016): fuentes OFL embebidas, ribbon de 2 filas, rotación libre, guías magnéticas, inspector `X/Y/W/H/°`/Z, multiselección, firma reutilizable, utilidades offline (PDF desde imágenes, marca de agua, numeración, compresión JPEG), `TransformImage` (`cm` con capas `ImageLayer`), aplanado de anotaciones, endurecimiento `Type3`/`Type0` y redacción acotada; sigue marcada como **WIP** con **Guardar copia…** por defecto. |

> Las casillas `[ ]` de las secciones §3–§9 conservan el listado original de criterios de salida de cada gate (incluidos los que aún requieren validación formal en VM limpia, macOS/Linux o beta cerrada).

## 3. M0 — Diseño y spikes (2–3 semanas)

**Objetivo:** reducir la incertidumbre técnica antes de comprometer el plan.

**Entregables**

- Este paquete de diseño revisado y aprobado.
- ADR-0001 a ADR-0010 aceptados.
- Backlog de M1 estimado y priorizado.
- Informe de cada spike con datos, no opiniones.

**Spikes (criterio de éxito)**

| Spike | Éxito | Si falla |
| :--- | :--- | :--- |
| Búsqueda: 50k PDFs sintéticos, indexar y medir | p95 ≤ 80 ms, índice ≤ 10 % del corpus | Evaluar FTS5 o cambiar granularidad (documento vs. página) |
| PDFium: 200 PDFs reales, extraer texto | ≥ 20 páginas/s, sin crashes | Aislar extracción en proceso hijo o limitar alcance |
| UI: grid virtualizado de 50k tarjetas | ≥ 60 fps en scroll | Modo lista/paginación por defecto |
| Robustez: 50 PDFs corruptos/maliciosos | 0 crashes del proceso | Contención y versión alternativa de PDFium |

**Salida (gate G0)**

- [ ] Documentos aprobados por producto e ingeniería.
- [ ] Spikes con datos y decisión registrada.
- [ ] Riesgos altos con plan de contingencia.
- [ ] Presupuesto y calendario aceptados.

## 4. M1 — Fundación y catálogo (3 semanas)

**Objetivo:** una app que descubre, registra y lista PDFs, con la base técnica correcta.

**Entregables**

- Workspace de crates y reglas de dependencia verificadas en CI.
- Configuración, logging, rutas de datos y modo portable.
- `woffices-store`: esquema `catalog.redb` (histórico: `catalog.db` → `redb` vía ADR-0011), migraciones y CRUD.
- `woffices-import`: walk, exclusiones, hash, deduplicación y cola.
- `woffices-ui`: shell de biblioteca, sidebar, grid virtualizado, estados vacío/carga/error.
- Migración del motor y la UI del visor actual como módulo del lector (sin integración completa).
- E2E: `--import` + `--search` (aún sin texto) y arranque limpio.

**Criterios de salida**

- [ ] Importar 1 000 PDFs en una carpeta con exclusiones; duplicados detectados.
- [ ] El catálogo sobrevive a un cierre forzado; no hay pérdida de metadatos confirmados.
- [ ] La biblioteca muestra 10 000 documentos con scroll fluido (benchmark del spike como referencia).
- [ ] Tests de store e import verdes en Windows/macOS/Linux.
- [x] Sin `unsafe` fuera de `woffices-pdf`.

**Demo:** arrastrar una carpeta, ver el progreso, abrir un PDF con el visor existente.

## 5. M2 — Extracción y búsqueda (3 semanas)

**Objetivo:** encontrar cualquier documento por su contenido.

**Entregables**

- `woffices-pdf`: metadatos, extracción de texto por página y filtros de color migrados.
- `texts.redb` con compresión `LZ4` (ADR-0014) y estadísticas por documento.
- `woffices-search`: esquema Tantivy por página, indexado, consultas, filtros y agrupación.
- Snippets y resaltado en la UI.
- Comando de reconstrucción de índice con progreso y swap atómico.
- Detección de PDFs escaneados ("sin texto").

**Criterios de salida**

- [ ] Buscar una frase del contenido abre el documento en la página correcta.
- [ ] p95 ≤ 100 ms con 10 000 documentos en un portátil de referencia.
- [x] Reconstruir el índice de 10 000 documentos ≤ 5 min sin abrir los PDFs (desde `texts.redb`).
- [x] Consulta inválida muestra ayuda, no un error fatal.
- [ ] Documentos escaneados visibles con badge y explicación.

**Demo:** buscar `"cláusula de confidencialidad"` y abrir el resultado en la página 12.

## 6. M3 — Lector integrado (2–3 semanas)

**Objetivo:** igualar la experiencia de VisorPDF dentro de la biblioteca.

**Entregables**

- `RasterImage` desacoplado de egui; worker con prioridades y cancelación por generación.
- Vista de lector con barra compacta, scroll continuo, zoom, arrastre y temas.
- Progreso de lectura persistente (página, desplazamiento, zoom).
- Miniaturas de página y panel de detalles.
- Búsqueda dentro del documento.
- Transición biblioteca ↔ lector conservando scroll y consulta.

**Criterios de salida**

- [ ] Paridad funcional con VisorPDF (checklist de la tabla de atajos y temas).
- [ ] Primera página visible ≤ 400 ms en un PDF de 50 MB.
- [x] Reabrir un documento restaura la posición exacta.
- [x] Cambiar zoom/tema no recarga el PDF.
- [ ] La ingesta en curso no degrada el render por encima de 50 ms p95.

**Demo:** leer 20 páginas, cambiar de tema, cerrar y reabrir en la misma posición.

## 7. M4 — Organización y reconciliación (2–3 semanas)

**Objetivo:** que la biblioteca se mantenga fiel al disco y sea organizable.

**Entregables**

- Etiquetas con color, favoritos, recientes y estado leído.
- Filtros combinables y chips en la UI.
- Watcher con debounce y reconciliación al arrancar.
- Recuperación de archivos movidos por hash; duplicados y promoción.
- Panel de fallidos y faltantes con reintento.
- Atajos y paleta de comandos completos.

**Criterios de salida**

- [ ] UC-05 y UC-06 pasan en pruebas manuales y automatizadas.
- [x] Mover 100 archivos fuera de la app y reconciliar conserva etiquetas y progreso.
- [x] Borrar un archivo lo marca faltante sin eliminarlo del catálogo.
- [x] Unidades de red no provocan tormentas de I/O.
- [ ] La etiqueta aplicada de forma optimista se confirma o revierte correctamente.

**Demo:** reorganizar una carpeta en el explorador y ver la biblioteca reencontrar todo.

## 8. M5 — Beta y distribución (3 semanas)

**Objetivo:** poner la app en manos de usuarios reales sin fricción.

**Entregables**

- Rendimiento y memoria dentro de presupuesto con 50k documentos.
- Accesibilidad AA: teclado, foco, contraste, escalado, AccessKit.
- i18n español/inglés completa.
- Onboarding de primera ejecución.
- MSI por usuario + ZIP portable, firmados; asociación opt-in.
- Crash handler local, `--diagnose`, logs redactados.
- Actualización opt-in con manifiesto firmado (puede quedar desactivada por defecto).
- Beta cerrada con 10–20 usuarios y canal de feedback.

**Criterios de salida**

- [ ] Instalación limpia, actualización y desinstalación en VM Windows limpia.
- [ ] 20 usuarios usan la beta 2 semanas; crash-free ≥ 99 %.
- [x] p95 de búsqueda ≤ 80 ms con 50k documentos.
- [ ] 0 issues S1 abiertos; S2 con plan.
- [x] `--diagnose` no filtra rutas ni contenido.

**Demo:** instalar desde el MSI en un equipo sin Rust y usar la app durante una semana.

## 9. M6 — 1.0 (2–3 semanas)

**Objetivo:** release estable, soportable y documentado.

**Entregables**

- Corrección de los defectos de la beta.
- Validación a 100 000 documentos.
- Documentación de usuario (primeros pasos, atajos, privacidad, solución de problemas).
- `CHANGELOG`, notas de release y página de descarga con checksums.
- Revisión legal de licencias y marca.
- Checklist de release completo.

**Criterios de salida**

- [ ] Todos los requisitos Must verificados.
- [ ] RNF de rendimiento, memoria y capacidad medidos y dentro de objetivo.
- [ ] 0 S1/S2 abiertos; S3 priorizados.
- [ ] Instalador y ZIP firmados, checksums publicados.
- [ ] Copia de instalador, símbolos y base de datos de prueba archivados.
- [ ] Aprobación de producto para publicar.

## 10. Camino crítico y paralelización

```text
M0 ──> M1 ──> M2 ──> M3 ──> M5 ──> M6
              └──> M4 ──┘
```

- M4 puede empezar en paralelo con M2/M3 una vez que M1 estabiliza el catálogo.
- La accesibilidad y la i18n se trabajan desde M1, no se dejan para M5.
- La migración del visor (M1/M3) es el mayor riesgo de calendario; se hace sin cambios de comportamiento para no mezclar refactor y features.

## 11. Capacidad y reservas

| Concepto | Supuesto |
| :--- | :--- |
| Equipo | 1,5 FTE (1 dev + 0,5 diseño/QA/producto) |
| Sprint | 2 semanas, 8–9 días efectivos |
| Reserva para defectos/soporte | 20 % |
| Reserva para imprevistos | 15 % |
| Días festivos/vacaciones | Según calendario; no se planifican al 100 % |

Si el equipo se reduce a 1 FTE, el orden se mantiene y M4 se pospone al final; si se amplía, M4 y M5 pueden solaparse.

## 12. Backlog posterior a 1.0 (priorizado)

| Prioridad | Elemento | Valor |
| :--- | :--- | :--- |
| 1 | OCR local (Tesseract) con detección y cola | Hace buscables los escaneados |
| 2 | Aislamiento de PDFium en proceso hijo | Robustez y paralelismo |
| 3 | Anotaciones y subrayados | Lectura activa |
| 4 | Colecciones y búsquedas guardadas | Organización avanzada |
| 5 | macOS y Linux | Alcance |
| 6 | Pestañas/multiventana | Flujo de trabajo |
| 7 | Biblioteca gestionada opcional | Usuarios que quieren copia propia |
| 8 | EPUB/DOCX en la biblioteca | Amplía el mercado |
| 9 | WinGet / Microsoft Store | Distribución |
| 10 | Sincronización opcional (carpeta del usuario) | Continuidad entre equipos |
| 11 | Exportar anotaciones y texto | Interoperabilidad |
| 12 | Plugins/automatización | Ecosistema |

## 13. Qué no se estima todavía

- OCR: depende de licencias, tamaño del binario y CPU.
- Sincronización: cambia el modelo de datos y de confianza.
- Edición de PDF: incorporada posteriormente como alcance **WIP** por decisión de producto (ver [ADR-0016](adr/0016-edicion-overlay-pdf.md)); sigue sin bloquear los criterios de `1.0` de la biblioteca/lector.
- Aplicación web/móvil: fuera de la visión.

Estos elementos no entran en 1.0 y no deben influir en el diseño de datos más allá de las extensiones ya previstas (campos opcionales, migraciones).

## 14. Gates de decisión

| Gate | Cuándo | Decisión |
| :--- | :--- | :--- |
| **G0** | Fin de M0 | ¿Se aprueba el diseño y se compromete M1? |
| **G1** | Fin de M1 | ¿La base técnica y el rendimiento permiten seguir? |
| **G2** | Fin de M2 | ¿La búsqueda cumple presupuesto? ¿Se mantiene Tantivy? |
| **G3** | Fin de M3 | ¿El lector alcanza paridad y el worker no se contiene? |
| **G4** | Fin de M4 | ¿La biblioteca es confiable ante cambios en disco? |
| **G5** | Fin de M5 | ¿La beta es estable y la distribución funciona? |
| **G6** | Fin de M6 | ¿Se publica 1.0? |

Cada gate puede terminar en **seguir**, **recortar alcance** o **cambiar de decisión** (con ADR). No se avanza por inercia.
