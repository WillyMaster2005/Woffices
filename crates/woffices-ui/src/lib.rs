//! Tema y componentes de Woffices Docs.
//!
//! La UI no conoce adaptadores ni `std::fs`: recibe datos y envía comandos.

#![cfg_attr(test, allow(clippy::expect_used, clippy::unwrap_used, clippy::panic))]

pub mod library;
pub mod reader;
pub mod theme;

pub use library::{
    LibraryAction, LibraryDocument, LibraryFilter, LibraryMode, LibraryView, render_library,
};
pub use reader::{
    CanvasOutput, PAGE_GAP, PAGE_INPUT_ID, PageView, ToolbarAction, render_canvas,
    render_empty_state, render_outline, render_toolbar,
};
pub use theme::{Theme, reader_theme_label};
