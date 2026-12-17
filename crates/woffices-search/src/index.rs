//! Índice full-text por página respaldado por Tantivy (`05-datos-y-configuracion.md` §4).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tantivy::collector::TopDocs;
use tantivy::query::{BooleanQuery, BoostQuery, Occur, PhraseQuery, Query, TermQuery};
use tantivy::schema::{
    Field, INDEXED, IndexRecordOption, STORED, STRING, Schema, TextFieldIndexing, TextOptions,
    Value,
};
use tantivy::tokenizer::{
    AsciiFoldingFilter, LowerCaser, RemoveLongFilter, SimpleTokenizer, TextAnalyzer,
};
use tantivy::{Index, IndexReader, IndexWriter, ReloadPolicy, TantivyDocument, Term};

use crate::error::SearchError;
use crate::query::ParsedQuery;

const TOKENIZER_NAME: &str = "woffices_text";
const WRITER_ARENA_BYTES: usize = 24 * 1024 * 1024;
const RAW_TOP_DOCS_LIMIT: usize = 1000;

/// Resultado agrupado por documento devuelto por el índice Tantivy.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchHit {
    /// Identificador del documento en el catálogo.
    pub doc_id: String,
    /// Página (base 0) donde se encontró la mejor coincidencia.
    pub page: u32,
    /// Puntuación BM25 de la mejor coincidencia.
    pub score: f32,
    /// Términos textuales de la consulta que se buscaron.
    pub matched_terms: Vec<String>,
}

#[derive(Clone, Copy)]
struct Fields {
    doc_id: Field,
    page: Field,
    title: Field,
    body: Field,
    tags: Field,
}

/// Índice full-text por página con un escritor serializado y lector recargable.
pub struct SearchIndex {
    dir: PathBuf,
    index: Index,
    reader: IndexReader,
    writer: Mutex<IndexWriter>,
    fields: Fields,
}

impl SearchIndex {
    /// Abre o crea el índice Tantivy en `dir`.
    ///
    /// # Errors
    ///
    /// Devuelve [`SearchError::Open`] si el directorio no puede crearse o
    /// [`SearchError::Tantivy`] si Tantivy no puede abrir o inicializar el índice.
    pub fn open(dir: impl AsRef<Path>) -> Result<Self, SearchError> {
        let dir = dir.as_ref().to_path_buf();
        std::fs::create_dir_all(&dir).map_err(|source| SearchError::Open {
            path: dir.clone(),
            source,
        })?;

        let (schema, fields) = build_schema();
        let directory =
            tantivy::directory::MmapDirectory::open(&dir).map_err(tantivy::TantivyError::from)?;
        let index = Index::open_or_create(directory, schema)?;
        register_tokenizer(&index);

        let writer = index.writer_with_num_threads(1, WRITER_ARENA_BYTES)?;
        let reader = index
            .reader_builder()
            .reload_policy(ReloadPolicy::Manual)
            .try_into()?;

        Ok(Self {
            dir,
            index,
            reader,
            writer: Mutex::new(writer),
            fields,
        })
    }

