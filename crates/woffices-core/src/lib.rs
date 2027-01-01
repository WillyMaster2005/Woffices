//! Núcleo puro de Woffices Docs.
//!
//! Este crate define tipos, reglas y errores de dominio. No conoce egui,
//! `redb`, Tantivy ni PDFium: esas dependencias viven en los adaptadores.

#![cfg_attr(test, allow(clippy::expect_used, clippy::unwrap_used, clippy::panic))]

pub mod document;
pub mod edit;
pub mod error;
pub mod fonts;
pub mod metadata;
pub mod page;
pub mod paths;
pub mod print;
pub mod query;
pub mod text;
pub mod theme;

pub use document::{Collection, DocumentId, DocumentStatus, UserBookmark};
pub use edit::{
    EditDraft, EditOperation, EditableTextBlock, ImageLayer, MarkupKind, PdfColor, PdfFontFamily,
    PdfListKind, PdfRect, PdfTextAlign, PdfTextScript, ReplacementImage, TextBoxEdit, TextSpan,
    TextSpanStyle, ZOrderAction, apply_style_to_char_range, clean_pdf_font_name,
    estimate_text_width, estimate_text_width_with_tracking, group_page_text_blocks,
    style_at_char_range, sync_text_spans, toggle_list_prefix, wrap_styled_lines,
    wrap_styled_lines_with_tracking, wrap_text_lines, wrap_text_lines_with_tracking,
};
pub use error::CoreError;
pub use fonts::{
    EmbeddedFontRef, TtfMetrics, embedded_font_by_postscript_name, embedded_font_bytes,
    embedded_font_metrics,
};
pub use metadata::DocumentMetadata;
pub use page::{
    AnnotationKind, DocumentInfo, OutlineItem, PageAnnotation, PageObject, PageObjectKind,
    PageObjects, PageSize, PageText, RasterImage, RenderedPage, RenderedTile, SystemFontHint,
    TextBlock, TextChar, TextHit, TextPoint, TextSelection, TextStyle, TileRect,
};
pub use paths::strip_verbatim_prefix;
pub use print::{
    MAX_PRINT_PAGES, PrintDuplex, PrintJob, PrintOrientation, PrintRangeMode, PrintScale,
    PrinterInfo, parse_page_ranges,
};
pub use query::{
    DocumentFilter, DocumentScope, QueryDocument, SearchField, SortKey, folder_contains_document,
    normalize_folder_key,
};
pub use text::{
    DEFAULT_SNIPPET_CHARS, ExtractedDocument, ExtractedPage, MAX_PAGE_TEXT_BYTES, OCR_DEFAULT_DPI,
    OCR_MAX_DPI, OCR_MIN_DPI, OcrJobStatus, OcrPageResult, OcrWord, SCANNED_MIN_TOTAL_CHARS,
    SCANNED_SPARSE_PAGE_CHARS, TextSnippet, TextSource, build_snippet, clamp_ocr_dpi,
    find_in_ocr_words, is_scanned_document, normalize_page_text, ocr_words_to_page_text,
};
pub use theme::{
    AccentPreset, ReaderTheme, RenderQuality, approx_unmap_rgb_from_reader_theme,
    map_rgb_for_reader_theme,
};
