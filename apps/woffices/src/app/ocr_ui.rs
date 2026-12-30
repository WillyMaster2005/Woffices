//! Integración de la cola OCR local (`ADR-0022`) con la interfaz y el catálogo.

use std::path::PathBuf;
use std::time::Duration;

use eframe::egui;
use woffices_core::DocumentStatus;

use super::WofficesApp;

impl WofficesApp {
    pub(super) fn sync_ocr_ui_state(&mut self) {
        let caps = &self.ocr_scheduler.capabilities;
        self.library_view.ocr_available = caps.has_any_engine();
        self.library_view.ocr_jobs = self.ocr_scheduler.ui_jobs();
        let (active_jobs, paused_jobs) = self.ocr_scheduler.queue_counts();
        self.settings.ocr_status = woffices_ui::OcrUiStatus {
            windows_available: caps.windows_available,
            windows_languages: caps.windows_languages.clone(),
            tesseract_path: caps
                .tesseract_path
                .as_ref()
                .map(|p| p.display().to_string()),
            tesseract_languages: caps.tesseract_languages.clone(),
            active_jobs,
            paused_jobs,
        };
    }

    pub(super) fn restore_ocr_checkpoints(&mut self) {
        let Some(texts) = self.texts.as_ref() else {
            return;
        };
        let Ok(saved_jobs) = texts.list_ocr_jobs() else {
            return;
        };
        for cp in saved_jobs {
            let Some(record) = self.records.iter().find(|r| r.id == cp.document_id) else {
                continue;
            };
            if record.status != DocumentStatus::Ready || record.page_count == 0 {
                continue;
            }
            self.ocr_scheduler.enqueue(
                record.id.clone(),
                PathBuf::from(&record.path),
                record.page_count,
                Some(cp),
                &self.config.ocr,
                true,
            );
        }
    }

    pub(super) fn enqueue_ocr_doc(&mut self, document_id: &str, start_paused: bool) {
        if !self.ocr_scheduler.capabilities.has_any_engine() {
            self.show_toast(woffices_ui::tr(
                "No hay ningún motor OCR disponible. Revisa Ajustes → Índice.",
                "No OCR engine available. Check Settings → Index.",
            ));
            return;
        }
        let Some(record) = self
            .records
            .iter()
            .find(|r| r.id == document_id && r.status == DocumentStatus::Ready)
            .cloned()
        else {
            return;
        };
        let checkpoint = self
            .texts
            .as_ref()
            .and_then(|t| t.load_ocr_job(document_id).ok().flatten());
        self.ocr_scheduler.enqueue(
            record.id,
            PathBuf::from(record.path),
            record.page_count,
            checkpoint,
            &self.config.ocr,
            start_paused,
        );
        self.sync_ocr_ui_state();
        self.show_toast(woffices_ui::tr(
            "Documento añadido a la cola de OCR.",
            "Document queued for OCR.",
        ));
    }

    pub(super) fn enqueue_ocr_batch(&mut self, ids: &[String]) {
        if !self.ocr_scheduler.capabilities.has_any_engine() {
            self.show_toast(woffices_ui::tr(
                "No hay ningún motor OCR disponible. Revisa Ajustes → Índice.",
                "No OCR engine available. Check Settings → Index.",
            ));
            return;
        }
        let mut added = 0_usize;
        for id in ids {
            let Some(record) = self
                .records
                .iter()
                .find(|r| &r.id == id && r.status == DocumentStatus::Ready)
                .cloned()
            else {
                continue;
            };
            let checkpoint = self
                .texts
                .as_ref()
                .and_then(|t| t.load_ocr_job(id).ok().flatten());
            self.ocr_scheduler.enqueue(
                record.id,
                PathBuf::from(record.path),
                record.page_count,
                checkpoint,
                &self.config.ocr,
                false,
            );
            added += 1;
        }
        self.sync_ocr_ui_state();
        if added > 0 {
            self.show_toast(if woffices_ui::is_english() {
                format!("{added} document(s) queued for OCR.")
            } else {
                format!("{added} documento(s) añadido(s) a la cola de OCR.")
            });
        }
    }

