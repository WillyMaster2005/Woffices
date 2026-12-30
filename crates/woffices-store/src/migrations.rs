//! Migraciones versionadas del catálogo.
//!
//! Cada paso se identifica por una versión creciente y se aplica una sola vez.
//! La escritura de los datos y la de `meta.schema_version` comparten la misma
//! transacción, de modo que un cierre forzado deja la base en la versión
//! anterior íntegra: nunca hay datos migrados con una versión sin actualizar.

use redb::{Database, ReadableTable, TableHandle, WriteTransaction};
use serde::Deserialize;
use woffices_core::{DocumentStatus, strip_verbatim_prefix};

use crate::error::{StoreError, table_error};
use crate::schema::{
    DOCUMENTS, DOCUMENTS_BY_PATH, DocumentRecord, META, SCHEMA_KEY, SCHEMA_VERSION,
};

/// Paso de migración del catálogo.
pub(crate) struct Migration {
    /// Versión que alcanza el catálogo al aplicarlo.
    pub(crate) version: u32,
    /// Trabajo a realizar dentro de la transacción de escritura.
    pub(crate) apply: fn(&WriteTransaction) -> Result<(), StoreError>,
}

/// Pasos en orden. El índice es informativo: manda `version`.
pub(crate) const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        apply: create_tables,
    },
    Migration {
        version: 2,
        apply: normalize_documents,
    },
    Migration {
        version: 3,
        apply: strip_verbatim_paths,
    },
    Migration {
        version: 4,
        apply: create_reading_stats,
    },
    Migration {
        version: 5,
        apply: create_bookmarks_and_collections,
    },
];

/// Lleva el catálogo de `db` hasta [`SCHEMA_VERSION`].
///
/// # Errors
///
/// Devuelve [`StoreError::NewerSchema`] si la base la creó una versión más
/// reciente, [`StoreError::Transaction`] si no se puede abrir la escritura y
/// [`StoreError::Migration`] si un paso falla; en ese caso no se confirma nada.
pub(crate) fn apply(db: &Database) -> Result<(), StoreError> {
    let current = current_version(db)?;
    if current > SCHEMA_VERSION {
        return Err(StoreError::NewerSchema {
            found: current,
            supported: SCHEMA_VERSION,
        });
    }

    for migration in MIGRATIONS
        .iter()
        .filter(|migration| migration.version > current)
    {
        let tx = db
            .begin_write()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        (migration.apply)(&tx).map_err(|error| StoreError::Migration {
            version: migration.version,
            detail: error.to_string(),
        })?;
        {
            let mut meta = tx
                .open_table(META)
                .map_err(|error| table_error(META.name(), error))?;
            let version = migration.version.to_string();
            meta.insert(SCHEMA_KEY, version.as_str())
                .map_err(|error| table_error(META.name(), error))?;
        }
        tx.commit()
            .map_err(|error| StoreError::Commit(error.to_string()))?;
    }

    Ok(())
}

/// Versión persistida; 0 cuando la tabla o la clave aún no existen.
pub(crate) fn current_version(db: &Database) -> Result<u32, StoreError> {
    let tx = db
        .begin_write()
        .map_err(|error| StoreError::Transaction(error.to_string()))?;
    let version = {
        let meta = tx
            .open_table(META)
            .map_err(|error| table_error(META.name(), error))?;
        meta.get(SCHEMA_KEY)
            .map_err(|error| table_error(META.name(), error))?
            .map(|value| value.value().to_owned())
            .and_then(|value| value.parse::<u32>().ok())
            .unwrap_or(0)
    };
    tx.commit()
        .map_err(|error| StoreError::Commit(error.to_string()))?;
    Ok(version)
}

/// v1: crea las tablas del catálogo.
fn create_tables(tx: &WriteTransaction) -> Result<(), StoreError> {
    tx.open_table(DOCUMENTS)
        .map_err(|error| table_error(DOCUMENTS.name(), error))?;
    tx.open_table(DOCUMENTS_BY_PATH)
        .map_err(|error| table_error(DOCUMENTS_BY_PATH.name(), error))?;
    tx.open_table(crate::schema::READING_STATE)
        .map_err(|error| table_error(crate::schema::READING_STATE.name(), error))?;
    Ok(())
}

