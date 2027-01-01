//! Estado persistente de lectura, progreso, filtros y sondas de metadatos.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui;
use woffices_core::{DocumentFilter, DocumentMetadata, DocumentStatus};
use woffices_pdf::RenderRequest;
use woffices_store::ReadingStateRecord;

use super::WofficesApp;
use super::clamp_position;
use super::library_helpers::needs_probe;
use crate::config::ZoomMode;

impl WofficesApp {
    pub(super) fn drain_instance_commands(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.instance_commands else {
            return;
        };
        let mut pending = Vec::new();
        while let Ok(command) = rx.try_recv() {
            pending.push(command);
        }
        for command in pending {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            if let crate::single_instance::InstanceCommand::Open { path, page } = command {
                self.open_in_new_tab_at(path, page);
            }
        }
    }

    /// Copia al portapapeles un enlace profundo `woffices-docs://open?path=...&page=N`.
    pub(super) fn copy_page_link(&mut self, ctx: &egui::Context, page: usize) {
        let Some(path) = self.current_path.as_deref() else {
            return;
        };
        let Some(uri) = crate::platform::build_deep_link_uri(path, page) else {
            self.show_toast(woffices_ui::tr(
                "La ruta es demasiado larga para crear un enlace",
                "Path is too long to build a link",
            ));
            return;
        };
        ctx.copy_text(uri);
        let one_based = page.saturating_add(1);
        self.show_toast(if woffices_ui::is_english() {
            format!("Link copied (p. {one_based})")
        } else {
            format!("Enlace copiado (pág. {one_based})")
        });
    }

    /// Aplica el zoom inicial cuando el lienzo ya conoce su viewport real.
    pub(super) fn apply_default_zoom(&mut self) {
        self.default_zoom_pending = false;
        let Some(size) = self.page_sizes.get(self.current_page) else {
            return;
        };
        if self.viewport_width <= 1.0 {
            return;
        }

        let available_width = (self.viewport_width - 80.0).max(120.0);
        let available_height = (self.viewport_height - 40.0).max(120.0);
        let target = match self.config.reader.default_zoom {
            ZoomMode::FitWidth => available_width / size.x.max(1.0),
            ZoomMode::FitPage => {
                (available_width / size.x.max(1.0)).min(available_height / size.y.max(1.0))
            }
            ZoomMode::Numeric => 1.0,
        };
        self.set_zoom(target, None);
        self.desired_scroll_offset =
            Some(egui::vec2(0.0, self.page_top(self.current_page, self.zoom)));
    }

    /// Página guardada de un documento, si «Recordar posición» está activo.
    pub(super) fn page_for(&self, id: &str) -> Option<u32> {
        if !self.config.reader.restore_position {
            return None;
        }
        self.reading_pages.get(id).copied()
    }

    /// Devuelve la posición guardada del documento que se acaba de abrir.
    ///
    /// Solo se usa con «Recordar posición» activo (RF-LEC-03). La página y el
    /// zoom se corrigen al aplicarlos, cuando ya se conoce el total de páginas.
    pub(super) fn saved_position(&self) -> Option<(usize, f32, f32)> {
        if !self.config.reader.restore_position {
            return None;
        }
        let id = self.current_document_id.as_deref()?;
        let catalog = self.catalog.as_ref()?;
        let state = catalog.get_reading_state(id).ok().flatten()?;
        Some((
            usize::try_from(state.page).ok()?,
            state.zoom,
            state.scroll_offset,
        ))
    }

