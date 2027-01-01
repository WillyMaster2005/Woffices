//! Operaciones de biblioteca, filtrado, búsqueda y acciones masivas sobre el catálogo.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use eframe::egui;
use rustc_hash::FxHashMap;
use woffices_core::{DocumentFilter, DocumentStatus};
use woffices_search::parse_query;
use woffices_store::DocumentRecord;
use woffices_ui::{LibraryDocument, SearchResultItem, SearchScope, Theme, messages};

use super::folder_tree::build_folder_tree;
use super::library_helpers::{
    duplicate_counts, has_catalog_filters, library_counts, matches_parsed_filters,
    merge_custom_tags, reached_last_page, reading_pages, rename_tag_in_vec, save_custom_tags,
    to_library_document, top_search_suggestion_indices,
};
use super::reading_lists;
use super::{Toast, WofficesApp};
use crate::stats::summarize_stats;

/// Construye un índice `ruta_en_minúsculas -> posición` para resolver pestañas en `O(1)`.
pub(super) fn build_doc_index_by_path(docs: &[LibraryDocument]) -> FxHashMap<String, usize> {
    let mut index = FxHashMap::with_capacity_and_hasher(docs.len(), Default::default());
    for (idx, doc) in docs.iter().enumerate() {
        index.entry(doc.path.to_ascii_lowercase()).or_insert(idx);
    }
    index
}

/// Construye un índice `document_id -> posición` en `all_documents` para filtrar en `O(1)`.
pub(super) fn build_doc_index_by_id(docs: &[LibraryDocument]) -> FxHashMap<String, usize> {
    let mut index = FxHashMap::with_capacity_and_hasher(docs.len(), Default::default());
    for (idx, doc) in docs.iter().enumerate() {
        index.entry(doc.id.clone()).or_insert(idx);
    }
    index
}

/// Rellena `out` con los índices de `all_documents` que cumplen `query`, reutilizando el buffer.
pub(super) fn filter_visible_indices(
    all_records: &[DocumentRecord],
    query: &DocumentFilter,
    reading_list_ids: Option<&[String]>,
    index_by_id: &FxHashMap<String, usize>,
    out: &mut Vec<usize>,
) {
    let mut records = query.apply_refs(all_records);
    if let Some(ordered_ids) = reading_list_ids {
        reading_lists::order_record_refs_by_list(&mut records, ordered_ids);
    }
    out.clear();
    out.reserve(records.len());
    for record in records {
        if let Some(&idx) = index_by_id.get(record.id.as_str()) {
            out.push(idx);
        }
    }
}

impl WofficesApp {
    pub(super) fn refresh_library(&mut self) {
        let Some(catalog) = self.catalog.as_ref().map(Arc::clone) else {
            self.visible_indices.clear();
            self.all_doc_index_by_id.clear();
            return;
        };
        // La página donde se quedó cada lectura se pide una vez por refresco.
        self.reading_pages = catalog
            .list_reading_states()
            .map(reading_pages)
            .unwrap_or_default();
        match catalog.list_documents() {
            Ok(records) => {
                let mut counts = library_counts(&records);
                merge_custom_tags(&mut counts.tags, &self.custom_tags);
                counts.folders = build_folder_tree(&self.library_roots, &records);
                for record in &records {
                    if record.status == DocumentStatus::Ready {
                        counts.indexing_total += 1;
                        if self.indexed_docs.contains(&record.id) {
                            counts.indexing_done += 1;
                        }
                    }
                }
                if let Ok(stats_list) = catalog.list_reading_stats() {
                    let summary = summarize_stats(&stats_list);
                    counts.reading_pages_total = summary.total_pages_read;
                    counts.reading_seconds_total = summary.total_seconds;
                }
                self.reading_lists = catalog.list_collections().unwrap_or_default();
                counts.reading_lists =
                    reading_lists::summarize_reading_lists(&self.reading_lists, &records);
                let (duplicate_groups, duplicate_docs) = duplicate_counts(&records);
                counts.duplicate_groups = duplicate_groups;
                counts.duplicate_docs = duplicate_docs;
                self.counts = counts;
                self.all_documents = records
                    .iter()
                    .map(|record| to_library_document(record, self.page_for(&record.id)))
                    .collect();
                self.doc_index_by_path = build_doc_index_by_path(&self.all_documents);
                self.all_doc_index_by_id = build_doc_index_by_id(&self.all_documents);
                self.catalog_version = self.catalog_version.wrapping_add(1);
                self.search_suggestions = top_search_suggestion_indices(&self.all_documents, 4);
                self.records = records;
                self.catalog_error = None;
            }
            Err(error) => {
                self.catalog_error = Some(error.to_string());
                return;
            }
        }
        self.refresh_visible();
        // Cualquier cambio del catálogo invalida los resultados de búsqueda.
        self.search_filter = None;
        self.library_dirty = false;
    }

