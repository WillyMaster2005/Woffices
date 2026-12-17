//! Almacén local comprimido del texto extraído por página (`texts.redb`).
//!
//! Siguiendo ADR-0010 y ADR-0014, el texto normalizado de cada página se guarda
//! fuera de Tantivy comprimido en bloque con `lz4_flex` (Rust puro, sin FFI C).
//! Esto permite generar extractos (`snippets`) al vuelo y reconstruir el índice
//! completo sin volver a abrir los archivos PDF con PDFium.

use std::path::Path;

use redb::{Database, ReadableTable, ReadableTableMetadata, TableDefinition, TableHandle};
use serde::{Deserialize, Serialize};
use woffices_core::ExtractedPage;

use crate::error::{StoreError, table_error};

const PAGE_TEXTS: TableDefinition<(&str, u32), &[u8]> = TableDefinition::new("page_texts");
const TEXT_STATS: TableDefinition<&str, &[u8]> = TableDefinition::new("text_stats");

/// Estadísticas agregadas de extracción de texto por documento.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextStatsRecord {
    /// Identificador del documento en el catálogo.
    pub document_id: String,
    /// Número de páginas con al menos un carácter de texto.
    pub pages_with_text: u32,
    /// Suma total de caracteres extraídos.
    pub total_chars: u64,
    /// `true` si el documento fue detectado como escaneado («Sin texto»).
    pub scanned: bool,
    /// Instante de actualización en formato RFC 3339 UTC.
    pub updated_at: String,
}

/// Almacén transaccional de textos comprimidos por página.
pub struct TextStore {
    db: Database,
}

impl TextStore {
    /// Abre o crea el almacén de textos en `path`.
    ///
    /// # Errors
    ///
    /// Devuelve [`StoreError::Open`] si el directorio no puede crearse o el
    /// archivo `redb` no puede abrirse, y [`StoreError::Transaction`] /
    /// [`StoreError::Table`] / [`StoreError::Commit`] si falla la inicialización
    /// de tablas.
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

        let tx = db
            .begin_write()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        {
            tx.open_table(PAGE_TEXTS)
                .map_err(|error| table_error(PAGE_TEXTS.name(), error))?;
            tx.open_table(TEXT_STATS)
                .map_err(|error| table_error(TEXT_STATS.name(), error))?;
        }
        tx.commit()
            .map_err(|error| StoreError::Commit(error.to_string()))?;

