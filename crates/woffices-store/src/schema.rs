use std::path::{Path, PathBuf};

use redb::{Database, ReadableTable, TableDefinition, TableHandle};
use serde::{Deserialize, Serialize};
use woffices_core::{DocumentFilter, DocumentId, DocumentStatus, QueryDocument};

use crate::error::{StoreError, table_error};
use crate::migrations;

pub(crate) const DOCUMENTS: TableDefinition<&str, &[u8]> = TableDefinition::new("documents");
pub(crate) const DOCUMENTS_BY_PATH: TableDefinition<&str, &str> =
    TableDefinition::new("documents_by_path");
pub(crate) const READING_STATE: TableDefinition<&str, &[u8]> =
    TableDefinition::new("reading_state");
pub(crate) const READING_STATS: TableDefinition<&str, &[u8]> =
    TableDefinition::new("reading_stats");
pub(crate) const META: TableDefinition<&str, &str> = TableDefinition::new("meta");

/// Versión de esquema que entiende este binario. Cada incremento exige un paso
/// nuevo en [`migrations::MIGRATIONS`].
pub const SCHEMA_VERSION: u32 = 4;
pub(crate) const SCHEMA_KEY: &str = "schema_version";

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
    pub status: DocumentStatus,
    pub pages_done: u32,
    pub failure: Option<String>,
    pub favorite: bool,
    /// Etiquetas del usuario, en el orden en que se añadieron.
    ///
    /// `serde(default)` permite abrir catálogos escritos antes de que
    /// existieran las etiquetas sin migrar el archivo.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Caracteres totales extraídos y normalizados en el documento (M2).
    #[serde(default)]
    pub text_chars: u64,
    /// `true` si el documento fue clasificado como escaneado («Sin texto», M2).
    #[serde(default)]
    pub scanned: bool,
    /// `true` cuando el título fue fijado manualmente por el usuario (`RF-CAT-02`).
    #[serde(default)]
    pub manual_title: bool,
    /// `true` cuando el autor fue fijado manualmente por el usuario (`RF-CAT-02`).
    #[serde(default)]
    pub manual_author: bool,
    /// `true` cuando el documento está marcado como leído (`RF-ORG-05`).
    #[serde(default)]
    pub read: bool,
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
            status: DocumentStatus::Pending,
            pages_done: 0,
            failure: None,
            favorite: false,
            tags: Vec::new(),
            text_chars: 0,
            scanned: false,
            manual_title: false,
            manual_author: false,
            read: false,
        }
    }
}

/// El registro es lo que consulta la biblioteca: el filtro vive en el dominio
/// y el catálogo solo aporta los campos.
impl QueryDocument for DocumentRecord {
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

/// Estado de lectura persistido.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadingStateRecord {
    pub document_id: String,
    pub page: u32,
    pub scroll_offset: f32,
    pub zoom: f32,
    pub updated_at: String,
}

