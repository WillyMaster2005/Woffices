//! Almacén local del catálogo.
//!
//! M1 usa `redb` como backend puro en Rust (ver ADR-0011). El contrato
//! conceptual sigue el esquema descrito en `05-datos-y-configuracion.md`.

#![cfg_attr(test, allow(clippy::expect_used, clippy::unwrap_used, clippy::panic))]

pub mod error;
pub mod schema;

pub use error::StoreError;
pub use schema::{CatalogStore, DocumentRecord, ReadingStateRecord};