    /// Filtra y ordena los registros ya cargados en memoria (`self.records`),
    /// guardando solo índices en `all_documents` sin clonar documentos.
    pub(super) fn refresh_visible(&mut self) {
        if self.catalog.is_none() {
            return;
        }
        let query = self.document_filter();
        let list_ids = self
            .library_view
            .reading_list
            .as_deref()
            .and_then(|list_id| {
                self.reading_lists
                    .iter()
                    .find(|l| l.id == list_id)
                    .map(|l| l.document_ids.as_slice())
            });
        filter_visible_indices(
            &self.records,
            &query,
            list_ids,
            &self.all_doc_index_by_id,
            &mut self.visible_indices,
        );
        self.library_view.duplicate_title_ids = woffices_ui::compute_duplicate_title_ids_indexed(
            &self.all_documents,
            &self.visible_indices,
        );
        self.active_filter = query;
        self.active_reading_list = self.library_view.reading_list.clone();
    }

    /// Repite la consulta de la vista de búsqueda cuando cambia el filtro.
    pub(super) fn refresh_search(&mut self) {
        let query = DocumentFilter::new()
            .with_search(self.search_view.query.trim())
            .with_search_field(self.search_view.scope.field());
        if self.search_filter.as_ref() == Some(&query) {
            return;
        }

        let raw_query = self.search_view.query.trim();
        let parsed = match parse_query(raw_query) {
            Ok(parsed) => {
                self.search_view.query_error = None;
                parsed
            }
            Err(error) => {
                self.search_view.query_error = Some(error.to_string());
                self.search_results.clear();
                self.search_filter = Some(query);
                return;
            }
        };

        let use_full_text = matches!(
            self.search_view.scope,
            SearchScope::All | SearchScope::Content
        ) && parsed.has_text_terms();
        if use_full_text
            && let Some(index) = self.search_index.as_ref()
            && let Ok(hits) = index.search(
                &parsed,
                if has_catalog_filters(&parsed) {
                    1000
                } else {
                    200
                },
            )
        {
            let mut items = Vec::with_capacity(hits.len().min(200));
            for hit in hits {
                if items.len() >= 200 {
                    break;
                }
                let Some(record) = self.records.iter().find(|r| r.id == hit.doc_id) else {
                    continue;
                };
                if !matches_parsed_filters(record, &parsed) {
                    continue;
                }
                let snippet = self
                    .texts
                    .as_ref()
                    .and_then(|store| store.get_page(&hit.doc_id, hit.page).ok().flatten())
                    .and_then(|text| {
                        woffices_core::build_snippet(
                            &text,
                            &hit.matched_terms,
                            woffices_core::DEFAULT_SNIPPET_CHARS,
                        )
                    });
                items.push(SearchResultItem {
                    doc: to_library_document(record, self.page_for(&record.id)),
                    matched_page: Some(hit.page),
                    snippet,
                });
            }
            self.search_results = items;
            self.search_filter = Some(query);
            if self.search_view.active >= self.search_results.len() {
                self.search_view.active = self.search_results.len().saturating_sub(1);
            }
            return;
        }

        let Some(catalog) = self.catalog.as_ref().map(Arc::clone) else {
            return;
        };
        let text_query = parsed.text_terms().join(" ");
        let catalog_filter = DocumentFilter::new()
            .with_search(&text_query)
            .with_search_field(self.search_view.scope.field());
        match catalog.query(&catalog_filter) {
            Ok(records) => {
                self.search_results = records
                    .iter()
                    .filter(|record| matches_parsed_filters(record, &parsed))
                    .map(|record| SearchResultItem {
                        doc: to_library_document(record, self.page_for(&record.id)),
                        matched_page: None,
                        snippet: None,
                    })
                    .collect();
                self.search_filter = Some(query);
                if self.search_view.active >= self.search_results.len() {
                    self.search_view.active = self.search_results.len().saturating_sub(1);
                }
            }
            Err(error) => self.catalog_error = Some(error.to_string()),
        }
    }

