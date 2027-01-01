//! Query objects de la biblioteca.
//!
//! La UI no recorre el catálogo por frame: describe lo que quiere ver con un
//! [`DocumentFilter`] y el catálogo lo aplica en una sola pasada. El criterio
//! —ámbito, búsqueda y orden— vive en el dominio, no en el dibujado.

use std::cell::OnceCell;
use std::cmp::Ordering;

use crate::DocumentStatus;

/// Ámbito de la barra lateral: qué documentos entran en la lista.
///
/// No lleva `#[non_exhaustive]`: la barra lateral dibuja cada ámbito y un
/// comodín ocultaría uno nuevo sin diseño, igual que en
/// [`crate::DocumentStatus`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum DocumentScope {
    /// Todos los documentos del catálogo.
    #[default]
    All,
    /// Solo los que se han abierto alguna vez.
    Recent,
    /// Solo los marcados como favoritos.
    Favorites,
    /// Solo los que nunca se han abierto.
    Unread,
}

/// Criterio de orden de la lista.
///
/// Tampoco lleva `#[non_exhaustive]` por el mismo motivo que
/// [`DocumentScope`]: cada orden necesita su etiqueta visible.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SortKey {
    /// Lo actualizado más recientemente primero; a igualdad, título.
    #[default]
    RecentActivity,
    /// Título alfabético sin distinguir mayúsculas; a igualdad, lo más reciente.
    Title,
    /// Más páginas primero; a igualdad, título.
    PageCount,
    /// Archivo más grande primero; a igualdad, título.
    Size,
    /// Alta más reciente en el catálogo primero; a igualdad, título.
    AddedAt,
}

/// Campos del documento que necesita una consulta.
///
/// Lo implementa el registro del catálogo; el dominio no conoce cómo se
/// almacena un documento.
pub trait QueryDocument {
    /// Título visible.
    fn title(&self) -> &str;
    /// Autor, si se conoce.
    fn author(&self) -> Option<&str>;
    /// `true` si está marcado como favorito.
    fn favorite(&self) -> bool;
    /// Última apertura en RFC 3339, si existe.
    fn last_opened_at(&self) -> Option<&str>;
    /// Última modificación del registro, en RFC 3339.
    fn updated_at(&self) -> &str;
    /// Alta en el catálogo, en RFC 3339.
    fn added_at(&self) -> &str;
    /// Número de páginas conocido; 0 mientras no se haya sondeado.
    fn page_count(&self) -> u32;
    /// Tamaño del archivo en bytes.
    fn size_bytes(&self) -> u64;
    /// Etiquetas puestas por el usuario.
    fn tags(&self) -> &[String];
    /// Estado de ingesta del documento.
    fn status(&self) -> DocumentStatus;
    /// `true` si el documento fue detectado como escaneado («Sin texto»).
    fn scanned(&self) -> bool {
        false
    }
    /// `true` si el documento está marcado como leído (`RF-ORG-05`).
    fn read(&self) -> bool {
        false
    }
    /// Ruta absoluta del archivo en disco, si se conoce.
    fn path(&self) -> &str {
        ""
    }
}

/// Normaliza una ruta de carpeta para comparaciones insensibles a mayúsculas
/// y separadores en Windows (quita el prefijo `\\?\` si existe).
#[must_use]
pub fn normalize_folder_key(raw: &str) -> String {
    let stripped = crate::strip_verbatim_prefix(raw.trim());
    let mut normalized = stripped.replace('/', "\\");
    while normalized.ends_with('\\') {
        if normalized.len() == 3 && normalized.as_bytes()[1] == b':' {
            break;
        }
        normalized.pop();
    }
    normalized.to_lowercase()
}

/// `true` si `document_path` está directamente dentro de `folder` o de una
/// subcarpeta suya.
#[must_use]
pub fn folder_contains_document(folder: &str, document_path: &str) -> bool {
    let dir = normalize_folder_key(folder);
    folder_contains_normalized(&dir, document_path)
}

