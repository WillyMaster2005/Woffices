use std::path::{Path, PathBuf};

use redb::{Database, ReadableTable, TableDefinition, TableHandle};
use serde::{Deserialize, Serialize};
use woffices_core::{DocumentId, DocumentStatus};

use crate::error::StoreError;

const DOCUMENTS: TableDefinition<&str, &[u8]> = TableDefinition::new("documents");
const DOCUMENTS_BY_PATH: TableDefinition<&str, &str> = TableDefinition::new("documents_by_path");
const READING_STATE: TableDefinition<&str, &[u8]> = TableDefinition::new("reading_state");
const META: TableDefinition<&str, &str> = TableDefinition::new("meta");

const SCHEMA_VERSION: u32 = 1;
const SCHEMA_KEY: &str = "schema_version";

/// Registro persistido de un documento. Los campos reflejan el modelo de M1.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentRecord {
    pub id: String,
    pub path: String,
    pub display_path: String,
    pub content_hash: String,
    pub title: String,
    pub author: Option<String>,
    pub page_count: u32,
    pub size_bytes: u64,
    pub mtime_unix: i64,
    pub added_at: String,
    pub updated_at: String,
    pub last_opened_at: Option<String>,
    pub status: String,
    pub pages_done: u32,
    pub failure: Option<String>,
    pub favorite: bool,
}

impl DocumentRecord {
    /// Crea un registro nuevo en estado pendiente.
    #[must_use]
    pub fn new_pending(
        id: DocumentId,
        path: PathBuf,
        content_hash: String,
        size_bytes: u64,
        mtime_unix: i64,
        now_rfc3339: String,
    ) -> Self {
        let display_path = path.display().to_string();
        let title = path
            .file_stem()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .unwrap_or("Documento sin título")
            .to_owned();
        let path = path.display().to_string();
        Self {
            id: id.as_str().to_owned(),
            path,
            display_path,
            content_hash,
            title,
            author: None,
            page_count: 0,
            size_bytes,
            mtime_unix,
            added_at: now_rfc3339.clone(),
            updated_at: now_rfc3339,
            last_opened_at: None,
            status: DocumentStatus::Pending.as_str().to_owned(),
            pages_done: 0,
            failure: None,
            favorite: false,
        }
    }

    fn status_enum(&self) -> Option<DocumentStatus> {
        DocumentStatus::parse(&self.status)
    }
}

/// Estado de lectura persistido.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadingStateRecord {
    pub document_id: String,
    pub page: u32,
    pub scroll_offset: f32,
    pub zoom: f32,
    pub updated_at: String,
}

/// Catálogo local respaldado por redb.
pub struct CatalogStore {
    db: Database,
}