    pub(super) fn open_document_by_id(&mut self, id: &str) {
        let path = {
            let Some(record) = self.records.iter().find(|record| record.id == id) else {
                return;
            };
            PathBuf::from(&record.path)
        };
        if self.open_in_new_tab(path) {
            self.touch_opened(id);
        }
    }

    /// Muestra el archivo del catálogo en el Explorador.
    ///
    /// Un fallo se queda en [`Self::library_error`] y la biblioteca lo enseña
    /// en rojo, con el texto que devuelve la capa de plataforma.
    pub(super) fn reveal_document(&mut self, id: &str) {
        let Some(path) = self
            .records
            .iter()
            .find(|record| record.id == id)
            .map(|record| PathBuf::from(&record.path))
        else {
            self.library_error = Some(messages::FILE_NOT_IN_LIBRARY.to_owned());
            return;
        };
        self.library_error = crate::platform::reveal_in_explorer(&path)
            .err()
            .map(|e| e.to_string());
    }

    /// Abre una carpeta importada directamente en el Explorador de Windows.
    pub(super) fn reveal_folder(&mut self, path: &str) {
        self.library_error = crate::platform::open_folder(Path::new(path))
            .err()
            .map(|e| e.to_string());
    }

    /// Abre el archivo con el visor externo del sistema (`RF-LEC-05`).
    pub(super) fn open_external_document(&mut self, id: &str) {
        let Some(path) = self
            .records
            .iter()
            .find(|record| record.id == id)
            .map(|record| PathBuf::from(&record.path))
        else {
            self.library_error = Some(messages::FILE_NOT_IN_LIBRARY.to_owned());
            return;
        };
        self.library_error = crate::platform::open_in_external_viewer(&path)
            .err()
            .map(|e| e.to_string());
    }

    /// Guarda título y autor editados manualmente y refresca la biblioteca (`RF-CAT-02`).
    pub(super) fn update_document_metadata(
        &mut self,
        id: &str,
        title: &str,
        author: Option<String>,
    ) {
        let now = crate::clock::now_rfc3339();
        if let Some(catalog) = self.catalog.as_ref()
            && let Err(error) = catalog.set_metadata(id, title, author, &now)
        {
            self.library_error = Some(error.to_string());
            return;
        }
        self.refresh_library();
    }