/// Variante sin asignaciones por documento cuando `normalized_folder` ya pasó
/// por [`normalize_folder_key`] una sola vez para toda la consulta.
#[must_use]
fn folder_contains_normalized(normalized_folder: &str, document_path: &str) -> bool {
    let doc = crate::strip_verbatim_prefix(document_path.trim());
    if normalized_folder.is_empty() || doc.is_empty() {
        return false;
    }

    // Ruta rápida ASCII: solo exige ASCII en los bytes del prefijo comparado,
    // así que nombres con acentos más adelante (p. ej. `\Auditoría\doc.pdf`)
    // se aceptan o rechazan sin decodificar UTF-8 ni asignar memoria.
    if normalized_folder.is_ascii() {
        let dir_bytes = normalized_folder.as_bytes();
        let doc_bytes = doc.as_bytes();
        let mut fallback_unicode = false;
        if doc_bytes.len() < dir_bytes.len() {
            return false;
        }
        for (&db, &pb) in dir_bytes.iter().zip(doc_bytes.iter()) {
            if pb >= 0x80 {
                fallback_unicode = true;
                break;
            }
            let norm_p = if pb == b'/' {
                b'\\'
            } else {
                pb.to_ascii_lowercase()
            };
            if db != norm_p {
                return false;
            }
        }
        if !fallback_unicode {
            if dir_bytes.ends_with(b"\\") {
                return true;
            }
            let rest = &doc_bytes[dir_bytes.len()..];
            return rest.first().is_some_and(|&b| b == b'\\' || b == b'/')
                && rest.iter().skip(1).any(|&b| b != b'\\' && b != b'/');
        }
    }

    // Ruta Unicode sin asignar: normaliza separadores y minúsculas al vuelo.
    let mut doc_chars = doc
        .chars()
        .map(|c| if c == '/' { '\\' } else { c })
        .flat_map(char::to_lowercase);
    for dir_ch in normalized_folder.chars() {
        if doc_chars.next() != Some(dir_ch) {
            return false;
        }
    }
    if normalized_folder.ends_with('\\') {
        return true;
    }
    matches!(doc_chars.next(), Some('\\')) && doc_chars.any(|c| c != '\\')
}

/// Campo del documento sobre el que actúa el texto de búsqueda en el catálogo.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SearchField {
    /// Título, autor y etiquetas.
    #[default]
    All,
    /// Solo el título visible.
    Title,
    /// Solo el autor; los documentos sin autor nunca coinciden.
    Author,
    /// Solo las etiquetas del usuario.
    Tags,
}

/// Consulta de la biblioteca: ámbito, búsqueda y orden.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DocumentFilter {
    /// Ámbito de la barra lateral.
    pub scope: DocumentScope,
    /// Texto de búsqueda; vacío o solo espacios significa sin filtro.
    pub search: String,
    /// Campo sobre el que se aplica `search`.
    pub search_field: SearchField,
    /// Orden del resultado.
    pub sort: SortKey,
    /// Estado concreto que se quiere ver; `None` admite todos.
    pub status: Option<DocumentStatus>,
    /// Etiqueta concreta que se quiere ver; `None` admite todas.
    pub tag: Option<String>,
    /// Carpeta importada concreta (incluye subcarpetas); `None` admite todas.
    pub folder: Option<String>,
    /// Filtra por documentos escaneados (`Some(true)`) o con texto (`Some(false)`).
    pub scanned: Option<bool>,
}

impl DocumentFilter {
    /// Consulta por defecto: toda la biblioteca, sin búsqueda, lo reciente primero.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Cambia el ámbito.
    #[must_use]
    pub fn with_scope(mut self, scope: DocumentScope) -> Self {
        self.scope = scope;
        self
    }

    /// Cambia la búsqueda.
    #[must_use]
    pub fn with_search(mut self, search: impl Into<String>) -> Self {
        self.search = search.into();
        self
    }

    /// Acota la búsqueda a un campo concreto.
    #[must_use]
    pub fn with_search_field(mut self, field: SearchField) -> Self {
        self.search_field = field;
        self
    }

    /// Cambia el orden.
    #[must_use]
    pub fn with_sort(mut self, sort: SortKey) -> Self {
        self.sort = sort;
        self
    }

    /// Filtra por un estado concreto, o quita el filtro con `None`.
    #[must_use]
    pub fn with_status(mut self, status: Option<DocumentStatus>) -> Self {
        self.status = status;
        self
    }

