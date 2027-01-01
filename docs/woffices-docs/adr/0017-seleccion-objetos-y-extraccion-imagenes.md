# ADR-0017 — Selección de objetos e imágenes y extracción de imágenes

**Estado:** Aceptada (parcial: objetos de solo lectura integrados en `woffices-pdf`) — **Fecha:** 2026-12-22 (actualizado: 2027-01-01)

> **Estado real (`v0.18.0`):** `PageObjectKind`, `PageObject` y `PageObjects` ya están integrados y cableados desde `woffices-pdf/src/engine.rs` hacia el lienzo y selección de objetos.

## Contexto

El lector ya permite seleccionar texto (`TextSelection`/`PageText`) y pintar su sombreado sobre el canvas. Las operaciones de edición (ADR-0016) actúan sobre rectángulos: cubrir (`CoverRect`) y redactar (`RedactRect`) se calculan desde la selección de texto.

Los usuarios piden dos cosas relacionadas:

1. Que las fotos, imágenes y objetos no textuales también se “sombreen” al seleccionarlos.
2. Una opción para extraer fotos/imágenes (o similares) de los PDF.

Hoy no existe un modelo de objetos de página en `core`, ni extracción de imágenes en `woffices-pdf`. La selección es exclusivamente por caracteres de texto.

## Decisión

Añadir soporte de **objetos de página de solo lectura** y una **selección de objetos** separada de la selección de texto, manteniendo la arquitectura hexagonal y las restricciones del proyecto.

### 1. Modelo de dominio (`woffices-core`)

Tipos puros, sin dependencia de PDFium/lopdf:

- `PageObjectKind`: `Image`, `FormXObject`, `Path`, `Shading`, `Other`.
- `PageObject`: índice local estable dentro de la página, `kind`, `bounds: PdfRect` (puntos PDF, origen arriba-izquierda, misma convención que `TextChar`).
- `PageObjects`: lista por página.
- `ObjectSelection`: página + rectángulo de marquesina + índices/objetos seleccionados (o rectángulos seleccionados). No sustituye a `TextSelection`.

Regla: el sombreado de objeto usa el mismo lenguaje visual que la selección existente (color de acento translúcido) pero con forma de objeto completo (rectángulo del bounds) y etiqueta de conteo; nunca solo color.

### 2. Lectura de objetos (`woffices-pdf`, único FFI)

Nueva operación del motor/worker: listar objetos de página visibles.

- Implementación con `pdfium-render`: `page.objects()`; clasificar por tipo; obtener bounds transformados y convertir a convención UI (top-left).
- Para imágenes, exponer también metadatos útiles (tamaño en píxeles, índice/identidad local) y una ruta de extracción.
- La enumeración se ejecuta en el worker PDFium existente (ADR-0007), con cache por página en la app como ya ocurre con `page_texts`.

No se añade `unsafe` ni FFI fuera de `woffices-pdf`.

### 3. UX de selección

- **Selección de texto**: sin cambios.
- **Selección de objetos (nueva)**: marquesina rectangular (arrastre) sobre la página; al soltar se sombrean los objetos cuyo bounds intersecta la marquesina.
- Gesto inicial propuesto: arrastrar con `Alt` (o modo explícito de herramienta “Seleccionar objeto”) para no romper la selección de texto. La decisión final de gesto se valida en UI.
- El panel/estado muestra “N objeto(s) seleccionado(s)” / “N imagen(es) seleccionada(s)”.
- `Esc` limpia selección de objetos; clic vacío limpia.

Alcance inicial: **imágenes** primero (`Image`). `Path`/`Shading`/`FormXObject` se listan solo cuando su bounds sea fiable; si no, se excluyen del sombreado seleccionable.

### 4. Extracción de imágenes

Nueva acción: “Extraer imagen…” (objeto seleccionado) y “Extraer imágenes de la página…”.