    /// Reubica manualmente un documento faltante conservando etiquetas y progreso.
    pub(super) fn relocate_missing_document(&mut self, id: &str) {
        let Some(mut record) = self
            .records
            .iter()
            .find(|record| record.id == id && record.status == DocumentStatus::Missing)
            .cloned()
        else {
            return;
        };
        let Some(picked) = rfd::FileDialog::new()
            .set_title(woffices_ui::tr(
                "Reubicar PDF faltante",
                "Relocate missing PDF",
            ))
            .add_filter("PDF", &["pdf"])
            .pick_file()
        else {
            return;
        };
        let canonical = woffices_import::canonical_path(&picked);
        let Some(catalog) = self.catalog.as_ref() else {
            return;
        };
        match catalog.get_document_by_path(&canonical) {
            Ok(Some(existing)) if existing.id != id => {
                self.toast = Some(Toast {
                    text: woffices_ui::tr(
                        "Ese archivo ya está registrado en la biblioteca.",
                        "That file is already registered in the library.",
                    )
                    .to_owned(),
                    since: Instant::now(),
                });
                return;
            }
            Ok(_) => {}
            Err(error) => {
                self.library_error = Some(error.to_string());
                return;
            }
        }
        let candidate = match woffices_import::candidate_from_path(&picked, u64::MAX) {
            Ok(Some(candidate)) => candidate,
            Ok(None) => return,
            Err(error) => {
                self.library_error = Some(error.to_string());
                return;
            }
        };
        let hash_changed = candidate.content_hash != record.content_hash;
        record.path = canonical;
        record.display_path = woffices_core::strip_verbatim_prefix(&picked.to_string_lossy());
        record.size_bytes = candidate.size_bytes;
        record.mtime_unix = candidate.mtime_unix;
        record.content_hash = candidate.content_hash;
        record.status = if hash_changed {
            DocumentStatus::Stale
        } else {
            DocumentStatus::Ready
        };
        if hash_changed {
            record.text_source = woffices_core::TextSource::Native;
            record.ocr_engine = None;
            record.ocr_lang = None;
            record.text_chars = 0;
            record.scanned = false;
        }
        record.failure = None;
        record.updated_at = crate::clock::now_rfc3339();
        if let Err(error) = catalog.upsert_document(&record) {
            self.library_error = Some(error.to_string());
            return;
        }
        if hash_changed {
            self.cancel_ocr_doc(id);
            if let Some(texts) = self.texts.as_ref() {
                let _ = texts.remove_document(id);
            }
            if let Some(index) = self.search_index.as_ref() {
                let _ = index.remove_document(id);
            }
            self.indexed_docs.remove(id);
        }
        self.library_error = None;
        self.refresh_library();
        self.prune_thumb_cache_now();
        if hash_changed {
            self.probe_unresolved();
        }
        self.toast = Some(Toast {
            text: if hash_changed {
                woffices_ui::tr(
                    "Archivo reubicado. Se actualizarán sus metadatos y texto.",
                    "File relocated. Metadata and text will be refreshed.",
                )
            } else {
                woffices_ui::tr(
                    "Archivo reubicado y vinculado correctamente.",
                    "File relocated and relinked successfully.",
                )
            }
            .to_owned(),
            since: Instant::now(),
        });
    }

    /// Quita del catálogo los documentos faltantes indicados (sin borrar archivos).
    pub(super) fn remove_missing_documents(&mut self, ids: &[String]) {
        let missing_ids: Vec<String> = self
            .records
            .iter()
            .filter(|record| {
                record.status == DocumentStatus::Missing
                    && ids.iter().any(|target| target == &record.id)
            })
            .map(|record| record.id.clone())
            .collect();
        if missing_ids.is_empty() {
            return;
        }
        let Some(catalog) = self.catalog.as_ref() else {
            return;
        };
        let removed = match catalog.remove_documents(&missing_ids) {
            Ok(count) => count,
            Err(error) => {
                self.library_error = Some(error.to_string());
                return;
            }
        };
        for id in &missing_ids {
            if let Some(texts) = self.texts.as_ref() {
                let _ = texts.remove_document(id);
            }
            if let Some(index) = self.search_index.as_ref() {
                let _ = index.remove_document(id);
            }
            self.indexed_docs.remove(id);
        }
        self.library_view
            .selection
            .retain(|sel| !missing_ids.iter().any(|id| id == sel));
        self.library_error = None;
        self.refresh_library();
        self.prune_thumb_cache_now();
        let text = if removed == 1 {
            woffices_ui::tr(
                "1 referencia faltante quitada de la biblioteca.",
                "1 missing reference removed from library.",
            )
            .to_owned()
        } else if woffices_ui::is_english() {
            format!("{removed} missing references removed from library.")
        } else {
            format!("{removed} referencias faltantes quitadas de la biblioteca.")
        };
        self.toast = Some(Toast {
            text,
            since: Instant::now(),
        });
    }

