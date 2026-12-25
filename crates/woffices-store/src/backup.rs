//! Respaldo portable y versionado de metadatos del catálogo (`RF-SIS-03`).
//!
//! Exporta e importa únicamente datos curados por el usuario (título/autor
//! manuales, etiquetas, favoritos, estado leído, progreso y búsquedas
//! guardadas) en formato JSON legible. No copia ni modifica ningún PDF.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::error::StoreError;
use crate::schema::{CatalogStore, ReadingStateRecord};

/// Versión actual del formato de respaldo portable.
pub const BACKUP_VERSION: u32 = 1;

/// Respaldo completo serializable en JSON.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CatalogBackup {
    /// Versión de esquema del respaldo.
    pub version: u32,
    /// Instante de exportación en RFC 3339.
    pub exported_at: String,
    /// Búsquedas guardadas por el usuario (`RF-BUS-08`).
    #[serde(default)]
    pub saved_searches: Vec<String>,
    /// Fichas de metadatos y progreso de lectura por documento.
    #[serde(default)]
    pub documents: Vec<DocumentBackup>,
}

/// Metadatos curados por el usuario y progreso de un documento.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DocumentBackup {
    /// Hash BLAKE3 del PDF en el momento de exportar.
    pub content_hash: String,
    /// Ruta original en el equipo de origen (respaldo si el hash cambió).
    pub path: String,
    /// Título visible del documento.
    pub title: String,
    /// Autor conocido, si existe.
    #[serde(default)]
    pub author: Option<String>,
    /// `true` si el título fue editado manualmente (`RF-CAT-02`).
    #[serde(default)]
    pub manual_title: bool,
    /// `true` si el autor fue editado manualmente (`RF-CAT-02`).
    #[serde(default)]
    pub manual_author: bool,
    /// `true` si estaba marcado como favorito.
    #[serde(default)]
    pub favorite: bool,
    /// `true` si estaba marcado como leído (`RF-ORG-05`).
    #[serde(default)]
    pub read: bool,
    /// Etiquetas asignadas por el usuario.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Posición de lectura guardada, si existe.
    #[serde(default)]
    pub reading_state: Option<ReadingStateBackup>,
}

/// Progreso de lectura de un documento dentro del respaldo.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadingStateBackup {
    /// Página (base 0).
    pub page: u32,
    /// Desplazamiento vertical guardado.
    pub scroll_offset: f32,
    /// Nivel de zoom guardado.
    pub zoom: f32,
    /// Instante de última actualización en RFC 3339.
    pub updated_at: String,
}

/// Resumen no destructivo tras aplicar un respaldo al catálogo local.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BackupImportReport {
    /// Documentos locales actualizados.
    pub updated_documents: usize,
    /// Entradas del respaldo que no coincidieron con ningún PDF local.
    pub unmatched_documents: usize,
}

impl CatalogStore {
    /// Exporta los metadatos y el progreso actuales a un [`CatalogBackup`].
    pub fn export_backup(
        &self,
        saved_searches: Vec<String>,
        exported_at: String,
    ) -> Result<CatalogBackup, StoreError> {
        let records = self.list_documents()?;
        let states: HashMap<String, ReadingStateRecord> = self
            .list_reading_states()?
            .into_iter()
            .map(|state| (state.document_id.clone(), state))
            .collect();

        let documents = records
            .into_iter()
            .map(|record| {
                let reading_state = states.get(&record.id).map(|state| ReadingStateBackup {
                    page: state.page,
                    scroll_offset: state.scroll_offset,
                    zoom: state.zoom,
                    updated_at: state.updated_at.clone(),
                });
                DocumentBackup {
                    content_hash: record.content_hash,
                    path: record.path,
                    title: record.title,
                    author: record.author,
                    manual_title: record.manual_title,
                    manual_author: record.manual_author,
                    favorite: record.favorite,
                    read: record.read,
                    tags: record.tags,
                    reading_state,
                }
            })
            .collect();

        Ok(CatalogBackup {
            version: BACKUP_VERSION,
            exported_at,
            saved_searches,
            documents,
        })
    }

