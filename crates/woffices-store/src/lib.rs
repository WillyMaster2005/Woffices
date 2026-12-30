//! Almacén local del catálogo.
//!
//! M1 usa `redb` como backend puro en Rust (ver ADR-0011). El contrato
//! conceptual sigue el esquema descrito en `05-datos-y-configuracion.md`.
//!
//! El esquema evoluciona con pasos versionados (`migrations`): abrir el
//! catálogo aplica los pendientes y deja `meta.schema_version` al día en la
//! misma transacción que los datos.

#![cfg_attr(test, allow(clippy::expect_used, clippy::unwrap_used, clippy::panic))]

pub mod backup;
pub mod error;
mod migrations;
pub mod schema;
pub mod texts;

pub use backup::{
    BACKUP_VERSION, BackupImportReport, BookmarkBackup, CatalogBackup, DocumentBackup,
    ReadingStateBackup, decode_backup_json, encode_backup_json,
};
pub use error::StoreError;
pub use schema::{
    CatalogStore, DocumentRecord, DuplicateGroup, ReadingStateRecord, ReadingStatsRecord,
    SCHEMA_VERSION,
};
pub use texts::{OcrJobRecord, TextStatsRecord, TextStore};