    pub(super) fn render_clear_missing_confirm(&mut self, ctx: &egui::Context) {
        let Some(ids) = self.pending_clear_missing.clone() else {
            return;
        };
        let count = ids.len();
        let mut cancel = false;
        let mut confirm = false;
        let close_req = woffices_ui::modal_dialog(
            ctx,
            woffices_ui::ModalConfig {
                id: "clear_missing_confirm",
                title: woffices_ui::tr("Quitar archivos faltantes", "Remove missing files"),
                icon: woffices_ui::icons::WARNING,
                tone: woffices_ui::ModalTone::Danger,
                width: 440.0,
            },
            |ui| {
                woffices_ui::modal_body(ui, |ui| {
                    let headline = if count == 1 {
                        woffices_ui::tr(
                            "¿Quitar 1 archivo faltante de la biblioteca?",
                            "Remove 1 missing file from library?",
                        )
                        .to_owned()
                    } else if woffices_ui::is_english() {
                        format!("Remove {count} missing files from library?")
                    } else {
                        format!("¿Quitar {count} archivos faltantes de la biblioteca?")
                    };
                    ui.add(
                        egui::Label::new(
                            Theme::semibold(headline, 13.5).color(Theme::text_primary()),
                        )
                        .wrap(),
                    );
                    woffices_ui::modal_callout(
                        ui,
                        woffices_ui::ModalTone::Neutral,
                        woffices_ui::icons::INFO,
                        woffices_ui::tr(
                            "Solo se eliminan las referencias del catálogo y sus textos indexados; no se borra ningún archivo del disco. Si una unidad externa está desconectada, espera a reconectarla.",
                            "Only catalog references and indexed text are removed; no files are deleted from disk. If an external drive is unplugged, reconnect it first.",
                        ),
                    );
                });
                woffices_ui::modal_footer(
                    ui,
                    |_| {},
                    |ui| {
                        if woffices_ui::modal_danger_button(
                            ui,
                            woffices_ui::tr("Quitar faltantes", "Remove missing"),
                            true,
                        ) {
                            confirm = true;
                        }
                        if woffices_ui::modal_secondary_button(
                            ui,
                            woffices_ui::tr("Cancelar", "Cancel"),
                        ) {
                            cancel = true;
                        }
                    },
                );
            },
        );
        cancel |= close_req;
        if cancel {
            self.pending_clear_missing = None;
        } else if confirm {
            self.pending_clear_missing = None;
            self.remove_missing_documents(&ids);
        }
    }

    /// Reencola un documento fallido o desactualizado para volver a sondearlo (`RF-BIB-08`).
    pub(super) fn retry_document(&mut self, id: &str) {
        let now = crate::clock::now_rfc3339();
        if let Some(catalog) = self.catalog.as_ref()
            && let Err(error) = catalog.update_status(id, DocumentStatus::Pending, 0, None, &now)
        {
            self.library_error = Some(error.to_string());
            return;
        }
        self.probing.remove(id);
        self.extracting_text.remove(id);
        self.indexed_docs.remove(id);
        self.failed_thumbnails.remove(id);
        self.missed_disk_thumbnails.remove(id);
        self.remove_thumbnail(id);
        self.refresh_library();
        self.probe_unresolved();
    }

    /// Marca o desmarca un documento como favorito y refresca la lista.
    pub(super) fn toggle_favorite(&mut self, id: &str) {
        let now = crate::clock::now_rfc3339();
        {
            let Some(catalog) = self.catalog.as_ref() else {
                return;
            };
            if let Ok(Some(mut record)) = catalog.get_document(id) {
                record.favorite = !record.favorite;
                record.updated_at = now;
                let _ = catalog.upsert_document(&record);
            }
        }
        self.search_filter = None;
        self.refresh_library();
    }

    /// Alterna el estado leído / no leído de un documento (`RF-ORG-05`).
    pub(super) fn toggle_read(&mut self, id: &str, from_reader: bool) {
        let next_read = !self
            .records
            .iter()
            .any(|record| record.id == id && record.read);
        self.set_document_read(id, next_read, from_reader);
    }

