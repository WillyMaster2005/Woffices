//! Motor de búsqueda full-text local para Woffices Docs (M2).
//!
//! Indexa una entrada por página en Tantivy (`SearchIndex`) sin almacenar el
//! cuerpo del documento y ofrece un parser de consultas (`parse_query`) con
//! soporte de frases exactas y filtros (`tag:`, `is:`, `after:`, `before:`,
//! `path:`).

#![cfg_attr(test, allow(clippy::expect_used, clippy::unwrap_used, clippy::panic))]

pub mod error;
pub mod index;
pub mod query;

pub use error::{QueryError, SearchError};
pub use index::{SearchHit, SearchIndex};
pub use query::{IsFilter, MAX_QUERY_CHARS, MAX_QUERY_TERMS, ParsedQuery, parse_query};
