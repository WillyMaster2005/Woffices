//! Almacén local comprimido del texto extraído por página (`texts.redb`).
//!
//! Siguiendo ADR-0010 y ADR-0014, el texto normalizado de cada página se guarda
//! fuera de Tantivy comprimido en bloque con `lz4_flex` (Rust puro, sin FFI C).
//! Esto permite generar extractos (`snippets`) al vuelo y reconstruir el índice
//! completo sin volver a abrir los archivos PDF con PDFium.

use std::path::Path;

use redb::{Database, ReadableTable, ReadableTableMetadata, TableDefinition, TableHandle};
use serde::{Deserialize, Serialize};
use woffices_core::{ExtractedPage, OcrWord, TextSource};

use crate::error::{StoreError, table_error};

const PAGE_TEXTS: TableDefinition<(&str, u32), &[u8]> = TableDefinition::new("page_texts");
const TEXT_STATS: TableDefinition<&str, &[u8]> = TableDefinition::new("text_stats");
const OCR_STAGING: TableDefinition<(&str, u32), &[u8]> = TableDefinition::new("ocr_staging");
const OCR_WORDS_STAGING: TableDefinition<(&str, u32), &[u8]> =
    TableDefinition::new("ocr_words_staging");
const OCR_WORDS: TableDefinition<(&str, u32), &[u8]> = TableDefinition::new("ocr_words");
const OCR_JOBS: TableDefinition<&str, &[u8]> = TableDefinition::new("ocr_jobs");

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
    /// Origen de la capa de texto persistida (`native` u `ocr`).
    #[serde(default)]
    pub text_source: TextSource,
    /// Identificador del motor OCR usado cuando `text_source == TextSource::Ocr`.
    #[serde(default)]
    pub ocr_engine: Option<String>,
    /// Idioma efectivo aplicado durante el OCR.
    #[serde(default)]
    pub ocr_lang: Option<String>,
    /// Instante de actualización en formato RFC 3339 UTC.
    pub updated_at: String,
}