    /// Filtra por una etiqueta, o quita el filtro con `None`.
    ///
    /// La comparación ignora mayúsculas y minúsculas porque las etiquetas las
    /// escribe el usuario; el catálogo guarda el texto tal cual se escribió.
    #[must_use]
    pub fn with_tag(mut self, tag: Option<String>) -> Self {
        self.tag = tag;
        self
    }

    /// Filtra por una carpeta real (incluye subcarpetas), o quita el filtro con `None`.
    #[must_use]
    pub fn with_folder(mut self, folder: Option<String>) -> Self {
        self.folder = folder;
        self
    }

    /// Filtra por documentos escaneados («Sin texto»), o quita el filtro con `None`.
    #[must_use]
    pub fn with_scanned(mut self, scanned: Option<bool>) -> Self {
        self.scanned = scanned;
        self
    }

    /// `true` si el documento entra en el ámbito y el estado, sin mirar la
    /// búsqueda.
    #[must_use]
    pub fn in_scope<D: QueryDocument + ?Sized>(&self, document: &D) -> bool {
        let normalized_folder = self.folder.as_deref().map(normalize_folder_key);
        self.in_scope_with_folder(document, normalized_folder.as_deref())
    }

    fn in_scope_with_folder<D: QueryDocument + ?Sized>(
        &self,
        document: &D,
        normalized_folder: Option<&str>,
    ) -> bool {
        if self
            .status
            .is_some_and(|status| document.status() != status)
        {
            return false;
        }
        if self
            .scanned
            .is_some_and(|scanned| document.scanned() != scanned)
        {
            return false;
        }
        if self.tag.as_deref().is_some_and(|tag| {
            !document
                .tags()
                .iter()
                .any(|candidate| candidate.eq_ignore_ascii_case(tag))
        }) {
            return false;
        }
        if normalized_folder
            .is_some_and(|folder| !folder_contains_normalized(folder, document.path()))
        {
            return false;
        }
        match self.scope {
            DocumentScope::All => true,
            DocumentScope::Recent => document.last_opened_at().is_some(),
            DocumentScope::Favorites => document.favorite(),
            DocumentScope::Unread => !document.read(),
        }
    }

    /// Aplica la consulta: conserva lo que entra y lo deja en el orden pedido.
    ///
    /// Toma el `Vec` por valor a propósito: filtra con `retain` y ordena en el
    /// sitio, sin clonar los registros para esquivar el préstamo.
    #[must_use]
    pub fn apply<D: QueryDocument>(&self, mut documents: Vec<D>) -> Vec<D> {
        let needle = self.search.trim().to_lowercase();
        let normalized_folder = self.folder.as_deref().map(normalize_folder_key);
        documents.retain(|document| {
            self.in_scope_with_folder(document, normalized_folder.as_deref())
                && matches_search(document, &needle, self.search_field)
        });
        documents.sort_by(|left, right| compare(self.sort, left, right));
        documents
    }

    /// Filtra y ordena préstamos sobre un slice ya cargado en memoria, evitando
    /// volver a leer el catálogo o clonar cada registro.
    #[must_use]
    pub fn apply_refs<'a, D: QueryDocument>(&self, documents: &'a [D]) -> Vec<&'a D> {
        let needle = self.search.trim().to_lowercase();
        let normalized_folder = self.folder.as_deref().map(normalize_folder_key);
        let mut keyed: Vec<(&'a D, OnceCell<String>)> = documents
            .iter()
            .filter(|document| {
                self.in_scope_with_folder(*document, normalized_folder.as_deref())
                    && matches_search(*document, &needle, self.search_field)
            })
            .map(|document| (document, OnceCell::new()))
            .collect();
        if keyed.len() > 1 {
            keyed.sort_by(|(left, left_key), (right, right_key)| {
                compare_cached(self.sort, *left, left_key, *right, right_key)
            });
        }
        keyed.into_iter().map(|(document, _)| document).collect()
    }
}