/// v2: reescribe los registros con el estado tipado y reconstruye el índice
/// por ruta.
///
/// Los catálogos de M1 guardaban `status` como cadena. Al pasar a
/// [`DocumentStatus`] el formato sigue siendo el mismo (`snake_case`), pero la
/// reescritura normaliza cualquier valor desconocido a `failed` con el motivo
/// anotado y deja `documents_by_path` coherente con `documents`.
fn normalize_documents(tx: &WriteTransaction) -> Result<(), StoreError> {
    let mut records = Vec::new();
    {
        let documents = tx
            .open_table(DOCUMENTS)
            .map_err(|error| table_error(DOCUMENTS.name(), error))?;
        let entries = documents
            .iter()
            .map_err(|error| table_error(DOCUMENTS.name(), error))?;
        for entry in entries {
            let (_key, value) = entry.map_err(|error| table_error(DOCUMENTS.name(), error))?;
            let legacy: LegacyDocument = serde_json::from_slice(value.value())
                .map_err(|error| StoreError::Decode(error.to_string()))?;
            records.push(legacy.into_record());
        }
    }

    rewrite_documents(tx, records)
}

/// v3: quita el prefijo verbatim de Windows de las rutas guardadas.
///
/// Las fichas importadas antes guardaban `\\?\C:\...` porque así lo devuelve
/// `std::fs::canonicalize`. El prefijo sobraba en la biblioteca, en
/// `--search` y al comparar con una ruta escrita a mano. La ruta sigue siendo
/// la canónica: solo cambia su forma de texto.
/// v4: crea la tabla `reading_stats` para estadísticas locales de lectura.
fn create_reading_stats(tx: &WriteTransaction) -> Result<(), StoreError> {
    tx.open_table(crate::schema::READING_STATS)
        .map_err(|error| table_error(crate::schema::READING_STATS.name(), error))?;
    Ok(())
}

/// v5: crea las tablas `user_bookmarks` y `collections`.
fn create_bookmarks_and_collections(tx: &WriteTransaction) -> Result<(), StoreError> {
    tx.open_table(crate::schema::USER_BOOKMARKS)
        .map_err(|error| table_error(crate::schema::USER_BOOKMARKS.name(), error))?;
    tx.open_table(crate::schema::COLLECTIONS)
        .map_err(|error| table_error(crate::schema::COLLECTIONS.name(), error))?;
    Ok(())
}

fn strip_verbatim_paths(tx: &WriteTransaction) -> Result<(), StoreError> {
    let mut records = Vec::new();
    {
        let documents = tx
            .open_table(DOCUMENTS)
            .map_err(|error| table_error(DOCUMENTS.name(), error))?;
        let entries = documents
            .iter()
            .map_err(|error| table_error(DOCUMENTS.name(), error))?;
        for entry in entries {
            let (_key, value) = entry.map_err(|error| table_error(DOCUMENTS.name(), error))?;
            let mut record: DocumentRecord = serde_json::from_slice(value.value())
                .map_err(|error| StoreError::Decode(error.to_string()))?;
            record.path = strip_verbatim_prefix(&record.path);
            record.display_path = strip_verbatim_prefix(&record.display_path);
            records.push(record);
        }
    }

    rewrite_documents(tx, records)
}

