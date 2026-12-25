use std::path::PathBuf;

use thiserror::Error;

/// Errores del descubrimiento e importación.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum ImportError {
    #[error("no se pudo recorrer «{path}»: {source}")]
    Walk {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("no se pudo leer los metadatos de «{path}»: {source}")]
    Metadata {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("no se pudo leer «{path}» para calcular el hash: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("«{0}» no es una carpeta válida")]
    NotADirectory(PathBuf),

    #[error("no se pudo iniciar la vigilancia de carpetas: {0}")]
    Watch(String),
}
