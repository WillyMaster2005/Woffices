# ADR-0023 — Vista dividida del lector (`Split View`)

**Estado:** Aceptada · **Fecha:** 2026-12-31

## Contexto

Los usuarios necesitan comparar dos versiones de un mismo documento (contratos, informes, tesis) o consultar dos páginas distintas del mismo PDF (teoría y ejercicios, índice y capítulo) lado a lado, con scroll independiente o sincronizado opcional.

La arquitectura actual ([ADR-0021](0021-aislamiento-pdfium-proceso-hijo.md)) y `AGENTS.md` §4–§5 exigen:
- *Un documento, una instancia de PDFium, un escritor por recurso.*
- Cero `unsafe` fuera de `woffices-pdf`, cero red/telemetría y sin runtime async.
- Reutilizar el motor unificado `ScrollSpring` y mantener el impacto en RAM/CPU en cero cuando la vista dividida no está abierta.

## Decisión

Implementar la vista dividida del lector (`SplitPaneState`) con dos modos bajo una misma UI en `woffices-ui::reader::split`:

1. **Mismo PDF (`SplitSource::SameDocument`):** reutiliza el worker `--pdf-worker` primario y las cachés ya cargadas (`page_sizes`, `page_views`, `page_texts`). Solo mantiene su propio `RowLayout`, `zoom`, `scroll_offset`, `desired_scroll_offset` y `ScrollSpring` (0 MB extra de PDFium).
2. **Otro PDF (`SplitSource::External`):** únicamente cuando la ruta derecha difiere de la izquierda se lanza un **segundo proceso hijo `--pdf-worker` perezoso** (con su propio hilo puente `pdf-resp-wakeup` y cierre limpio al desactivar la vista dividida o volver a `SameDocument`).
3. **Scroll sincronizado por desfase (`sync_delta_y`):** al activar la sincronización se almacena `right_y - left_y`, de forma que dos versiones con portada o páginas extra conservan su alineación relativa al desplazar cualquiera de los dos paneles.
4. **Alcance v1:** el panel derecho es de lectura (selección/copia de texto, zoom, paginación, scroll independiente o sincronizado y tema de papel compartido con el lector). Las herramientas de edición y el modo presentación (`F5`) actúan sobre el panel izquierdo.

## Consecuencias

- **Positivas:** cero coste en arranque y lectura normal; aislamiento total de PDFium en modo dos PDFs; dos lienzos `render_canvas` coexisten con IDs `egui` aislados por `ui.id()`.
- **Negativas:** mientras hay dos PDFs distintos abiertos simultáneamente, existen dos procesos hijo `--pdf-worker` (más RAM proporcional al segundo documento).
- **Mitigaciones:** creación perezosa del worker secundario y liberación inmediata al cerrar el panel derecho o regresar a modo `SameDocument`.

## Alternativas

- **Dos documentos abiertos en la misma instancia PDFium:** descartada porque complica la cancelación por generación/`visible_range` y contradice la invariante *un documento, una instancia de PDFium*.
- **Forzar siempre el mismo número de página al sincronizar:** descartada porque falla cuando una versión tiene portada, índice o páginas añadidas; el desfase `sync_delta_y` resuelve ambos casos.
