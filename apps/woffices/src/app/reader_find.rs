//! Búsqueda interna (`Ctrl+F`) dentro del lector, incluida ruta rápida para OCR.

use std::sync::atomic::Ordering;
use std::time::Instant;

use eframe::egui;
use woffices_pdf::RenderRequest;

use super::{FIND_DEBOUNCE, Screen, WofficesApp};

impl WofficesApp {
    /// Abre la barra de búsqueda o la cierra si ya estaba abierta.
    pub(super) fn toggle_find(&mut self) {
        if self.find.open {
            self.find.close();
        } else {
            self.find.open = true;
            self.find.focus = true;
        }
    }

    /// Pide las coincidencias cuando cambia la consulta.
    ///
    /// El worker recibe una petición por texto distinto; las respuestas de una
    /// consulta vieja se ignoran al comparar el texto.
    pub(super) fn sync_find(&mut self, ctx: &egui::Context) {
        let visible = self.find.open && self.total_pages > 0 && self.screen == Screen::Reader;
        let query = if visible {
            self.find.query.trim().to_owned()
        } else {
            String::new()
        };

        // Cerrar la barra o borrar la consulta cancela la búsqueda en curso.
        if query.is_empty() {
            self.find_due = None;
            if self.find_requested.take().is_some() {
                self.search_generation.fetch_add(1, Ordering::Relaxed);
                self.find_hits.clear();
                self.find.hits = 0;
                self.find.active = 0;
                self.find.searching = false;
            }
            return;
        }

        if self.find_requested.as_deref() == Some(query.as_str()) {
            self.find_due = None;
            return;
        }

        // Se espera a que el usuario deje de escribir: una búsqueda en un PDF
        // largo recorre cientos de hojas y taparía el render.
        match &self.find_due {
            Some((pending, since)) if pending == &query => {
                let elapsed = since.elapsed();
                if elapsed < FIND_DEBOUNCE {
                    ctx.request_repaint_after(FIND_DEBOUNCE - elapsed);
                    return;
                }
            }
            _ => {
                self.find_due = Some((query, Instant::now()));
                self.find_hits.clear();
                self.find.hits = 0;
                self.find.active = 0;
                self.find.searching = true;
                ctx.request_repaint_after(FIND_DEBOUNCE);
                return;
            }
        }

        self.find_due = None;
        self.find_requested = Some(query.clone());
        // Ruta rápida instantánea para PDFs 100 % OCR: evita escanear PDFium cuando
        // todas las páginas con contenido ya están en `ocr_words`.
        if let Some(doc_id) = self.current_document_id.as_deref()
            && self.records.iter().any(|r| {
                r.id == doc_id && r.text_source == woffices_core::TextSource::Ocr && !r.scanned
            })
            && let Some(texts) = self.texts.as_ref()
            && let Ok(ocr_pages) = texts.document_ocr_words(doc_id)
            && !ocr_pages.is_empty()
            && ocr_pages.len() >= self.total_pages
        {
            let mut hits = Vec::new();
            for (page_u32, words) in ocr_pages {
                let page = usize::try_from(page_u32).unwrap_or(usize::MAX);
                let Some(size) = self.base_page_sizes.get(page) else {
                    continue;
                };
                hits.extend(woffices_core::find_in_ocr_words(
                    page, &words, size.x, size.y, &query,
                ));
            }
            hits.sort_by(|a, b| {
                a.page
                    .cmp(&b.page)
                    .then_with(|| a.y.total_cmp(&b.y))
                    .then_with(|| a.x.total_cmp(&b.x))
            });
            self.find.searching = false;
            self.find.hits = hits.len();
            self.find.active = 0;
            let start = hits
                .iter()
                .position(|hit| hit.page >= self.current_page)
                .unwrap_or(0);
            self.find_hits = hits;
            if !self.find_hits.is_empty() {
                self.find.active = start;
                self.goto_find_hit(start);
            }
            return;
        }
        let search_id = self.search_generation.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = self.requests.send(RenderRequest::Find {
            query,
            generation: self.generation,
            search_id,
        });
    }

    /// Salta a la coincidencia anterior o siguiente, con vuelta al extremo.
    pub(super) fn step_find(&mut self, delta: isize) {
        if self.find_hits.is_empty() {
            return;
        }
        let total = self.find_hits.len() as isize;
        let next = (self.find.active as isize + delta).rem_euclid(total) as usize;
        self.find.active = next;
        self.goto_find_hit(next);
    }

    /// Lleva la vista a la coincidencia: página, desplazamiento y píldora.
    pub(super) fn goto_find_hit(&mut self, index: usize) {
        let Some(hit) = self.find_hits.get(index).copied() else {
            return;
        };
        if hit.page >= self.total_pages {
            return;
        }
        let top = self.page_top(hit.page, self.zoom);
        let whole = self.total_content_height(self.zoom);
        let max_offset = (whole - self.viewport_height).max(0.0);
        // La coincidencia queda a un tercio de la ventana, no pegada al borde.
        let target = (top + hit.y * self.zoom - self.viewport_height * 0.3).clamp(0.0, max_offset);
        if hit.page != self.current_page
            || (target - self.scroll_offset.y).abs() > self.viewport_height * 0.5
        {
            self.record_jump_origin();
        }
        self.current_page = hit.page;
        self.page_input = (hit.page + 1).to_string();
        self.desired_scroll_offset = Some(egui::vec2(self.scroll_offset.x, target));
        self.mark_interacted();
    }
}