    /// Fusiona de forma no destructiva un [`CatalogBackup`] en el catálogo local.
    ///
    /// Empareja cada entrada primero por `content_hash` (resiste movimientos de
    /// carpeta o cambio de equipo) y como respaldo por ruta insensible a
    /// mayúsculas. Nunca borra documentos ni quita marcas locales existentes.
    pub fn import_backup(
        &self,
        backup: &CatalogBackup,
        now_rfc3339: &str,
    ) -> Result<BackupImportReport, StoreError> {
        validate_backup_version(backup.version)?;

        let records = self.list_documents()?;
        let mut by_hash: HashMap<String, usize> = HashMap::with_capacity(records.len());
        let mut by_path: HashMap<String, usize> = HashMap::with_capacity(records.len());
        for (idx, record) in records.iter().enumerate() {
            if !record.content_hash.is_empty() {
                by_hash.entry(record.content_hash.clone()).or_insert(idx);
            }
            by_path.entry(record.path.to_lowercase()).or_insert(idx);
        }

        let mut states: HashMap<String, ReadingStateRecord> = self
            .list_reading_states()?
            .into_iter()
            .map(|state| (state.document_id.clone(), state))
            .collect();

        let mut report = BackupImportReport::default();

        for entry in &backup.documents {
            let matched_idx = (!entry.content_hash.is_empty())
                .then(|| by_hash.get(&entry.content_hash).copied())
                .flatten()
                .or_else(|| by_path.get(&entry.path.to_lowercase()).copied());
            let Some(idx) = matched_idx else {
                report.unmatched_documents += 1;
                continue;
            };
            let mut record = records[idx].clone();
            let mut changed = false;

            if entry.manual_title && (record.title != entry.title || !record.manual_title) {
                record.title.clone_from(&entry.title);
                record.manual_title = true;
                changed = true;
            }
            if entry.manual_author && (record.author != entry.author || !record.manual_author) {
                record.author.clone_from(&entry.author);
                record.manual_author = true;
                changed = true;
            }
            if entry.favorite && !record.favorite {
                record.favorite = true;
                changed = true;
            }
            if entry.read && !record.read {
                record.read = true;
                changed = true;
            }
            for tag in &entry.tags {
                let clean = tag.trim();
                if !clean.is_empty()
                    && !record
                        .tags
                        .iter()
                        .any(|known| known.eq_ignore_ascii_case(clean))
                {
                    record.tags.push(clean.to_owned());
                    changed = true;
                }
            }

            if changed {
                record.updated_at = now_rfc3339.to_owned();
                self.upsert_document(&record)?;
            }

            let mut state_changed = false;
            if let Some(incoming) = entry.reading_state.as_ref() {
                let should_apply = states
                    .get(&record.id)
                    .is_none_or(|existing| incoming.updated_at > existing.updated_at);
                if should_apply {
                    let next_state = ReadingStateRecord {
                        document_id: record.id.clone(),
                        page: incoming.page,
                        scroll_offset: incoming.scroll_offset,
                        zoom: incoming.zoom,
                        updated_at: incoming.updated_at.clone(),
                    };
                    self.save_reading_state(&next_state)?;
                    states.insert(record.id.clone(), next_state);
                    state_changed = true;
                }
            }

            if changed || state_changed {
                report.updated_documents += 1;
            }
        }

        Ok(report)
    }
}

/// Serializa un [`CatalogBackup`] en JSON legible.
pub fn encode_backup_json(backup: &CatalogBackup) -> Result<String, StoreError> {
    serde_json::to_string_pretty(backup).map_err(|error| StoreError::Encode(error.to_string()))
}

/// Deserializa y valida la versión de un [`CatalogBackup`] desde JSON.
pub fn decode_backup_json(raw: &str) -> Result<CatalogBackup, StoreError> {
    let backup: CatalogBackup =
        serde_json::from_str(raw).map_err(|error| StoreError::Decode(error.to_string()))?;
    validate_backup_version(backup.version)?;
    Ok(backup)
}