fn matches_search<D: QueryDocument + ?Sized>(
    document: &D,
    needle: &str,
    field: SearchField,
) -> bool {
    if needle.is_empty() {
        return true;
    }
    let title = || document.title().to_lowercase().contains(needle);
    let author = || {
        document
            .author()
            .is_some_and(|author| author.to_lowercase().contains(needle))
    };
    let tags = || {
        document
            .tags()
            .iter()
            .any(|tag| tag.to_lowercase().contains(needle))
    };
    match field {
        SearchField::All => title() || author() || tags(),
        SearchField::Title => title(),
        SearchField::Author => author(),
        SearchField::Tags => tags(),
    }
}

fn compare<D: QueryDocument + ?Sized>(sort: SortKey, left: &D, right: &D) -> Ordering {
    match sort {
        SortKey::RecentActivity => right
            .updated_at()
            .cmp(left.updated_at())
            .then_with(|| title_order(left, right)),
        SortKey::Title => {
            title_order(left, right).then_with(|| right.updated_at().cmp(left.updated_at()))
        }
        SortKey::PageCount => right
            .page_count()
            .cmp(&left.page_count())
            .then_with(|| title_order(left, right)),
        SortKey::Size => right
            .size_bytes()
            .cmp(&left.size_bytes())
            .then_with(|| title_order(left, right)),
        SortKey::AddedAt => right
            .added_at()
            .cmp(left.added_at())
            .then_with(|| title_order(left, right)),
    }
}

fn compare_cached<D: QueryDocument + ?Sized>(
    sort: SortKey,
    left: &D,
    left_key: &OnceCell<String>,
    right: &D,
    right_key: &OnceCell<String>,
) -> Ordering {
    let cmp_title = || {
        let lk = left_key.get_or_init(|| left.title().to_lowercase());
        let rk = right_key.get_or_init(|| right.title().to_lowercase());
        lk.cmp(rk)
    };
    match sort {
        SortKey::RecentActivity => right
            .updated_at()
            .cmp(left.updated_at())
            .then_with(cmp_title),
        SortKey::Title => cmp_title().then_with(|| right.updated_at().cmp(left.updated_at())),
        SortKey::PageCount => right
            .page_count()
            .cmp(&left.page_count())
            .then_with(cmp_title),
        SortKey::Size => right
            .size_bytes()
            .cmp(&left.size_bytes())
            .then_with(cmp_title),
        SortKey::AddedAt => right.added_at().cmp(left.added_at()).then_with(cmp_title),
    }
}

