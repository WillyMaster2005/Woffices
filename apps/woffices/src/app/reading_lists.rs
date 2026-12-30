//! Gestión de listas de lectura ordenadas (respaldadas por `collections` en `redb`).
//!
//! A diferencia de las etiquetas, cada lista conserva el orden manual de sus
//! documentos, calcula el progreso agregado y permite continuar por el primer
//! no leído, abrir la sesión en pestañas o unir los PDFs en ese mismo orden.

use rustc_hash::FxHashMap;
use std::path::PathBuf;

use woffices_core::{Collection, DocumentStatus};
use woffices_store::DocumentRecord;
use woffices_ui::ReadingListSummary;

use super::WofficesApp;
use crate::editor::spawn_merge_pdfs;
use crate::tabs::Tab;

/// Construye los resúmenes de progreso para la barra lateral y la cabecera.
pub(super) fn summarize_reading_lists(
    lists: &[Collection],
    records: &[DocumentRecord],
) -> Vec<ReadingListSummary> {
    let by_id: FxHashMap<&str, &DocumentRecord> =
        records.iter().map(|r| (r.id.as_str(), r)).collect();
    lists
        .iter()
        .map(|list| {
            let mut total = 0_usize;
            let mut read_count = 0_usize;
            let mut pages_total = 0_u64;
            let mut pages_remaining = 0_u64;
            let mut valid_ids = Vec::with_capacity(list.document_ids.len());
            for id in &list.document_ids {
                let Some(record) = by_id.get(id.as_str()) else {
                    continue;
                };
                total += 1;
                let pages = u64::from(record.page_count);
                pages_total += pages;
                if record.read {
                    read_count += 1;
                } else {
                    pages_remaining += pages;
                }
                valid_ids.push(id.clone());
            }
            ReadingListSummary {
                id: list.id.clone(),
                name: list.name.clone(),
                total,
                read_count,
                pages_total,
                pages_remaining,
                document_ids: valid_ids,
            }
        })
        .collect()
}

/// Ordena préstamos de registros siguiendo estrictamente el orden de `ordered_ids`.
pub(super) fn order_record_refs_by_list(
    records: &mut Vec<&DocumentRecord>,
    ordered_ids: &[String],
) {
    let rank: FxHashMap<&str, usize> = ordered_ids
        .iter()
        .enumerate()
        .map(|(idx, id)| (id.as_str(), idx))
        .collect();
    records.retain(|rec| rank.contains_key(rec.id.as_str()));
    records.sort_by_key(|rec| rank.get(rec.id.as_str()).copied().unwrap_or(usize::MAX));
}