    pub(super) fn set_document_read(&mut self, id: &str, read: bool, show_toast: bool) {
        let now = crate::clock::now_rfc3339();
        {
            let Some(catalog) = self.catalog.as_ref() else {
                return;
            };
            let _ = catalog.set_read(id, read, &now);
        }
        if self.current_document_id.as_deref() == Some(id) {
            self.auto_read_suppressed = !read;
        }
        self.search_filter = None;
        self.refresh_library();
        if show_toast {
            self.show_toast(if read {
                woffices_ui::tr("Marcado como leído", "Marked as read")
            } else {
                woffices_ui::tr("Marcado como no leído", "Marked as unread")
            });
        }
    }

    pub(super) fn maybe_mark_current_doc_read(&mut self) {
        if self.auto_read_suppressed
            || !reached_last_page(self.current_page, self.total_pages, self.two_page)
        {
            return;
        }
        let Some(id) = self.current_document_id.clone() else {
            return;
        };
        let already_read = self
            .records
            .iter()
            .any(|record| record.id == id && record.read);
        if !already_read {
            self.set_document_read(&id, true, false);
        }
    }

    /// Sustituye las etiquetas de un documento y refresca la lista.
    ///
    /// Normaliza la entrada: recorta espacios, descarta vacías y evita
    /// repetidas sin distinguir mayúsculas.
    pub(super) fn set_tags(&mut self, id: &str, tags: Vec<String>) {
        let mut clean: Vec<String> = Vec::new();
        for tag in tags {
            let tag = tag.trim();
            if tag.is_empty() || clean.iter().any(|known| known.eq_ignore_ascii_case(tag)) {
                continue;
            }
            clean.push(tag.to_owned());
        }

        let now = crate::clock::now_rfc3339();
        let mut updated_record = None;
        {
            let Some(catalog) = self.catalog.as_ref() else {
                return;
            };
            if catalog.set_tags(id, &clean, &now).is_ok() {
                updated_record = catalog.get_document(id).ok().flatten();
            }
        }
        if let Some(record) = updated_record {
            self.reindex_document_tags(&[record]);
        }
        self.search_filter = None;
        self.refresh_library();
    }

    /// Reindexa el campo `tags` en Tantivy para los registros ya extraídos.
    fn reindex_document_tags(&mut self, records: &[DocumentRecord]) {
        let (Some(index), Some(texts)) = (self.search_index.as_ref(), self.texts.as_ref()) else {
            return;
        };
        let mut dirty = false;
        for record in records {
            if !self.indexed_docs.contains(&record.id) {
                continue;
            }
            let Ok(pages) = texts.document_pages(&record.id) else {
                continue;
            };
            let borrowed = pages.iter().map(|(page, text)| (*page, text.as_str()));
            if index
                .index_document(&record.id, &record.title, &record.tags, borrowed, false)
                .is_ok()
            {
                dirty = true;
            }
        }
        if dirty && let Err(error) = index.commit() {
            let message = format!("No se pudo confirmar cambios en el índice: {error}");
            self.library_error = Some(message.clone());
            self.show_toast(message);
        }
    }

    /// Aplica una mutación en lote a los documentos indicados con una sola transacción `redb`.
    fn apply_batch_update<F>(&mut self, ids: &[String], mut mutate: F, reindex_tags: bool)
    where
        F: FnMut(&mut DocumentRecord) -> bool,
    {
        if ids.is_empty() {
            return;
        }
        let id_set: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let now = crate::clock::now_rfc3339();
        let mut updated = Vec::new();
        for record in &self.records {
            if !id_set.contains(record.id.as_str()) {
                continue;
            }
            let mut next = record.clone();
            if mutate(&mut next) {
                next.updated_at.clone_from(&now);
                updated.push(next);
            }
        }
        if updated.is_empty() {
            return;
        }
        if let Some(catalog) = self.catalog.as_ref() {
            let _ = catalog.upsert_documents_batch(&updated);
        }
        if reindex_tags {
            self.reindex_document_tags(&updated);
        }
        self.search_filter = None;
        self.refresh_library();
    }

    pub(super) fn bulk_set_favorite(&mut self, ids: &[String], favorite: bool) {
        self.apply_batch_update(
            ids,
            |record| {
                if record.favorite == favorite {
                    return false;
                }
                record.favorite = favorite;
                true
            },
            false,
        );
    }