    pub(super) fn pause_ocr_doc(&mut self, document_id: &str) {
        let now = crate::clock::now_rfc3339();
        if let Some(cp) = self.ocr_scheduler.pause(document_id, &now)
            && let Some(texts) = self.texts.as_ref()
        {
            let _ = texts.save_ocr_job(&cp);
        }
        self.sync_ocr_ui_state();
    }

    pub(super) fn resume_ocr_doc(&mut self, document_id: &str) {
        let now = crate::clock::now_rfc3339();
        if let Some(cp) = self.ocr_scheduler.resume(document_id, &now)
            && let Some(texts) = self.texts.as_ref()
        {
            let _ = texts.save_ocr_job(&cp);
        }
        self.sync_ocr_ui_state();
    }

    pub(super) fn cancel_ocr_doc(&mut self, document_id: &str) {
        self.ocr_scheduler.cancel(document_id);
        if let Some(texts) = self.texts.as_ref() {
            let _ = texts.clear_ocr_job(document_id);
        }
        self.sync_ocr_ui_state();
    }

    pub(super) fn resume_all_ocr_jobs(&mut self) {
        let ids: Vec<String> = self
            .ocr_scheduler
            .jobs
            .iter()
            .filter(|(_, job)| job.paused)
            .map(|(id, _)| id.clone())
            .collect();
        let now = crate::clock::now_rfc3339();
        for id in ids {
            if let Some(cp) = self.ocr_scheduler.resume(&id, &now)
                && let Some(texts) = self.texts.as_ref()
            {
                let _ = texts.save_ocr_job(&cp);
            }
        }
        self.sync_ocr_ui_state();
    }

    pub(super) fn clear_all_ocr_jobs(&mut self) {
        let ids = self.ocr_scheduler.clear_all();
        if let Some(texts) = self.texts.as_ref() {
            for id in ids {
                let _ = texts.clear_ocr_job(&id);
            }
        }
        self.sync_ocr_ui_state();
    }