    /// Directorio en disco donde vive el índice.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.dir
    }

    /// Indexa o re-indexa de forma idempotente todas las páginas de un documento.
    ///
    /// Primero borra cualquier entrada previa de `doc_id` y luego añade una
    /// entrada por página (incluyendo la página `0` para que el título y las
    /// etiquetas sigan siendo buscables aunque el PDF sea escaneado).
    ///
    /// # Errors
    ///
    /// Devuelve [`SearchError::WriterPoisoned`] o [`SearchError::Tantivy`] si
    /// falla la escritura en Tantivy.
    pub fn index_document<'a, I>(
        &self,
        doc_id: &str,
        title: &str,
        tags: &[String],
        pages: I,
        commit_now: bool,
    ) -> Result<(), SearchError>
    where
        I: IntoIterator<Item = (u32, &'a str)>,
    {
        let mut writer = self
            .writer
            .lock()
            .map_err(|_| SearchError::WriterPoisoned)?;

        writer.delete_term(Term::from_field_text(self.fields.doc_id, doc_id));

        let tags_joined = tags.join(" ");
        let mut count = 0_usize;
        for (page, body) in pages {
            let mut doc = TantivyDocument::default();
            doc.add_text(self.fields.doc_id, doc_id);
            doc.add_u64(self.fields.page, u64::from(page));
            doc.add_text(self.fields.title, title);
            doc.add_text(self.fields.body, body);
            if !tags_joined.is_empty() {
                doc.add_text(self.fields.tags, &tags_joined);
            }
            writer.add_document(doc)?;
            count += 1;
        }

        if count == 0 {
            let mut doc = TantivyDocument::default();
            doc.add_text(self.fields.doc_id, doc_id);
            doc.add_u64(self.fields.page, 0);
            doc.add_text(self.fields.title, title);
            doc.add_text(self.fields.body, "");
            if !tags_joined.is_empty() {
                doc.add_text(self.fields.tags, &tags_joined);
            }
            writer.add_document(doc)?;
        }

        if commit_now {
            writer.commit()?;
            drop(writer);
            self.reader.reload()?;
        }

        Ok(())
    }

    /// Elimina todas las páginas de `doc_id` del índice.
    ///
    /// # Errors
    ///
    /// Devuelve [`SearchError`] si falla el borrado o el commit.
    pub fn remove_document(&self, doc_id: &str) -> Result<(), SearchError> {
        let mut writer = self
            .writer
            .lock()
            .map_err(|_| SearchError::WriterPoisoned)?;
        writer.delete_term(Term::from_field_text(self.fields.doc_id, doc_id));
        writer.commit()?;
        drop(writer);
        self.reader.reload()?;
        Ok(())
    }

    /// Confirma los cambios pendientes en el escritor y recarga el lector.
    ///
    /// # Errors
    ///
    /// Devuelve [`SearchError`] si falla el commit o la recarga.
    pub fn commit(&self) -> Result<(), SearchError> {
        let mut writer = self
            .writer
            .lock()
            .map_err(|_| SearchError::WriterPoisoned)?;
        writer.commit()?;
        drop(writer);
        self.reader.reload()?;
        Ok(())
    }

    /// Busca en el índice y agrupa los aciertos por `doc_id` conservando la
    /// mejor página y puntuación.
    ///
    /// # Errors
    ///
    /// Devuelve [`SearchError::Tantivy`] si falla la lectura del índice.
    pub fn search(
        &self,
        parsed: &ParsedQuery,
        limit: usize,
    ) -> Result<Vec<SearchHit>, SearchError> {
        if !parsed.has_text_terms() && parsed.tags.is_empty() {
            return Ok(Vec::new());
        }

        let query = self.build_query(parsed);
        let searcher = self.reader.searcher();
        let top_docs = searcher.search(
            &query,
            &TopDocs::with_limit(RAW_TOP_DOCS_LIMIT).order_by_score(),
        )?;

        let matched_terms = parsed.text_terms();
        let mut grouped: HashMap<String, SearchHit> = HashMap::new();

        for (score, addr) in top_docs {
            let doc: TantivyDocument = searcher.doc(addr)?;
            let Some(doc_id) = doc
                .get_first(self.fields.doc_id)
                .and_then(|v| v.as_str())
                .map(ToOwned::to_owned)
            else {
                continue;
            };
            let page = doc
                .get_first(self.fields.page)
                .and_then(|v| v.as_u64())
                .and_then(|p| u32::try_from(p).ok())
                .unwrap_or(0);

            grouped
                .entry(doc_id.clone())
                .and_modify(|existing| {
                    if score > existing.score || (score == existing.score && page < existing.page) {
                        existing.score = score;
                        existing.page = page;
                    }
                })
                .or_insert_with(|| SearchHit {
                    doc_id,
                    page,
                    score,
                    matched_terms: matched_terms.clone(),
                });
        }

        let mut hits: Vec<SearchHit> = grouped.into_values().collect();
        hits.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| a.page.cmp(&b.page))
                .then_with(|| a.doc_id.cmp(&b.doc_id))
        });
        hits.truncate(limit);
        Ok(hits)
    }

    fn build_query(&self, parsed: &ParsedQuery) -> BooleanQuery {
        let mut must_clauses: Vec<(Occur, Box<dyn Query>)> = Vec::new();

        for word in &parsed.words {
            let tokens = self.tokenize(word);
            for token in tokens {
                must_clauses.push((Occur::Must, self.multi_field_term(&token)));
            }
        }

        for phrase in &parsed.phrases {
            let tokens = self.tokenize(phrase);
            if tokens.len() == 1 {
                must_clauses.push((Occur::Must, self.multi_field_term(&tokens[0])));
            } else if tokens.len() > 1 {
                let mut should: Vec<(Occur, Box<dyn Query>)> = Vec::with_capacity(3);
                let title_terms: Vec<Term> = tokens
                    .iter()
                    .map(|t| Term::from_field_text(self.fields.title, t))
                    .collect();
                let body_terms: Vec<Term> = tokens
                    .iter()
                    .map(|t| Term::from_field_text(self.fields.body, t))
                    .collect();
                should.push((
                    Occur::Should,
                    Box::new(BoostQuery::new(
                        Box::new(PhraseQuery::new(title_terms)),
                        3.0,
                    )),
                ));
                should.push((Occur::Should, Box::new(PhraseQuery::new(body_terms))));
                must_clauses.push((Occur::Must, Box::new(BooleanQuery::new(should))));
            }
        }

        for tag in &parsed.tags {
            let tokens = self.tokenize(tag);
            for token in tokens {
                let term = Term::from_field_text(self.fields.tags, &token);
                must_clauses.push((
                    Occur::Must,
                    Box::new(TermQuery::new(term, IndexRecordOption::WithFreqs)),
                ));
            }
        }

        BooleanQuery::new(must_clauses)
    }

    fn multi_field_term(&self, token: &str) -> Box<dyn Query> {
        let title_q = BoostQuery::new(
            Box::new(TermQuery::new(
                Term::from_field_text(self.fields.title, token),
                IndexRecordOption::WithFreqsAndPositions,
            )),
            3.0,
        );
        let tags_q = BoostQuery::new(
            Box::new(TermQuery::new(
                Term::from_field_text(self.fields.tags, token),
                IndexRecordOption::WithFreqsAndPositions,
            )),
            2.0,
        );
        let body_q = TermQuery::new(
            Term::from_field_text(self.fields.body, token),
            IndexRecordOption::WithFreqsAndPositions,
        );
        Box::new(BooleanQuery::new(vec![
            (Occur::Should, Box::new(title_q)),
            (Occur::Should, Box::new(tags_q)),
            (Occur::Should, Box::new(body_q)),
        ]))
    }

    fn tokenize(&self, text: &str) -> Vec<String> {
        let Some(mut analyzer) = self.index.tokenizers().get(TOKENIZER_NAME) else {
            return text.split_whitespace().map(|s| s.to_lowercase()).collect();
        };
        let mut stream = analyzer.token_stream(text);
        let mut out = Vec::new();
        while stream.advance() {
            out.push(stream.token().text.clone());
        }
        out
    }
}

