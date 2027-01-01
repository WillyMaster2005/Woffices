# ADR-0016 — Edición de PDF por capas (overlay) con guardado incremental y «Guardar como»

**Estado:** Aceptada (Fases 0–5 implementadas en WIP) — **Fecha:** 2026-12-19 (actualizado: 2027-01-01)

> **Evolución `v0.13–v0.18`:** Se incorporaron `TransformImage`/`ImageLayer` (`cm`/`Do`), rotación libre, guías magnéticas inteligentes, inspector `X/Y/W/H/°`/Z, multiselección por marquesina, firmas reutilizables (`signatures/`), `flatten_annotations`, utilidades offline (PDF desde imágenes, marca de agua, numeración y compresión JPEG) y endurecimiento adicional de fuentes `Type3`/`Type0`. La edición mantiene aviso **WIP** y **Guardar copia…** por defecto.

## Contexto

El producto es un lector/biblioteca PDF local-first (ADR-0002, ADR-0005,
ADR-0008). Los usuarios piden poder corregir o completar PDFs (reemplazar un
dato visible, tapar información, añadir firma/imagen, anotar, rellenar).

La edición “real” del contenido PDF (reescribir content streams para cambiar
texto existente) es frágil: el texto está posicionado por glifos, las fuentes
pueden estar subset/embebidas, no hay reflujo y el maquetado se rompe con
facilidad. PDFium (ADR-0002) es un motor de render/extracción, no un editor de
layout.

Hay que definir un modelo de edición que sea útil, seguro para los archivos del
usuario y compatible con la arquitectura hexagonal del workspace.

## Decisión

Adoptar **edición por capas (overlay)** sobre el PDF original, con **guardado
como copia nueva por defecto**:

1. **Modelo de cambios.** Las ediciones se representan como operaciones de
   dominio (`AddText`, `CoverRect`, `InsertImage`, `Highlight`) con coordenadas
   de página en puntos PDF (origen arriba-izquierda, coherente con
   `TextHit`/`PageText`). El borrador vive en memoria y soporta
   deshacer/rehacer.
2. **Render de vista previa.** La UI dibuja la vista previa de las operaciones
   encima del canvas (egui); no se re-renderiza el PDF fuente hasta guardar.
3. **Escritura.** Un adaptador nuevo (`woffices-pdf-edit`, Rust puro, sin
   `unsafe`, dependiente solo de `woffices-core`) aplica las operaciones y
   escribe un **PDF nuevo** mediante actualización incremental (append de
   objetos). La escritura se hace a archivo temporal y luego renombre atómico.
4. **Guardado seguro.** La acción por defecto es **Guardar copia… / Guardar
   como…** (nombre sugerido: `nombre (editado).pdf`). Sobrescribir el original
   solo se permite con confirmación explícita del usuario. El original nunca se
   modifica en silencio.
5. **Alcance MVP.** Reemplazo visual (rectángulo de cobertura + texto nuevo con
   fuente estándar PDF), cuadro de texto, inserción de imagen/firma y resaltado.
   La “redacción” del MVP es **ocultación visual** (overlay opaco), no
   eliminación criptográfica del contenido subyacente; la UI debe etiquetarlo
   con claridad.
6. **Fuentes.** El texto nuevo usa fuentes estándar PDF (Helvetica/Times/Courier)
   o una fuente embebida elegida por el proyecto; no se promete fidelidad con la
   fuente original del documento.
7. **Sin FFI/unsafe nuevo.** La edición no se implementa en `woffices-pdf` con
   FFI adicional; el crate de escritura es Rust puro. `unsafe` sigue confinado a
   `woffices-pdf` (ADR-0002/0009).

## Consecuencias

- Positivas:
  - Funciona con PDFs vectoriales y escaneados, incluso sin capa de texto o con
    fuentes subset.
  - No pone en riesgo el archivo original; fácil de auditar y deshacer antes de
    guardar.
  - Encaja con la arquitectura hexagonal y con el modelo local-first/sin red.
  - Reutiliza PDFium y la capa de texto existente para selección/coordenadas.
- Negativas:
  - No es edición de layout tipo Word: no hay reflujo, ni sustitución tipográfica
    perfecta.
  - El overlay no elimina el texto original del stream; no equivale a redacción
    segura.
  - Aumenta el tamaño del PDF guardado (objetos añadidos).
  - Añade una dependencia de escritura PDF cuyo formato/licencia debe validarse.
- Mitigaciones:
  - UI explícita: “edición sobre la página”, “Guardar copia”, advertencia en
    ocultación/redacción visual.
  - Pruebas con PDFs reales (escaneado, vectorial, rotado, formularios,
    grande); abrir el resultado con PDFium y con visores externos.
  - Redacción real (eliminar contenido bajo el área) queda como fase posterior,
    con criterio de seguridad propio.
  - Selección de librería de escritura: licencia compatible, Rust puro, sin red,
    API acotada; justificar en la PR de dependencia.

## Dependencia de escritura

Se eligió `lopdf` 0.34.0: Rust puro, sin FFI ni red, con licencia **MIT**
(verificada en el manifiesto publicado del crate). Cumple la mitigación de
licencia del ADR y se usa solo en `woffices-pdf-edit`, que depende
exclusivamente de `woffices-core`. No se añade `unsafe` fuera de
`woffices-pdf`.

## Redacción acotada (Fase 4)

`EditOperation::RedactRect` es la excepción al modelo de overlay: al guardar la
copia reescribe el *content stream* de la página. El archivo origen nunca se
modifica; la escritura sigue siendo atómica (temporal + renombre).

