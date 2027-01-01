# 00 — Visión y alcance

## 1. Problema

Quien trabaja con documentos en Windows acumula cientos o miles de PDFs en carpetas, descargas y unidades externas. Encontrar uno concreto exige recordar el nombre, abrir el explorador y esperar a que un visor pesado cargue el archivo. Las alternativas habituales tienen tres costes:

1. **Dependencia de la nube**: obligan a subir documentación confidencial y a tener conexión.
2. **Búsqueda pobre**: indexan el nombre, no el contenido, o tardan segundos.
3. **Lectura incómoda**: visores con barras recargadas, sin modo oscuro real y con scroll entrecortado.

El resultado es que el usuario **no encuentra lo que ya tiene** y relee o descarga de nuevo documentos que estaban en su disco.

## 2. Público objetivo

| Persona | Contexto | Necesidad principal |
| :--- | :--- | :--- |
| **Ana, investigadora** | 20 000–60 000 papers y libros en varias carpetas | Buscar por una frase del contenido y retomar la lectura donde la dejó |
| **Luis, administrativo** | Facturas, contratos y nóminas de varios años | Encontrar por número, proveedor o importe sin depender de la nube |
| **Marta, estudiante** | Apuntes, temarios y bibliografía dispersa | Organizar por asignatura y leer durante horas sin fatiga visual |

**Mercado inicial:** profesionales y estudiantes en Windows x64 con bibliotecas de 1 000 a 100 000 PDFs. No se persigue al usuario ocasional de un único archivo.

## 3. Propuesta de valor

> **Tu biblioteca de PDFs, en tu equipo, encontrable en segundos y cómoda de leer durante horas.**

Tres promesas medibles:

1. **Encontrar:** búsqueda full-text con resultados en menos de 80 ms (p95) sobre 50 000 documentos.
2. **Leer:** lector continuo con render progresivo, temas de hoja y memoria acotada.
3. **Poseer:** sin cuenta, sin nube, sin telemetría, sin copiar archivos y sin coste; la biblioteca es portable y exportable.
4. **Confiar:** el producto es gratuito y completo; no hay compra, suscripción ni versión «pro» que esconda funciones.

## 4. Principios de producto

| Principio | Implicación de diseño |
| :--- | :--- |
| **Local-first** | Ninguna función esencial requiere red. La red es opt-in y visible. |
| **El documento manda** | La interfaz desaparece al leer; el contenido ocupa el espacio. |
| **Teclado primero** | Toda acción frecuente tiene atajo y la paleta de comandos lo cubre todo. |
| **Rápido siempre** | Presupuestos de latencia por operación; nada bloquea el hilo de UI. |
| **Sin secuestro** | Se referencian archivos; el usuario puede moverlos o borrarlos y la app lo refleja. |
| **Reparable** | Catálogo e índice se pueden reconstruir; los fallos no destruyen datos. |
| **Gratuito y completo** | Sin compra, suscripción, cuenta ni funciones bloqueadas; el modelo no condiciona la UX. |
| **Accesible** | Contraste AA, navegación completa por teclado y escalado de UI. |

## 5. Alcance

### MVP (hitos M1–M4)

- Biblioteca con múltiples raíces y exclusión de patrones.
- Ingesta por arrastre, selector, CLI y carpeta recursiva.
- Catálogo con metadatos, miniatura de portada y estado.
- Extracción de texto y búsqueda full-text con snippets.
- Filtros por etiqueta, favorito y estado.
- Lector integrado con scroll continuo, zoom, temas y progreso de lectura.
- Etiquetas, favoritos y recientes.
- Reconciliación ante archivos movidos, cambiados o borrados.

### 1.0 (hitos M5–M6)

- Empaquetado MSI/ZIP, firma, onboarding y diagnóstico.
- Accesibilidad AA e i18n español/inglés.
- Rendimiento validado a 100 000 documentos.
- Actualización opt-in y reporte de fallos local.

### Fuera de alcance (explícito)