    /// Guarda página, desplazamiento, zoom y estadísticas del documento abierto.
    pub(super) fn save_reading_state(&mut self) {
        self.flush_reading_stats();
        self.maybe_mark_current_doc_read();
        if !self.config.reader.restore_position || self.total_pages == 0 {
            return;
        }
        let Some(id) = self.current_document_id.as_deref() else {
            return;
        };
        let Some(catalog) = self.catalog.as_ref() else {
            return;
        };
        let state = ReadingStateRecord {
            document_id: id.to_owned(),
            page: u32::try_from(self.current_page).unwrap_or(u32::MAX),
            scroll_offset: self.saved_scroll_y(),
            zoom: self.zoom,
            updated_at: crate::clock::now_rfc3339(),
        };
        if let Err(error) = catalog.save_reading_state(&state) {
            let message = if woffices_ui::is_english() {
                format!("Could not save reading progress: {error}")
            } else {
                format!("No se pudo guardar el progreso de lectura: {error}")
            };
            self.library_error = Some(message.clone());
            self.show_toast(message);
        } else {
            let displayed_page = (state.page > 0).then(|| state.page.saturating_add(1));
            if self.reading_pages.get(id).copied() != displayed_page {
                self.library_dirty = true;
            }
        }
    }

    pub(super) fn flush_reading_stats(&mut self) {
        if !self.reading_session.dirty {
            return;
        }
        let Some(id) = self.reading_session.document_id.as_deref() else {
            return;
        };
        let Some(catalog) = self.catalog.as_ref() else {
            return;
        };
        let existing = match catalog.get_reading_stats(id) {
            Ok(val) => val,
            Err(error) => {
                self.error_message = Some(error.to_string());
                return;
            }
        };
        if let Some(merged) = self.reading_session.merge_into_record(existing) {
            if let Err(error) = catalog.save_reading_stats(&merged) {
                self.error_message = Some(error.to_string());
                return;
            }
            self.reading_session.mark_flushed();
            self.last_stats_flush = Instant::now();
            self.library_dirty = true;
        }
    }

    pub(super) fn tick_reading_stats(&mut self, ctx: &egui::Context, has_document: bool) {
        if !has_document {
            return;
        }
        let (dt, focused) =
            ctx.input(|input| (input.stable_dt, input.viewport().focused.unwrap_or(true)));
        let recently_active = self.last_interaction.elapsed() < Duration::from_secs(60);
        let right_page = if self.two_page && self.current_page + 1 < self.total_pages {
            Some(self.current_page + 1)
        } else {
            None
        };
        self.reading_session
            .tick(dt, focused, recently_active, self.current_page, right_page);
        if self.reading_session.dirty && self.last_stats_flush.elapsed() >= Duration::from_secs(60)
        {
            self.flush_reading_stats();
        }
    }

    /// Aplica la posición guardada; el zoom guardado manda sobre el inicial.
    pub(super) fn restore_position(&mut self, saved: (usize, f32, f32)) {
        let Some((page, zoom, scroll)) =
            clamp_position(saved.0, saved.1, saved.2, self.total_pages)
        else {
            return;
        };
        self.default_zoom_pending = false;
        self.zoom = zoom;
        for (&index, view) in &mut self.page_views {
            if let Some(size) = self.page_sizes.get(index) {
                view.display_size = *size * zoom;
            }
        }
        let top = self.page_top(page, zoom);
        let scroll_y = if scroll >= top { scroll } else { top };
        self.current_page = page;
        self.page_input = (page + 1).to_string();
        let scroll = egui::vec2(0.0, scroll_y);
        self.scroll_offset = scroll;
        self.prev_scroll_offset = scroll;
        self.desired_scroll_offset = Some(scroll);
    }

    /// Traduce el estado efímero de la vista a una consulta del dominio.
    pub(super) fn document_filter(&self) -> DocumentFilter {
        DocumentFilter::new()
            .with_scope(self.library_view.filter)
            .with_search(self.library_view.search.trim())
            .with_sort(self.library_view.sort)
            .with_status(self.library_view.status)
            .with_tag(self.library_view.tag.clone())
            .with_folder(self.library_view.folder.clone())
            .with_scanned(self.library_view.only_scanned.then_some(true))
    }

