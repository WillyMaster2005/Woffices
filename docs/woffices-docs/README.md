# Woffices Docs — Documentación técnica y de diseño

**Versión de la app:** `0.18.0` (ver `Cargo.toml`)
**Última actualización documental:** 2027-01-01 (diseño inicial v0.2: 2026-12-06)
**Estado:** Hitos M1–M4 completados, base M5 verificada; apariencia, vistas y prototipo navegable validados
**Lenguaje principal:** Rust (edición 2024, MSRV 1.100)
**Plataforma objetivo:** Windows 10/11 x64
**Modelo:** gratuito, sin cuenta, sin nube y sin telemetría

## Resumen ejecutivo

Woffices Docs es una biblioteca documental **local-first** para Windows: indexa los PDF que el usuario ya tiene, permite encontrarlos en milisegundos por su contenido y los abre en un lector continuo y cómodo. No sube archivos a la nube, no exige cuenta y no secuestra los documentos: los referencia donde viven. Es **gratuito** y no tiene compra, suscripción ni versión «pro»: esa decisión simplifica el producto y su distribución.

El producto se apoya en dos activos ya presentes en este repositorio:

- El motor PDFium y el lector de **VisorPDF** (render progresivo, caché acotada, temas de hoja).
- Un sistema visual propio de **sala de lectura editorial**, derivado de `DESIGN.md` y especificado en el [estudio de apariencia](diseno/estudio-apariencia.md).

Esta etapa define visión, requisitos, arquitectura, diseño detallado, UI/UX, datos, calidad, distribución, riesgos y roadmap, además de la **apariencia**, las **vistas** y un **prototipo navegable** autocontenido. El resultado es un paquete de decisiones revisable **antes** de escribir código de producción.

## Decisiones clave

