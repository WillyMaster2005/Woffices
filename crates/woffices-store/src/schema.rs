use std::path::{Path, PathBuf};

use redb::{Database, ReadableTable, TableDefinition, TableHandle};
use serde::{Deserialize, Serialize};
use woffices_core::{
    Collection, DocumentFilter, DocumentId, DocumentStatus, QueryDocument, TextSource, UserBookmark,
};

use crate::error::{StoreError, table_error};
use crate::migrations;

pub(crate) const DOCUMENTS: TableDefinition<&str, &[u8]> = TableDefinition::new("documents");
pub(crate) const DOCUMENTS_BY_PATH: TableDefinition<&str, &str> =
    TableDefinition::new("documents_by_path");
pub(crate) const READING_STATE: TableDefinition<&str, &[u8]> =
    TableDefinition::new("reading_state");
pub(crate) const READING_STATS: TableDefinition<&str, &[u8]> =
    TableDefinition::new("reading_stats");
pub(crate) const USER_BOOKMARKS: TableDefinition<&str, &[u8]> =
    TableDefinition::new("user_bookmarks");
pub(crate) const COLLECTIONS: TableDefinition<&str, &[u8]> = TableDefinition::new("collections");
pub(crate) const META: TableDefinition<&str, &str> = TableDefinition::new("meta");

/// Versión de esquema que entiende este binario. Cada incremento exige un paso
/// nuevo en [`migrations::MIGRATIONS`].
pub const SCHEMA_VERSION: u32 = 5;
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
    /// Origen del texto indexado (`native` u `ocr`, `ADR-0022`).
    #[serde(default)]
    pub text_source: TextSource,
    /// Motor OCR usado cuando `text_source == TextSource::Ocr`.
    #[serde(default)]
    pub ocr_engine: Option<String>,
    /// Idioma efectivo usado cuando `text_source == TextSource::Ocr`.
    #[serde(default)]
    pub ocr_lang: Option<String>,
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
            text_source: TextSource::Native,
            ocr_engine: None,
            ocr_lang: None,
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

