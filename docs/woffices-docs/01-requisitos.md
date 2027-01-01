# 01 — Requisitos

**Convenciones**

- `RF-AAA-NN`: requisito funcional; `RNF-AAA-NN`: no funcional.
- Prioridad MoSCoW: **M**ust (MVP), **S**hould (1.0), **C**ould (posterior), **W**on't (fuera de alcance).
- Cada requisito Must tiene un criterio de aceptación verificable.

## 1. Requisitos funcionales

### 1.1 Biblioteca e ingesta (`BIB`)

| ID | Requisito | Prio | Criterio de aceptación |
| :--- | :--- | :--- | :--- |
| RF-BIB-01 | Importar PDFs por arrastre, selector de archivos y argumento CLI. | M | Los tres caminos registran el documento y muestran progreso. |
| RF-BIB-02 | Importar una carpeta de forma recursiva. | M | 1 000 PDFs en subcarpetas se descubren y encolan. |
| RF-BIB-03 | Aplicar patrones de exclusión glob por raíz. | M | Los archivos que coinciden con `exclude` no se registran ni indexan. |
| RF-BIB-04 | Detectar duplicados por hash BLAKE3. | M | Un archivo copiado dos veces produce una sola ficha visible (agrupada) y un aviso de duplicado. |
| RF-BIB-05 | Referenciar el archivo en su ubicación original. | M | El PDF no se copia ni se mueve; el catálogo guarda la ruta canónica. |
| RF-BIB-06 | Detectar altas, cambios y bajas con watcher y reconciliación. | M | Mover/renombrar conserva etiquetas y progreso; borrar marca "faltante". |
| RF-BIB-07 | Mostrar progreso por documento y global de la ingesta. | M | La barra de estado indica `n/total` y el documento en curso. |
| RF-BIB-08 | Reintentar documentos fallidos y explicar la causa. | S | Acción "Reintentar" y mensaje legible por error. |
| RF-BIB-09 | Pausar y reanudar la ingesta. | C | El estado se conserva entre sesiones. |
| RF-BIB-10 | Soportar rutas UNC y unidades extraíbles. | S | Indexa una ruta `\\servidor\carpeta` y una unidad USB. |
| RF-BIB-11 | Importar desde el menú contextual de Windows. | C | Aparece "Abrir con Woffices Docs" tras la instalación. |
| RF-BIB-12 | Importación gestionada (copiar a la biblioteca). | W | — |

### 1.2 Catálogo y metadatos (`CAT`)

| ID | Requisito | Prio | Criterio de aceptación |
| :--- | :--- | :--- | :--- |
| RF-CAT-01 | Extraer título, autor, número de páginas, tamaño y fechas. | M | La ficha muestra los metadatos del PDF o valores derivados del nombre. |
| RF-CAT-02 | Editar título y autor manualmente. | S | El valor editado persiste y prevalece sobre el metadato del archivo. |
| RF-CAT-03 | Generar y cachear miniatura de portada. | M | La tarjeta muestra portada en < 150 ms desde caché. |
| RF-CAT-04 | Exponer estado del documento. | M | Estados: pendiente, extrayendo, listo, fallido, faltante, obsoleto. |
| RF-CAT-05 | Detectar PDFs sin capa de texto (escaneados). | S | Documentos con < 100 caracteres se marcan "sin texto" y se explican. |
| RF-CAT-06 | Ver metadatos técnicos (ruta, hash, tamaño, fechas). | S | Panel de detalles con copia de ruta. |

### 1.3 Búsqueda (`BUS`)

| ID | Requisito | Prio | Criterio de aceptación |
| :--- | :--- | :--- | :--- |
| RF-BUS-01 | Búsqueda full-text en título, cuerpo y etiquetas. | M | Una frase del contenido devuelve el documento correcto. |
| RF-BUS-02 | Búsqueda incremental con debounce de 120 ms. | M | Escribir rápido no lanza más de una consulta por pausa. |
| RF-BUS-03 | Resaltado del término y snippet contextual. | M | El resultado muestra ±120 caracteres alrededor del match. |
| RF-BUS-04 | Filtrar por etiqueta, favorito, estado y rango de fechas. | M (etiqueta) / S | `tag:x`, `is:favorite`, `after:2025-01-01` acotan resultados. |
| RF-BUS-05 | Soportar frases entre comillas. | S | `"contrato de alquiler"` busca la secuencia exacta. |
| RF-BUS-06 | Ordenar por relevancia, fecha de alta y última apertura. | M | El selector cambia el orden de forma estable. |
| RF-BUS-07 | Historial de búsquedas. | C | Las últimas 20 consultas se ofrecen al enfocar el buscador. |
| RF-BUS-08 | Búsquedas guardadas. | C | Se guardan y ejecutan desde la barra lateral. |
| RF-BUS-09 | Búsqueda dentro del documento abierto. | S | Coincidencias navegables con anterior/siguiente. |

