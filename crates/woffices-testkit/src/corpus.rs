//! Generadores sintéticos deterministas para catálogos y texto indexable.

use woffices_core::{
    DocumentMetadata, DocumentStatus, ExtractedDocument, ExtractedPage, QueryDocument,
};

const TOPICS: [&str; 12] = [
    "arquitectura",
    "auditoria",
    "redes",
    "sistemas",
    "algoritmos",
    "rust",
    "seguridad",
    "compiladores",
    "bases",
    "diseno",
    "protocolos",
    "criptografia",
];

const AUTHORS: [&str; 8] = [
    "Ana Pérez",
    "Luis García",
    "Marta Ruiz",
    "Carlos Soto",
    "Elena Díaz",
    "Jorge Mora",
    "Lucía Vega",
    "Sofía León",
];

const WORDS: [&str; 24] = [
    "biblioteca",
    "documento",
    "pagina",
    "indice",
    "consulta",
    "busqueda",
    "arquitectura",
    "local",
    "sistema",
    "memoria",
    "rendimiento",
    "protocolo",
    "auditoria",
    "riesgo",
    "control",
    "evidencia",
    "formato",
    "lectura",
    "cache",
    "filtro",
    "catalogo",
    "archivo",
    "etiqueta",
    "resumen",
];

const FOLDERS: [&str; 5] = [
    r"C:\Biblioteca\Universidad\Redes",
    r"C:\Biblioteca\Universidad\Auditoria",
    r"C:\Biblioteca\Ingenieria\Rust",
    r"C:\Biblioteca\Libros\Historia",
    r"C:\Biblioteca\Trabajo\Informes",
];

/// Documento sintético ligero que implementa [`QueryDocument`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyntheticDoc {
    pub id: String,
    pub title: String,
    pub author: Option<String>,
    pub path: String,
    pub favorite: bool,
    pub read: bool,
    pub scanned: bool,
    pub last_opened_at: Option<String>,
    pub updated_at: String,
    pub added_at: String,
    pub page_count: u32,
    pub size_bytes: u64,
    pub tags: Vec<String>,
    pub status: DocumentStatus,
}

impl QueryDocument for SyntheticDoc {
    fn title(&self) -> &str {
        &self.title
    }

    fn author(&self) -> Option<&str> {
        self.author.as_deref()
    }

    fn favorite(&self) -> bool {
        self.favorite
    }

    fn last_opened_at(&self) -> Option<&str> {
        self.last_opened_at.as_deref()
    }

    fn updated_at(&self) -> &str {
        &self.updated_at
    }

    fn added_at(&self) -> &str {
        &self.added_at
    }

    fn page_count(&self) -> u32 {
        self.page_count
    }

    fn size_bytes(&self) -> u64 {
        self.size_bytes
    }

    fn tags(&self) -> &[String] {
        &self.tags
    }

    fn status(&self) -> DocumentStatus {
        self.status
    }

    fn scanned(&self) -> bool {
        self.scanned
    }

    fn read(&self) -> bool {
        self.read
    }

    fn path(&self) -> &str {
        &self.path
    }
}

/// Genera `count` documentos deterministas distribuidos en carpetas y temas.
#[must_use]
pub fn synthetic_docs(count: usize) -> Vec<SyntheticDoc> {
    (0..count)
        .map(|i| {
            let topic = TOPICS[i % TOPICS.len()];
            let secondary = TOPICS[(i * 7 + 3) % TOPICS.len()];
            let folder = FOLDERS[i % FOLDERS.len()];
            let day = (i % 28) + 1;
            let month = (i % 12) + 1;
            let year = 2024 + (i % 3);
            let added_at = format!("{year:04}-{month:02}-{day:02}T10:00:00Z");
            let updated_at = format!("{year:04}-{month:02}-{day:02}T12:30:00Z");
            let last_opened_at = (i % 3 != 0).then(|| updated_at.clone());
            SyntheticDoc {
                id: format!("syn-{i:06}"),
                title: format!("Guía {i:05} — {topic} y {secondary}"),
                author: (i % 5 != 0).then(|| AUTHORS[i % AUTHORS.len()].to_owned()),
                path: format!(r"{folder}\doc-{i:05}.pdf"),
                favorite: i % 11 == 0,
                read: i % 4 == 0,
                scanned: i % 29 == 0,
                last_opened_at,
                updated_at,
                added_at,
                page_count: u32::try_from((i % 240) + 1).unwrap_or(1),
                size_bytes: 50_000_u64 + (i as u64 % 5_000) * 1_024,
                tags: if topic == secondary {
                    vec![topic.to_owned()]
                } else {
                    vec![topic.to_owned(), secondary.to_owned()]
                },
                status: DocumentStatus::Ready,
            }
        })
        .collect()
}

/// Produce texto sintético determinista de aproximadamente `approx_chars` bytes.
#[must_use]
pub fn synthetic_page_text(seed: usize, approx_chars: usize) -> String {
    let mut out = String::with_capacity(approx_chars.saturating_add(64));
    let mut state = (seed as u64)
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1);
    let mut word_idx = 0_usize;

    while out.len() < approx_chars {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let idx = ((state >> 33) as usize) % WORDS.len();
        if !out.is_empty() {
            if word_idx.is_multiple_of(14) {
                out.push_str(". ");
            } else {
                out.push(' ');
            }
        }
        out.push_str(WORDS[idx]);
        word_idx += 1;
    }
    out.push('.');
    out
}

/// Construye un [`ExtractedDocument`] sintético con `pages` páginas de ~600 caracteres.
#[must_use]
pub fn synthetic_extracted_document(seed: usize, pages: u32) -> ExtractedDocument {
    let topic = TOPICS[seed % TOPICS.len()];
    let metadata = DocumentMetadata {
        title: Some(format!("Manual {seed:05} de {topic}")),
        author: Some(AUTHORS[seed % AUTHORS.len()].to_owned()),
        page_count: pages,
    };
    let extracted_pages: Vec<ExtractedPage> = (0..pages)
        .map(|page| {
            let text = synthetic_page_text(seed * 100 + page as usize, 600);
            ExtractedPage::from_raw(page, &text)
        })
        .collect();
    ExtractedDocument::new(metadata, extracted_pages)
}
