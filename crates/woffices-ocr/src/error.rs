//! Tipos de error para el adaptador OCR local.

use thiserror::Error;

/// Error producido al descubrir motores OCR o reconocer texto en una página.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum OcrError {
    /// No hay ningún motor OCR utilizable en el equipo.
    #[error("no hay ningún motor OCR disponible en este equipo")]
    NoEngineAvailable,
    /// El idioma solicitado no está instalado en el motor seleccionado.
    #[error("el idioma OCR '{0}' no está disponible")]
    LanguageUnavailable(String),
    /// El buffer `Gray8` no coincide con las dimensiones indicadas.
    #[error("imagen OCR inválida: {0}")]
    InvalidImage(String),
    /// La imagen excede el tamaño máximo permitido por el motor OCR.
    #[error("imagen OCR demasiado grande ({width}x{height}; máximo {max_dimension}px)")]
    ImageTooLarge {
        /// Ancho de la imagen en píxeles.
        width: u32,
        /// Alto de la imagen en píxeles.
        height: u32,
        /// Límite por lado reportado por el motor.
        max_dimension: u32,
    },
    /// El subproceso OCR superó el tiempo máximo configurado para la página.
    #[error("el proceso OCR excedió el límite de {seconds}s")]
    Timeout {
        /// Segundos transcurridos antes de cancelar el proceso.
        seconds: u64,
    },
    /// El ejecutable externo OCR devolvió error o falló al arrancar.
    #[error("falló el proceso OCR externo: {0}")]
    ProcessFailed(String),
    /// Error reportado por el motor OCR del sistema operativo.
    #[error("error del motor OCR: {0}")]
    Backend(String),
}
