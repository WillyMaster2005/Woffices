use std::path::PathBuf;

use thiserror::Error;

/// Errores del almacén local.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum StoreError {
    #[error("no se pudo abrir la base de datos «{path}»: {detail}")]
    Open { path: PathBuf, detail: String },

    #[error("no se pudo iniciar una transacción: {0}")]
    Transaction(String),

    #[error("no se pudo confirmar la transacción: {0}")]
    Commit(String),

    #[error("no se pudo leer/escribir la tabla «{table}»: {detail}")]
    Table { table: &'static str, detail: String },

    #[error("no se pudo serializar el registro: {0}")]
    Encode(String),

    #[error("no se pudo leer el registro: {0}")]
    Decode(String),

    #[error("no se pudo migrar el catálogo a la versión {version}: {detail}")]
    Migration { version: u32, detail: String },

    #[error(
        "la base de datos fue creada por una versión más reciente (encontrada {found}, soportada {supported})"
    )]
    NewerSchema { found: u32, supported: u32 },

    #[error(
        "el respaldo fue creado por una versión no compatible (encontrada {found}, soportada {supported})"
    )]
    UnsupportedBackupVersion { found: u32, supported: u32 },
}

/// Envuelve un fallo de redb indicando la tabla afectada.
pub(crate) fn table_error(table: &'static str, error: impl std::fmt::Display) -> StoreError {
    StoreError::Table {
        table,
        detail: error.to_string(),
    }
}
