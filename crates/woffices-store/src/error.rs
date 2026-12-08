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

    #[error(
        "la base de datos fue creada por una versión más reciente (encontrada {found}, soportada {supported})"
    )]
    NewerSchema { found: u32, supported: u32 },
}
