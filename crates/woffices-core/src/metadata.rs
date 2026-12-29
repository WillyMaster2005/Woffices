/// Metadatos que se pueden extraer de un PDF sin abrirlo en el lector.
///
/// Es la información mínima que la biblioteca necesita para mostrar una
/// tarjeta honesta antes de que el documento se lea por primera vez.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DocumentMetadata {
    /// Número de páginas del documento.
    pub page_count: u32,
    /// Título incrustado en el PDF, si existe.
    pub title: Option<String>,
    /// Autor incrustado en el PDF, si existe.
    pub author: Option<String>,
}

impl DocumentMetadata {
    #[must_use]
    pub const fn new(page_count: u32, title: Option<String>, author: Option<String>) -> Self {
        Self {
            page_count,
            title,
            author,
        }
    }
}
