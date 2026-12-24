use std::path::PathBuf;

use thiserror::Error;

/// Errores del adaptador de edición/escritura de PDF.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum PdfEditError {
    #[error("no se pudo leer el PDF origen {path}: {detail}")]
    Read {
        path: PathBuf,
        #[source]
        detail: lopdf::Error,
    },

    #[error("no se pudo guardar el PDF editado {path}: {detail}")]
    Save {
        path: PathBuf,
        #[source]
        detail: lopdf::Error,
    },

    #[error("la página {page} no existe en el documento")]
    MissingPage { page: usize },

    #[error("la página {page} no tiene tamaño de página (MediaBox)")]
    MissingPageSize { page: usize },

    #[error("la operación de edición no es válida: {detail}")]
    InvalidOperation { detail: String },

    #[error("no se pudo interpretar el contenido de la página {page}: {detail}")]
    ContentDecode { page: usize, detail: lopdf::Error },

    #[error("la redacción de la página {page} no puede garantizarse: {detail}")]
    UnsupportedRedaction { page: usize, detail: String },

    #[error("no se pudo editar el texto nativo de la página {page}: {detail}")]
    UnsupportedTextEdit { page: usize, detail: String },

    #[error("no se pudo escribir el archivo temporal {path}: {detail}")]
    TempWrite {
        path: PathBuf,
        #[source]
        detail: std::io::Error,
    },

    #[error("no se pudo reemplazar el archivo destino {path}: {detail}")]
    Persist {
        path: PathBuf,
        #[source]
        detail: std::io::Error,
    },
}
