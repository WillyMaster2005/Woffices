//! Núcleo puro de Woffices Docs.
//!
//! Este crate define tipos, reglas y errores de dominio. No conoce egui,
//! SQLite, Tantivy ni PDFium: esas dependencias viven en los adaptadores.

pub mod document;
pub mod error;
pub mod metadata;
pub mod page;
pub mod paths;
pub mod query;
pub mod theme;

pub use document::{DocumentId, DocumentStatus};
pub use error::CoreError;
pub use metadata::DocumentMetadata;
pub use page::{
    DocumentInfo, PageSize, PageText, RasterImage, RenderedPage, TextChar, TextHit, TextPoint,
    TextSelection,
};
pub use paths::strip_verbatim_prefix;
pub use query::{DocumentFilter, DocumentScope, QueryDocument, SearchField, SortKey};
pub use theme::{ReaderTheme, RenderQuality};