| ID | Decisión | Referencia |
| :--- | :--- | :--- |
| D-01 | UI nativa con `egui`/`eframe`, no webview | [ADR-0001](adr/README.md#adr-0001--ui-nativa-con-eguieframe) |
| D-02 | PDFium para render y extracción de texto | [ADR-0002](adr/README.md#adr-0002--pdfium-como-motor-pdf) |
| D-03 | Tantivy para búsqueda full-text | [ADR-0003](adr/README.md#adr-0003--tantivy-para-búsqueda-full-text) |
| D-04 | `redb` (`catalog.redb`) para el catálogo (sustituye SQLite) | [ADR-0011](adr/0011-catalogo-redb-m1.md) |
| D-05 | Referenciar archivos en su ubicación, no copiarlos | [ADR-0005](adr/README.md#adr-0005--referencia-en-sitio) |
| D-06 | Hilos dedicados y canales; sin runtime async | [ADR-0006](adr/README.md#adr-0006--hilos-dedicados-sin-runtime-async) |
| D-07 | PDFium aislado en proceso hijo (`--pdf-worker`) | [ADR-0021](adr/0021-aislamiento-pdfium-proceso-hijo.md) |
| D-08 | Local-first: sin red por defecto | [ADR-0008](adr/README.md#adr-0008--local-first-sin-red-por-defecto) |
| D-09 | Workspace hexagonal con puertos y adaptadores (10 crates) | [ADR-0009](adr/README.md#adr-0009--workspace-hexagonal-de-crates) |
| D-10 | Texto extraído en `texts.redb` (LZ4); Tantivy indexa sin almacenar | [ADR-0014](adr/0014-busqueda-tantivy-texts-redb-m2.md) |
| D-11 | Producto gratuito: sin cuenta, nube, telemetría ni versión de pago | [Visión](00-vision.md#3-propuesta-de-valor) · [Riesgos](08-riesgos.md#5-preguntas-abiertas) |
| D-12 | Apariencia editorial, vistas y prototipo navegable como contrato visual | [Estudio](diseno/estudio-apariencia.md) · [Vistas](diseno/vistas.md) · [Prototipo](diseno/prototipo/README.md) |
| D-13 | OCR local opcional, vista dividida, modo libro y sesiones | [ADR-0022](adr/0022-ocr-local-opcional.md) · [ADR-0023](adr/0023-vista-dividida-lector.md) · [ADR-0024](adr/0024-modo-libro-lector.md) · [ADR-0025](adr/0025-pestanas-fijadas-sesiones-estudio.md) |

## Índice

| Documento | Contenido |
| :--- | :--- |
| [00 — Visión](00-vision.md) | Problema, personas, propuesta de valor, alcance y métricas |
| [01 — Requisitos](01-requisitos.md) | Funcionales, no funcionales, casos de uso y criterios de aceptación |
| [02 — Arquitectura](02-arquitectura.md) | C4, workspace, hilos, flujos, FFI y errores |
| [03 — Diseño detallado](03-diseno-detallado.md) | Tipos, máquinas de estado, puertos, protocolos y algoritmos |
| [04 — UI/UX](04-ui-ux.md) | Navegación, layout, design system, atajos y accesibilidad |
| [05 — Datos y configuración](05-datos-y-configuracion.md) | Directorios, esquema `redb` v5, `texts.redb` (LZ4), índice Tantivy, config y migraciones |
| [06 — Calidad](06-calidad.md) | Estrategia de pruebas, fuzzing, benchmarks, CI y política `unsafe` |
| [07 — Distribución](07-distribucion.md) | Empaquetado, firma, actualizaciones, licencias y soporte |
| [08 — Riesgos](08-riesgos.md) | Registro de riesgos, deuda aceptada y preguntas abiertas |
| [09 — Roadmap](09-roadmap.md) | Hitos M0–M6, criterios de salida y backlog posterior |
| [Guía de usuario](guia-usuario.md) | Instalación, atajos, privacidad, impresión y solución de problemas |
| [ADR](adr/README.md) | Registro de decisiones de arquitectura (`ADR-0001..0025`) |

### Diseño de interfaz

| Documento | Contenido |
| :--- | :--- |
| [Estudio de apariencia](diseno/estudio-apariencia.md) | Concepto visual, tokens, tipografía, portadas, movimiento y traducción a egui |
| [Vistas](diseno/vistas.md) | Rutas, shell, biblioteca, detalles, búsqueda, lector, onboarding, ajustes y kit |
| [Prototipo navegable](diseno/prototipo/index.html) | Maqueta interactiva autocontenida (HTML/CSS/JS, sin red) |
| [Guía del prototipo](diseno/prototipo/README.md) | Qué es, cómo abrirlo, recorrido de revisión, atajos y límites |

## Qué cubre y qué no

**Cubre:** el diseño del producto, de la ingeniería y de la interfaz necesario para empezar a implementar con riesgo controlado. Incluye un prototipo navegable de alta fidelidad para revisar la apariencia antes de escribir la UI real.

**No cubre:** implementación, branding definitivo, sincronización en la nube ni aplicación móvil. El modelo de negocio **sí está decidido**: gratuito, sin cuenta y sin telemetría. Todo lo demás se trata como fuera de alcance en la [visión](00-vision.md#5-alcance).

## Proceso de la etapa de diseño

| Fase | Duración | Actividad | Salida |
| :--- | :--- | :--- | :--- |
| 0. Encuadre | 2–3 días | Entrevistas, problema, personas, no-objetivos | `00-vision.md` |
| 1. Requisitos | 3–5 días | RF/RNF, casos de uso, presupuestos medibles | `01-requisitos.md` |
| 2. Arquitectura | 4–6 días | C4, crates, hilos, ADRs, spikes | `02-arquitectura.md` + ADRs |
| 3. Diseño detallado | 5–8 días | Tipos, estados, protocolos, algoritmos | `03-diseno-detallado.md` |
| 4. UI/UX | 3–5 días | Flujos, layout, tokens, accesibilidad | `04-ui-ux.md` |
| 5. Datos y calidad | 3–4 días | Esquemas, migraciones, pruebas, CI | `05-…` y `06-…` |
| 6. Distribución y riesgos | 2–3 días | Empaquetado, licencias, registro de riesgos | `07-…` y `08-…` |
| 7. Revisión y plan | 2 días | Gate review, roadmap y backlog listo | `09-roadmap.md` |
| 8. Apariencia y prototipo | 4–6 días | Concepto visual, vistas, maqueta navegable y validación | `diseno/` |

Duración total estimada: **4–5 semanas** con 1–2 personas.

## Spikes obligatorios antes de aprobar (M0)

1. **Búsqueda:** indexar 50 000 PDFs sintéticos y medir búsqueda p95 (objetivo ≤ 80 ms).
2. **PDFium:** extraer texto de 200 PDFs reales y medir páginas/s y memoria.
3. **UI:** grid virtualizado de 50 000 tarjetas a 60 fps en `egui`.
4. **Robustez:** abrir 50 PDFs corruptos o maliciosos sin tumbar el proceso.

Si un spike falla, se revisa la decisión afectada (ADR) antes de continuar.

## Criterios de salida de la etapa inicial M0 *(histórico — superado en `v0.18.0`)*

- [ ] Visión y no-objetivos aprobados por producto.
- [ ] Requisitos Must con criterio de aceptación verificable.
- [ ] Arquitectura y ADRs revisados por ingeniería.
- [ ] Presupuestos de rendimiento medidos en spikes.
- [ ] Esquema de datos y migraciones definidos.
- [ ] Estrategia de pruebas y CI acordada.
- [ ] Riesgos altos con mitigación y disparador.
- [ ] Backlog del hito M1 listo para estimar.
- [x] Apariencia, vistas y prototipo navegable validados sin errores de consola ni desbordamiento.
- [ ] Aprobación visual del usuario y congelación de tokens para M1.

## Glosario

| Término | Definición |
| :--- | :--- |
| **Biblioteca** | Conjunto de raíces de carpetas que el usuario decide indexar. |
| **Documento** | PDF registrado en el catálogo, con identidad estable (`DocumentId`). |
| **Raíz** | Carpeta configurada como parte de la biblioteca. |
| **Ingesta** | Proceso de descubrir, validar, registrar y extraer texto de un PDF. |
| **Catálogo** | Base `redb` (`catalog.redb`, v5) con metadatos, progreso, marcadores y listas de lectura. |
| **Índice** | Índice Tantivy con el texto extraído para búsqueda full-text. |
| **Worker PDFium** | Proceso hijo `--pdf-worker` propietario de la instancia PDFium y del documento abierto (`ADR-0021`). |
| **Generación** | Contador que invalida peticiones de render obsoletas. |
| **Reconciliación** | Comparación entre el catálogo y el sistema de archivos. |
| **Local-first** | Los datos viven en el equipo del usuario y la app funciona sin red. |

## Control de cambios

| Versión | Fecha | Cambio |
| :--- | :--- | :--- |
| 0.1 | 2026-12-06 | Borrador inicial completo para revisión |
| 0.2 | 2026-12-06 | Modelo gratuito y plataforma x64 única; estudio de apariencia, especificación de vistas y prototipo navegable validado; tokens y medidas alineados con la maqueta |
| 0.18 | 2027-01-01 | Actualizado al estado real de `v0.18.0`: Rust `2024` / MSRV `1.100`, 10 crates, `redb` + `LZ4`, `--pdf-worker`, guía de usuario y `ADR-0011..0025` |
