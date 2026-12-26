use thiserror::Error;

/// Errores de dominio. Los adaptadores tienen sus propios tipos y los
/// convierten en mensajes accionables para la UI.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum CoreError {
    #[error("no se encontró el documento «{0}»")]
    DocumentNotFound(String),
    #[error("la consulta no es válida: {0}")]
    InvalidQuery(String),
    #[error("«{value}» no es un estado de documento válido")]
    InvalidStatus { value: String },
    #[error("rango de impresión no válido: {0}")]
    InvalidPrintRange(String),
}