        Ok(Self { db })
    }

    /// Reemplaza de forma atómica todas las páginas y estadísticas de un documento.
    ///
    /// Limpia previamente cualquier página anterior de `document_id` para evitar
    /// páginas huérfanas cuando un PDF modificado tiene menos hojas.
    ///
    /// # Errors
    ///
    /// Devuelve [`StoreError`] si la transacción, la serialización o el commit
    /// en disco fallan.
    pub fn put_document(
        &self,
        document_id: &str,
        pages: &[ExtractedPage],
        scanned: bool,
        now_rfc3339: &str,
    ) -> Result<TextStatsRecord, StoreError> {
        let mut pages_with_text = 0_u32;
        let mut total_chars = 0_u64;
        for page in pages {
            if !page.text.is_empty() {
                pages_with_text = pages_with_text.saturating_add(1);
                total_chars = total_chars.saturating_add(u64::from(page.char_count));
            }
        }

        let stats = TextStatsRecord {
            document_id: document_id.to_owned(),
            pages_with_text,
            total_chars,
            scanned,
            updated_at: now_rfc3339.to_owned(),
        };
        let encoded_stats =
            serde_json::to_vec(&stats).map_err(|error| StoreError::Encode(error.to_string()))?;

        let tx = self
            .db
            .begin_write()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        {
            let mut page_table = tx
                .open_table(PAGE_TEXTS)
                .map_err(|error| table_error(PAGE_TEXTS.name(), error))?;
            let mut stats_table = tx
                .open_table(TEXT_STATS)
                .map_err(|error| table_error(TEXT_STATS.name(), error))?;

            let old_pages = existing_page_numbers(&page_table, document_id)?;
            for old_page in old_pages {
                page_table
                    .remove((document_id, old_page))
                    .map_err(|error| table_error(PAGE_TEXTS.name(), error))?;
            }

            for page in pages {
                if page.text.is_empty() {
                    continue;
                }
                let compressed = lz4_flex::block::compress_prepend_size(page.text.as_bytes());
                page_table
                    .insert((document_id, page.page), compressed.as_slice())
                    .map_err(|error| table_error(PAGE_TEXTS.name(), error))?;
            }

            stats_table
                .insert(document_id, encoded_stats.as_slice())
                .map_err(|error| table_error(TEXT_STATS.name(), error))?;
        }
        tx.commit()
            .map_err(|error| StoreError::Commit(error.to_string()))?;

        Ok(stats)
    }

    /// Recupera y descomprime el texto de una página concreta (`0`-based).
    ///
    /// # Errors
    ///
    /// Devuelve [`StoreError`] si la lectura de `redb` falla o si el bloque
    /// comprimido está corrupto.
    pub fn get_page(&self, document_id: &str, page: u32) -> Result<Option<String>, StoreError> {
        let tx = self
            .db
            .begin_read()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        let table = tx
            .open_table(PAGE_TEXTS)
            .map_err(|error| table_error(PAGE_TEXTS.name(), error))?;
        let Some(entry) = table
            .get((document_id, page))
            .map_err(|error| table_error(PAGE_TEXTS.name(), error))?
        else {
            return Ok(None);
        };
        decode_page(entry.value()).map(Some)
    }

    /// Devuelve todas las páginas con texto almacenadas para `document_id`, en orden.
    ///
    /// Se utiliza para reconstruir el índice Tantivy sin reabrir los PDFs.
    ///
    /// # Errors
    ///
    /// Devuelve [`StoreError`] si falla la lectura de la tabla o la descompresión.
    pub fn document_pages(&self, document_id: &str) -> Result<Vec<(u32, String)>, StoreError> {
        let tx = self
            .db
            .begin_read()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        let table = tx
            .open_table(PAGE_TEXTS)
            .map_err(|error| table_error(PAGE_TEXTS.name(), error))?;

        let mut pages = Vec::new();
        let range = table
            .range((document_id, 0_u32)..=(document_id, u32::MAX))
            .map_err(|error| table_error(PAGE_TEXTS.name(), error))?;
        for item in range {
            let (key, value) = item.map_err(|error| table_error(PAGE_TEXTS.name(), error))?;
            let (_, page_num) = key.value();
            let text = decode_page(value.value())?;
            pages.push((page_num, text));
        }
        Ok(pages)
    }

    /// Obtiene las estadísticas de extracción de un documento, si ya se procesó.
    ///
    /// # Errors
    ///
    /// Devuelve [`StoreError`] si falla la transacción o la deserialización JSON.
    pub fn get_stats(&self, document_id: &str) -> Result<Option<TextStatsRecord>, StoreError> {
        let tx = self
            .db
            .begin_read()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        let table = tx
            .open_table(TEXT_STATS)
            .map_err(|error| table_error(TEXT_STATS.name(), error))?;
        let Some(entry) = table
            .get(document_id)
            .map_err(|error| table_error(TEXT_STATS.name(), error))?
        else {
            return Ok(None);
        };
        let stats = serde_json::from_slice(entry.value())
            .map_err(|error| StoreError::Decode(error.to_string()))?;
        Ok(Some(stats))
    }

    /// Devuelve el conjunto de `document_id` que ya tienen estadísticas registradas.
    ///
    /// # Errors
    ///
    /// Devuelve [`StoreError`] si falla la lectura de la tabla `text_stats`.
    pub fn indexed_document_ids(&self) -> Result<std::collections::HashSet<String>, StoreError> {
        let tx = self
            .db
            .begin_read()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        let table = tx
            .open_table(TEXT_STATS)
            .map_err(|error| table_error(TEXT_STATS.name(), error))?;
        let cap = usize::try_from(
            table
                .len()
                .map_err(|error| table_error(TEXT_STATS.name(), error))?,
        )
        .unwrap_or(0);
        let mut ids = std::collections::HashSet::with_capacity(cap);
        for item in table
            .iter()
            .map_err(|error| table_error(TEXT_STATS.name(), error))?
        {
            let (key, _) = item.map_err(|error| table_error(TEXT_STATS.name(), error))?;
            ids.insert(key.value().to_owned());
        }
        Ok(ids)
    }

    /// Elimina todas las páginas y estadísticas asociadas a `document_id`.
    ///
    /// # Errors
    ///
    /// Devuelve [`StoreError`] si falla la transacción o el commit.
    pub fn remove_document(&self, document_id: &str) -> Result<(), StoreError> {
        let tx = self
            .db
            .begin_write()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        {
            let mut page_table = tx
                .open_table(PAGE_TEXTS)
                .map_err(|error| table_error(PAGE_TEXTS.name(), error))?;
            let mut stats_table = tx
                .open_table(TEXT_STATS)
                .map_err(|error| table_error(TEXT_STATS.name(), error))?;

            let old_pages = existing_page_numbers(&page_table, document_id)?;
            for old_page in old_pages {
                page_table
                    .remove((document_id, old_page))
                    .map_err(|error| table_error(PAGE_TEXTS.name(), error))?;
            }
            stats_table
                .remove(document_id)
                .map_err(|error| table_error(TEXT_STATS.name(), error))?;
        }
        tx.commit()
            .map_err(|error| StoreError::Commit(error.to_string()))
    }
}