### 1.4 Lector (`LEC`)

| ID | Requisito | Prio | Criterio de aceptación |
| :--- | :--- | :--- | :--- |
| RF-LEC-01 | Abrir el documento en el lector integrado. | M | Doble clic/Enter abre la primera página en < 400 ms. |
| RF-LEC-02 | Scroll continuo, zoom, arrastre y navegación por teclado. | M | Se reutiliza el comportamiento de VisorPDF. |
| RF-LEC-03 | Recordar página, desplazamiento y zoom por documento. | M | Al reabrir, se restaura la posición exacta. |
| RF-LEC-04 | Temas de hoja claro, oscuro suave, oscuro invertido y sepia. | M | El cambio se aplica sin recargar el PDF. |
| RF-LEC-05 | Abrir en el visor externo del sistema. | S | Lanza la aplicación asociada a `.pdf`. |
| RF-LEC-06 | Panel de miniaturas del documento. | S | Saltar a página desde la miniatura. |
| RF-LEC-07 | Exportar la página actual como imagen/PDF recortado. | C | — |

### 1.5 Organización (`ORG`)

| ID | Requisito | Prio | Criterio de aceptación |
| :--- | :--- | :--- | :--- |
| RF-ORG-01 | Crear, renombrar y borrar etiquetas con color. | M | Los cambios se reflejan en todas las vistas. |
| RF-ORG-02 | Asignar y quitar etiquetas a uno o varios documentos. | M | La etiqueta aparece en la ficha y en los filtros. |
| RF-ORG-03 | Marcar favoritos. | M | Vista "Favoritos" y filtro `is:favorite`. |
| RF-ORG-04 | Vista de recientes. | M | Ordenada por última apertura. |
| RF-ORG-05 | Estado leído / no leído. | S | Se marca al llegar a la última página o manualmente. |
| RF-ORG-06 | Colecciones jerárquicas (carpetas virtuales). | C | — |
| RF-ORG-07 | Anotaciones y subrayados. | W | Posterior a 1.0. |

### 1.6 Sistema (`SIS`)

| ID | Requisito | Prio | Criterio de aceptación |
| :--- | :--- | :--- | :--- |
| RF-SIS-01 | Configurar raíces de biblioteca y exclusiones. | M | Los cambios se aplican sin reiniciar. |
| RF-SIS-02 | Reconciliar y reconstruir catálogo/índice. | M | Tras borrar el índice, "Reconstruir" lo regenera. |
| RF-SIS-03 | Exportar/importar catálogo (metadatos y etiquetas). | S | JSON portable con versiones. |
| RF-SIS-04 | Paleta de comandos y atajos. | M | `Ctrl+K` abre la paleta con todas las acciones. |
| RF-SIS-05 | Tema claro/oscuro de la interfaz. | S | Cambio inmediato y persistente. |
| RF-SIS-06 | Idioma español e inglés. | S | Toda cadena visible está externalizada. |
| RF-SIS-07 | Diagnóstico y logs locales. | M | `--diagnose` genera un informe `.txt` redactado sin datos sensibles. |
| RF-SIS-08 | Comprobar actualizaciones (opt-in). | C | Solo con consentimiento explícito. |
| RF-SIS-09 | Funcionar sin red. | M | Con el adaptador de red deshabilitado, todo el MVP funciona. |

## 2. Requisitos no funcionales

### 2.1 Rendimiento (`PERF`)

