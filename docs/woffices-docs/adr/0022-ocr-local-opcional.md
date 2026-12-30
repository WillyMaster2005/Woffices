# ADR-0022 — OCR local opcional (`woffices-ocr`)

**Estado:** Aceptada · **Fecha:** 2026-12-30

## Contexto

Woffices Docs ya detecta documentos escaneados (`Sin texto`, `RF-CAT-05`) cuando una página o documento no contiene capa de texto útil (`< 100` caracteres totales o `> 90 %` de páginas con `< 20` caracteres). Para hacerlos buscables y exportables sin violar el principio *local-first* ni inflar el binario/instalador con modelos pesados o bibliotecas C/C++, se requiere un diseño de OCR offline, eficiente, reanudable y compatible con las fronteras hexagonales del workspace.

## Decisión

1. **Nuevo adaptador aislado `crates/woffices-ocr`:** depende únicamente de `woffices-core`, `thiserror` y (en Windows) la crate `windows` ya presente en `Cargo.lock` (`0.58`). Sin red, sin `redb`/`egui`/`PDFium` y sin bloques `unsafe` (las llamadas WinRT de `Windows.Media.Ocr` se ejecutan en Rust seguro usando `DataWriter` → `DetachBuffer` → `SoftwareBitmap::CreateCopyFromBuffer(Gray8)` → `OcrEngine::RecognizeAsync().get()`).
2. **Motor dual tras un enum `OcrBackend` (`Auto`, `Windows`, `Tesseract`):**
   - **`Windows.Media.Ocr` (predeterminado en Windows 10/11):** 0 MB adicionales en `woffices.exe`, MSI o ZIP, usando los paquetes de idioma instalados en Windows.
   - **`tesseract.exe` externo opcional:** sin embeberlo en el instalador. Se detecta en `PATH` / ruta estándar o ruta configurada por el usuario, ejecutándose como subproceso aislado (`CREATE_NO_WINDOW`, `BELOW_NORMAL_PRIORITY_CLASS`, timeout por página) alimentado con **PGM binario `P5` por `stdin`** y leyendo UTF-8/TSV por `stdout` (cero archivos temporales en disco).
3. **Pipeline óptimo en `Gray8` a `200 DPI` (configurable `150 / 200 / 300`):**
   - Reutiliza el pool en segundo plano `--pdf-worker` (`woffices-pdf`) mediante `RenderRequest::RenderOcrPage`, que mantiene cacheado el último `PdfDocument` abierto para no reparsear el PDF en cada folio.
   - Omite páginas que ya tienen `>= 20` caracteres nativos (`SCANNED_SPARSE_PAGE_CHARS`).
   - Convierte a `Gray8` dentro del worker PDFium (~3.87 MB en A4 a 200 DPI, 4× menor que RGBA y por debajo del umbral de memoria compartida de 4 MiB).
4. **Nivel A primero y persistencia reanudable:**
   - **No modifica el PDF original.** Los resultados por página se guardan primero en `ocr_staging` y el checkpoint en `ocr_jobs` dentro de `texts.redb` (comprimidos con LZ4).
   - Al completar el documento se promueven atómicamente a `page_texts` (conservando texto nativo en páginas mixtas), se actualiza `catalog.redb` (`scanned = false`, `text_source = Ocr`, `ocr_engine`, `ocr_lang`) y se re-indexa en `Tantivy`.
   - Fase 2 (Nivel B opcional): **Guardar copia con OCR…** en `woffices-pdf-edit` con capa de texto invisible (`3 Tr`).
5. **Concurrencia explícita sin runtime async:** un único hilo dedicado (`woffices-ocr`) en `apps/woffices` con canales `mpsc`, pausa/reanudación y cancelación cooperativa por `AtomicBool`. Desactivado en automático por defecto hasta que el usuario lo lance o active `auto_queue_scanned` en **Ajustes → Índice**.

## Consecuencias

- **Positivas:** cero peso extra en distribución, cero `unsafe` adicional, cero archivos temporales, recuperación ante cancelación/cierre y sin tocar PDFs originales.
- **Negativas:** `Windows.Media.Ocr` depende de los idiomas instalados en Windows y puede rendir menos que Tesseract 5 en escaneos inclinados; los usuarios que necesiten máxima precisión pueden instalar Tesseract por su cuenta y elegirlo en **Ajustes → Índice**.
- **Fronteras:** `scripts/check-boundaries.ps1` incluye `woffices-ocr` entre los adaptadores permitidos y mantiene `unsafe` restringido exclusivamente a `woffices-pdf`.