    pub(super) fn tick_ocr(&mut self, ctx: &egui::Context) {
        let now = crate::clock::now_rfc3339();
        let events = self.ocr_scheduler.poll_worker(&now);
        if !events.is_empty() {
            self.apply_ocr_events(events);
        }
        if self.ocr_scheduler.dispatch_next(&self.requests) {
            self.sync_ocr_ui_state();
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    pub(super) fn apply_ocr_events(&mut self, events: Vec<crate::ocr::OcrTickEvent>) {
        let mut need_refresh = false;
        for event in events {
            match event {
                crate::ocr::OcrTickEvent::PageCompleted {
                    record,
                    page,
                    text,
                    words,
                } => {
                    if let Some(texts) = self.texts.as_ref()
                        && let Err(error) =
                            texts.save_ocr_page_with_words(&record, page, &text, &words)
                    {
                        self.library_error =
                            Some(format!("No se pudo guardar el avance de OCR: {error}"));
                    }
                }
                crate::ocr::OcrTickEvent::DocumentCompleted {
                    document_id,
                    engine,
                    language,
                } => {
                    let now = crate::clock::now_rfc3339();
                    let committed = self.texts.as_ref().and_then(|texts| {
                        match texts.commit_ocr_document(&document_id, &engine, &language, &now) {
                            Ok(pair) => Some(pair),
                            Err(error) => {
                                self.library_error =
                                    Some(format!("No se pudo guardar el texto OCR: {error}"));
                                None
                            }
                        }
                    });
                    if let Some((stats, promoted)) = committed {
                        let has_text = stats.pages_with_text > 0;
                        if let Some(catalog) = self.catalog.as_ref()
                            && let Ok(Some(mut record)) = catalog.get_document(&document_id)
                        {
                            record.text_chars = stats.total_chars;
                            record.scanned = stats.scanned;
                            record.text_source = stats.text_source;
                            record.ocr_engine = stats.ocr_engine.clone();
                            record.ocr_lang = stats.ocr_lang.clone();
                            record.updated_at = now;
                            if let Err(error) = catalog.upsert_document(&record) {
                                self.library_error = Some(format!(
                                    "No se pudo actualizar la ficha tras OCR: {error}"
                                ));
                            } else if has_text && let Some(index) = self.search_index.as_ref() {
                                let pages = promoted.iter().map(|(p, t)| (*p, t.as_str()));
                                if let Err(error) = index.index_document(
                                    &record.id,
                                    &record.title,
                                    &record.tags,
                                    pages,
                                    true,
                                ) {
                                    self.library_error =
                                        Some(format!("No se pudo indexar el texto OCR: {error}"));
                                }
                            }
                        }
                        if has_text && self.current_document_id.as_deref() == Some(&document_id) {
                            // Recarga la capa de texto del lector y los bloques del editor al vuelo.
                            self.page_texts.clear();
                            self.cached_text_blocks.clear();
                            self.texts_pending.clear();
                        }
                        self.indexed_docs.insert(document_id);
                        self.show_toast(if !has_text {
                            woffices_ui::tr(
                                "OCR no detectó texto legible en este documento.",
                                "OCR found no readable text in this document.",
                            )
                            .to_owned()
                        } else if woffices_ui::is_english() {
                            format!("OCR complete ({} pages with text).", stats.pages_with_text)
                        } else {
                            format!(
                                "OCR completado ({} páginas con texto).",
                                stats.pages_with_text
                            )
                        });
                        need_refresh = true;
                    }
                }
                crate::ocr::OcrTickEvent::DocumentFailed {
                    document_id,
                    reason,
                } => {
                    let _ = document_id;
                    self.show_toast(if woffices_ui::is_english() {
                        format!("OCR failed: {reason}")
                    } else {
                        format!("OCR falló: {reason}")
                    });
                }
            }
        }
        self.sync_ocr_ui_state();
        if need_refresh {
            self.refresh_library();
        }
    }

    /// Exporta una copia PDF buscable con capa de texto OCR invisible (`3 Tr`) sin tocar el original.
    pub(super) fn export_searchable_ocr_pdf(&mut self, doc_id: &str) {
        let Some(record) = self.records.iter().find(|r| r.id == doc_id).cloned() else {
            return;
        };
        let pages_words = self
            .texts
            .as_ref()
            .and_then(|ts| ts.document_ocr_words(doc_id).ok())
            .unwrap_or_default();
        if pages_words.is_empty() {
            self.show_toast(woffices_ui::tr(
                "Este documento aún no tiene coordenadas OCR. Pulsa «Reprocesar con OCR…».",
                "This document has no OCR word coordinates yet. Click «Re-run OCR…».",
            ));
            return;
        }
        let source = PathBuf::from(&record.path);
        let stem = source
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("documento");
        let suggested = format!("{stem}-ocr.pdf");
        let mut dialog = rfd::FileDialog::new()
            .set_title(woffices_ui::tr(
                "Guardar copia PDF con OCR",
                "Save searchable OCR PDF copy",
            ))
            .set_file_name(&suggested)
            .add_filter("PDF", &["pdf"]);
        if let Some(parent) = source.parent() {
            dialog = dialog.set_directory(parent);
        }
        let Some(target) = dialog.save_file() else {
            return;
        };
        match woffices_pdf_edit::embed_ocr_text_layer(&source, &target, &pages_words) {
            Ok(report) => {
                self.show_toast(if woffices_ui::is_english() {
                    format!(
                        "Searchable OCR copy saved ({} words): {}",
                        report.operations_applied,
                        target.display()
                    )
                } else {
                    format!(
                        "Copia PDF con OCR guardada ({} palabras): {}",
                        report.operations_applied,
                        target.display()
                    )
                });
            }
            Err(error) => {
                self.show_toast(if woffices_ui::is_english() {
                    format!("Could not save OCR copy: {error}")
                } else {
                    format!("No se pudo guardar la copia con OCR: {error}")
                });
            }
        }
    }
}