- Sincronización en la nube o multiusuario.
- Edición avanzada de PDF y firma digital con validez legal *(existe edición WIP opt-in vía [ADR-0016](adr/0016-edicion-overlay-pdf.md) con «Guardar copia…» por defecto)*.
- OCR obligatorio en la nube *(existe **OCR local opcional** en `woffices-ocr` vía [ADR-0022](adr/0022-ocr-local-opcional.md) con `Windows.Media.Ocr` / Tesseract aislado)*.
- Aplicaciones móviles o web.
- Suite ofimática completa (editor de texto, hojas de cálculo).
- Gestión de biblioteca copiando archivos a un almacén propio.

## 6. Métricas de éxito

| Métrica | Objetivo | Cómo se mide |
| :--- | :--- | :--- |
| Búsqueda p95 | ≤ 80 ms con 50 000 docs | Benchmark `criterion` + traza local |
| Apertura hasta primera página | ≤ 400 ms (PDF 50 MB, SSD) | Instrumentación de la app |
| Arranque en frío | ≤ 500 ms con 10 000 docs | Medición en release |
| Memoria en reposo | ≤ 200 MB | Monitor del sistema |
| Memoria leyendo | ≤ 500 MB con 3 páginas visibles | Monitor del sistema |
| Ingreso de 1 000 PDFs | ≤ 5 min (extracción incluida) | Prueba de ingesta |
| Sesiones sin fallo | ≥ 99.5 % | Contador local opcional; nunca se envía fuera del equipo |
| Reconstrucción de índice | ≤ 10 min para 50 000 docs | Comando de mantenimiento |

## 7. Escenarios de uso

**E-01 — La cita que no recuerdas.** Ana busca `"atención selectiva"` y ve 12 resultados con la frase resaltada. Abre el tercero, el lector la coloca en la página 47 y recuerda el zoom. Al cerrar, la posición queda guardada.

**E-02 — La factura de marzo.** Luis escribe `tag:facturas after:2025-03-01` y encuentra el PDF del proveedor. Lo abre en una ventana, lo marca como favorito y lo deja en la colección "Trimestre 1".

**E-03 — La carpeta que se movió.** Marta reorganiza sus apuntes en el explorador. Al volver a la app, los documentos aparecen como "faltantes"; un reescaneo los reencuentra por hash y conserva etiquetas y progreso.

**E-04 — El PDF que no debe salir del equipo.** Un abogado indexa contratos confidenciales. La app no realiza ninguna petición de red y los logs redactan rutas y contenido.

## 8. Supuestos y restricciones

| Tipo | Supuesto / restricción |
| :--- | :--- |
| Plataforma | Windows 10/11 x64 en el MVP; el diseño no debe impedir macOS/Linux. |
| Runtime | Rust estable, edición 2024, MSRV 1.100. |
| PDF | PDFium x64; documentos hasta 2 GB y 10 000 páginas. |
| Permisos | Instalación y ejecución sin privilegios de administrador. |
| Red | No disponible por defecto; solo actualizaciones opt-in. |
| Almacenamiento | SSD recomendado; la app debe funcionar en HDD sin bloquear. |
| Pantalla | De 1280×720 a 4K; escalado de Windows 100–200 %. |
| Equipo | 1–2 desarrolladores; sin equipo de QA dedicado. |
| Legal | Código propio bajo licencia MIT; dependencias con licencias compatibles. |
| Modelo | Gratuito, sin cuenta, sin nube y sin telemetría; sin publicidad ni funciones de pago. |

## 9. Riesgos de producto que condicionan la visión

- **Deriva hacia suite ofimática:** cualquier funcionalidad que no sea *encontrar, organizar o leer* queda fuera hasta después de 1.0.
- **Complejidad de OCR:** se pospone para no comprometer el MVP; se detectan documentos sin texto y se informa.
- **Expectativa de sincronización:** se comunica desde el onboarding que la biblioteca es local.

El registro completo está en [08 — Riesgos](08-riesgos.md).