/// Reescribe `records` y reconstruye `documents_by_path` por completo.
fn rewrite_documents(
    tx: &WriteTransaction,
    mut records: Vec<DocumentRecord>,
) -> Result<(), StoreError> {
    // Orden estable para que dos rutas repetidas resuelvan siempre igual.
    records.sort_by(|a, b| a.path.cmp(&b.path));

    {
        let mut documents = tx
            .open_table(DOCUMENTS)
            .map_err(|error| table_error(DOCUMENTS.name(), error))?;
        let mut by_path = tx
            .open_table(DOCUMENTS_BY_PATH)
            .map_err(|error| table_error(DOCUMENTS_BY_PATH.name(), error))?;

        // Reconstrucción total: elimina entradas huérfanas de documentos que ya
        // no existen y añade las que faltaban.
        let mut stale = Vec::new();
        let entries = by_path
            .iter()
            .map_err(|error| table_error(DOCUMENTS_BY_PATH.name(), error))?;
        for entry in entries {
            let (key, _value) =
                entry.map_err(|error| table_error(DOCUMENTS_BY_PATH.name(), error))?;
            stale.push(key.value().to_owned());
        }
        for key in &stale {
            by_path
                .remove(key.as_str())
                .map_err(|error| table_error(DOCUMENTS_BY_PATH.name(), error))?;
        }

        for record in &records {
            let encoded = serde_json::to_vec(record)
                .map_err(|error| StoreError::Encode(error.to_string()))?;
            documents
                .insert(record.id.as_str(), encoded.as_slice())
                .map_err(|error| table_error(DOCUMENTS.name(), error))?;
            by_path
                .insert(record.path.as_str(), record.id.as_str())
                .map_err(|error| table_error(DOCUMENTS_BY_PATH.name(), error))?;
        }
    }

    Ok(())
}

/// Forma en que M1 guardaba un documento, con `status` como cadena.
#[derive(Deserialize)]
struct LegacyDocument {
    id: String,
    path: String,
    #[serde(default)]
    display_path: String,
    #[serde(default)]
    content_hash: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    author: Option<String>,
    #[serde(default)]
    page_count: u32,
    #[serde(default)]
    size_bytes: u64,
    #[serde(default)]
    mtime_unix: i64,
    #[serde(default)]
    added_at: String,
    #[serde(default)]
    updated_at: String,
    #[serde(default)]
    last_opened_at: Option<String>,
    status: String,
    #[serde(default)]
    pages_done: u32,
    #[serde(default)]
    failure: Option<String>,
    #[serde(default)]
    favorite: bool,
    #[serde(default)]
    tags: Vec<String>,
}

impl LegacyDocument {
    fn into_record(self) -> DocumentRecord {
        let (status, failure) = match DocumentStatus::parse(&self.status) {
            Some(status) => (status, self.failure),
            None => (
                DocumentStatus::Failed,
                Some(unknown_status_detail(&self.status, self.failure)),
            ),
        };

        let display_path = if self.display_path.is_empty() {
            self.path.clone()
        } else {
            self.display_path
        };

        DocumentRecord {
            id: self.id,
            path: self.path,
            display_path,
            content_hash: self.content_hash,
            title: self.title,
            author: self.author,
            page_count: self.page_count,
            size_bytes: self.size_bytes,
            mtime_unix: self.mtime_unix,
            added_at: self.added_at,
            updated_at: self.updated_at,
            last_opened_at: self.last_opened_at,
            status,
            pages_done: self.pages_done,
            failure,
            favorite: self.favorite,
            tags: self.tags,
            text_chars: 0,
            scanned: false,
            manual_title: false,
            manual_author: false,
            read: false,
            text_source: woffices_core::TextSource::Native,
            ocr_engine: None,
            ocr_lang: None,
        }
    }
}