/// Grupo de documentos activos con idéntico contenido según hash BLAKE3.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DuplicateGroup {
    /// Hash BLAKE3 hexadecimal compartido.
    pub content_hash: String,
    /// Documentos del grupo ordenados por fecha de alta ascendente.
    pub documents: Vec<DocumentRecord>,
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
            let mut bookmarks = tx
                .open_table(USER_BOOKMARKS)
                .map_err(|error| table_error(USER_BOOKMARKS.name(), error))?;
            let mut collections = tx
                .open_table(COLLECTIONS)
                .map_err(|error| table_error(COLLECTIONS.name(), error))?;

            let removed_set: std::collections::HashSet<&str> =
                ids.iter().map(String::as_str).collect();
            let mut stale_bookmarks = Vec::new();
            for entry in bookmarks
                .iter()
                .map_err(|error| table_error(USER_BOOKMARKS.name(), error))?
            {
                let (key, value) =
                    entry.map_err(|error| table_error(USER_BOOKMARKS.name(), error))?;
                let bm: UserBookmark = serde_json::from_slice(value.value())
                    .map_err(|error| StoreError::Decode(error.to_string()))?;
                if removed_set.contains(bm.document_id.as_str()) {
                    stale_bookmarks.push(key.value().to_owned());
                }
            }
            for key in &stale_bookmarks {
                let _ = bookmarks.remove(key.as_str());
            }

            let mut updated_collections = Vec::new();
            for entry in collections
                .iter()
                .map_err(|error| table_error(COLLECTIONS.name(), error))?
            {
                let (key, value) = entry.map_err(|error| table_error(COLLECTIONS.name(), error))?;
                let mut col: woffices_core::Collection = serde_json::from_slice(value.value())
                    .map_err(|error| StoreError::Decode(error.to_string()))?;
                let prev_len = col.document_ids.len();
                col.document_ids
                    .retain(|doc_id| !removed_set.contains(doc_id.as_str()));
                if col.document_ids.len() != prev_len {
                    let encoded = serde_json::to_vec(&col)
                        .map_err(|error| StoreError::Encode(error.to_string()))?;
                    updated_collections.push((key.value().to_owned(), encoded));
                }
            }
            for (key, encoded) in &updated_collections {
                collections
                    .insert(key.as_str(), encoded.as_slice())
                    .map_err(|error| table_error(COLLECTIONS.name(), error))?;
            }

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

    /// Lista los marcadores personales de un documento ordenados por página y posición.
    ///
    /// # Errors
    ///
    /// Devuelve errores de transacción, tabla o decodificación si falla la lectura en `redb`.
    pub fn list_bookmarks(&self, document_id: &str) -> Result<Vec<UserBookmark>, StoreError> {
        let mut out: Vec<UserBookmark> = self
            .list_all_bookmarks()?
            .into_iter()
            .filter(|bm| bm.document_id == document_id)
            .collect();
        sort_bookmarks(&mut out);
        Ok(out)
    }

    /// Lista todos los marcadores personales almacenados en el catálogo.
    ///
    /// # Errors
    ///
    /// Devuelve errores de transacción, tabla o decodificación si falla la lectura en `redb`.
    pub fn list_all_bookmarks(&self) -> Result<Vec<UserBookmark>, StoreError> {
        let tx = self
            .db
            .begin_read()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        let table = tx
            .open_table(USER_BOOKMARKS)
            .map_err(|error| table_error(USER_BOOKMARKS.name(), error))?;
        let mut out = Vec::new();
        for entry in table
            .iter()
            .map_err(|error| table_error(USER_BOOKMARKS.name(), error))?
        {
            let (_key, value) = entry.map_err(|error| table_error(USER_BOOKMARKS.name(), error))?;
            let bookmark: UserBookmark = serde_json::from_slice(value.value())
                .map_err(|error| StoreError::Decode(error.to_string()))?;
            out.push(bookmark);
        }
        sort_bookmarks(&mut out);
        Ok(out)
    }

    /// Inserta o actualiza un marcador personal.
    ///
    /// # Errors
    ///
    /// Devuelve errores de serialización, transacción, tabla o confirmación de `redb`.
    pub fn upsert_bookmark(&self, bookmark: &UserBookmark) -> Result<(), StoreError> {
        let encoded =
            serde_json::to_vec(bookmark).map_err(|error| StoreError::Encode(error.to_string()))?;
        let tx = self
            .db
            .begin_write()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        {
            let mut table = tx
                .open_table(USER_BOOKMARKS)
                .map_err(|error| table_error(USER_BOOKMARKS.name(), error))?;
            table
                .insert(bookmark.id.as_str(), encoded.as_slice())
                .map_err(|error| table_error(USER_BOOKMARKS.name(), error))?;
        }
        tx.commit()
            .map_err(|error| StoreError::Commit(error.to_string()))
    }

    /// Elimina un marcador personal por su identificador.
    ///
    /// # Errors
    ///
    /// Devuelve errores de transacción, tabla o confirmación de `redb`.
    pub fn delete_bookmark(&self, id: &str) -> Result<bool, StoreError> {
        let tx = self
            .db
            .begin_write()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        let removed = {
            let mut table = tx
                .open_table(USER_BOOKMARKS)
                .map_err(|error| table_error(USER_BOOKMARKS.name(), error))?;
            table
                .remove(id)
                .map_err(|error| table_error(USER_BOOKMARKS.name(), error))?
                .is_some()
        };
        tx.commit()
            .map_err(|error| StoreError::Commit(error.to_string()))?;
        Ok(removed)
    }

    /// Elimina todos los marcadores personales asociados a `document_id`.
    ///
    /// # Errors
    ///
    /// Devuelve errores de lectura, decodificación, tabla o confirmación de `redb`.
    pub fn delete_bookmarks_for_doc(&self, document_id: &str) -> Result<usize, StoreError> {
        let tx = self
            .db
            .begin_write()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        let removed = {
            let mut table = tx
                .open_table(USER_BOOKMARKS)
                .map_err(|error| table_error(USER_BOOKMARKS.name(), error))?;
            let mut to_remove = Vec::new();
            for entry in table
                .iter()
                .map_err(|error| table_error(USER_BOOKMARKS.name(), error))?
            {
                let (key, value) =
                    entry.map_err(|error| table_error(USER_BOOKMARKS.name(), error))?;
                let bookmark: UserBookmark = serde_json::from_slice(value.value())
                    .map_err(|error| StoreError::Decode(error.to_string()))?;
                if bookmark.document_id == document_id {
                    to_remove.push(key.value().to_owned());
                }
            }
            for key in &to_remove {
                let _ = table.remove(key.as_str());
            }
            to_remove.len()
        };
        tx.commit()
            .map_err(|error| StoreError::Commit(error.to_string()))?;
        Ok(removed)
    }

    /// Lista todas las colecciones virtuales ordenadas alfabéticamente.
    ///
    /// # Errors
    ///
    /// Devuelve errores de transacción, tabla o decodificación si falla la lectura.
    pub fn list_collections(&self) -> Result<Vec<Collection>, StoreError> {
        let tx = self
            .db
            .begin_read()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        let table = tx
            .open_table(COLLECTIONS)
            .map_err(|error| table_error(COLLECTIONS.name(), error))?;
        let mut out = Vec::new();
        for entry in table
            .iter()
            .map_err(|error| table_error(COLLECTIONS.name(), error))?
        {
            let (_key, value) = entry.map_err(|error| table_error(COLLECTIONS.name(), error))?;
            let col: Collection = serde_json::from_slice(value.value())
                .map_err(|error| StoreError::Decode(error.to_string()))?;
            out.push(col);
        }
        out.sort_by_key(|c| c.name.to_lowercase());
        Ok(out)
    }

    /// Inserta o actualiza una colección virtual.
    ///
    /// # Errors
    ///
    /// Devuelve errores de codificación, transacción, tabla o confirmación.
    pub fn upsert_collection(&self, collection: &Collection) -> Result<(), StoreError> {
        let encoded = serde_json::to_vec(collection)
            .map_err(|error| StoreError::Encode(error.to_string()))?;
        let tx = self
            .db
            .begin_write()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        {
            let mut table = tx
                .open_table(COLLECTIONS)
                .map_err(|error| table_error(COLLECTIONS.name(), error))?;
            table
                .insert(collection.id.as_str(), encoded.as_slice())
                .map_err(|error| table_error(COLLECTIONS.name(), error))?;
        }
        tx.commit()
            .map_err(|error| StoreError::Commit(error.to_string()))
    }

    /// Crea y persiste una nueva colección virtual vacía.
    ///
    /// # Errors
    ///
    /// Devuelve errores de persistencia de [`Self::upsert_collection`].
    pub fn create_collection(
        &self,
        id: String,
        name: String,
        created_at: String,
    ) -> Result<Collection, StoreError> {
        let col = Collection {
            id,
            name: name.trim().to_owned(),
            document_ids: Vec::new(),
            created_at,
        };
        self.upsert_collection(&col)?;
        Ok(col)
    }

    /// Renombra una colección existente. Devuelve `false` si no existía.
    ///
    /// # Errors
    ///
    /// Devuelve errores de lectura, escritura o confirmación de `redb`.
    pub fn rename_collection(&self, id: &str, name: &str) -> Result<bool, StoreError> {
        let tx = self
            .db
            .begin_write()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        let updated = {
            let mut table = tx
                .open_table(COLLECTIONS)
                .map_err(|error| table_error(COLLECTIONS.name(), error))?;
            let Some(existing) = table
                .get(id)
                .map_err(|error| table_error(COLLECTIONS.name(), error))?
            else {
                return Ok(false);
            };
            let mut col: Collection = serde_json::from_slice(existing.value())
                .map_err(|error| StoreError::Decode(error.to_string()))?;
            drop(existing);
            col.name = name.trim().to_owned();
            let encoded =
                serde_json::to_vec(&col).map_err(|error| StoreError::Encode(error.to_string()))?;
            table
                .insert(id, encoded.as_slice())
                .map_err(|error| table_error(COLLECTIONS.name(), error))?;
            true
        };
        tx.commit()
            .map_err(|error| StoreError::Commit(error.to_string()))?;
        Ok(updated)
    }

    /// Elimina una colección virtual (no borra documentos). Devuelve `false` si no existía.
    ///
    /// # Errors
    ///
    /// Devuelve errores de transacción, tabla o confirmación de `redb`.
    pub fn delete_collection(&self, id: &str) -> Result<bool, StoreError> {
        let tx = self
            .db
            .begin_write()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        let removed = {
            let mut table = tx
                .open_table(COLLECTIONS)
                .map_err(|error| table_error(COLLECTIONS.name(), error))?;
            table
                .remove(id)
                .map_err(|error| table_error(COLLECTIONS.name(), error))?
                .is_some()
        };
        tx.commit()
            .map_err(|error| StoreError::Commit(error.to_string()))?;
        Ok(removed)
    }

    /// Añade o quita documentos de una colección virtual.
    ///
    /// # Errors
    ///
    /// Devuelve errores de lectura, escritura o confirmación de `redb`.
    pub fn set_collection_membership(
        &self,
        collection_id: &str,
        doc_ids: &[String],
        include: bool,
    ) -> Result<bool, StoreError> {
        if doc_ids.is_empty() {
            return Ok(false);
        }
        let tx = self
            .db
            .begin_write()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        let changed = {
            let mut table = tx
                .open_table(COLLECTIONS)
                .map_err(|error| table_error(COLLECTIONS.name(), error))?;
            let Some(existing) = table
                .get(collection_id)
                .map_err(|error| table_error(COLLECTIONS.name(), error))?
            else {
                return Ok(false);
            };
            let mut col: Collection = serde_json::from_slice(existing.value())
                .map_err(|error| StoreError::Decode(error.to_string()))?;
            drop(existing);
            let prev_len = col.document_ids.len();
            if include {
                for id in doc_ids {
                    if !col.document_ids.iter().any(|known| known == id) {
                        col.document_ids.push(id.clone());
                    }
                }
            } else {
                col.document_ids.retain(|known| !doc_ids.contains(known));
            }
            if col.document_ids.len() == prev_len {
                false
            } else {
                let encoded = serde_json::to_vec(&col)
                    .map_err(|error| StoreError::Encode(error.to_string()))?;
                table
                    .insert(collection_id, encoded.as_slice())
                    .map_err(|error| table_error(COLLECTIONS.name(), error))?;
                true
            }
        };
        tx.commit()
            .map_err(|error| StoreError::Commit(error.to_string()))?;
        Ok(changed)
    }

    /// Mueve un documento hacia arriba (`delta < 0`) o abajo (`delta > 0`) dentro
    /// del orden manual de una colección/lista de lectura.
    ///
    /// # Errors
    ///
    /// Devuelve errores de lectura, escritura o confirmación de `redb`.
    pub fn move_collection_document(
        &self,
        collection_id: &str,
        doc_id: &str,
        delta: isize,
    ) -> Result<bool, StoreError> {
        if delta == 0 {
            return Ok(false);
        }
        let tx = self
            .db
            .begin_write()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        let changed = {
            let mut table = tx
                .open_table(COLLECTIONS)
                .map_err(|error| table_error(COLLECTIONS.name(), error))?;
            let Some(existing) = table
                .get(collection_id)
                .map_err(|error| table_error(COLLECTIONS.name(), error))?
            else {
                return Ok(false);
            };
            let mut col: Collection = serde_json::from_slice(existing.value())
                .map_err(|error| StoreError::Decode(error.to_string()))?;
            drop(existing);
            let Some(idx) = col.document_ids.iter().position(|known| known == doc_id) else {
                return Ok(false);
            };
            let target = idx
                .saturating_add_signed(delta)
                .min(col.document_ids.len().saturating_sub(1));
            if target == idx {
                false
            } else {
                let moved = col.document_ids.remove(idx);
                col.document_ids.insert(target, moved);
                let encoded = serde_json::to_vec(&col)
                    .map_err(|error| StoreError::Encode(error.to_string()))?;
                table
                    .insert(collection_id, encoded.as_slice())
                    .map_err(|error| table_error(COLLECTIONS.name(), error))?;
                true
            }
        };
        tx.commit()
            .map_err(|error| StoreError::Commit(error.to_string()))?;
        Ok(changed)
    }

    /// Reemplaza exactamente en qué colecciones aparece un documento.
    ///
    /// # Errors
    ///
    /// Devuelve errores de lectura, escritura o confirmación de `redb`.
    pub fn set_document_collections(
        &self,
        doc_id: &str,
        collection_ids: &[String],
    ) -> Result<(), StoreError> {
        let tx = self
            .db
            .begin_write()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        {
            let mut table = tx
                .open_table(COLLECTIONS)
                .map_err(|error| table_error(COLLECTIONS.name(), error))?;
            let mut updates = Vec::new();
            for entry in table
                .iter()
                .map_err(|error| table_error(COLLECTIONS.name(), error))?
            {
                let (key, value) = entry.map_err(|error| table_error(COLLECTIONS.name(), error))?;
                let mut col: Collection = serde_json::from_slice(value.value())
                    .map_err(|error| StoreError::Decode(error.to_string()))?;
                let should_have = collection_ids.iter().any(|cid| cid == &col.id);
                let has = col.document_ids.iter().any(|id| id == doc_id);
                if should_have && !has {
                    col.document_ids.push(doc_id.to_owned());
                    let encoded = serde_json::to_vec(&col)
                        .map_err(|error| StoreError::Encode(error.to_string()))?;
                    updates.push((key.value().to_owned(), encoded));
                } else if !should_have && has {
                    col.document_ids.retain(|id| id != doc_id);
                    let encoded = serde_json::to_vec(&col)
                        .map_err(|error| StoreError::Encode(error.to_string()))?;
                    updates.push((key.value().to_owned(), encoded));
                }
            }
            for (key, encoded) in &updates {
                table
                    .insert(key.as_str(), encoded.as_slice())
                    .map_err(|error| table_error(COLLECTIONS.name(), error))?;
            }
        }
        tx.commit()
            .map_err(|error| StoreError::Commit(error.to_string()))
    }

    /// Agrupa documentos activos (`!= Missing`) con el mismo hash BLAKE3 (`>= 2` copias).
    ///
    /// # Errors
    ///
    /// Devuelve errores de lectura o decodificación si falla el catálogo.
    pub fn find_duplicate_groups(&self) -> Result<Vec<DuplicateGroup>, StoreError> {
        let mut by_hash: std::collections::BTreeMap<String, Vec<DocumentRecord>> =
            std::collections::BTreeMap::new();
        for record in self.list_documents()? {
            if record.status == DocumentStatus::Missing || record.content_hash.trim().is_empty() {
                continue;
            }
            by_hash
                .entry(record.content_hash.clone())
                .or_default()
                .push(record);
        }
        let mut groups: Vec<DuplicateGroup> = by_hash
            .into_iter()
            .filter_map(|(content_hash, mut documents)| {
                if documents.len() < 2 {
                    return None;
                }
                documents.sort_by(|a, b| {
                    a.added_at
                        .cmp(&b.added_at)
                        .then_with(|| a.path.cmp(&b.path))
                });
                Some(DuplicateGroup {
                    content_hash,
                    documents,
                })
            })
            .collect();
        groups.sort_by(|a, b| {
            b.documents.len().cmp(&a.documents.len()).then_with(|| {
                a.documents[0]
                    .title
                    .to_lowercase()
                    .cmp(&b.documents[0].title.to_lowercase())
            })
        });
        Ok(groups)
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

fn sort_bookmarks(bookmarks: &mut [UserBookmark]) {
    bookmarks.sort_by(|a, b| {
        a.page
            .cmp(&b.page)
            .then_with(|| a.scroll_y.total_cmp(&b.scroll_y))
            .then_with(|| a.created_at.cmp(&b.created_at))
            .then_with(|| a.id.cmp(&b.id))
    });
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

    #[test]
    fn bookmarks_crud_and_cascade_on_remove_documents() {
        let dir = TempDir::new();
        let store = CatalogStore::open(dir.path().join("catalog.redb")).expect("open");
        let doc1 = sample_record("doc-1", r"C:\docs\one.pdf");
        let doc2 = sample_record("doc-2", r"C:\docs\two.pdf");
        store.upsert_document(&doc1).expect("doc1");
        store.upsert_document(&doc2).expect("doc2");

        let bm_b = UserBookmark {
            id: "bm-b".to_owned(),
            document_id: "doc-1".to_owned(),
            page: 5,
            scroll_y: 120.0,
            label: "Conclusión".to_owned(),
            created_at: "2026-12-29T10:01:00Z".to_owned(),
        };
        let bm_a = UserBookmark {
            id: "bm-a".to_owned(),
            document_id: "doc-1".to_owned(),
            page: 1,
            scroll_y: 10.0,
            label: "Intro".to_owned(),
            created_at: "2026-12-29T10:00:00Z".to_owned(),
        };
        let bm_other = UserBookmark {
            id: "bm-other".to_owned(),
            document_id: "doc-2".to_owned(),
            page: 0,
            scroll_y: 0.0,
            label: "Portada".to_owned(),
            created_at: "2026-12-29T10:02:00Z".to_owned(),
        };
        store.upsert_bookmark(&bm_b).expect("upsert b");
        store.upsert_bookmark(&bm_a).expect("upsert a");
        store.upsert_bookmark(&bm_other).expect("upsert other");

        let listed = store.list_bookmarks("doc-1").expect("list");
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].id, "bm-a");
        assert_eq!(listed[1].id, "bm-b");

        let mut renamed = bm_a.clone();
        renamed.label = "Introducción".to_owned();
        store.upsert_bookmark(&renamed).expect("rename");
        assert_eq!(
            store.list_bookmarks("doc-1").expect("list")[0].label,
            "Introducción"
        );

        assert!(store.delete_bookmark("bm-b").expect("delete bm-b"));
        assert!(!store.delete_bookmark("bm-b").expect("delete missing"));
        assert_eq!(store.list_bookmarks("doc-1").expect("list").len(), 1);

        let removed_docs = store.remove_documents(&["doc-1".to_owned()]).expect("rm");
        assert_eq!(removed_docs, 1);
        assert!(store.list_bookmarks("doc-1").expect("empty").is_empty());
        assert_eq!(store.list_bookmarks("doc-2").expect("kept").len(), 1);
        assert_eq!(store.delete_bookmarks_for_doc("doc-2").expect("del"), 1);
        assert!(store.list_all_bookmarks().expect("all").is_empty());
    }

    #[test]
    fn collections_crud_and_cascade_on_remove_documents() {
        let dir = TempDir::new();
        let store = CatalogStore::open(dir.path().join("catalog.redb")).expect("open");
        let doc1 = sample_record("doc-1", r"C:\docs\a.pdf");
        let doc2 = sample_record("doc-2", r"C:\docs\b.pdf");
        store.upsert_document(&doc1).expect("doc1");
        store.upsert_document(&doc2).expect("doc2");

        let col = store
            .create_collection(
                "col-1".to_owned(),
                "Estudio".to_owned(),
                "2026-12-29T12:00:00Z".to_owned(),
            )
            .expect("create");
        assert!(
            store
                .set_collection_membership(&col.id, &["doc-1".to_owned(), "doc-2".to_owned()], true)
                .expect("add")
        );
        assert!(store.rename_collection(&col.id, "Tesis").expect("rename"));
        let cols = store.list_collections().expect("list");
        assert_eq!(cols.len(), 1);
        assert_eq!(cols[0].name, "Tesis");
        assert_eq!(cols[0].document_ids.len(), 2);

        let _ = store.remove_documents(&["doc-1".to_owned()]).expect("rm");
        let after = store.list_collections().expect("list after");
        assert_eq!(after[0].document_ids, vec!["doc-2".to_owned()]);

        assert!(store.delete_collection(&col.id).expect("delete"));
        assert!(store.list_collections().expect("empty").is_empty());
    }

    #[test]
    fn find_duplicate_groups_ignores_unique_empty_and_missing_records() {
        let dir = TempDir::new();
        let store = CatalogStore::open(dir.path().join("catalog.redb")).expect("open");
        let mut a1 = sample_record("a1", r"C:\docs\copy1.pdf");
        a1.content_hash = "hash-dup".to_owned();
        let mut a2 = sample_record("a2", r"C:\docs\copy2.pdf");
        a2.content_hash = "hash-dup".to_owned();
        let mut a_missing = sample_record("a3", r"C:\docs\gone.pdf");
        a_missing.content_hash = "hash-dup".to_owned();
        a_missing.status = DocumentStatus::Missing;
        let mut unique = sample_record("u1", r"C:\docs\unique.pdf");
        unique.content_hash = "hash-unique".to_owned();
        let mut empty1 = sample_record("e1", r"C:\docs\e1.pdf");
        empty1.content_hash.clear();
        let mut empty2 = sample_record("e2", r"C:\docs\e2.pdf");
        empty2.content_hash.clear();
        store
            .upsert_documents_batch(&[a1, a2, a_missing, unique, empty1, empty2])
            .expect("batch");

        let groups = store.find_duplicate_groups().expect("groups");
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].content_hash, "hash-dup");
        assert_eq!(groups[0].documents.len(), 2);
    }
}