impl CatalogStore {
    /// Abre o crea el catálogo en `path`.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| StoreError::Open {
                path: path.to_path_buf(),
                detail: error.to_string(),
            })?;
        }

        let db = if path.exists() {
            Database::open(path).map_err(|error| StoreError::Open {
                path: path.to_path_buf(),
                detail: error.to_string(),
            })?
        } else {
            Database::create(path).map_err(|error| StoreError::Open {
                path: path.to_path_buf(),
                detail: error.to_string(),
            })?
        };

        let store = Self { db };
        store.ensure_schema()?;
        Ok(store)
    }

    fn ensure_schema(&self) -> Result<(), StoreError> {
        let tx = self
            .db
            .begin_write()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        {
            let mut meta = tx
                .open_table(META)
                .map_err(|error| table_error(META.name(), error))?;
            let existing = meta
                .get(SCHEMA_KEY)
                .map_err(|error| table_error(META.name(), error))?
                .map(|value| value.value().to_owned());
            match existing {
                None => {
                    let version = SCHEMA_VERSION.to_string();
                    meta.insert(SCHEMA_KEY, version.as_str())
                        .map_err(|error| table_error(META.name(), error))?;
                }
                Some(value) => {
                    let found = value.parse::<u32>().unwrap_or(0);
                    if found > SCHEMA_VERSION {
                        return Err(StoreError::NewerSchema {
                            found,
                            supported: SCHEMA_VERSION,
                        });
                    }
                }
            }
            // Ensure tables exist.
            tx.open_table(DOCUMENTS)
                .map_err(|error| table_error(DOCUMENTS.name(), error))?;
            tx.open_table(DOCUMENTS_BY_PATH)
                .map_err(|error| table_error(DOCUMENTS_BY_PATH.name(), error))?;
            tx.open_table(READING_STATE)
                .map_err(|error| table_error(READING_STATE.name(), error))?;
        }
        tx.commit()
            .map_err(|error| StoreError::Commit(error.to_string()))?;
        Ok(())
    }

    /// Inserta o actualiza un documento y su índice por ruta.
    pub fn upsert_document(&self, record: &DocumentRecord) -> Result<(), StoreError> {
        let encoded =
            serde_json::to_vec(record).map_err(|error| StoreError::Encode(error.to_string()))?;
        let tx = self
            .db
            .begin_write()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        {
            let mut docs = tx
                .open_table(DOCUMENTS)
                .map_err(|error| table_error(DOCUMENTS.name(), error))?;
            let mut by_path = tx
                .open_table(DOCUMENTS_BY_PATH)
                .map_err(|error| table_error(DOCUMENTS_BY_PATH.name(), error))?;

            // Si la ruta cambió, retirar el índice anterior.
            if let Some(existing) = docs
                .get(record.id.as_str())
                .map_err(|error| table_error(DOCUMENTS.name(), error))?
            {
                let old: DocumentRecord = serde_json::from_slice(existing.value())
                    .map_err(|error| StoreError::Decode(error.to_string()))?;
                if old.path != record.path {
                    let _ = by_path.remove(old.path.as_str());
                }
            }

            docs.insert(record.id.as_str(), encoded.as_slice())
                .map_err(|error| table_error(DOCUMENTS.name(), error))?;
            by_path
                .insert(record.path.as_str(), record.id.as_str())
                .map_err(|error| table_error(DOCUMENTS_BY_PATH.name(), error))?;
        }
        tx.commit()
            .map_err(|error| StoreError::Commit(error.to_string()))
    }

    /// Obtiene un documento por id.
    pub fn get_document(&self, id: &str) -> Result<Option<DocumentRecord>, StoreError> {
        let tx = self
            .db
            .begin_read()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        let docs = tx
            .open_table(DOCUMENTS)
            .map_err(|error| table_error(DOCUMENTS.name(), error))?;
        let Some(value) = docs
            .get(id)
            .map_err(|error| table_error(DOCUMENTS.name(), error))?
        else {
            return Ok(None);
        };
        let record = serde_json::from_slice(value.value())
            .map_err(|error| StoreError::Decode(error.to_string()))?;
        Ok(Some(record))
    }

    /// Obtiene un documento por ruta canónica.
    pub fn get_document_by_path(&self, path: &str) -> Result<Option<DocumentRecord>, StoreError> {
        let tx = self
            .db
            .begin_read()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        let by_path = tx
            .open_table(DOCUMENTS_BY_PATH)
            .map_err(|error| table_error(DOCUMENTS_BY_PATH.name(), error))?;
        let Some(id) = by_path
            .get(path)
            .map_err(|error| table_error(DOCUMENTS_BY_PATH.name(), error))?
        else {
            return Ok(None);
        };
        let id = id.value().to_owned();
        drop(by_path);
        drop(tx);
        self.get_document(&id)
    }

    /// Devuelve documentos cuyo hash coincide.
    pub fn documents_by_hash(&self, hash: &str) -> Result<Vec<DocumentRecord>, StoreError> {
        // M1: escaneo lineal; M2 puede añadir índice secundario por hash.
        let mut matches = Vec::new();
        for record in self.list_documents()? {
            if record.content_hash == hash {
                matches.push(record);
            }
        }
        Ok(matches)
    }

    /// Lista todos los documentos.
    pub fn list_documents(&self) -> Result<Vec<DocumentRecord>, StoreError> {
        let tx = self
            .db
            .begin_read()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        let docs = tx
            .open_table(DOCUMENTS)
            .map_err(|error| table_error(DOCUMENTS.name(), error))?;
        let mut out = Vec::new();
        let iter = docs
            .iter()
            .map_err(|error| table_error(DOCUMENTS.name(), error))?;
        for entry in iter {
            let (_key, value) = entry.map_err(|error| table_error(DOCUMENTS.name(), error))?;
            let record: DocumentRecord = serde_json::from_slice(value.value())
                .map_err(|error| StoreError::Decode(error.to_string()))?;
            out.push(record);
        }
        Ok(out)
    }

    /// Actualiza el estado y el progreso de páginas.
    pub fn update_status(
        &self,
        id: &str,
        status: DocumentStatus,
        pages_done: u32,
        failure: Option<String>,
        updated_at: &str,
    ) -> Result<bool, StoreError> {
        self.update_document(id, |record| {
            record.status = status.as_str().to_owned();
            record.pages_done = pages_done;
            record.failure = failure;
            record.updated_at = updated_at.to_owned();
        })
    }

    /// Marca o desmarca favorito.
    pub fn set_favorite(
        &self,
        id: &str,
        favorite: bool,
        updated_at: &str,
    ) -> Result<bool, StoreError> {
        self.update_document(id, |record| {
            record.favorite = favorite;
            record.updated_at = updated_at.to_owned();
        })
    }

    /// Guarda el estado de lectura.
    pub fn save_reading_state(&self, state: &ReadingStateRecord) -> Result<(), StoreError> {
        let encoded =
            serde_json::to_vec(state).map_err(|error| StoreError::Encode(error.to_string()))?;
        let tx = self
            .db
            .begin_write()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        {
            let mut table = tx
                .open_table(READING_STATE)
                .map_err(|error| table_error(READING_STATE.name(), error))?;
            table
                .insert(state.document_id.as_str(), encoded.as_slice())
                .map_err(|error| table_error(READING_STATE.name(), error))?;
        }
        tx.commit()
            .map_err(|error| StoreError::Commit(error.to_string()))
    }

    /// Obtiene el estado de lectura de un documento.
    pub fn get_reading_state(
        &self,
        document_id: &str,
    ) -> Result<Option<ReadingStateRecord>, StoreError> {
        let tx = self
            .db
            .begin_read()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        let table = tx
            .open_table(READING_STATE)
            .map_err(|error| table_error(READING_STATE.name(), error))?;
        let Some(value) = table
            .get(document_id)
            .map_err(|error| table_error(READING_STATE.name(), error))?
        else {
            return Ok(None);
        };
        let record = serde_json::from_slice(value.value())
            .map_err(|error| StoreError::Decode(error.to_string()))?;
        Ok(Some(record))
    }

    fn update_document(
        &self,
        id: &str,
        update: impl FnOnce(&mut DocumentRecord),
    ) -> Result<bool, StoreError> {
        let tx = self
            .db
            .begin_write()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        let updated;
        {
            let mut docs = tx
                .open_table(DOCUMENTS)
                .map_err(|error| table_error(DOCUMENTS.name(), error))?;
            let Some(existing) = docs
                .get(id)
                .map_err(|error| table_error(DOCUMENTS.name(), error))?
            else {
                return Ok(false);
            };
            let mut record: DocumentRecord = serde_json::from_slice(existing.value())
                .map_err(|error| StoreError::Decode(error.to_string()))?;
            drop(existing);
            update(&mut record);
            // Mantener coherencia básica del estado.
            if record.status_enum().is_none() {
                record.status = DocumentStatus::Failed.as_str().to_owned();
                record.failure = Some("estado inválido persistido".to_owned());
            }
            let encoded = serde_json::to_vec(&record)
                .map_err(|error| StoreError::Encode(error.to_string()))?;
            docs.insert(id, encoded.as_slice())
                .map_err(|error| table_error(DOCUMENTS.name(), error))?;
            updated = true;
        }
        tx.commit()
            .map_err(|error| StoreError::Commit(error.to_string()))?;
        Ok(updated)
    }
}