- Fuente: bitmap de imagen desde PDFium (`get_raw_bitmap`/imagen procesada), normalizada a RGBA.
- Salida: archivo nuevo, por defecto PNG, mediante codificador Rust puro con licencia compatible (MIT/Apache-2.0/BSD). La dependencia se añade solo si pasa revisión de licencia y se justifica.
- Ubicación: diálogo “Guardar como…” / carpeta elegida por el usuario; nombre por defecto `<nombre-pdf> - p<N> - imagen <M>.png`.
- Nunca sobrescribe el PDF original ni archivos existentes sin confirmación explícita.
- Sin red, sin telemetría.

Fuera del MVP de esta fase: extracción de vectores como SVG; extracción de Form XObject como recurso editable. Alternativa futura: “Exportar objeto como imagen (raster)” renderizando la región.

### 5. Integración con edición

- “Cubrir objeto” crea `CoverRect` con el bounds del objeto.
- “Redactar objeto/imagen” crea `RedactRect`; solo se permite cuando el motor puede garantizar el resultado (imagen completamente cubierta). Los casos inseguros fallan con error explícito, como ya hace la redacción actual.
- “Extraer imagen” no modifica el PDF.

## Consecuencias

- Positivas:
  - La selección deja de ser solo textual y cubre el caso real de fotos/imágenes.
  - La extracción reutiliza PDFium y no requiere servicio externo.
  - El modelo separa texto/objeto y evita romper copiar texto.
- Negativas:
  - Más estado por página (texto + objetos + selección de objetos).
  - Los bounds de objetos PDF pueden ser complejos (rotación, clip, Form XObject, inline images).
  - Añadir codificación PNG puede introducir una dependencia nueva (requiere revisión de licencia).
- Mitigaciones:
  - Empezar por `Image` con bounds fiables; excluir objetos ambiguos.
  - Cache y carga lazy por página en worker.
  - Pruebas con PDFs con imagen embebida, imagen rotada, página rotada y objeto parcialmente visible.
  - Si un objeto no puede identificarse con seguridad, no se ofrece como redactable/extractable; se muestra mensaje claro.

## Plan de implementación

- [ ] **Fase A (modelo + lectura):** tipos en `woffices-core`, listado de objetos en `woffices-pdf`, request/response en worker, cache en app, pruebas.
- [ ] **Fase B (selección visual):** marquesina + sombreado de objetos + contador de selección en UI; atajo/gesto documentado.
- [ ] **Fase C (extracción):** extraer imagen seleccionada/página a PNG con “Guardar como…”, toast y prueba de archivo.
- [ ] **Fase D (edición):** cubrir/redactar objeto seleccionado reutilizando `CoverRect`/`RedactRect`.
- [ ] **Fase E (ampliación):** objetos no imagen (vector/Form XObject) y “exportar como imagen (raster)”.

## Criterios de aceptación

- Una imagen visible en una página puede seleccionarse y queda sombreada con contorno/etiqueta visible.
- La selección de texto existente sigue funcionando.
- “Extraer imagen…” guarda un PNG válido en la ruta elegida y no modifica el PDF origen.
- “Redactar imagen” solo guarda copia cuando la imagen queda completamente cubierta; en caso inseguro falla sin escribir salida.
- `cargo fmt`, `clippy -D warnings` y `cargo test --workspace` pasan.
- Sin `unsafe` nuevo fuera de `woffices-pdf`; sin red/telemetría.

## Alternativas

- **Extender `TextSelection` para incluir objetos:** descartado para el MVP porque mezcla rangos de texto con objetos discretos y complica copiar/buscar/redactar.
- **Usar solo `lopdf` para localizar imágenes:** útil para escritura/redacción, pero no da la misma geometría de página renderizada que PDFium; se reserva como apoyo.
- **Renderizar recorte de pantalla de la región:** simple para “extraer”, pero pierde el bitmap original y no sirve para selección precisa de objeto.