const fn validate_backup_version(version: u32) -> Result<(), StoreError> {
    if version == 0 || version > BACKUP_VERSION {
        return Err(StoreError::UnsupportedBackupVersion {
            found: version,
            supported: BACKUP_VERSION,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use woffices_core::DocumentId;

    use super::*;
    use crate::schema::DocumentRecord;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("woffices_backup_{}_{id}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("create temp dir");
            Self(path)
        }

        fn path(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn make_record(id: &str, path: &str, hash: &str) -> DocumentRecord {
        DocumentRecord::new_pending(
            DocumentId::new(id),
            PathBuf::from(path),
            hash.to_owned(),
            1024,
            0,
            "2026-12-20T00:00:00Z".to_owned(),
        )
    }

    #[test]
    fn export_and_import_backup_round_trip_by_hash_and_path() {
        let dir_a = TempDir::new();
        let store_a = CatalogStore::open(dir_a.path().join("a.redb")).expect("open a");

        let mut doc1 = make_record("a-1", r"C:\old\libro.pdf", "hash-libro");
        doc1.title = "Título Manual".to_owned();
        doc1.author = Some("Autor Manual".to_owned());
        doc1.manual_title = true;
        doc1.manual_author = true;
        doc1.favorite = true;
        doc1.read = true;
        doc1.tags = vec!["Arquitectura".to_owned(), "Rust".to_owned()];
        store_a.upsert_document(&doc1).expect("upsert doc1");
        store_a
            .save_reading_state(&ReadingStateRecord {
                document_id: "a-1".to_owned(),
                page: 14,
                scroll_offset: 320.0,
                zoom: 1.25,
                updated_at: "2026-12-24T12:00:00Z".to_owned(),
            })
            .expect("save state");

        let mut doc2 = make_record("a-2", r"C:\docs\guia.pdf", "hash-guia-viejo");
        doc2.tags = vec!["Trabajo".to_owned()];
        store_a.upsert_document(&doc2).expect("upsert doc2");

        let mut doc3 = make_record("a-3", r"C:\docs\solo-origen.pdf", "hash-ausente");
        doc3.favorite = true;
        store_a.upsert_document(&doc3).expect("upsert doc3");

        let backup = store_a
            .export_backup(
                vec!["hexagonal".to_owned()],
                "2026-12-25T16:00:00Z".to_owned(),
            )
            .expect("export");
        let json = encode_backup_json(&backup).expect("encode");
        let parsed = decode_backup_json(&json).expect("decode");
        assert_eq!(parsed.saved_searches, vec!["hexagonal".to_owned()]);

        let dir_b = TempDir::new();
        let store_b = CatalogStore::open(dir_b.path().join("b.redb")).expect("open b");
        // Mismo hash en ruta distinta (movido o en otro equipo).
        let mut target1 = make_record("b-1", r"D:\nuevo\libro.pdf", "hash-libro");
        target1.tags = vec!["rust".to_owned(), "Local".to_owned()];
        store_b.upsert_document(&target1).expect("upsert target1");
        // Hash distinto, misma ruta con distinta capitalización.
        let target2 = make_record("b-2", r"c:\docs\GUIA.PDF", "hash-guia-nuevo");
        store_b.upsert_document(&target2).expect("upsert target2");

        let report = store_b
            .import_backup(&parsed, "2026-12-25T16:20:00Z")
            .expect("import");
        assert_eq!(report.updated_documents, 2);
        assert_eq!(report.unmatched_documents, 1);

        let loaded1 = store_b
            .get_document("b-1")
            .expect("get b-1")
            .expect("exists");
        assert_eq!(loaded1.title, "Título Manual");
        assert_eq!(loaded1.author.as_deref(), Some("Autor Manual"));
        assert!(loaded1.manual_title);
        assert!(loaded1.manual_author);
        assert!(loaded1.favorite);
        assert!(loaded1.read);
        assert_eq!(loaded1.tags, vec!["rust", "Local", "Arquitectura"]);

        let state1 = store_b
            .get_reading_state("b-1")
            .expect("get state")
            .expect("state exists");
        assert_eq!(state1.page, 14);
        assert_eq!(state1.zoom, 1.25);

        let loaded2 = store_b
            .get_document("b-2")
            .expect("get b-2")
            .expect("exists");
        assert_eq!(loaded2.tags, vec!["Trabajo"]);
    }

    #[test]
    fn import_rejects_unsupported_backup_version() {
        let bad_future = r#"{"version":99,"exported_at":"2026-12-25T00:00:00Z"}"#;
        assert!(matches!(
            decode_backup_json(bad_future),
            Err(StoreError::UnsupportedBackupVersion {
                found: 99,
                supported: 1
            })
        ));
        let bad_zero = r#"{"version":0,"exported_at":"2026-12-25T00:00:00Z"}"#;
        assert!(matches!(
            decode_backup_json(bad_zero),
            Err(StoreError::UnsupportedBackupVersion {
                found: 0,
                supported: 1
            })
        ));
    }
}
