//! Núcleo puro de Woffices Docs.
//!
//! Este crate define tipos, reglas y errores de dominio. No conoce egui,
//! SQLite, Tantivy ni PDFium: esas dependencias viven en los adaptadores.

pub mod document;
pub mod edit;
pub mod error;
pub mod metadata;
pub mod page;
pub mod paths;
pub mod query;
pub mod text;
pub mod theme;

pub use document::{DocumentId, DocumentStatus};
pub use edit::{
    EditDraft, EditOperation, EditableTextBlock, PdfColor, PdfFontFamily, PdfRect, PdfTextAlign,
    TextBoxEdit, TextSpan, TextSpanStyle, estimate_text_width, group_page_text_blocks,
    sync_text_spans, wrap_styled_lines, wrap_text_lines,
};
pub use error::CoreError;
pub use metadata::DocumentMetadata;
pub use page::{
    AnnotationKind, DocumentInfo, OutlineItem, PageAnnotation, PageObject, PageObjectKind,
    PageObjects, PageSize, PageText, RasterImage, RenderedPage, SystemFontHint, TextBlock,
    TextChar, TextHit, TextPoint, TextSelection, TextStyle,
};
pub use paths::strip_verbatim_prefix;
pub use query::{
    DocumentFilter, DocumentScope, QueryDocument, SearchField, SortKey, folder_contains_document,
    normalize_folder_key,
};
pub use text::{
    DEFAULT_SNIPPET_CHARS, ExtractedDocument, ExtractedPage, MAX_PAGE_TEXT_BYTES, TextSnippet,
    build_snippet, is_scanned_document, normalize_page_text,
};
pub use theme::{AccentPreset, ReaderTheme, RenderQuality};
