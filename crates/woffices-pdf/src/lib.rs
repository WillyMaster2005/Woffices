//! Adaptador de PDFium.
//!
//! Es el único crate autorizado a tocar FFI. La instancia de PDFium y el
//! documento abierto viven en un hilo propietario; el resto del programa solo
//! ve mensajes y píxeles propiedad de Rust.

#![cfg_attr(test, allow(clippy::expect_used, clippy::unwrap_used, clippy::panic))]

pub mod engine;
pub mod error;
pub mod filters;

pub use engine::{PdfEngine, RenderRequest, RenderResponse, spawn_render_worker};
pub use error::PdfError;
pub use filters::apply_page_theme;