Alcance implementado:

- Texto: se eliminan los glifos cuyo rectángulo interseca el área. Con fuentes
  simples (`/Widths` o AFM de Helvetica) se recorta glifo a glifo y se conserva
  el resto mediante `TJ` con ajustes de desplazamiento. Sin métricas fiables se
  elimina el operador completo de forma conservadora.
- Imágenes: un XObject completamente cubierto se sustituye por un píxel blanco
  en el mismo objeto (afecta también a otras páginas que lo compartan).
- Anotaciones: se eliminan las que intersectan el área, salvo widgets de
  formulario.
- Se podan objetos huérfanos para que streams antiguos e historial incremental
  no queden en la copia.

Límites explícitos: la operación falla con `UnsupportedRedaction` (y no se guarda
nada) si el área toca imágenes parcialmente cubiertas, Form XObjects, imágenes
en línea (`BI`), fuentes Type3 o campos de formulario. Las coordenadas de UI
(con origen arriba-izquierda) se convierten a espacio de usuario considerando
`/MediaBox` y `/Rotate`. `CoverRect` sigue siendo solo visual y se etiqueta como
tal; la vista previa de redacción usa color, doble trazo y el texto
`REDACCIÓN`.

## Estado de implementación

- [x] **Fase 0:** ADR, barra contextual de edición, aviso WIP y librería de
  escritura (`lopdf` MIT) verificada.
- [x] **Fase 1:** `woffices-core::edit` y `woffices-pdf-edit` con
  `CoverRect`/`AddText`/`InsertImage`, editor en línea, estilos, guardado
  atómico a copia nueva y rechazo de `source == target`.
- [x] **Fase 2:** codificación (`/WinAnsiEncoding`, `/MacRomanEncoding`,
  `/Differences`, `/ToUnicode`), arrays `TJ`/*kerning* y `Form XObjects`.
- [x] **Fase 3:** vista previa en vivo de PDFium de 1 página en memoria
  (`extract_single_page_doc` + `PreviewDocCache`).
- [x] **Fase 4:** editor por bloques/párrafos (`TextBox`), resaltado
  interactivo (`/Highlight`), notas adhesivas (`/Text`), operaciones de página
  (`Rotate`, `Delete`, `Reorder`, `InsertBlank`), respaldo `.bak` opcional
  (manteniendo **Guardar copia…** por defecto), diálogo de cierre con cambios
  sin guardar y redacción acotada (`RedactRect`).
- [x] **Fase 5:** extracción de rango de páginas (`extract_pages`), unión de
  múltiples PDFs (`merge_pdfs`), lectura/edición/borrado de anotaciones
  guardadas (`/Annots` + pestaña lateral **Notas**).
- [x] **Endurecimiento de fuentes (en curso, WIP):** comentarios/bytes no UTF-8
  y rangos hasta `1 024` en `/ToUnicode`, `FontEncoding::raw_two_byte()` para
  `Type0` sin mapa, sub-arreglos `/W` indirectos y redacción glifo a glifo de
  2 bytes en `Type0/CID` horizontales con `DescendantFonts`. Además, las fuentes
  `Type3`, `Type0` `Identity-V` o sin `DescendantFonts` y con longitud de código
  inesperada solo abortan la redacción cuando su envolvente conservadora
  interseca el área redactada (evitando falsos bloqueos si viven fuera del área,
  manteniendo el rechazo estricto al tocarla).
- [x] **Reescritura nativa `cm` y aplanado opcional (backend):**
  `EditOperation::TransformImage` ya transforma operadores `Do` de imágenes
  existentes sin pérdida, y `woffices-pdf-edit::flatten_annotations` (con
  respaldo `.bak` opcional) aplana `/Highlight` (`/BM /Multiply` + `/CA`) y
  marcadores `/Text` en el content stream preservando `/Widget` y `/Link`.
  La integración en UI del botón de aplanado queda opcional.

La etiqueta **WIP** permanece visible en la interfaz y en las notas de versión
mientras se validan más PDFs reales con fuentes subset / `Type0` / `Type3` e
imágenes inline (`BI` sigue bloqueándose de forma conservadora porque `lopdf`
0.34 no expone un parser binario dedicado de `BI..ID..EI`).

## Plan de fases

- **Fase 0:** este ADR + elección de librería de escritura (licencia verificada).
- **Fase 1:** `woffices-core` (tipos/errores de edición) + `woffices-pdf-edit`
  (CoverRect/AddText/InsertImage, guardado atómico a copia nueva) + pruebas.
- **Fase 2:** modo edición en UI (selección, herramientas, vista previa,
  deshacer/rehacer, Guardar copia).
- **Fase 3:** resaltado, notas, operaciones de página (rotar/borrar/reordenar) e
  integración con biblioteca.
- **Fase 4:** aplanado opcional, robustez de fuentes, evaluación de redacción
  real.

## Alternativas

- **Reescritura de content streams (edición real del texto):** descartada para
  MVP por fragilidad (fuentes subset, kerning, sin reflujo, PDFs complejos).
  Solo viable como mejora acotada para casos simples.
- **MuPDF como motor principal de edición:** descartado por ahora por impacto de
  licencia (AGPL/comercial) en distribución; se reevalúa solo si el overlay no
  cubre un caso crítico.
- **Convertir a modelo editable y regenerar PDF:** descartado por pérdida de
  fidelidad y coste muy alto.
- **Guardar anotaciones solo en el catálogo (sidecar) sin tocar el PDF:**
  útil como complemento, pero no cumple “entregar un PDF editado”; puede
  considerarse como formato de trabajo futuro.