/// Estadísticas locales de lectura por documento.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReadingStatsRecord {
    pub document_id: String,
    pub seconds_read: u64,
    pub pages_seen: Vec<u8>,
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

        migrations::apply(&db)?;
        Ok(Self { db })
    }

    /// Inserta o actualiza un documento y su índice por ruta.
    pub fn upsert_document(&self, record: &DocumentRecord) -> Result<(), StoreError> {
        self.upsert_documents_batch(std::slice::from_ref(record))
    }

    /// Inserta o actualiza un lote de documentos en una sola transacción de escritura.
    ///
    /// Evita un `commit` por archivo en importaciones masivas y reconciliaciones.
    pub fn upsert_documents_batch(&self, records: &[DocumentRecord]) -> Result<(), StoreError> {
        if records.is_empty() {
            return Ok(());
        }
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

            for record in records {
                let encoded = serde_json::to_vec(record)
                    .map_err(|error| StoreError::Encode(error.to_string()))?;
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
        }
        tx.commit()
            .map_err(|error| StoreError::Commit(error.to_string()))
    }

    /// Elimina uno o varios documentos del catálogo junto con su índice de ruta,
    /// estado y estadísticas de lectura (no borra archivos del disco).
    pub fn remove_documents(&self, ids: &[String]) -> Result<usize, StoreError> {
        if ids.is_empty() {
            return Ok(0);
        }
        let mut removed = 0_usize;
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
            let mut reading_state = tx
                .open_table(READING_STATE)
                .map_err(|error| table_error(READING_STATE.name(), error))?;
            let mut reading_stats = tx
                .open_table(READING_STATS)
                .map_err(|error| table_error(READING_STATS.name(), error))?;

            for id in ids {
                let Some(existing) = docs
                    .remove(id.as_str())
                    .map_err(|error| table_error(DOCUMENTS.name(), error))?
                else {
                    continue;
                };
                let old: DocumentRecord = serde_json::from_slice(existing.value())
                    .map_err(|error| StoreError::Decode(error.to_string()))?;
                let _ = by_path.remove(old.path.as_str());
                let _ = reading_state.remove(id.as_str());
                let _ = reading_stats.remove(id.as_str());
                removed += 1;
            }
        }
        tx.commit()
            .map_err(|error| StoreError::Commit(error.to_string()))?;
        Ok(removed)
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

    /// Devuelve la versión de esquema guardada en el catálogo.
    ///
    /// Útil para el diagnóstico: un catálogo de una versión más reciente que la
    /// soportada se abre sin migrar y conviene decirlo.
    ///
    /// # Errors
    ///
    /// Devuelve [`StoreError::Transaction`] si no puede abrir la lectura y
    /// [`StoreError::Migration`] si la tabla `meta` no se puede leer.
    pub fn schema_version(&self) -> Result<u32, StoreError> {
        migrations::current_version(&self.db)
    }

    /// Consulta la biblioteca: filtra y ordena dentro del catálogo.
    ///
    /// La UI no recorre todos los registros: pide lo que quiere ver y recibe
    /// solo eso, ya ordenado.
    ///
    /// # Errors
    ///
    /// Devuelve [`StoreError::Transaction`] si no puede abrir la lectura y
    /// [`StoreError::Decode`] si un registro guardado no se puede leer.
    pub fn query(&self, filter: &DocumentFilter) -> Result<Vec<DocumentRecord>, StoreError> {
        Ok(filter.apply(self.list_documents()?))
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
            record.status = status;
            record.pages_done = pages_done;
            record.failure = failure;
            record.updated_at = updated_at.to_owned();
        })
    }

    /// Guarda título y autor editados manualmente (`RF-CAT-02`).
    ///
    /// Marca ambos campos como manuales para que futuras sondas o
    /// reconciliaciones no los sobrescriban con metadatos del archivo.
    pub fn set_metadata(
        &self,
        id: &str,
        title: &str,
        author: Option<String>,
        updated_at: &str,
    ) -> Result<bool, StoreError> {
        self.update_document(id, |record| {
            record.title = title.to_owned();
            record.author = author;
            record.manual_title = true;
            record.manual_author = true;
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

    /// Marca o desmarca un documento como leído (`RF-ORG-05`).
    pub fn set_read(&self, id: &str, read: bool, updated_at: &str) -> Result<bool, StoreError> {
        self.update_document(id, |record| {
            record.read = read;
            record.updated_at = updated_at.to_owned();
        })
    }

    /// Sustituye las etiquetas de un documento.
    ///
    /// El anfitrión normaliza la lista (sin vacíos y sin repetidas) antes de
    /// llamar; el catálogo solo guarda.
    pub fn set_tags(
        &self,
        id: &str,
        tags: &[String],
        updated_at: &str,
    ) -> Result<bool, StoreError> {
        self.update_document(id, |record| {
            record.tags = tags.to_vec();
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

    /// Lista los estados de lectura guardados.
    ///
    /// La biblioteca lo usa para enseñar en qué página se quedó cada documento
    /// sin consultar uno a uno.
    pub fn list_reading_states(&self) -> Result<Vec<ReadingStateRecord>, StoreError> {
        let tx = self
            .db
            .begin_read()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        let table = tx
            .open_table(READING_STATE)
            .map_err(|error| table_error(READING_STATE.name(), error))?;
        let mut out = Vec::new();
        let iter = table
            .iter()
            .map_err(|error| table_error(READING_STATE.name(), error))?;
        for entry in iter {
            let (_key, value) = entry.map_err(|error| table_error(READING_STATE.name(), error))?;
            let record: ReadingStateRecord = serde_json::from_slice(value.value())
                .map_err(|error| StoreError::Decode(error.to_string()))?;
            out.push(record);
        }
        Ok(out)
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

    /// Guarda o actualiza las estadísticas de lectura de un documento.
    pub fn save_reading_stats(&self, stats: &ReadingStatsRecord) -> Result<(), StoreError> {
        let encoded =
            serde_json::to_vec(stats).map_err(|error| StoreError::Encode(error.to_string()))?;
        let tx = self
            .db
            .begin_write()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        {
            let mut table = tx
                .open_table(READING_STATS)
                .map_err(|error| table_error(READING_STATS.name(), error))?;
            table
                .insert(stats.document_id.as_str(), encoded.as_slice())
                .map_err(|error| table_error(READING_STATS.name(), error))?;
        }
        tx.commit()
            .map_err(|error| StoreError::Commit(error.to_string()))
    }

    /// Obtiene las estadísticas de lectura de un documento.
    pub fn get_reading_stats(
        &self,
        document_id: &str,
    ) -> Result<Option<ReadingStatsRecord>, StoreError> {
        let tx = self
            .db
            .begin_read()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        let table = tx
            .open_table(READING_STATS)
            .map_err(|error| table_error(READING_STATS.name(), error))?;
        let Some(value) = table
            .get(document_id)
            .map_err(|error| table_error(READING_STATS.name(), error))?
        else {
            return Ok(None);
        };
        let record = serde_json::from_slice(value.value())
            .map_err(|error| StoreError::Decode(error.to_string()))?;
        Ok(Some(record))
    }

    /// Lista todas las estadísticas de lectura guardadas.
    pub fn list_reading_stats(&self) -> Result<Vec<ReadingStatsRecord>, StoreError> {
        let tx = self
            .db
            .begin_read()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        let table = tx
            .open_table(READING_STATS)
            .map_err(|error| table_error(READING_STATS.name(), error))?;
        let mut out = Vec::new();
        let iter = table
            .iter()
            .map_err(|error| table_error(READING_STATS.name(), error))?;
        for entry in iter {
            let (_key, value) = entry.map_err(|error| table_error(READING_STATS.name(), error))?;
            let record: ReadingStatsRecord = serde_json::from_slice(value.value())
                .map_err(|error| StoreError::Decode(error.to_string()))?;
            out.push(record);
        }
        Ok(out)
    }

    /// Borra las estadísticas de un documento concreto.
    pub fn delete_reading_stats(&self, document_id: &str) -> Result<(), StoreError> {
        let tx = self
            .db
            .begin_write()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        {
            let mut table = tx
                .open_table(READING_STATS)
                .map_err(|error| table_error(READING_STATS.name(), error))?;
            table
                .remove(document_id)
                .map_err(|error| table_error(READING_STATS.name(), error))?;
        }
        tx.commit()
            .map_err(|error| StoreError::Commit(error.to_string()))
    }

    /// Reinicia todas las estadísticas de lectura sin tocar documentos ni posiciones.
    pub fn reset_reading_stats(&self) -> Result<(), StoreError> {
        let tx = self
            .db
            .begin_write()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        {
            let mut table = tx
                .open_table(READING_STATS)
                .map_err(|error| table_error(READING_STATS.name(), error))?;
            let keys: Vec<String> = table
                .iter()
                .map_err(|error| table_error(READING_STATS.name(), error))?
                .filter_map(Result::ok)
                .map(|(k, _)| k.value().to_owned())
                .collect();
            for key in keys {
                table
                    .remove(key.as_str())
                    .map_err(|error| table_error(READING_STATS.name(), error))?;
            }
        }
        tx.commit()
            .map_err(|error| StoreError::Commit(error.to_string()))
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
        assert_eq!(loaded.status, DocumentStatus::Ready);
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
    fn tags_are_stored_and_replace_the_previous_list() {
        let (_dir, path) = temp_db();
        let store = CatalogStore::open(&path).expect("open store");
        store
            .upsert_document(&sample_record("doc-1", "C:/docs/uno.pdf"))
            .expect("upsert");

        let tags = ["Impuestos".to_owned(), "2026".to_owned()];
        assert!(
            store
                .set_tags("doc-1", &tags, "2026-12-08T00:00:00Z")
                .expect("set tags")
        );
        let loaded = store.get_document("doc-1").expect("get").expect("exists");
        assert_eq!(loaded.tags, tags);

        store
            .set_tags("doc-1", &[], "2026-12-08T01:00:00Z")
            .expect("clear tags");
        let cleared = store.get_document("doc-1").expect("get").expect("exists");
        assert!(cleared.tags.is_empty());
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

    #[test]
    fn query_filters_and_orders_in_the_catalog() {
        use woffices_core::DocumentScope;

        let (_dir, path) = temp_db();
        let store = CatalogStore::open(&path).expect("open store");

        let mut older = sample_record("doc-1", "C:/docs/uno.pdf");
        older.title = "Zeta".to_owned();
        older.updated_at = "2026-12-01T00:00:00Z".to_owned();

        let mut newer = sample_record("doc-2", "C:/docs/dos.pdf");
        newer.title = "alfa".to_owned();
        newer.author = Some("Beto".to_owned());
        newer.updated_at = "2026-12-07T00:00:00Z".to_owned();
        newer.favorite = true;
        newer.last_opened_at = Some("2026-12-07T00:00:00Z".to_owned());

        store.upsert_document(&older).expect("older");
        store.upsert_document(&newer).expect("newer");

        let all = store.query(&DocumentFilter::new()).expect("query all");
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].title, "alfa");

        let favorites = store
            .query(&DocumentFilter::new().with_scope(DocumentScope::Favorites))
            .expect("query favorites");
        assert_eq!(favorites.len(), 1);
        assert_eq!(favorites[0].id, "doc-2");

        let by_author = store
            .query(&DocumentFilter::new().with_search("beto"))
            .expect("query search");
        assert_eq!(by_author.len(), 1);
        assert_eq!(by_author[0].id, "doc-2");
    }

    #[test]
    fn set_metadata_persists_manual_title_and_author() {
        let dir = TempDir::new();
        let store = CatalogStore::open(dir.path().join("catalog.redb")).expect("open");
        let record = sample_record("doc-1", r"C:\docs\quijote.pdf");
        store.upsert_document(&record).expect("upsert");

        let updated = store
            .set_metadata(
                "doc-1",
                "Don Quijote",
                Some("Miguel de Cervantes".to_owned()),
                "2026-12-25T01:20:00Z",
            )
            .expect("set metadata");
        assert!(updated);

        let loaded = store
            .get_document("doc-1")
            .expect("get")
            .expect("record exists");
        assert_eq!(loaded.title, "Don Quijote");
        assert_eq!(loaded.author.as_deref(), Some("Miguel de Cervantes"));
        assert!(loaded.manual_title);
        assert!(loaded.manual_author);
    }

    #[test]
    fn set_read_persists_read_state() {
        let dir = TempDir::new();
        let store = CatalogStore::open(dir.path().join("catalog.redb")).expect("open");
        let record = sample_record("doc-1", r"C:\docs\manual.pdf");
        assert!(!record.read);
        store.upsert_document(&record).expect("upsert");

        assert!(
            store
                .set_read("doc-1", true, "2026-12-25T16:10:00Z")
                .expect("set read true")
        );
        let loaded = store
            .get_document("doc-1")
            .expect("get")
            .expect("record exists");
        assert!(loaded.read);

        assert!(
            store
                .set_read("doc-1", false, "2026-12-25T16:11:00Z")
                .expect("set read false")
        );
        let loaded = store
            .get_document("doc-1")
            .expect("get")
            .expect("record exists");
        assert!(!loaded.read);
    }

    #[test]
    fn upsert_documents_batch_inserts_and_updates_path_index() {
        let dir = TempDir::new();
        let store = CatalogStore::open(dir.path().join("catalog.redb")).expect("open");
        let mut docs: Vec<DocumentRecord> = (0..5)
            .map(|i| sample_record(&format!("doc-{i}"), &format!(r"C:\docs\f{i}.pdf")))
            .collect();
        store.upsert_documents_batch(&docs).expect("batch insert");
        assert_eq!(store.list_documents().expect("list").len(), 5);

        docs[0].path = r"C:\docs\moved.pdf".to_owned();
        store
            .upsert_documents_batch(&docs[..1])
            .expect("batch move");
        assert_eq!(
            store.get_document_by_path(r"C:\docs\f0.pdf").expect("old"),
            None
        );
        assert!(
            store
                .get_document_by_path(r"C:\docs\moved.pdf")
                .expect("new")
                .is_some()
        );
    }

    #[test]
    fn remove_documents_cleans_all_tables_atomically() {
        let dir = TempDir::new();
        let store = CatalogStore::open(dir.path().join("catalog.redb")).expect("open");
        let kept = sample_record("doc-keep", r"C:\docs\keep.pdf");
        let gone = sample_record("doc-gone", r"C:\docs\gone.pdf");
        store.upsert_document(&kept).expect("insert keep");
        store.upsert_document(&gone).expect("insert gone");
        store
            .save_reading_stats(&ReadingStatsRecord {
                document_id: "doc-gone".to_owned(),
                seconds_read: 90,
                pages_seen: vec![0b0000_0111],
            })
            .expect("insert stats");

        let removed = store
            .remove_documents(&["doc-gone".to_owned(), "doc-missing".to_owned()])
            .expect("remove");
        assert_eq!(removed, 1);
        assert!(store.get_document("doc-gone").expect("get").is_none());
        assert!(
            store
                .get_document_by_path(r"C:\docs\gone.pdf")
                .expect("by_path")
                .is_none()
        );
        assert!(
            store
                .get_reading_stats("doc-gone")
                .expect("stats")
                .is_none()
        );
        assert!(store.get_document("doc-keep").expect("keep").is_some());
    }
}
