use std::path::PathBuf;

use thiserror::Error;

/// Errores de codificación de texto respecto a la tabla de la fuente original.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub(crate) enum CodecError {
    #[error("el carácter '{ch}' no existe en la codificación de la fuente original")]
    UnencodableSimpleChar { ch: char },

    #[error("el carácter '{ch}' no está incluido en el subconjunto /ToUnicode de la fuente")]
    UnencodableToUnicodeChar { ch: char },

    #[error("la fuente Type0/CID sin /ToUnicode no permite recodificar texto")]
    ReadOnlyType0,

    #[error("{0}")]
    NativeReplaceUnsupported(&'static str),
}

/// Errores de reescritura segura al redactar un operador de texto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub(crate) enum RewriteError {
    #[error("la fuente Type0/CID vertical no puede redactarse con seguridad")]
    VerticalType0,

    #[error("la fuente Type0/CID sin DescendantFonts no puede redactarse con seguridad")]
    Type0MissingDescendant,

    #[error(
        "la fuente Type0/CID con longitud de código distinta de 2 no puede redactarse con seguridad"
    )]
    Type0UnexpectedCodeLen,

    #[error("cadena Type0/CID con número impar de bytes; se aborta la redacción")]
    OddType0Bytes,

    #[error("ancho de glifo no disponible")]
    MissingGlyphWidth,

    #[error("la fuente Type3 tiene procedimientos de glifo bajo el área; usa una fuente normal")]
    Type3UnderRedaction,
}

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
