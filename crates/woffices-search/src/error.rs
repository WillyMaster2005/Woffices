//! Errores del parser de consultas y del índice Tantivy.

use std::path::PathBuf;

use thiserror::Error;

/// Error sintáctico o de validación en una consulta escrita por el usuario.
///
/// Estos fallos no son errores fatales del sistema: la interfaz los presenta
/// como ayuda contextual junto al buscador (`09-roadmap.md` §5).
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum QueryError {
    /// La consulta supera el límite de 256 caracteres.
    #[error("la consulta supera el máximo de {max} caracteres (tiene {found})")]
    TooLong {
        /// Longitud medida en caracteres.
        found: usize,
        /// Máximo permitido.
        max: usize,
    },

    /// La consulta contiene más de 16 términos o filtros.
    #[error("la consulta tiene demasiados términos (máximo {max}) en la posición {position}")]
    TooManyTerms {
        /// Máximo permitido.
        max: usize,
        /// Índice de byte aproximado donde se superó el tope.
        position: usize,
    },

    /// Un filtro lleva dos puntos sin valor (`tag:`, `after:`).
    #[error("falta el valor del filtro «{filter}:» en la posición {position}")]
    EmptyFilterValue {
        /// Nombre del filtro.
        filter: String,
        /// Posición de inicio del filtro en la consulta.
        position: usize,
    },

    /// Valor no reconocido en `is:`.
    #[error(
        "filtro «is:{value}» desconocido en la posición {position} (usa favorite, unread, read, missing, failed o scanned)"
    )]
    UnknownIsValue {
        /// Valor recibido.
        value: String,
        /// Posición en la consulta.
        position: usize,
    },

    /// Fecha inválida en `after:` o `before:` (se exige `AAAA-MM-DD`).
    #[error("fecha «{value}» inválida en la posición {position} (usa el formato AAAA-MM-DD)")]
    InvalidDate {
        /// Cadena recibida.
        value: String,
        /// Posición en la consulta.
        position: usize,
    },
}

/// Errores operativos del motor de búsqueda.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum SearchError {
    /// No se pudo preparar o abrir el directorio del índice.
    #[error("no se pudo abrir el índice en «{path}»: {source}")]
    Open {
        /// Ruta del directorio del índice.
        path: PathBuf,
        /// Causa subyacente de E/S.
        #[source]
        source: std::io::Error,
    },

    /// La consulta del usuario no es válida.
    #[error("{0}")]
    Query(#[from] QueryError),

    /// Fallo interno de Tantivy al indexar, confirmar o buscar.
    #[error("error en el motor de índice Tantivy: {0}")]
    Tantivy(#[from] tantivy::TantivyError),

    /// Error de sistema de archivos durante una reconstrucción atómica.
    #[error("fallo de disco al actualizar el índice en «{path}»: {source}")]
    Io {
        /// Ruta afectada.
        path: PathBuf,
        /// Error del sistema operativo.
        #[source]
        source: std::io::Error,
    },

    /// El cerrojo del escritor quedó envenenado tras un pánico previo.
    #[error("el escritor del índice quedó bloqueado tras un fallo previo")]
    WriterPoisoned,
}