    pub(super) fn bulk_set_read(&mut self, ids: &[String], read: bool) {
        self.apply_batch_update(
            ids,
            |record| {
                if record.read == read {
                    return false;
                }
                record.read = read;
                true
            },
            false,
        );
    }

    pub(super) fn bulk_add_tag(&mut self, ids: &[String], raw_tag: &str) {
        let tag = raw_tag.trim();
        if tag.is_empty() {
            return;
        }
        self.apply_batch_update(
            ids,
            |record| {
                if record
                    .tags
                    .iter()
                    .any(|known| known.eq_ignore_ascii_case(tag))
                {
                    return false;
                }
                record.tags.push(tag.to_owned());
                true
            },
            true,
        );
    }

    pub(super) fn bulk_remove_tag(&mut self, ids: &[String], target: &str) {
        self.apply_batch_update(
            ids,
            |record| {
                let before = record.tags.len();
                record
                    .tags
                    .retain(|known| !known.eq_ignore_ascii_case(target));
                record.tags.len() != before
            },
            true,
        );
    }

    /// Crea una etiqueta persistente desde la barra lateral y la aplica a la selección si la hay.
    pub(super) fn create_tag(&mut self, raw_tag: &str) {
        let tag = raw_tag.trim();
        if tag.is_empty() {
            return;
        }
        let mut custom_changed = false;
        if !self
            .custom_tags
            .iter()
            .any(|known| known.eq_ignore_ascii_case(tag))
        {
            self.custom_tags.push(tag.to_owned());
            save_custom_tags(&self.data_dir, &self.custom_tags);
            custom_changed = true;
        }
        let selected_ids = self.library_view.selection.clone();
        if !selected_ids.is_empty() {
            self.bulk_add_tag(&selected_ids, tag);
        } else if custom_changed {
            self.refresh_library();
        }
    }

    /// Renombra una etiqueta en todo el catálogo (`RF-ORG-01`), evitando duplicados.
    pub(super) fn rename_tag(&mut self, old: &str, new_raw: &str) {
        let new_tag = new_raw.trim();
        if new_tag.is_empty() || old == new_tag {
            return;
        }
        let custom_changed = rename_tag_in_vec(&mut self.custom_tags, old, new_tag);
        if custom_changed {
            save_custom_tags(&self.data_dir, &self.custom_tags);
        }
        let ids: Vec<String> = self
            .records
            .iter()
            .filter(|record| record.tags.iter().any(|t| t.eq_ignore_ascii_case(old)))
            .map(|record| record.id.clone())
            .collect();
        self.apply_batch_update(
            &ids,
            |record| rename_tag_in_vec(&mut record.tags, old, new_tag),
            true,
        );
        if custom_changed && ids.is_empty() {
            self.refresh_library();
        }
        if self
            .library_view
            .tag
            .as_deref()
            .is_some_and(|active| active.eq_ignore_ascii_case(old))
        {
            self.library_view.tag = Some(new_tag.to_owned());
            self.refresh_visible();
        }
    }

    /// Elimina una etiqueta de todo el catálogo (`RF-ORG-01`) sin borrar los PDFs.
    pub(super) fn delete_tag(&mut self, target: &str) {
        let before = self.custom_tags.len();
        self.custom_tags
            .retain(|tag| !tag.eq_ignore_ascii_case(target));
        let custom_changed = self.custom_tags.len() != before;
        if custom_changed {
            save_custom_tags(&self.data_dir, &self.custom_tags);
        }
        let ids: Vec<String> = self
            .records
            .iter()
            .filter(|record| record.tags.iter().any(|t| t.eq_ignore_ascii_case(target)))
            .map(|record| record.id.clone())
            .collect();
        self.bulk_remove_tag(&ids, target);
        if custom_changed && ids.is_empty() {
            self.refresh_library();
        }
        if self
            .library_view
            .tag
            .as_deref()
            .is_some_and(|active| active.eq_ignore_ascii_case(target))
        {
            self.library_view.tag = None;
            self.refresh_visible();
        }
    }
}