| ID | Requisito | Objetivo | Medición |
| :--- | :--- | :--- | :--- |
| RNF-PERF-01 | Arranque en frío | ≤ 500 ms (10 000 docs, SSD) | Instrumentación release |
| RNF-PERF-02 | Búsqueda p95 | ≤ 80 ms (50 000 docs) / ≤ 150 ms (100 000) | `criterion` + traza |
| RNF-PERF-03 | Búsqueda p99 | ≤ 200 ms (50 000 docs) | `criterion` |
| RNF-PERF-04 | Primera página visible | ≤ 400 ms (PDF 50 MB) | Traza de apertura |
| RNF-PERF-05 | Render de página | ≤ 120 ms (A4 a 1200 px) | Benchmark del worker |
| RNF-PERF-06 | Ingesta | ≥ 20 páginas/s de extracción | Prueba de lote |
| RNF-PERF-07 | Memoria | ≤ 200 MB reposo / ≤ 500 MB leyendo | Monitor |
| RNF-PERF-08 | Fluidez de UI | ≥ 60 fps en scroll de 50 000 tarjetas | Perfil de egui |
| RNF-PERF-09 | Reconstrucción de índice | ≤ 10 min (50 000 docs) | Comando de mantenimiento |

### 2.2 Capacidad (`CAP`)

| ID | Requisito | Objetivo |
| :--- | :--- | :--- |
| RNF-CAP-01 | Documentos por biblioteca | 100 000 |
| RNF-CAP-02 | Tamaño de PDF individual | Hasta 2 GB / 10 000 páginas |
| RNF-CAP-03 | Corpus total | 500 GB |
| RNF-CAP-04 | Tamaño del índice | ≤ 10 % del corpus |
| RNF-CAP-05 | Catálogo `redb` (`catalog.redb`, ADR-0011) | ≤ 150 MB con 100 000 docs |

### 2.3 Fiabilidad (`REL`)

| ID | Requisito | Objetivo |
| :--- | :--- | :--- |
| RNF-REL-01 | Sesiones sin fallo | ≥ 99.5 % |
| RNF-REL-02 | Un PDF corrupto no tumba la app | Se marca `failed` y se continúa |
| RNF-REL-03 | Cierre inesperado | Transacciones ACID de `redb` (ADR-0011); sin pérdida de metadatos confirmados |
| RNF-REL-04 | Recuperación de índice corrupto | Detección al abrir y reconstrucción guiada |

### 2.4 Seguridad (`SEC`)

| ID | Requisito | Objetivo |
| :--- | :--- | :--- |
| RNF-SEC-01 | No ejecutar JavaScript embebido en PDFs | Render y extracción sin ejecución de scripts |
| RNF-SEC-02 | Tratar todo PDF como no confiable | Fuzzing del wrapper y límites de tamaño |
| RNF-SEC-03 | Validar rutas y evitar escrituras fuera de datos/caché | Rutas canónicas y *allowlist* de directorios |
| RNF-SEC-04 | Dependencias auditadas | `cargo-audit` y `cargo-deny` en CI |

### 2.5 Privacidad (`PRIV`)

| ID | Requisito | Objetivo |
| :--- | :--- | :--- |
| RNF-PRIV-01 | Cero red por defecto | Sin sockets salvo actualización opt-in |
| RNF-PRIV-02 | Logs sin contenido ni rutas completas | Redacción de usuario y nombre de archivo |
| RNF-PRIV-03 | Telemetría desactivada por defecto | Consentimiento explícito y revocable |

### 2.6 Accesibilidad (`ACC`)

| ID | Requisito | Objetivo |
| :--- | :--- | :--- |
| RNF-ACC-01 | Contraste WCAG 2.1 AA | ≥ 4.5:1 en texto normal |
| RNF-ACC-02 | Operación completa por teclado | Foco visible y orden lógico |
| RNF-ACC-03 | Escalado de UI | 100–200 % sin recortes |
| RNF-ACC-04 | Lector de pantalla | Etiquetas AccessKit en controles |
| RNF-ACC-05 | Movimiento reducido | Respetar preferencia del sistema |

### 2.7 Internacionalización (`I18N`)

| ID | Requisito | Objetivo |
| :--- | :--- | :--- |
| RNF-I18N-01 | Español e inglés desde 1.0 | 100 % de cadenas externalizadas |
| RNF-I18N-02 | Formatos locales | Fechas y números según configuración regional |

### 2.8 Mantenibilidad (`MANT`)

| ID | Requisito | Objetivo |
| :--- | :--- | :--- |
| RNF-MANT-01 | `cargo clippy -- -D warnings` | CI bloqueante |
| RNF-MANT-02 | Cobertura del núcleo | ≥ 80 % en `woffices-core` y `woffices-store` |
| RNF-MANT-03 | `unsafe` confinado | Solo en `woffices-pdf`, con justificación |
| RNF-MANT-04 | Decisiones documentadas | ADR por decisión estructural |