fn existing_page_numbers(
    table: &impl ReadableTable<(&'static str, u32), &'static [u8]>,
    document_id: &str,
) -> Result<Vec<u32>, StoreError> {
    let mut pages = Vec::new();
    let range = table
        .range((document_id, 0_u32)..=(document_id, u32::MAX))
        .map_err(|error| table_error(PAGE_TEXTS.name(), error))?;
    for item in range {
        let (key, _) = item.map_err(|error| table_error(PAGE_TEXTS.name(), error))?;
        pages.push(key.value().1);
    }
    Ok(pages)
}

fn decode_page(compressed: &[u8]) -> Result<String, StoreError> {
    let bytes = lz4_flex::block::decompress_size_prepended(compressed)
        .map_err(|error| StoreError::Decode(format!("bloque lz4 inválido: {error}")))?;
    String::from_utf8(bytes)
        .map_err(|error| StoreError::Decode(format!("texto UTF-8 inválido: {error}")))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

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
    fn compresses_and_reads_pages_and_stats_round_trip() {
        let dir = TempDir::new("woffices-texts-rt");
        let store = TextStore::open(dir.0.join("texts.redb")).expect("open texts db");

        let pages = vec![
            ExtractedPage::from_raw(0, "Portada del contrato marco 2026"),
            ExtractedPage::from_raw(1, "   "),
            ExtractedPage::from_raw(2, "Cláusula de confidencialidad y protección de datos."),
        ];

        let stats = store
            .put_document("doc-1", &pages, false, "2026-12-16T00:00:00Z")
            .expect("put document");
        assert_eq!(stats.pages_with_text, 2);
        assert!(!stats.scanned);

        assert_eq!(
            store.get_page("doc-1", 0).expect("page 0").as_deref(),
            Some("Portada del contrato marco 2026")
        );
        assert_eq!(store.get_page("doc-1", 1).expect("empty page"), None);
        assert_eq!(
            store.get_page("doc-1", 2).expect("page 2").as_deref(),
            Some("Cláusula de confidencialidad y protección de datos.")
        );

        let all = store.document_pages("doc-1").expect("all pages");
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].0, 0);
        assert_eq!(all[1].0, 2);

        let loaded_stats = store.get_stats("doc-1").expect("get stats").expect("some");
        assert_eq!(loaded_stats, stats);
    }

    #[test]
    fn re_extracting_clears_trailing_pages_from_older_version() {
        let dir = TempDir::new("woffices-texts-replace");
        let store = TextStore::open(dir.0.join("texts.redb")).expect("open texts db");

        let initial = vec![
            ExtractedPage::from_raw(0, "Uno"),
            ExtractedPage::from_raw(5, "Página cinco antigua"),
        ];
        store
            .put_document("doc-a", &initial, false, "2026-12-16T00:00:00Z")
            .expect("first put");

        let shorter = vec![ExtractedPage::from_raw(0, "Uno actualizado")];
        store
            .put_document("doc-a", &shorter, true, "2026-12-16T01:00:00Z")
            .expect("second put");

        assert_eq!(
            store.get_page("doc-a", 5).expect("old page 5 removed"),
            None
        );
        assert_eq!(
            store.get_page("doc-a", 0).expect("page 0").as_deref(),
            Some("Uno actualizado")
        );

        store.remove_document("doc-a").expect("remove");
        assert_eq!(store.get_stats("doc-a").expect("removed stats"), None);
        assert!(
            store
                .document_pages("doc-a")
                .expect("removed pages")
                .is_empty()
        );
    }
}
