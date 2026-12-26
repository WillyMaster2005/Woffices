use thiserror::Error;

/// Errores del adaptador PDFium. El mensaje está pensado para la barra de
/// estado; el detalle técnico se conserva en `source` cuando existe.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum PdfError {
    #[error("no se pudo inicializar el motor PDFium: {0}")]
    Init(String),
    #[error("no se pudo abrir el documento: {0}")]
    Open(String),
    #[error("no se pudo leer la página {page}: {detail}")]
    Page { page: usize, detail: String },
    #[error("no hay ningún documento abierto")]
    NoDocument,
    #[error("la página {page} está fuera de rango (total {total})")]
    PageOutOfRange { page: usize, total: usize },
    #[error("no se pudo renderizar la página {page}: {detail}")]
    Render { page: usize, detail: String },
    #[error("no se pudo extraer PDFium al directorio de ejecución: {0}")]
    Extract(String),
    #[error("la extracción de PDFium quedó incompleta")]
    IncompleteExtraction,
    #[error("no se pudo instalar la DLL de PDFium en el directorio de ejecución")]
    InstallDll,
    #[error("no se pudo lanzar el hilo de render: {0}")]
    Thread(String),
    #[error("no se pudo imprimir el documento: {0}")]
    Print(String),
    #[error("impresión cancelada")]
    PrintCancelled,
}
