//! Núcleo puro de Woffices Docs.
//!
//! Este crate define tipos, reglas y errores de dominio. No conoce egui,
//! SQLite, Tantivy ni PDFium: esas dependencias viven en los adaptadores.

pub mod document;
pub mod error;
pub mod metadata;
pub mod page;
pub mod theme;

pub use document::{DocumentId, DocumentStatus};
pub use error::CoreError;
pub use metadata::DocumentMetadata;
pub use page::{DocumentInfo, PageSize, RasterImage, RenderedPage};
pub use theme::{ReaderTheme, RenderQuality};