/// Checkpoint persistido de un trabajo OCR en progreso o pausado.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OcrJobRecord {
    /// Identificador del documento en el catálogo.
    pub document_id: String,
    /// Total de páginas del PDF al iniciar el trabajo.
    pub total_pages: u32,
    /// Siguiente índice de página pendiente (base 0).
    pub next_page: u32,
    /// Resolución DPI configurada para este trabajo.
    pub dpi: u16,
    /// Motor efectivo usado o solicitado.
    pub engine: String,
    /// Idioma efectivo usado o solicitado.
    pub language: String,
    /// `true` si el trabajo está pausado por el usuario.
    #[serde(default)]
    pub paused: bool,
    /// Última actualización en formato RFC 3339 UTC.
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
            tx.open_table(OCR_STAGING)
                .map_err(|error| table_error(OCR_STAGING.name(), error))?;
            tx.open_table(OCR_WORDS_STAGING)
                .map_err(|error| table_error(OCR_WORDS_STAGING.name(), error))?;
            tx.open_table(OCR_WORDS)
                .map_err(|error| table_error(OCR_WORDS.name(), error))?;
            tx.open_table(OCR_JOBS)
                .map_err(|error| table_error(OCR_JOBS.name(), error))?;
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
            text_source: TextSource::Native,
            ocr_engine: None,
            ocr_lang: None,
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
            let mut ocr_words = tx
                .open_table(OCR_WORDS)
                .map_err(|error| table_error(OCR_WORDS.name(), error))?;
            let old_words = existing_page_numbers(&ocr_words, document_id)?;
            for p in old_words {
                ocr_words
                    .remove((document_id, p))
                    .map_err(|error| table_error(OCR_WORDS.name(), error))?;
            }
            let mut words_staging = tx
                .open_table(OCR_WORDS_STAGING)
                .map_err(|error| table_error(OCR_WORDS_STAGING.name(), error))?;
            let old_ws = existing_page_numbers(&words_staging, document_id)?;
            for p in old_ws {
                words_staging
                    .remove((document_id, p))
                    .map_err(|error| table_error(OCR_WORDS_STAGING.name(), error))?;
            }
            let mut staging = tx
                .open_table(OCR_STAGING)
                .map_err(|error| table_error(OCR_STAGING.name(), error))?;
            let old_staged = existing_page_numbers(&staging, document_id)?;
            for p in old_staged {
                staging
                    .remove((document_id, p))
                    .map_err(|error| table_error(OCR_STAGING.name(), error))?;
            }
            stats_table
                .remove(document_id)
                .map_err(|error| table_error(TEXT_STATS.name(), error))?;
            let mut jobs = tx
                .open_table(OCR_JOBS)
                .map_err(|error| table_error(OCR_JOBS.name(), error))?;
            jobs.remove(document_id)
                .map_err(|error| table_error(OCR_JOBS.name(), error))?;
        }
        tx.commit()
            .map_err(|error| StoreError::Commit(error.to_string()))
    }

    /// Guarda una página procesada por OCR en `ocr_staging` y actualiza el checkpoint `ocr_jobs`.
    ///
    /// # Errors
    ///
    /// Devuelve [`StoreError`] si falla la serialización, compresión o commit en `redb`.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn save_ocr_page(
        &self,
        job: &OcrJobRecord,
        page: u32,
        text: &str,
    ) -> Result<(), StoreError> {
        self.save_ocr_page_with_words(job, page, text, &[])
    }

    /// Guarda una página procesada por OCR junto con sus cajas de palabras normalizadas.
    ///
    /// # Errors
    ///
    /// Devuelve [`StoreError`] si falla la serialización, compresión o commit en `redb`.
    pub fn save_ocr_page_with_words(
        &self,
        job: &OcrJobRecord,
        page: u32,
        text: &str,
        words: &[OcrWord],
    ) -> Result<(), StoreError> {
        let encoded_job =
            serde_json::to_vec(job).map_err(|error| StoreError::Encode(error.to_string()))?;
        let encoded_words = if words.is_empty() {
            None
        } else {
            let json =
                serde_json::to_vec(words).map_err(|error| StoreError::Encode(error.to_string()))?;
            Some(lz4_flex::block::compress_prepend_size(&json))
        };
        let tx = self
            .db
            .begin_write()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        {
            let mut staging = tx
                .open_table(OCR_STAGING)
                .map_err(|error| table_error(OCR_STAGING.name(), error))?;
            if text.is_empty() {
                staging
                    .remove((job.document_id.as_str(), page))
                    .map_err(|error| table_error(OCR_STAGING.name(), error))?;
            } else {
                let compressed = lz4_flex::block::compress_prepend_size(text.as_bytes());
                staging
                    .insert((job.document_id.as_str(), page), compressed.as_slice())
                    .map_err(|error| table_error(OCR_STAGING.name(), error))?;
            }
            let mut words_staging = tx
                .open_table(OCR_WORDS_STAGING)
                .map_err(|error| table_error(OCR_WORDS_STAGING.name(), error))?;
            if let Some(compressed_words) = encoded_words.as_deref() {
                words_staging
                    .insert((job.document_id.as_str(), page), compressed_words)
                    .map_err(|error| table_error(OCR_WORDS_STAGING.name(), error))?;
            } else {
                words_staging
                    .remove((job.document_id.as_str(), page))
                    .map_err(|error| table_error(OCR_WORDS_STAGING.name(), error))?;
            }
            let mut jobs = tx
                .open_table(OCR_JOBS)
                .map_err(|error| table_error(OCR_JOBS.name(), error))?;
            jobs.insert(job.document_id.as_str(), encoded_job.as_slice())
                .map_err(|error| table_error(OCR_JOBS.name(), error))?;
        }
        tx.commit()
            .map_err(|error| StoreError::Commit(error.to_string()))
    }

    /// Actualiza solo el registro de checkpoint de un trabajo OCR (p. ej. pausa).
    ///
    /// # Errors
    ///
    /// Devuelve [`StoreError`] si falla la serialización o escritura en `redb`.
    pub fn save_ocr_job(&self, job: &OcrJobRecord) -> Result<(), StoreError> {
        let encoded_job =
            serde_json::to_vec(job).map_err(|error| StoreError::Encode(error.to_string()))?;
        let tx = self
            .db
            .begin_write()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        {
            let mut jobs = tx
                .open_table(OCR_JOBS)
                .map_err(|error| table_error(OCR_JOBS.name(), error))?;
            jobs.insert(job.document_id.as_str(), encoded_job.as_slice())
                .map_err(|error| table_error(OCR_JOBS.name(), error))?;
        }
        tx.commit()
            .map_err(|error| StoreError::Commit(error.to_string()))
    }

    /// Carga el checkpoint OCR de un documento, si existe.
    ///
    /// # Errors
    ///
    /// Devuelve [`StoreError`] si falla la lectura o decodificación JSON.
    pub fn load_ocr_job(&self, document_id: &str) -> Result<Option<OcrJobRecord>, StoreError> {
        let tx = self
            .db
            .begin_read()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        let jobs = tx
            .open_table(OCR_JOBS)
            .map_err(|error| table_error(OCR_JOBS.name(), error))?;
        let Some(entry) = jobs
            .get(document_id)
            .map_err(|error| table_error(OCR_JOBS.name(), error))?
        else {
            return Ok(None);
        };
        let record = serde_json::from_slice(entry.value())
            .map_err(|error| StoreError::Decode(error.to_string()))?;
        Ok(Some(record))
    }

    /// Lista todos los checkpoints OCR pendientes o pausados.
    ///
    /// # Errors
    ///
    /// Devuelve [`StoreError`] si falla la lectura de `ocr_jobs`.
    pub fn list_ocr_jobs(&self) -> Result<Vec<OcrJobRecord>, StoreError> {
        let tx = self
            .db
            .begin_read()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        let jobs = tx
            .open_table(OCR_JOBS)
            .map_err(|error| table_error(OCR_JOBS.name(), error))?;
        let mut out = Vec::new();
        for item in jobs
            .iter()
            .map_err(|error| table_error(OCR_JOBS.name(), error))?
        {
            let (_, value) = item.map_err(|error| table_error(OCR_JOBS.name(), error))?;
            let record: OcrJobRecord = serde_json::from_slice(value.value())
                .map_err(|error| StoreError::Decode(error.to_string()))?;
            out.push(record);
        }
        Ok(out)
    }

    /// Promueve atómicamente `ocr_staging` a `page_texts`, borra el staging/job y
    /// devuelve las estadísticas actualizadas junto con las páginas listas para Tantivy.
    ///
    /// # Errors
    ///
    /// Devuelve [`StoreError`] si falla la transacción o la descompresión LZ4.
    pub fn commit_ocr_document(
        &self,
        document_id: &str,
        engine: &str,
        language: &str,
        now_rfc3339: &str,
    ) -> Result<(TextStatsRecord, Vec<(u32, String)>), StoreError> {
        let tx = self
            .db
            .begin_write()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        let mut promoted: Vec<(u32, String)> = Vec::new();
        let mut pages_with_text = 0_u32;
        let mut total_chars = 0_u64;
        let stats: TextStatsRecord;
        {
            let mut staging = tx
                .open_table(OCR_STAGING)
                .map_err(|error| table_error(OCR_STAGING.name(), error))?;
            let mut words_staging = tx
                .open_table(OCR_WORDS_STAGING)
                .map_err(|error| table_error(OCR_WORDS_STAGING.name(), error))?;
            let mut ocr_words = tx
                .open_table(OCR_WORDS)
                .map_err(|error| table_error(OCR_WORDS.name(), error))?;
            let mut page_table = tx
                .open_table(PAGE_TEXTS)
                .map_err(|error| table_error(PAGE_TEXTS.name(), error))?;
            let mut stats_table = tx
                .open_table(TEXT_STATS)
                .map_err(|error| table_error(TEXT_STATS.name(), error))?;
            let mut jobs = tx
                .open_table(OCR_JOBS)
                .map_err(|error| table_error(OCR_JOBS.name(), error))?;

            let staged_pages = existing_page_numbers(&staging, document_id)?;
            let mut staged_data = Vec::with_capacity(staged_pages.len());
            for page_num in staged_pages {
                if let Some(entry) = staging
                    .get((document_id, page_num))
                    .map_err(|error| table_error(OCR_STAGING.name(), error))?
                {
                    let bytes = entry.value().to_vec();
                    let text = decode_page(&bytes)?;
                    staged_data.push((page_num, bytes, text));
                }
            }

            let staged_word_pages = existing_page_numbers(&words_staging, document_id)?;
            let mut staged_words = Vec::with_capacity(staged_word_pages.len());
            for &page_num in &staged_word_pages {
                if let Some(entry) = words_staging
                    .get((document_id, page_num))
                    .map_err(|error| table_error(OCR_WORDS_STAGING.name(), error))?
                {
                    staged_words.push((page_num, entry.value().to_vec()));
                }
            }

            let old_pages = existing_page_numbers(&page_table, document_id)?;
            for old_page in old_pages {
                page_table
                    .remove((document_id, old_page))
                    .map_err(|error| table_error(PAGE_TEXTS.name(), error))?;
            }
            let old_words = existing_page_numbers(&ocr_words, document_id)?;
            for old_page in old_words {
                ocr_words
                    .remove((document_id, old_page))
                    .map_err(|error| table_error(OCR_WORDS.name(), error))?;
            }

            for (page_num, compressed, text) in staged_data {
                if text.is_empty() {
                    continue;
                }
                pages_with_text = pages_with_text.saturating_add(1);
                total_chars =
                    total_chars.saturating_add(u64::try_from(text.chars().count()).unwrap_or(0));
                page_table
                    .insert((document_id, page_num), compressed.as_slice())
                    .map_err(|error| table_error(PAGE_TEXTS.name(), error))?;
                promoted.push((page_num, text));
            }
            for (page_num, compressed_words) in staged_words {
                ocr_words
                    .insert((document_id, page_num), compressed_words.as_slice())
                    .map_err(|error| table_error(OCR_WORDS.name(), error))?;
            }

            for (page_num, _) in &promoted {
                staging
                    .remove((document_id, *page_num))
                    .map_err(|error| table_error(OCR_STAGING.name(), error))?;
            }
            for page_num in staged_word_pages {
                words_staging
                    .remove((document_id, page_num))
                    .map_err(|error| table_error(OCR_WORDS_STAGING.name(), error))?;
            }
            jobs.remove(document_id)
                .map_err(|error| table_error(OCR_JOBS.name(), error))?;

            stats = TextStatsRecord {
                document_id: document_id.to_owned(),
                pages_with_text,
                total_chars,
                scanned: total_chars < woffices_core::SCANNED_MIN_TOTAL_CHARS,
                text_source: if pages_with_text > 0 {
                    TextSource::Ocr
                } else {
                    TextSource::Native
                },
                ocr_engine: (pages_with_text > 0).then(|| engine.to_owned()),
                ocr_lang: (pages_with_text > 0).then(|| language.to_owned()),
                updated_at: now_rfc3339.to_owned(),
            };
            let encoded_stats = serde_json::to_vec(&stats)
                .map_err(|error| StoreError::Encode(error.to_string()))?;
            stats_table
                .insert(document_id, encoded_stats.as_slice())
                .map_err(|error| table_error(TEXT_STATS.name(), error))?;
        }
        tx.commit()
            .map_err(|error| StoreError::Commit(error.to_string()))?;
        Ok((stats, promoted))
    }

    /// Recupera las cajas de palabras OCR normalizadas de una página concreta.
    ///
    /// # Errors
    ///
    /// Devuelve [`StoreError`] si falla la lectura, descompresión LZ4 o decodificación JSON.
    pub fn get_ocr_words(
        &self,
        document_id: &str,
        page: u32,
    ) -> Result<Option<Vec<OcrWord>>, StoreError> {
        let tx = self
            .db
            .begin_read()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        let table = tx
            .open_table(OCR_WORDS)
            .map_err(|error| table_error(OCR_WORDS.name(), error))?;
        let Some(entry) = table
            .get((document_id, page))
            .map_err(|error| table_error(OCR_WORDS.name(), error))?
        else {
            return Ok(None);
        };
        let raw = lz4_flex::block::decompress_size_prepended(entry.value())
            .map_err(|error| StoreError::Decode(format!("bloque lz4 inválido: {error}")))?;
        let words =
            serde_json::from_slice(&raw).map_err(|error| StoreError::Decode(error.to_string()))?;
        Ok(Some(words))
    }

    /// Devuelve todas las páginas con palabras OCR guardadas para `document_id`, en orden.
    ///
    /// # Errors
    ///
    /// Devuelve [`StoreError`] si falla la lectura o decodificación en `redb`.
    pub fn document_ocr_words(
        &self,
        document_id: &str,
    ) -> Result<Vec<(u32, Vec<OcrWord>)>, StoreError> {
        let tx = self
            .db
            .begin_read()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        let table = tx
            .open_table(OCR_WORDS)
            .map_err(|error| table_error(OCR_WORDS.name(), error))?;
        let mut out = Vec::new();
        let range = table
            .range((document_id, 0_u32)..=(document_id, u32::MAX))
            .map_err(|error| table_error(OCR_WORDS.name(), error))?;
        for item in range {
            let (key, value) = item.map_err(|error| table_error(OCR_WORDS.name(), error))?;
            let (_, page_num) = key.value();
            let raw = lz4_flex::block::decompress_size_prepended(value.value())
                .map_err(|error| StoreError::Decode(format!("bloque lz4 inválido: {error}")))?;
            let words: Vec<OcrWord> = serde_json::from_slice(&raw)
                .map_err(|error| StoreError::Decode(error.to_string()))?;
            out.push((page_num, words));
        }
        Ok(out)
    }

    /// Elimina cualquier avance OCR pendiente de `document_id` sin tocar `page_texts`.
    ///
    /// # Errors
    ///
    /// Devuelve [`StoreError`] si falla la transacción en `redb`.
    pub fn clear_ocr_job(&self, document_id: &str) -> Result<(), StoreError> {
        let tx = self
            .db
            .begin_write()
            .map_err(|error| StoreError::Transaction(error.to_string()))?;
        {
            let mut staging = tx
                .open_table(OCR_STAGING)
                .map_err(|error| table_error(OCR_STAGING.name(), error))?;
            let staged = existing_page_numbers(&staging, document_id)?;
            for p in staged {
                staging
                    .remove((document_id, p))
                    .map_err(|error| table_error(OCR_STAGING.name(), error))?;
            }
            let mut words_staging = tx
                .open_table(OCR_WORDS_STAGING)
                .map_err(|error| table_error(OCR_WORDS_STAGING.name(), error))?;
            let staged_w = existing_page_numbers(&words_staging, document_id)?;
            for p in staged_w {
                words_staging
                    .remove((document_id, p))
                    .map_err(|error| table_error(OCR_WORDS_STAGING.name(), error))?;
            }
            let mut jobs = tx
                .open_table(OCR_JOBS)
                .map_err(|error| table_error(OCR_JOBS.name(), error))?;
            jobs.remove(document_id)
                .map_err(|error| table_error(OCR_JOBS.name(), error))?;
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

    #[test]
    fn stages_resumes_and_commits_ocr_pages_atomically() {
        let dir = TempDir::new("woffices-texts-ocr");
        let store = TextStore::open(dir.0.join("texts.redb")).expect("open texts db");

        let job0 = OcrJobRecord {
            document_id: "scan-1".to_owned(),
            total_pages: 2,
            next_page: 1,
            dpi: 200,
            engine: "windows".to_owned(),
            language: "es-ES".to_owned(),
            paused: true,
            updated_at: "2026-12-30T00:00:00Z".to_owned(),
        };
        store
            .save_ocr_page(&job0, 0, "Factura número 123 del proveedor.")
            .expect("stage page 0");

        let loaded = store
            .load_ocr_job("scan-1")
            .expect("load job")
            .expect("some job");
        assert_eq!(loaded.next_page, 1);
        assert!(loaded.paused);
        assert_eq!(store.get_page("scan-1", 0).expect("not promoted yet"), None);

        let mut job1 = loaded;
        job1.next_page = 2;
        job1.paused = false;
        store
            .save_ocr_page_with_words(
                &job1,
                1,
                "Total a pagar en concepto de servicios técnicos profesionales y mantenimiento anual.",
                &[OcrWord {
                    text: "Total".to_owned(),
                    x: 0.1,
                    y: 0.2,
                    width: 0.15,
                    height: 0.04,
                }],
            )
            .expect("stage page 1");

        let (stats, promoted) = store
            .commit_ocr_document("scan-1", "windows", "es-ES", "2026-12-30T00:01:00Z")
            .expect("commit ocr");
        assert_eq!(stats.text_source, TextSource::Ocr);
        assert_eq!(stats.ocr_engine.as_deref(), Some("windows"));
        assert_eq!(stats.ocr_lang.as_deref(), Some("es-ES"));
        assert_eq!(stats.pages_with_text, 2);
        assert!(!stats.scanned);
        assert_eq!(promoted.len(), 2);
        assert!(store.load_ocr_job("scan-1").expect("job cleared").is_none());
        assert_eq!(
            store.get_page("scan-1", 0).expect("promoted p0").as_deref(),
            Some("Factura número 123 del proveedor.")
        );
        let words_p1 = store
            .get_ocr_words("scan-1", 1)
            .expect("words p1")
            .expect("some words");
        assert_eq!(words_p1.len(), 1);
        assert_eq!(words_p1[0].text, "Total");
    }

    #[test]
    fn empty_ocr_result_stays_native_scanned() {
        let dir = TempDir::new("woffices-texts-ocr-empty");
        let store = TextStore::open(dir.0.join("texts.redb")).expect("open texts db");
        let (stats, promoted) = store
            .commit_ocr_document("scan-empty", "windows", "es-ES", "2026-12-30T00:01:00Z")
            .expect("commit empty ocr");
        assert!(promoted.is_empty());
        assert_eq!(stats.pages_with_text, 0);
        assert!(stats.scanned);
        assert_eq!(stats.text_source, TextSource::Native);
        assert_eq!(stats.ocr_engine, None);
    }
}