fn build_schema() -> (Schema, Fields) {
    let mut b = Schema::builder();
    let text_indexing = TextFieldIndexing::default()
        .set_tokenizer(TOKENIZER_NAME)
        .set_index_option(IndexRecordOption::WithFreqsAndPositions);
    let text_opts = TextOptions::default().set_indexing_options(text_indexing);

    let doc_id = b.add_text_field("doc_id", STRING | STORED);
    let page = b.add_u64_field("page", INDEXED | STORED);
    let title = b.add_text_field("title", text_opts.clone());
    let body = b.add_text_field("body", text_opts.clone());
    let tags = b.add_text_field("tags", text_opts);

    let schema = b.build();
    (
        schema,
        Fields {
            doc_id,
            page,
            title,
            body,
            tags,
        },
    )
}

fn register_tokenizer(index: &Index) {
    let analyzer = TextAnalyzer::builder(SimpleTokenizer::default())
        .filter(RemoveLongFilter::limit(40))
        .filter(LowerCaser)
        .filter(AsciiFoldingFilter)
        .build();
    index.tokenizers().register(TOKENIZER_NAME, analyzer);
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;
    use crate::query::parse_query;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or(0);
            let path =
                std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
            std::fs::create_dir_all(&path).expect("create temp dir");
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn indexes_pages_and_returns_best_matching_page() {
        let dir = TempDir::new("woffices-tantivy-test");
        let index = SearchIndex::open(dir.0.join("index")).expect("open index");

        let pages_1 = [
            (0_u32, "Portada del contrato"),
            (
                11_u32,
                "En esta sección se detalla la cláusula de confidencialidad.",
            ),
        ];
        index
            .index_document(
                "doc-1",
                "Contrato Marco",
                &["Legal".to_owned()],
                pages_1,
                true,
            )
            .expect("index doc-1");

        let pages_2 = [(0_u32, "Resumen de gastos mensuales")];
        index
            .index_document("doc-2", "Factura 2026", &[], pages_2, true)
            .expect("index doc-2");

        // Búsqueda sin tilde debe encontrar "cláusula" gracias a AsciiFoldingFilter.
        let parsed = parse_query("clausula").expect("parse");
        let hits = index.search(&parsed, 50).expect("search");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].doc_id, "doc-1");
        assert_eq!(hits[0].page, 11);

        // Frase exacta.
        let phrase = parse_query(r#""clausula de confidencialidad""#).expect("parse phrase");
        let hits = index.search(&phrase, 50).expect("search phrase");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].page, 11);

        // Borrado.
        index.remove_document("doc-1").expect("remove");
        let after = index.search(&parsed, 50).expect("search after remove");
        assert!(after.is_empty());
    }
}