fn table_error(table: &'static str, error: impl std::fmt::Display) -> StoreError {
    StoreError::Table {
        table,
        detail: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    /// Directorio temporal mínimo con limpieza RAII, sin dependencias externas.
    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new() -> Self {
            let unique = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("woffices-store-{}-{unique}", std::process::id()));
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

    fn temp_db() -> (TempDir, PathBuf) {
        let dir = TempDir::new();
        let path = dir.path().join("catalog.redb");
        (dir, path)
    }

    fn sample_record(id: &str, path: &str) -> DocumentRecord {
        DocumentRecord::new_pending(
            DocumentId::new(id),
            PathBuf::from(path),
            "hash-a".to_owned(),
            123,
            1_700_000_000,
            "2026-12-07T00:00:00Z".to_owned(),
        )
    }

    #[test]
    fn upsert_and_get_round_trip() {
        let (_dir, path) = temp_db();
        let store = CatalogStore::open(&path).expect("open store");
        let record = sample_record("doc-1", "C:/docs/uno.pdf");
        store.upsert_document(&record).expect("upsert");

        let loaded = store.get_document("doc-1").expect("get").expect("exists");
        assert_eq!(loaded, record);
        let by_path = store
            .get_document_by_path("C:/docs/uno.pdf")
            .expect("by path")
            .expect("exists");
        assert_eq!(by_path.id, "doc-1");
    }

    #[test]
    fn upsert_updates_path_index() {
        let (_dir, path) = temp_db();
        let store = CatalogStore::open(&path).expect("open store");
        let mut record = sample_record("doc-1", "C:/docs/uno.pdf");
        store.upsert_document(&record).expect("upsert");

        record.path = "C:/docs/dos.pdf".to_owned();
        record.display_path = record.path.clone();
        store.upsert_document(&record).expect("upsert moved");

        assert!(
            store
                .get_document_by_path("C:/docs/uno.pdf")
                .expect("old path")
                .is_none()
        );
        let moved = store
            .get_document_by_path("C:/docs/dos.pdf")
            .expect("new path")
            .expect("exists");
        assert_eq!(moved.id, "doc-1");
    }

    #[test]
    fn status_favorite_and_reading_state() {
        let (_dir, path) = temp_db();
        let store = CatalogStore::open(&path).expect("open store");
        store
            .upsert_document(&sample_record("doc-1", "C:/docs/uno.pdf"))
            .expect("upsert");

        let changed = store
            .update_status(
                "doc-1",
                DocumentStatus::Ready,
                10,
                None,
                "2026-12-07T01:00:00Z",
            )
            .expect("status");
        assert!(changed);
        store
            .set_favorite("doc-1", true, "2026-12-07T01:00:00Z")
            .expect("favorite");

        let loaded = store.get_document("doc-1").expect("get").expect("exists");
        assert_eq!(loaded.status, "ready");
        assert_eq!(loaded.pages_done, 10);
        assert!(loaded.favorite);

        let state = ReadingStateRecord {
            document_id: "doc-1".to_owned(),
            page: 3,
            scroll_offset: 120.5,
            zoom: 1.25,
            updated_at: "2026-12-07T01:00:00Z".to_owned(),
        };
        store.save_reading_state(&state).expect("save state");
        let loaded_state = store
            .get_reading_state("doc-1")
            .expect("get state")
            .expect("exists");
        assert_eq!(loaded_state.page, 3);
        assert!((loaded_state.zoom - 1.25).abs() < f32::EPSILON);
    }

    #[test]
    fn finds_documents_by_hash() {
        let (_dir, path) = temp_db();
        let store = CatalogStore::open(&path).expect("open store");
        let mut a = sample_record("doc-1", "C:/docs/a.pdf");
        a.content_hash = "same".to_owned();
        let mut b = sample_record("doc-2", "C:/docs/b.pdf");
        b.content_hash = "same".to_owned();
        let c = sample_record("doc-3", "C:/docs/c.pdf");
        store.upsert_document(&a).expect("a");
        store.upsert_document(&b).expect("b");
        store.upsert_document(&c).expect("c");

        let matches = store.documents_by_hash("same").expect("hash");
        assert_eq!(matches.len(), 2);
    }
}