/// Orden alfabético sin distinguir mayúsculas y sin asignar memoria.
///
/// Comparar con `to_lowercase()` crearía dos `String` por comparación; con
/// 10 000 fichas eso son cientos de miles de asignaciones por consulta.
fn title_order<D: QueryDocument + ?Sized>(left: &D, right: &D) -> Ordering {
    left.title()
        .chars()
        .flat_map(char::to_lowercase)
        .cmp(right.title().chars().flat_map(char::to_lowercase))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Row {
        title: &'static str,
        author: Option<&'static str>,
        favorite: bool,
        last_opened_at: Option<&'static str>,
        updated_at: &'static str,
        added_at: &'static str,
        page_count: u32,
        size_bytes: u64,
        tags: Vec<String>,
        status: DocumentStatus,
        read: bool,
    }

    impl QueryDocument for Row {
        fn title(&self) -> &str {
            self.title
        }

        fn author(&self) -> Option<&str> {
            self.author
        }

        fn favorite(&self) -> bool {
            self.favorite
        }

        fn last_opened_at(&self) -> Option<&str> {
            self.last_opened_at
        }

        fn updated_at(&self) -> &str {
            self.updated_at
        }

        fn added_at(&self) -> &str {
            self.added_at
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

        fn read(&self) -> bool {
            self.read
        }
    }

    fn library() -> Vec<Row> {
        vec![
            Row {
                title: "Zeta",
                author: Some("Ana"),
                favorite: false,
                last_opened_at: None,
                updated_at: "2026-12-01T00:00:00Z",
                added_at: "2026-12-01T00:00:00Z",
                page_count: 12,
                size_bytes: 1_000,
                tags: vec!["Impuestos".to_owned()],
                status: DocumentStatus::Failed,
                read: false,
            },
            Row {
                title: "alfa",
                author: Some("Beto"),
                favorite: true,
                last_opened_at: Some("2026-12-07T00:00:00Z"),
                updated_at: "2026-12-02T00:00:00Z",
                added_at: "2026-12-05T00:00:00Z",
                page_count: 40,
                size_bytes: 3_000,
                tags: vec!["Trabajo".to_owned()],
                status: DocumentStatus::Ready,
                read: true,
            },
            Row {
                title: "Beta",
                author: None,
                favorite: true,
                last_opened_at: None,
                updated_at: "2026-12-05T00:00:00Z",
                added_at: "2026-12-04T00:00:00Z",
                page_count: 3,
                size_bytes: 2_000,
                tags: Vec::new(),
                status: DocumentStatus::Missing,
                read: false,
            },
        ]
    }

    fn titles(documents: &[Row]) -> Vec<&str> {
        documents.iter().map(|row| row.title).collect()
    }

    #[test]
    fn scope_selects_documents() {
        assert_eq!(
            titles(&DocumentFilter::new().apply(library())),
            ["Beta", "alfa", "Zeta"]
        );
        assert_eq!(
            titles(
                &DocumentFilter::new()
                    .with_scope(DocumentScope::Recent)
                    .apply(library())
            ),
            ["alfa"]
        );
        assert_eq!(
            titles(
                &DocumentFilter::new()
                    .with_scope(DocumentScope::Favorites)
                    .apply(library())
            ),
            ["Beta", "alfa"]
        );
        assert_eq!(
            titles(
                &DocumentFilter::new()
                    .with_scope(DocumentScope::Unread)
                    .apply(library())
            ),
            ["Beta", "Zeta"]
        );

        let mut started_but_unread = library();
        started_but_unread[0].last_opened_at = Some("2026-12-06T00:00:00Z");
        assert_eq!(
            titles(
                &DocumentFilter::new()
                    .with_scope(DocumentScope::Unread)
                    .apply(started_but_unread)
            ),
            ["Beta", "Zeta"]
        );
    }

    #[test]
    fn search_is_case_insensitive_and_matches_author() {
        let by_title = DocumentFilter::new().with_search("  ALF ");
        assert_eq!(titles(&by_title.apply(library())), ["alfa"]);

        let by_author = DocumentFilter::new().with_search("beto");
        assert_eq!(titles(&by_author.apply(library())), ["alfa"]);

        let blank = DocumentFilter::new().with_search("   ");
        assert_eq!(blank.apply(library()).len(), 3);
    }

    #[test]
    fn search_can_be_scoped_to_title_or_author() {
        // «Ana» solo aparece en el autor de Zeta.
        let author = DocumentFilter::new()
            .with_search("ana")
            .with_search_field(SearchField::Author);
        assert_eq!(titles(&author.apply(library())), ["Zeta"]);

        let title = DocumentFilter::new()
            .with_search("ana")
            .with_search_field(SearchField::Title);
        assert!(title.apply(library()).is_empty());
    }

    #[test]
    fn status_selects_only_that_state() {
        let failed = DocumentFilter::new()
            .with_status(Some(DocumentStatus::Failed))
            .apply(library());
        assert_eq!(titles(&failed), ["Zeta"]);

        let missing = DocumentFilter::new()
            .with_status(Some(DocumentStatus::Missing))
            .apply(library());
        assert_eq!(titles(&missing), ["Beta"]);

        let all = DocumentFilter::new().with_status(None).apply(library());
        assert_eq!(all.len(), 3);
    }

    #[test]
    fn sort_key_orders_the_result() {
        let by_title = DocumentFilter::new()
            .with_sort(SortKey::Title)
            .apply(library());
        assert_eq!(titles(&by_title), ["alfa", "Beta", "Zeta"]);

        let by_activity = DocumentFilter::new().apply(library());
        assert_eq!(titles(&by_activity), ["Beta", "alfa", "Zeta"]);
    }

    #[test]
    fn tag_filter_ignores_case() {
        let tagged = DocumentFilter::new()
            .with_tag(Some("trabajo".to_owned()))
            .apply(library());
        assert_eq!(titles(&tagged), ["alfa"]);

        let none = DocumentFilter::new()
            .with_tag(Some("inexistente".to_owned()))
            .apply(library());
        assert!(none.is_empty());

        let untagged = DocumentFilter::new().with_tag(None).apply(library());
        assert_eq!(untagged.len(), 3);
    }

    #[test]
    fn sort_by_pages_size_and_added_date() {
        let by_pages = DocumentFilter::new()
            .with_sort(SortKey::PageCount)
            .apply(library());
        assert_eq!(titles(&by_pages), ["alfa", "Zeta", "Beta"]);

        let by_size = DocumentFilter::new()
            .with_sort(SortKey::Size)
            .apply(library());
        assert_eq!(titles(&by_size), ["alfa", "Beta", "Zeta"]);

        let by_added = DocumentFilter::new()
            .with_sort(SortKey::AddedAt)
            .apply(library());
        assert_eq!(titles(&by_added), ["alfa", "Beta", "Zeta"]);
    }

    #[test]
    fn folder_matching_handles_subfolders_case_and_verbatim_prefix() {
        assert!(folder_contains_document(r"C:\Docs", r"C:\Docs\manual.pdf"));
        assert!(folder_contains_document(
            r"C:\Docs\",
            r"c:\docs\sub\manual.pdf"
        ));
        assert!(folder_contains_document(
            r"C:\Docs",
            r"\\?\C:\Docs\sub\manual.pdf"
        ));
        assert!(folder_contains_document("C:/Docs", r"C:\Docs\nested\a.pdf"));
        assert!(folder_contains_document(r"C:\", r"C:\root.pdf"));
        assert!(!folder_contains_document(
            r"C:\Docs",
            r"C:\Docs2\manual.pdf"
        ));
        assert!(!folder_contains_document(r"C:\Docs", r"D:\Docs\manual.pdf"));
        assert!(!folder_contains_document("", r"C:\Docs\manual.pdf"));
    }

    #[test]
    fn apply_refs_matches_apply_without_cloning() {
        let docs = library();
        let filter = DocumentFilter::new()
            .with_scope(DocumentScope::Favorites)
            .with_search("a")
            .with_sort(SortKey::Size);
        let owned: Vec<&str> = filter.apply(library()).iter().map(|d| d.title).collect();
        let borrowed: Vec<&str> = filter
            .apply_refs(&docs)
            .into_iter()
            .map(|d| d.title)
            .collect();
        assert_eq!(borrowed, owned);
    }

    #[test]
    fn apply_refs_cached_title_key_matches_and_outperforms_title_order_on_5k_docs() {
        struct OwnedRow {
            title: String,
            updated_at: String,
        }
        impl QueryDocument for OwnedRow {
            fn title(&self) -> &str {
                &self.title
            }
            fn author(&self) -> Option<&str> {
                None
            }
            fn favorite(&self) -> bool {
                false
            }
            fn last_opened_at(&self) -> Option<&str> {
                None
            }
            fn updated_at(&self) -> &str {
                &self.updated_at
            }
            fn added_at(&self) -> &str {
                &self.updated_at
            }
            fn page_count(&self) -> u32 {
                10
            }
            fn size_bytes(&self) -> u64 {
                1024
            }
            fn tags(&self) -> &[String] {
                &[]
            }
            fn status(&self) -> DocumentStatus {
                DocumentStatus::Ready
            }
        }

        let docs: Vec<OwnedRow> = (0..5_000_usize)
            .map(|i| OwnedRow {
                title: format!("Título de libro {}.pdf", (i * 37) % 1200),
                updated_at: format!("2026-01-{:02}T00:00:00Z", (i % 28) + 1),
            })
            .collect();
        let filter = DocumentFilter::new().with_sort(SortKey::RecentActivity);

        let mut legacy_refs: Vec<&OwnedRow> = docs.iter().collect();
        legacy_refs.sort_by(|left, right| compare(filter.sort, *left, *right));
        let fast_refs = filter.apply_refs(&docs);
        assert_eq!(
            fast_refs
                .iter()
                .map(|d| d.title.as_str())
                .collect::<Vec<_>>(),
            legacy_refs
                .iter()
                .map(|d| d.title.as_str())
                .collect::<Vec<_>>()
        );

        let t_legacy = std::time::Instant::now();
        for _ in 0..10 {
            let mut refs: Vec<&OwnedRow> = docs.iter().collect();
            refs.sort_by(|left, right| compare(filter.sort, *left, *right));
            std::hint::black_box(&refs);
        }
        let legacy_us = t_legacy.elapsed().as_micros();

        let t_fast = std::time::Instant::now();
        for _ in 0..10 {
            let refs = filter.apply_refs(&docs);
            std::hint::black_box(&refs);
        }
        let fast_us = t_fast.elapsed().as_micros();

        println!(
            "[perf] apply_refs_title_cache (5k docs × 10 passes): legacy={} µs, cached={} µs (speedup {:.2}x)",
            legacy_us,
            fast_us,
            legacy_us as f64 / fast_us.max(1) as f64
        );
        assert!(
            fast_us * 3 < legacy_us,
            "se esperaba >=3x mejora: legacy={legacy_us} µs, cached={fast_us} µs"
        );
    }

    #[test]
    fn folder_contains_normalized_matches_unicode_edges_and_outperforms_legacy() {
        let legacy = |folder: &str, doc_path: &str| {
            let dir = normalize_folder_key(folder);
            let doc = normalize_folder_key(doc_path);
            if dir.is_empty() || doc.is_empty() {
                return false;
            }
            if dir.ends_with('\\') {
                doc.starts_with(&dir)
            } else {
                doc.strip_prefix(&dir)
                    .is_some_and(|rest| rest.starts_with('\\'))
            }
        };

        let cases = [
            (r"C:\Docs\Auditoría", r"\\?\C:\docs\auditoría\sub\a.pdf"),
            (r"C:\Docs\Auditoría\", r"C:/Docs/Auditoría/a.pdf"),
            (r"C:\Docs\Auditoría", r"C:\Docs\Auditoría\"),
            (r"C:\Docs", r"C:\Docs2\manual.pdf"),
            (r"C:\", r"C:\root.pdf"),
            (r"C:\", r"C:\"),
            (r"C:\Docs", r""),
            (r"", r"C:\Docs\a.pdf"),
            (r"C:\Docs", r"D:\Docs\a.pdf"),
        ];
        for (folder, doc_path) in cases {
            let norm = normalize_folder_key(folder);
            assert_eq!(
                folder_contains_normalized(&norm, doc_path),
                legacy(folder, doc_path),
                "folder={folder:?}, doc={doc_path:?}"
            );
        }

        let paths: Vec<String> = (0..10_000_usize)
            .map(|i| match i % 4 {
                0 => format!(r"\\?\C:\Users\Usuario\Documents\Proyecto\doc_{i}.pdf"),
                1 => format!(r"C:/Users/Usuario/Documents/Otro/doc_{i}.pdf"),
                2 => format!(r"C:\Users\Usuario\Documents\Proyecto2\doc_{i}.pdf"),
                _ => format!(r"C:\Users\Usuario\Documents\Auditoría\doc_{i}.pdf"),
            })
            .collect();
        let target = r"C:\Users\Usuario\Documents\Proyecto";
        let norm_target = normalize_folder_key(target);

        let t_legacy = std::time::Instant::now();
        let mut legacy_hits = 0_usize;
        for _ in 0..5 {
            for p in &paths {
                if legacy(target, p) {
                    legacy_hits += 1;
                }
            }
        }
        let legacy_us = t_legacy.elapsed().as_micros();

        let t_fast = std::time::Instant::now();
        let mut fast_hits = 0_usize;
        for _ in 0..5 {
            for p in &paths {
                if folder_contains_normalized(&norm_target, p) {
                    fast_hits += 1;
                }
            }
        }
        let fast_us = t_fast.elapsed().as_micros();

        assert_eq!(fast_hits, legacy_hits);
        println!(
            "[perf] folder_contains_normalized (10k paths × 5 passes): legacy={} µs, zero_alloc={} µs (speedup {:.2}x)",
            legacy_us,
            fast_us,
            legacy_us as f64 / fast_us.max(1) as f64
        );
        assert!(
            fast_us < legacy_us,
            "se esperaba mejora sobre legacy: legacy={legacy_us} µs, zero_alloc={fast_us} µs"
        );
    }
}