    pub(super) fn touch_opened(&mut self, id: &str) {
        let now = crate::clock::now_rfc3339();
        {
            let Some(catalog) = self.catalog.as_ref() else {
                return;
            };
            if let Ok(Some(mut record)) = catalog.get_document(id) {
                record.last_opened_at = Some(now.clone());
                record.updated_at = now;
                let _ = catalog.upsert_document(&record);
            }
        }
        self.refresh_library();
    }

    /// Refleja en el catálogo que el documento abierto tiene `total_pages`.
    pub(super) fn note_opened(&mut self, total_pages: u32) {
        let Some(id) = self.current_document_id.clone() else {
            return;
        };
        let now = crate::clock::now_rfc3339();
        {
            let Some(catalog) = self.catalog.as_ref() else {
                return;
            };
            if let Ok(Some(mut record)) = catalog.get_document(&id) {
                record.page_count = total_pages;
                record.pages_done = total_pages;
                record.status = DocumentStatus::Ready;
                record.failure = None;
                record.last_opened_at = Some(now.clone());
                record.updated_at = now;
                let _ = catalog.upsert_document(&record);
            }
        }
        self.refresh_library();
    }

    /// Encola una sonda de metadatos por cada documento sin resolver.
    ///
    /// La sonda corre en el hilo de PDFium, así que la UI nunca toca FFI. Una
    /// ficha obsoleta vuelve a sondearse para salir de `Stale` en cuanto se lee
    /// el archivo cambiado.
    pub(super) fn probe_unresolved(&mut self) {
        if self.config.ingest.paused {
            return;
        }
        let mut pending = Vec::new();
        let mut to_extract = Vec::new();
        for record in &self.records {
            if needs_probe(record.status) {
                if !self.probing.contains(&record.id) {
                    pending.push((record.id.clone(), PathBuf::from(&record.path)));
                }
            } else if record.status == DocumentStatus::Ready
                && !self.indexed_docs.contains(&record.id)
                && !self.extracting_text.contains(&record.id)
            {
                to_extract.push((record.id.clone(), PathBuf::from(&record.path)));
            }
        }

        for (document_id, path) in pending {
            if self
                .requests
                .send(RenderRequest::Probe {
                    document_id: document_id.clone(),
                    path,
                })
                .is_ok()
            {
                self.probing.insert(document_id);
            }
        }

        for (document_id, path) in to_extract.into_iter().take(4) {
            if self
                .requests
                .send(RenderRequest::ExtractText {
                    document_id: document_id.clone(),
                    path,
                })
                .is_ok()
            {
                self.extracting_text.insert(document_id);
            }
        }
    }

    pub(super) fn apply_metadata(&self, document_id: &str, metadata: &DocumentMetadata) {
        let Some(catalog) = self.catalog.as_ref() else {
            return;
        };
        let Ok(Some(mut record)) = catalog.get_document(document_id) else {
            return;
        };

        record.page_count = metadata.page_count;
        record.pages_done = metadata.page_count;
        if !record.manual_title
            && let Some(title) = metadata.title.as_ref()
        {
            record.title.clone_from(title);
        }
        if !record.manual_author
            && let Some(author) = metadata.author.as_ref()
        {
            record.author = Some(author.clone());
        }
        record.status = DocumentStatus::Ready;
        record.failure = None;
        record.updated_at = crate::clock::now_rfc3339();
        let _ = catalog.upsert_document(&record);
    }

    pub(super) fn mark_probe_failed(&self, document_id: &str, message: &str) {
        let Some(catalog) = self.catalog.as_ref() else {
            return;
        };
        let Ok(Some(mut record)) = catalog.get_document(document_id) else {
            return;
        };

        // Una sonda que falla después de una reconciliación no debe borrar el
        // estado `Missing`: el archivo ya no está, no es un PDF ilegible.
        if record.status == DocumentStatus::Missing {
            return;
        }

        record.status = DocumentStatus::Failed;
        record.failure = Some(message.to_owned());
        record.updated_at = crate::clock::now_rfc3339();
        let _ = catalog.upsert_document(&record);
    }
}