/// Conserva el motivo previo, si lo había, y añade el estado normalizado.
fn unknown_status_detail(status: &str, previous: Option<String>) -> String {
    let detail = format!("estado desconocido «{status}» normalizado a fallido");
    match previous {
        Some(existing) => format!("{existing}; {detail}"),
        None => detail,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    use redb::ReadableTable;
    use serde_json::json;

    use crate::schema::CatalogStore;

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    /// Directorio temporal con limpieza RAII, sin dependencias externas.
    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new() -> Self {
            let unique = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "woffices-migrations-{}-{unique}",
                std::process::id()
            ));
            std::fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    /// Registro con el formato exacto que escribía M1 (estado como cadena).
    fn legacy_record(id: &str, path: &str, status: &str) -> serde_json::Value {
        json!({
            "id": id,
            "path": path,
            "display_path": path,
            "content_hash": format!("hash-{id}"),
            "title": format!("Documento {id}"),
            "author": null,
            "page_count": 4,
            "size_bytes": 1024,
            "mtime_unix": 1_700_000_000,
            "added_at": "2026-12-01T10:00:00Z",
            "updated_at": "2026-12-02T10:00:00Z",
            "last_opened_at": null,
            "status": status,
            "pages_done": 4,
            "failure": null,
            "favorite": false,
        })
    }

    /// Crea un catálogo con el esquema y el formato de M1 (versión 1).
    fn write_legacy_catalog(
        path: &Path,
        records: &[serde_json::Value],
        stale_paths: &[(&str, &str)],
    ) {
        let db = Database::create(path).expect("create legacy db");
        let tx = db.begin_write().expect("legacy write");
        {
            let mut documents = tx.open_table(DOCUMENTS).expect("documents table");
            let mut by_path = tx.open_table(DOCUMENTS_BY_PATH).expect("by_path table");
            for record in records {
                let id = record["id"].as_str().expect("id");
                let doc_path = record["path"].as_str().expect("path");
                let encoded = serde_json::to_vec(record).expect("encode legacy");
                documents
                    .insert(id, encoded.as_slice())
                    .expect("insert legacy doc");
                by_path.insert(doc_path, id).expect("insert legacy path");
            }
            for (doc_path, id) in stale_paths {
                by_path.insert(*doc_path, *id).expect("insert stale path");
            }
            let mut meta = tx.open_table(META).expect("meta table");
            meta.insert(SCHEMA_KEY, "1").expect("schema version");
        }
        tx.commit().expect("commit legacy");
    }

    /// Cuenta las fichas sin pasar por `CatalogStore` (referencia independiente).
    fn raw_document_ids(path: &Path) -> Vec<String> {
        let db = Database::open(path).expect("open raw db");
        let tx = db.begin_read().expect("raw read");
        let documents = tx.open_table(DOCUMENTS).expect("raw documents");
        let mut ids = Vec::new();
        for entry in documents.iter().expect("raw iter") {
            let (key, _value) = entry.expect("raw entry");
            ids.push(key.value().to_owned());
        }
        ids.sort();
        ids
    }

    fn stored_version(path: &Path) -> u32 {
        let db = Database::open(path).expect("open for version");
        let tx = db.begin_read().expect("version read");
        let meta = tx.open_table(META).expect("meta");
        meta.get(SCHEMA_KEY)
            .expect("get version")
            .map(|value| value.value().parse().expect("parse version"))
            .expect("version present")
    }

    #[test]
    fn opens_m1_catalog_without_losing_records() {
        let dir = TempDir::new();
        let path = dir.path().join("catalog.redb");
        let legacy = vec![
            legacy_record("doc-a", "C:/docs/a.pdf", "ready"),
            legacy_record("doc-b", "C:/docs/b.pdf", "pending"),
            legacy_record("doc-c", "C:/docs/c.pdf", "failed"),
        ];
        write_legacy_catalog(&path, &legacy, &[]);
        let before = raw_document_ids(&path);
        assert_eq!(before.len(), 3, "el fixture debe tener tres fichas");

        let store = CatalogStore::open(&path).expect("open migrated store");
        let mut after: Vec<String> = store
            .list_documents()
            .expect("list")
            .into_iter()
            .map(|record| record.id)
            .collect();
        after.sort();
        assert_eq!(before, after, "no debe perderse ninguna ficha");

        let a = store
            .get_document("doc-a")
            .expect("get")
            .expect("doc-a present");
        assert_eq!(a.status, DocumentStatus::Ready);
        assert_eq!(a.pages_done, 4);

        // redb bloquea el archivo por proceso: se cierra antes de releerlo.
        drop(store);
        assert_eq!(stored_version(&path), SCHEMA_VERSION);
    }

    #[test]
    fn rebuilds_path_index_and_drops_orphans() {
        let dir = TempDir::new();
        let path = dir.path().join("catalog.redb");
        let legacy = vec![legacy_record("doc-a", "C:/docs/a.pdf", "ready")];
        // Entrada huérfana: apunta a un documento que ya no existe.
        write_legacy_catalog(&path, &legacy, &[("C:/docs/borrado.pdf", "doc-borrado")]);

        let store = CatalogStore::open(&path).expect("open migrated store");
        assert!(
            store
                .get_document_by_path("C:/docs/borrado.pdf")
                .expect("orphan lookup")
                .is_none(),
            "el índice por ruta no debe conservar huérfanos"
        );
        let found = store
            .get_document_by_path("C:/docs/a.pdf")
            .expect("path lookup")
            .expect("ficha presente");
        assert_eq!(found.id, "doc-a");
    }

    #[test]
    fn normalizes_unknown_status_to_failed() {
        let dir = TempDir::new();
        let path = dir.path().join("catalog.redb");
        let mut broken = legacy_record("doc-raro", "C:/docs/raro.pdf", "extraviado");
        broken["failure"] = json!("lectura interrumpida");
        write_legacy_catalog(&path, &[broken], &[]);

        let store = CatalogStore::open(&path).expect("open migrated store");
        let record = store
            .get_document("doc-raro")
            .expect("get")
            .expect("ficha presente");
        assert_eq!(record.status, DocumentStatus::Failed);
        let failure = record.failure.expect("motivo anotado");
        assert!(failure.contains("extraviado"));
        assert!(failure.contains("lectura interrumpida"));
    }

    fn record(id: &str, path: &str) -> DocumentRecord {
        DocumentRecord {
            id: id.to_owned(),
            path: path.to_owned(),
            display_path: path.to_owned(),
            content_hash: format!("hash-{id}"),
            title: format!("Documento {id}"),
            author: None,
            page_count: 4,
            size_bytes: 1024,
            mtime_unix: 1_700_000_000,
            added_at: "2026-12-01T10:00:00Z".to_owned(),
            updated_at: "2026-12-02T10:00:00Z".to_owned(),
            last_opened_at: None,
            status: DocumentStatus::Ready,
            pages_done: 4,
            failure: None,
            favorite: false,
            tags: Vec::new(),
            text_chars: 0,
            scanned: false,
            manual_title: false,
            manual_author: false,
            read: false,
            text_source: woffices_core::TextSource::Native,
            ocr_engine: None,
            ocr_lang: None,
        }
    }

    /// Crea un catálogo ya migrado a `version`, con registros del modelo actual.
    fn write_catalog_at_version(path: &Path, records: &[DocumentRecord], version: u32) {
        let db = Database::create(path).expect("create db");
        let tx = db.begin_write().expect("write");
        {
            let mut documents = tx.open_table(DOCUMENTS).expect("documents table");
            let mut by_path = tx.open_table(DOCUMENTS_BY_PATH).expect("by_path table");
            for record in records {
                let encoded = serde_json::to_vec(record).expect("encode record");
                documents
                    .insert(record.id.as_str(), encoded.as_slice())
                    .expect("insert record");
                by_path
                    .insert(record.path.as_str(), record.id.as_str())
                    .expect("insert path");
            }
            let mut meta = tx.open_table(META).expect("meta table");
            let version = version.to_string();
            meta.insert(SCHEMA_KEY, version.as_str())
                .expect("schema version");
        }
        tx.commit().expect("commit catalog");
    }

    #[test]
    fn strips_the_verbatim_prefix_from_stored_paths() {
        let dir = TempDir::new();
        let path = dir.path().join("catalog.redb");
        let records = [
            record("doc-a", r"\\?\C:\docs\a.pdf"),
            record("doc-b", r"\\?\UNC\srv\recurso\b.pdf"),
        ];
        write_catalog_at_version(&path, &records, 2);

        let store = CatalogStore::open(&path).expect("open migrated store");
        let a = store
            .get_document("doc-a")
            .expect("get a")
            .expect("doc-a present");
        assert_eq!(a.path, r"C:\docs\a.pdf");
        assert_eq!(a.display_path, r"C:\docs\a.pdf");
        assert!(
            store
                .get_document_by_path(r"C:\docs\a.pdf")
                .expect("path lookup")
                .is_some(),
            "el índice por ruta debe usar la ruta limpia"
        );

        let b = store
            .get_document("doc-b")
            .expect("get b")
            .expect("doc-b present");
        assert_eq!(b.path, r"\\srv\recurso\b.pdf");

        drop(store);
        assert_eq!(stored_version(&path), SCHEMA_VERSION);
    }

    #[test]
    fn rejects_newer_schema() {
        let dir = TempDir::new();
        let path = dir.path().join("catalog.redb");
        write_legacy_catalog(&path, &[], &[]);

        let db = Database::open(&path).expect("open raw");
        let tx = db.begin_write().expect("write");
        {
            let mut meta = tx.open_table(META).expect("meta");
            let future = (SCHEMA_VERSION + 1).to_string();
            meta.insert(SCHEMA_KEY, future.as_str())
                .expect("set future");
        }
        tx.commit().expect("commit future");
        drop(db);

        let outcome = CatalogStore::open(&path);
        assert!(
            matches!(outcome, Err(StoreError::NewerSchema { .. })),
            "una base más nueva debe rechazarse, no sobrescribirse"
        );
    }

    /// Verifica un catálogo real aportado por el usuario.
    ///
    /// Solo se ejecuta si existe `WOFFICES_TEST_CATALOG`; nunca lee una ruta
    /// fija para que las pruebas no toquen datos de la máquina.
    #[test]
    fn opens_external_catalog_when_provided() {
        let Ok(external) = std::env::var("WOFFICES_TEST_CATALOG") else {
            return;
        };
        let source = PathBuf::from(external);
        let dir = TempDir::new();
        let copy = dir.path().join("catalog.redb");
        std::fs::copy(&source, &copy).expect("copiar catálogo externo");

        let before = raw_document_ids(&copy);
        println!("catálogo externo: {} fichas antes de migrar", before.len());
        let store = CatalogStore::open(&copy).expect("abrir catálogo externo migrado");
        let mut after: Vec<String> = store
            .list_documents()
            .expect("listar catálogo externo")
            .into_iter()
            .map(|record| record.id)
            .collect();
        after.sort();
        assert_eq!(
            before, after,
            "el catálogo externo debe conservar todas sus fichas"
        );
    }

    #[test]
    fn migrates_v4_catalog_to_v5_preserving_records_and_creating_tables() {
        let dir = TempDir::new();
        let path = dir.path().join("catalog.redb");
        let records = [record("doc-1", r"C:\docs\manual.pdf")];
        write_catalog_at_version(&path, &records, 4);
        {
            let db = Database::open(&path).expect("open v4");
            let tx = db.begin_write().expect("write v4");
            {
                let mut stats = tx
                    .open_table(crate::schema::READING_STATS)
                    .expect("stats table");
                let encoded = serde_json::to_vec(&crate::schema::ReadingStatsRecord {
                    document_id: "doc-1".to_owned(),
                    seconds_read: 42,
                    pages_seen: vec![0b0001],
                })
                .expect("encode stats");
                stats.insert("doc-1", encoded.as_slice()).expect("insert");
            }
            tx.commit().expect("commit stats");
        }

        let store = CatalogStore::open(&path).expect("open migrated v5");
        assert_eq!(store.schema_version().expect("version"), 5);
        assert_eq!(store.list_documents().expect("docs").len(), 1);
        assert_eq!(
            store
                .get_reading_stats("doc-1")
                .expect("stats")
                .expect("present")
                .seconds_read,
            42
        );
        assert!(store.list_bookmarks("doc-1").expect("bookmarks").is_empty());
        store
            .upsert_bookmark(&woffices_core::UserBookmark {
                id: "bm-1".to_owned(),
                document_id: "doc-1".to_owned(),
                page: 2,
                scroll_y: 80.0,
                label: "Cap. 2".to_owned(),
                created_at: "2026-12-29T12:00:00Z".to_owned(),
            })
            .expect("insert bookmark");
        assert_eq!(store.list_bookmarks("doc-1").expect("list").len(), 1);
    }
}