impl WofficesApp {
    pub(super) fn create_reading_list(&mut self, name: &str) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        let Some(catalog) = self.catalog.clone() else {
            return;
        };
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let id = format!("list-{stamp}");
        if let Err(error) =
            catalog.create_collection(id.clone(), trimmed.to_owned(), crate::clock::now_rfc3339())
        {
            self.library_error = Some(error.to_string());
            return;
        }
        let selected_ids = self.library_view.selection.clone();
        if !selected_ids.is_empty() {
            let _ = catalog.set_collection_membership(&id, &selected_ids, true);
        }
        self.refresh_library();
    }

    pub(super) fn rename_reading_list(&mut self, id: &str, name: &str) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        let Some(catalog) = self.catalog.clone() else {
            return;
        };
        if let Err(error) = catalog.rename_collection(id, trimmed) {
            self.library_error = Some(error.to_string());
            return;
        }
        self.refresh_library();
    }

    pub(super) fn delete_reading_list(&mut self, id: &str) {
        let Some(catalog) = self.catalog.clone() else {
            return;
        };
        if let Err(error) = catalog.delete_collection(id) {
            self.library_error = Some(error.to_string());
            return;
        }
        if self.library_view.reading_list.as_deref() == Some(id) {
            self.library_view.reading_list = None;
        }
        self.refresh_library();
    }

    pub(super) fn update_reading_list_membership(
        &mut self,
        list_id: &str,
        ids: &[String],
        include: bool,
    ) {
        let Some(catalog) = self.catalog.clone() else {
            return;
        };
        if let Err(error) = catalog.set_collection_membership(list_id, ids, include) {
            self.library_error = Some(error.to_string());
            return;
        }
        self.refresh_library();
    }

    pub(super) fn move_in_reading_list(&mut self, list_id: &str, doc_id: &str, delta: isize) {
        let Some(catalog) = self.catalog.clone() else {
            return;
        };
        if let Err(error) = catalog.move_collection_document(list_id, doc_id, delta) {
            self.library_error = Some(error.to_string());
            return;
        }
        self.refresh_library();
    }

    /// Abre el primer documento no leído (o el primero disponible) de la lista.
    pub(super) fn continue_reading_list(&mut self, list_id: &str) {
        let ordered = self.available_records_for_list(list_id);
        let Some(target) = ordered.iter().find(|r| !r.read).or_else(|| ordered.first()) else {
            self.show_toast(woffices_ui::tr(
                "No hay documentos disponibles en esta lista.",
                "No available documents in this list.",
            ));
            return;
        };
        let path = PathBuf::from(&target.path);
        self.open_file(path);
    }

    /// Abre los documentos de la lista en pestañas respetando el orden manual.
    pub(super) fn open_reading_list_in_tabs(&mut self, list_id: &str) {
        let ordered = self.available_records_for_list(list_id);
        if ordered.is_empty() {
            self.show_toast(woffices_ui::tr(
                "No hay documentos disponibles en esta lista.",
                "No available documents in this list.",
            ));
            return;
        }
        let target_path = ordered
            .iter()
            .find(|r| !r.read)
            .or_else(|| ordered.first())
            .map(|r| PathBuf::from(&r.path));
        let mut skipped = 0_usize;
        for record in &ordered {
            let path = PathBuf::from(&record.path);
            if self.tabs.paths().contains(&path) {
                continue;
            }
            if self.tabs.push(Tab::new(path)).is_none() {
                skipped += 1;
            }
        }
        self.persist_tabs();
        if let Some(first) = target_path {
            if let Some(idx) = self.tabs.paths().iter().position(|open| *open == first) {
                self.tabs.set_active(idx);
            }
            self.load_active(&first, None);
        }
        if skipped > 0 {
            self.show_toast(if woffices_ui::is_english() {
                format!(
                    "Tab limit ({}) reached; {skipped} document(s) skipped.",
                    crate::tabs::MAX_TABS
                )
            } else {
                format!(
                    "Límite de pestañas ({}) alcanzado; {skipped} documento(s) omitido(s).",
                    crate::tabs::MAX_TABS
                )
            });
        }
    }

    /// Une los PDFs disponibles de la lista en un solo archivo siguiendo su orden manual.
    pub(super) fn merge_reading_list_pdf(&mut self, list_id: &str) {
        if self.saving_edit_copy {
            self.show_toast(woffices_ui::tr(
                "Ya hay un guardado en curso…",
                "A save operation is already running…",
            ));
            return;
        }
        let Some(list_name) = self
            .reading_lists
            .iter()
            .find(|l| l.id == list_id)
            .map(|l| l.name.clone())
        else {
            return;
        };
        let sources: Vec<PathBuf> = self
            .available_records_for_list(list_id)
            .into_iter()
            .map(|r| PathBuf::from(&r.path))
            .collect();
        if sources.len() < 2 {
            self.show_toast(woffices_ui::tr(
                "Se necesitan al menos dos PDFs disponibles en la lista para unirlos.",
                "At least two available PDFs are needed in this list to merge them.",
            ));
            return;
        }
        let safe_stem: String = list_name
            .chars()
            .map(|ch| match ch {
                '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
                _ => ch,
            })
            .collect();
        let default_name = format!("{}.pdf", safe_stem.trim().if_empty_fallback("lista-unida"));
        let Some(target) = rfd::FileDialog::new()
            .set_title(woffices_ui::tr(
                "Guardar lista unida en PDF",
                "Save merged list as PDF",
            ))
            .set_file_name(&default_name)
            .add_filter("PDF", &["pdf"])
            .save_file()
        else {
            return;
        };
        match spawn_merge_pdfs(sources, target, self.edit_save_sender.clone()) {
            Ok(()) => {
                self.saving_edit_copy = true;
                self.show_toast(woffices_ui::tr(
                    "Uniendo PDFs de la lista…",
                    "Merging list PDFs…",
                ));
            }
            Err(err) => {
                self.show_toast(if woffices_ui::is_english() {
                    format!("Could not start merge: {err}")
                } else {
                    format!("No se pudo iniciar la unión: {err}")
                });
            }
        }
    }

    fn available_records_for_list(&self, list_id: &str) -> Vec<DocumentRecord> {
        let Some(list) = self.reading_lists.iter().find(|l| l.id == list_id) else {
            return Vec::new();
        };
        let by_id: FxHashMap<&str, &DocumentRecord> =
            self.records.iter().map(|r| (r.id.as_str(), r)).collect();
        list.document_ids
            .iter()
            .filter_map(|id| by_id.get(id.as_str()).copied())
            .filter(|r| r.status != DocumentStatus::Missing)
            .cloned()
            .collect()
    }
}

trait StrFallback {
    fn if_empty_fallback<'a>(&'a self, fallback: &'a str) -> &'a str;
}

impl StrFallback for str {
    fn if_empty_fallback<'a>(&'a self, fallback: &'a str) -> &'a str {
        if self.is_empty() { fallback } else { self }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use woffices_core::{Collection, DocumentId, DocumentStatus};
    use woffices_store::DocumentRecord;

    use super::*;

    fn doc(id: &str, pages: u32, read: bool) -> DocumentRecord {
        let mut r = DocumentRecord::new_pending(
            DocumentId::new(id),
            PathBuf::from(format!(r"C:\docs\{id}.pdf")),
            format!("hash-{id}"),
            1000,
            0,
            "2026-12-29T00:00:00Z".to_owned(),
        );
        r.page_count = pages;
        r.read = read;
        r.status = DocumentStatus::Ready;
        r
    }

    #[test]
    fn summarizes_progress_and_preserves_manual_order() {
        let records = vec![doc("a", 10, false), doc("b", 20, true), doc("c", 30, false)];
        let list = Collection {
            id: "l1".to_owned(),
            name: "Auditoría".to_owned(),
            document_ids: vec![
                "c".to_owned(),
                "ghost".to_owned(),
                "b".to_owned(),
                "a".to_owned(),
            ],
            created_at: "2026-12-29T00:00:00Z".to_owned(),
        };
        let summaries = summarize_reading_lists(std::slice::from_ref(&list), &records);
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].total, 3);
        assert_eq!(summaries[0].read_count, 1);
        assert_eq!(summaries[0].pages_total, 60);
        assert_eq!(summaries[0].pages_remaining, 40);
        assert_eq!(summaries[0].progress_percent(), 33);
        assert_eq!(summaries[0].document_ids, vec!["c", "b", "a"]);

        let mut refs: Vec<&DocumentRecord> = records.iter().collect();
        order_record_refs_by_list(&mut refs, &list.document_ids);
        let ids: Vec<&str> = refs.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, vec!["c", "b", "a"]);
    }
}