## 3. Casos de uso

### UC-01 — Primera ejecución

**Actor:** usuario nuevo.
**Precondición:** app instalada, sin datos.
**Flujo:** bienvenida → elegir una o varias carpetas → confirmar exclusiones → la app cuenta PDFs y comienza la ingesta en segundo plano → panel principal con progreso.
**Postcondición:** biblioteca configurada; ingesta en curso reanudable.

### UC-02 — Importar carpeta

**Actor:** usuario.
**Precondición:** biblioteca existente.
**Flujo:** `Ctrl+O` o arrastrar carpeta → validación → descubrimiento → deduplicación → extracción → índice.
**Alternos:** archivo corrupto → estado `failed` con motivo; duplicado → se conserva una ficha y se avisa.
**Postcondición:** documentos listos o en cola; conteo actualizado.

### UC-03 — Buscar y abrir

**Actor:** usuario.
**Precondición:** al menos un documento indexado.
**Flujo:** `Ctrl+K` → escribir → resultados con snippet → `Enter` abre el lector en la coincidencia.
**Alternos:** sin resultados → sugerencias (quitar filtros, reconstruir índice); índice ocupado → resultados parciales con aviso.
**Postcondición:** documento abierto; posición de lectura actualizada.

### UC-04 — Leer y retomar

**Actor:** usuario.
**Precondición:** documento abierto.
**Flujo:** scroll/zoom/temas → cerrar → reabrir → misma página, desplazamiento y zoom.
**Postcondición:** progreso persistido.

### UC-05 — Organizar con etiquetas

**Actor:** usuario.
**Precondición:** documento seleccionado.
**Flujo:** `F2` o panel → asignar etiqueta con color → filtrar por etiqueta.
**Postcondición:** etiqueta visible y persistente; índice actualizado (campo `tags`).

### UC-06 — Recuperar tras mover archivos

**Actor:** usuario.
**Precondición:** archivos movidos fuera de la app.
**Flujo:** watcher detecta baja → estado `missing` → reescaneo → coincidencia por hash → ruta actualizada, etiquetas y progreso intactos.
**Postcondición:** documento reenlazado o marcado como faltante.

## 4. Trazabilidad visión → requisitos

| Objetivo de visión | Requisitos |
| :--- | :--- |
| Encontrar en segundos | RF-BUS-01…06, RNF-PERF-02/03, RNF-CAP-01 |
| Leer cómodamente | RF-LEC-01…06, RNF-PERF-04/05/07/08 |
| Poseer los datos | RF-BIB-05, RF-SIS-03/09, RNF-PRIV-01/02 |
| No secuestrar archivos | RF-BIB-05/06, UC-06 |
| Accesible | RNF-ACC-01…05 |
| Reparable | RF-SIS-02, RNF-REL-03/04 |

## 5. Restricciones y dependencias

- **Sistema:** Windows 10 1809+ / Windows 11, x64.
- **Toolchain:** Rust estable, MSRV 1.100 (edición 2024); `windows-gnu` o `msvc`.
- **PDFium:** binario x64 versionado y con checksum; no se compila en cada build.
- **Almacén local:** `redb` (`catalog.redb` y `texts.redb` con compresión `LZ4`, ADR-0011/0014; Rust puro sin C/SQLite).
- **Licencias:** código propio MIT; PDFium BSD-3; Tantivy MIT; `redb` MIT/Apache-2.0; `egui` MIT/Apache-2.0; **8 familias tipográficas SIL OFL 1.1** (`Inter` + 7 del editor). Ver [THIRD_PARTY_LICENSES.md](../../THIRD_PARTY_LICENSES.md).
- **Sin servicios externos** en el MVP.

## 6. Requisitos descartados y su motivo

| Requisito | Motivo |
| :--- | :--- |
| OCR en el MVP | Coste de empaquetado (Tesseract) y CPU; se pospone a post-1.0. |
| Anotaciones | Requiere modelo de datos y UI propios; no es núcleo de "encontrar y leer". |
| Sincronización | Cambia el modelo de confianza y multiplica el esfuerzo por diez; fuera de la visión. |
| Copiar archivos a la biblioteca | Duplica almacenamiento y rompe la expectativa de "mis archivos". |
| Edición de PDF | Producto distinto; riesgo legal y de alcance. |
