//! Interfaz y flujo de edición WIP del lector PDF.

mod canvas_edit;
mod dialogs;
mod guides;
mod images;
mod pickers;
mod ribbon;
pub(in crate::app) mod signatures;

use super::*;

/// Fuente TrueType extraída de un PDF y registrada en `egui` para edición en vivo.
pub(in crate::app) struct LivePdfFont {
    pub(in crate::app) family_key: String,
    pub(in crate::app) clean_name_lower: String,
    pub(in crate::app) ttf_bytes: Vec<u8>,
    pub(in crate::app) covered_chars: HashSet<char>,
    pub(in crate::app) is_subset: bool,
}

/// Resultado de la extracción de fuentes `FontFile2` fuera del hilo de UI.
pub(in crate::app) enum LiveFontEvent {
    Extracted {
        generation: u64,
        path: PathBuf,
        batch: Vec<(usize, Vec<woffices_pdf_edit::ExtractedPdfFont>)>,
    },
    Failed {
        generation: u64,
    },
}

fn hash_str_key(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

impl WofficesApp {
    pub(in crate::app) fn save_edit_copy(&mut self) {
        if self.saving_edit_copy {
            self.show_toast(woffices_ui::tr(
                "Ya hay un guardado en curso…",
                "A save is already in progress…",
            ));
            return;
        }
        if !self.edit_draft.is_dirty() {
            self.show_toast(woffices_ui::tr(
                "No hay cambios de edición para guardar.",
                "There are no edit changes to save.",
            ));
            return;
        }
        let Some(source) = self.current_path.clone() else {
            self.show_toast(woffices_ui::tr(
                "No hay documento abierto para guardar.",
                "No open document to save.",
            ));
            return;
        };
        let default_name = source
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("documento");
        let default_name = format!("{default_name} (editado).pdf");
        let Some(target) = rfd::FileDialog::new()
            .set_title("Guardar copia editada")
            .set_file_name(default_name)
            .add_filter("PDF", &["pdf"])
            .save_file()
        else {
            return;
        };

        let ops = self.edit_draft.operations().to_vec();
        match spawn_save_copy(source, target, ops, self.edit_save_sender.clone()) {
            Ok(()) => {
                self.saving_edit_copy = true;
                self.show_toast(woffices_ui::tr(
                    "Guardando copia editada…",
                    "Saving edited copy…",
                ));
            }
            Err(err) => {
                self.show_toast(if woffices_ui::is_english() {
                    format!("Could not start save: {err}")
                } else {
                    format!("No se pudo iniciar el guardado: {err}")
                });
            }
        }
    }

    pub(in crate::app) fn drain_edit_save_events(&mut self) {
        while let Ok(event) = self.edit_save_receiver.try_recv() {
            self.saving_edit_copy = false;
            match event {
                EditSaveEvent::Saved {
                    source,
                    report,
                    backup,
                    reload,
                } => {
                    let was_current = self.current_path.as_ref() == Some(&source);
                    if was_current && !reload {
                        self.edit_draft.clear();
                        self.selected_edit_id = None;
                        self.overlay_drag = None;
                        self.active_text_box = None;
                        self.edit_image_textures.clear();
                        self.reset_edit_preview_state();
                    }
                    if reload {
                        self.edit_draft.clear();
                        self.selected_edit_id = None;
                        self.overlay_drag = None;
                        self.active_text_box = None;
                        self.edit_image_textures.clear();
                        self.edit_drafts.remove(&source);
                        if was_current {
                            let restore = Some((
                                self.current_page.min(self.total_pages.saturating_sub(1)),
                                self.zoom,
                                self.scroll_offset.y,
                            ));
                            self.load_active(&source, restore);
                        }
                    } else {
                        self.edit_drafts.remove(&source);
                    }
                    let redaction_note = if report.redactions_applied > 0 {
                        if woffices_ui::is_english() {
                            format!(" ({} removal(s))", report.redactions_applied)
                        } else {
                            format!(" ({} eliminación/es)", report.redactions_applied)
                        }
                    } else {
                        String::new()
                    };
                    if let Some(bak) = backup {
                        self.show_toast(if woffices_ui::is_english() {
                            format!(
                                "Saved ({} change(s){}). Backup: {}",
                                report.operations_applied,
                                redaction_note,
                                bak.display()
                            )
                        } else {
                            format!(
                                "Original actualizado ({} cambio/s{}). Respaldo: {}",
                                report.operations_applied,
                                redaction_note,
                                bak.display()
                            )
                        });
                    } else {
                        self.show_toast(if woffices_ui::is_english() {
                            format!(
                                "Copy saved ({} change(s){}): {}",
                                report.operations_applied,
                                redaction_note,
                                report.output.display()
                            )
                        } else {
                            format!(
                                "Copia guardada ({} cambio/s{}): {}",
                                report.operations_applied,
                                redaction_note,
                                report.output.display()
                            )
                        });
                    }
                }
                EditSaveEvent::UnsupportedRedaction {
                    source,
                    target,
                    page,
                    detail,
                } => {
                    if self.current_path.as_ref() == Some(&source) {
                        self.pending_redaction_fallback = Some(RedactionFallback {
                            source,
                            target,
                            page,
                            detail,
                            is_text_edit: false,
                        });
                    } else {
                        self.show_toast(if woffices_ui::is_english() {
                            format!("Could not permanently remove (page {}): {detail}", page + 1)
                        } else {
                            format!(
                                "No se pudo eliminar definitivamente (página {}): {detail}",
                                page + 1
                            )
                        });
                    }
                }
                EditSaveEvent::UnsupportedTextEdit {
                    source,
                    target,
                    page,
                    detail,
                } => {
                    if self.current_path.as_ref() == Some(&source) {
                        self.pending_redaction_fallback = Some(RedactionFallback {
                            source,
                            target,
                            page,
                            detail,
                            is_text_edit: true,
                        });
                    } else {
                        self.show_toast(if woffices_ui::is_english() {
                            format!("Could not edit native text (page {}): {detail}", page + 1)
                        } else {
                            format!(
                                "No se pudo editar el texto nativo (página {}): {detail}",
                                page + 1
                            )
                        });
                    }
                }
                EditSaveEvent::Failed {
                    source,
                    message,
                    reopen,
                } => {
                    if reopen
                        && let Some(path) = source
                        && self.current_path.as_ref() == Some(&path)
                    {
                        let restore = Some((self.current_page, self.zoom, self.scroll_offset.y));
                        self.load_active(&path, restore);
                    }
                    self.show_toast(if woffices_ui::is_english() {
                        format!("Could not save PDF: {message}")
                    } else {
                        format!("No se pudo guardar el PDF: {message}")
                    });
                }
            }
        }
    }

    /// Limpia la textura en vivo y la caché del worker de vista previa.
    pub(in crate::app) fn reset_edit_preview_state(&mut self) {
        self.preview_revision = self.preview_revision.wrapping_add(1);
        self.preview_last_draft_rev = self.edit_draft.revision();
        self.preview_last_theme = self.page_theme;
        self.preview_last_preserve_images = self.preserve_images_for_theme(self.page_theme);
        self.preview_last_zoom = self.zoom;
        self.preview_last_ppp = self.pixels_per_point;
        self.preview_debounce_at = None;
        self.preview_page_ready.clear();
        self.preview_page_fingerprints.clear();
        self.preview_failed_pages.clear();
        self.preview_page_textures.clear();
        if let Some(path) = self.current_path.as_ref() {
            self.page_risk_cache
                .retain(|(cached_path, _), _| cached_path != path);
        }
        self.preview_status = PreviewStatus::Idle;
        if let Some(worker) = self.preview_worker.as_ref() {
            worker.clear_cache();
        }
    }

    /// Reenvía a PDFium los bytes generados por `woffices-pdf-preview` o muestra avisos.
    pub(in crate::app) fn drain_preview_events(&mut self) {
        while let Ok(event) = self.preview_receiver.try_recv() {
            match event {
                PreviewEvent::Ready {
                    generation,
                    revision,
                    page,
                    pdf_bytes,
                } => {
                    if generation != self.open_generation || revision != self.preview_revision {
                        continue;
                    }
                    // `woffices-pdf` descarta peticiones cuya generación no coincide con
                    // `current_generation` (`self.generation`), que avanza también al hacer
                    // zoom, cambiar tema o alternar dos páginas.
                    let _ = self.requests.send(RenderRequest::RenderPreviewPage {
                        pdf_bytes,
                        page,
                        zoom: self.zoom,
                        pixels_per_point: self.pixels_per_point,
                        theme: self.page_theme,
                        preserve_images: self.preserve_images_for_theme(self.page_theme),
                        quality: RenderQuality::Sharp,
                        generation: self.generation,
                        revision,
                    });
                }
                PreviewEvent::UnsupportedRedaction {
                    generation,
                    revision,
                    page,
                    detail,
                } => {
                    if generation != self.open_generation || revision != self.preview_revision {
                        continue;
                    }
                    self.preview_page_ready.remove(&page);
                    self.preview_failed_pages.insert(page);
                    self.preview_status = PreviewStatus::Warning {
                        page,
                        detail,
                        kind: PreviewIssueKind::UnsupportedRedaction,
                    };
                }
                PreviewEvent::UnsupportedTextEdit {
                    generation,
                    revision,
                    page,
                    detail,
                } => {
                    if generation != self.open_generation || revision != self.preview_revision {
                        continue;
                    }
                    self.preview_page_ready.remove(&page);
                    self.preview_failed_pages.insert(page);
                    self.preview_status = PreviewStatus::Warning {
                        page,
                        detail,
                        kind: PreviewIssueKind::UnsupportedTextEdit,
                    };
                }
                PreviewEvent::Failed {
                    generation,
                    revision,
                    page,
                    detail,
                } => {
                    if generation != self.open_generation || revision != self.preview_revision {
                        continue;
                    }
                    self.preview_page_ready.remove(&page);
                    self.preview_failed_pages.insert(page);
                    self.preview_status = PreviewStatus::Warning {
                        page,
                        detail,
                        kind: PreviewIssueKind::Failed,
                    };
                }
            }
        }
    }

    /// Programa la regeneración real con PDFium tras 180 ms sin cambios (debounce)
    /// y mantiene el repintado despierto mientras el worker responde.
    pub(in crate::app) fn pump_preview_sync(&mut self, ctx: &egui::Context) {
        const DEBOUNCE: Duration = Duration::from_millis(180);
        const POLL_INTERVAL: Duration = Duration::from_millis(50);

        let draft_rev = self.edit_draft.revision();
        let draft_changed = draft_rev != self.preview_last_draft_rev;
        let zoom_changed = (self.zoom - self.preview_last_zoom).abs() > 0.01;
        let ppp_changed = (self.pixels_per_point - self.preview_last_ppp).abs() > 0.01;
        let effective_preserve = self.preserve_images_for_theme(self.page_theme);
        let theme_changed = self.page_theme != self.preview_last_theme
            || effective_preserve != self.preview_last_preserve_images;
        let dirty_pages = if draft_changed
            || zoom_changed
            || ppp_changed
            || theme_changed
            || (self.preview_debounce_at.is_none()
                && self.edit_draft.is_dirty()
                && !matches!(self.preview_status, PreviewStatus::Updating))
        {
            Some(self.collect_dirty_preview_pages())
        } else {
            None
        };
        if draft_changed || zoom_changed || ppp_changed || theme_changed {
            self.preview_last_draft_rev = draft_rev;
            self.preview_last_zoom = self.zoom;
            self.preview_last_ppp = self.pixels_per_point;
            self.preview_last_theme = self.page_theme;
            self.preview_last_preserve_images = effective_preserve;
            if zoom_changed || ppp_changed || theme_changed {
                self.preview_page_ready.clear();
                self.preview_failed_pages.clear();
            } else if let Some(ref dirty) = dirty_pages {
                // Solo invalida las páginas cuyas operaciones cambiaron o quedaron limpias,
                // evitando dejar otras páginas editadas sin textura sincronizada.
                self.preview_page_ready.retain(|p| {
                    dirty.get(p) == self.preview_page_fingerprints.get(p) && dirty.contains_key(p)
                });
                self.preview_failed_pages.retain(|p| {
                    dirty.get(p) == self.preview_page_fingerprints.get(p) && dirty.contains_key(p)
                });
            }
            if let Some(dirty) = dirty_pages.clone() {
                self.preview_page_fingerprints = dirty;
            }
            self.preview_revision = self.preview_revision.wrapping_add(1);
            if self.edit_draft.is_dirty() {
                self.preview_debounce_at = Some(Instant::now() + DEBOUNCE);
                if self.overlay_drag.is_some() || self.active_text_box.is_some() {
                    self.preview_status = PreviewStatus::Editing;
                } else if draft_changed || !matches!(self.preview_status, PreviewStatus::Synced) {
                    self.preview_status = PreviewStatus::Updating;
                }
            } else {
                self.preview_debounce_at = None;
                self.preview_page_ready.clear();
                self.preview_page_fingerprints.clear();
                self.preview_failed_pages.clear();
                self.preview_status = PreviewStatus::Idle;
                return;
            }
        }

        if !self.edit_draft.is_dirty() {
            return;
        }
        if self.overlay_drag.is_some() || self.active_text_box.is_some() {
            self.preview_debounce_at = Some(Instant::now() + DEBOUNCE);
            if !matches!(self.preview_status, PreviewStatus::Editing) {
                self.preview_status = PreviewStatus::Editing;
            }
            return;
        }

        let Some(due) = self.preview_debounce_at else {
            // Mientras el hilo de vista previa o PDFium está procesando, pide
            // repintados breves para vaciar el canal sin esperar movimiento del ratón.
            if matches!(self.preview_status, PreviewStatus::Updating) {
                ctx.request_repaint_after(POLL_INTERVAL);
            } else if let Some(ref dirty) = dirty_pages
                && self.next_unsynced_preview_page(dirty).is_some()
            {
                self.preview_debounce_at = Some(Instant::now() + DEBOUNCE);
                self.preview_status = PreviewStatus::Updating;
                ctx.request_repaint_after(DEBOUNCE);
            }
            return;
        };
        let now = Instant::now();
        if now < due {
            ctx.request_repaint_after(due - now);
            return;
        }

        self.preview_debounce_at = None;
        let dirty = dirty_pages.unwrap_or_else(|| self.collect_dirty_preview_pages());
        let Some(page) = self.next_unsynced_preview_page(&dirty) else {
            if self.preview_failed_pages.is_empty() {
                self.preview_status = PreviewStatus::Synced;
            }
            return;
        };
        self.schedule_preview_page(ctx, page);
    }

    pub(in crate::app) fn collect_dirty_preview_pages(&self) -> BTreeMap<usize, u64> {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::Hasher;

        let mut pages: BTreeMap<usize, DefaultHasher> = BTreeMap::new();
        for op in self.edit_draft.operations() {
            let Some(page) = edit_op_page(op) else {
                continue;
            };
            let hasher = pages.entry(page).or_default();
            hash_edit_operation(op, hasher);
        }
        pages
            .into_iter()
            .map(|(page, hasher)| (page, hasher.finish()))
            .collect()
    }

    pub(in crate::app) fn next_unsynced_preview_page(
        &self,
        dirty_pages: &BTreeMap<usize, u64>,
    ) -> Option<usize> {
        let is_pending = |page: usize| {
            dirty_pages.contains_key(&page)
                && !self.preview_page_ready.contains(&page)
                && !self.preview_failed_pages.contains(&page)
        };
        if let Some(sel_page) = self
            .selected_edit_id
            .and_then(|id| self.edit_draft.find(id))
            .and_then(|(_, op)| edit_op_page(op))
            && is_pending(sel_page)
        {
            return Some(sel_page);
        }
        if is_pending(self.current_page) {
            return Some(self.current_page);
        }
        dirty_pages.keys().copied().find(|&page| is_pending(page))
    }

    pub(in crate::app) fn schedule_preview_page(&mut self, ctx: &egui::Context, page: usize) {
        const POLL_INTERVAL: Duration = Duration::from_millis(50);

        let Some(source) = self.current_path.clone() else {
            return;
        };
        let Some(worker) = self.preview_worker.as_ref() else {
            self.preview_status = PreviewStatus::Idle;
            return;
        };
        self.preview_revision = self.preview_revision.wrapping_add(1);
        self.preview_status = PreviewStatus::Updating;
        ctx.request_repaint_after(POLL_INTERVAL);
        worker.schedule(
            source,
            page,
            self.edit_draft.operations().to_vec(),
            self.open_generation,
            self.preview_revision,
        );
    }

    /// Mantiene subidas a GPU las texturas de los overlays `InsertImage` activos.
    pub(in crate::app) fn sync_edit_image_textures(&mut self, ctx: &egui::Context) {
        let active_ids: HashSet<u64> = self.edit_draft.ids().iter().copied().collect();
        self.edit_image_textures
            .retain(|id, _| active_ids.contains(id));

        for (&id, op) in self
            .edit_draft
            .ids()
            .iter()
            .zip(self.edit_draft.operations())
        {
            if self.edit_image_textures.contains_key(&id) {
                continue;
            }
            let image_data = match op {
                EditOperation::InsertImage {
                    pixels,
                    pixel_width,
                    pixel_height,
                    ..
                } => Some((pixels.as_slice(), *pixel_width, *pixel_height)),
                EditOperation::TransformImage {
                    replacement: Some(repl),
                    ..
                } => Some((repl.pixels.as_slice(), repl.pixel_width, repl.pixel_height)),
                _ => None,
            };
            if let Some((pixels, pixel_width, pixel_height)) = image_data {
                let size = [pixel_width as usize, pixel_height as usize];
                let max_tex = ctx.input(|i| i.max_texture_side).min(8192);
                let expected_len = size[0].checked_mul(size[1]).and_then(|n| n.checked_mul(4));
                if size[0] > 0
                    && size[1] > 0
                    && size[0] <= max_tex
                    && size[1] <= max_tex
                    && expected_len == Some(pixels.len())
                {
                    let img = egui::ColorImage::from_rgba_unmultiplied(size, pixels);
                    let handle = ctx.load_texture(
                        format!("edit_img_{id}"),
                        img,
                        egui::TextureOptions::LINEAR,
                    );
                    self.edit_image_textures.insert(id, handle);
                }
            }
        }
    }

    /// Drena resultados de extracción asíncrona de fuentes TrueType del PDF.
    pub(in crate::app) fn drain_live_font_events(&mut self, ctx: &egui::Context) {
        let mut changed = false;
        while let Ok(event) = self.live_font_receiver.try_recv() {
            match event {
                LiveFontEvent::Extracted {
                    generation,
                    path,
                    batch,
                } => {
                    self.live_font_in_flight = false;
                    if generation != self.open_generation
                        || self.current_path.as_ref() != Some(&path)
                    {
                        continue;
                    }
                    for (_page, extracted) in batch {
                        for font in extracted {
                            let key = font.pdf_name.to_ascii_lowercase();
                            let should_replace = self.live_pdf_fonts.get(&key).is_none_or(|prev| {
                                font.covered_chars.len() > prev.covered_chars.len()
                            });
                            if !should_replace {
                                continue;
                            }
                            let family_key = format!(
                                "pdf-live-{:x}",
                                hash_str_key(&format!("{}:{}", path.to_string_lossy(), key))
                            );
                            self.live_pdf_fonts.insert(
                                key,
                                LivePdfFont {
                                    family_key,
                                    clean_name_lower: font.clean_name.to_ascii_lowercase(),
                                    ttf_bytes: font.ttf_bytes,
                                    covered_chars: font.covered_chars,
                                    is_subset: font.is_subset,
                                },
                            );
                            changed = true;
                        }
                    }
                }
                LiveFontEvent::Failed { generation } => {
                    if generation == self.open_generation {
                        self.live_font_in_flight = false;
                    }
                }
            }
        }
        if changed {
            self.live_pdf_fonts_rev = self.live_pdf_fonts_rev.wrapping_add(1);
            self.reinstall_fonts_with_live_pdf(ctx);
        }
    }

    /// Programa en segundo plano la extracción `FontFile2` de las páginas visibles
    /// (cargando el documento `lopdf` una sola vez por lote) sin bloquear la UI.
    pub(in crate::app) fn ensure_live_pdf_fonts_for_visible_pages(&mut self, ctx: &egui::Context) {
        if !self.edit_mode || self.live_font_in_flight {
            return;
        }
        let Some(path) = self.current_path.clone() else {
            return;
        };
        let pages: Vec<usize> = self
            .edit_page_rects
            .iter()
            .map(|&(page, _)| page)
            .filter(|page| !self.live_pdf_fonts_loaded_pages.contains(page))
            .collect();
        if pages.is_empty() {
            return;
        }
        let queued_pages = pages.clone();
        let generation = self.open_generation;
        let sender = self.live_font_sender.clone();
        let repaint_ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("woffices-live-fonts".to_owned())
            .spawn(move || {
                let event = match woffices_pdf_edit::extract_pages_fonts(&path, &pages) {
                    Ok(batch) => LiveFontEvent::Extracted {
                        generation,
                        path,
                        batch,
                    },
                    Err(_) => LiveFontEvent::Failed { generation },
                };
                let _ = sender.send(event);
                repaint_ctx.request_repaint();
            });
        if spawned.is_ok() {
            self.live_pdf_fonts_loaded_pages.extend(queued_pages);
            self.live_font_in_flight = true;
        }
    }

    fn find_live_pdf_font(&self, source_name: &str) -> Option<&LivePdfFont> {
        let lower = source_name
            .trim()
            .trim_start_matches('/')
            .to_ascii_lowercase();
        if lower.is_empty() {
            return None;
        }
        if let Some(exact) = self.live_pdf_fonts.get(&lower) {
            return Some(exact);
        }
        let clean = woffices_core::clean_pdf_font_name(&lower).to_ascii_lowercase();
        self.live_pdf_fonts
            .values()
            .filter(|entry| entry.clean_name_lower == clean)
            .max_by_key(|entry| entry.covered_chars.len())
    }

    /// Devuelve la familia `egui` real extraída del PDF solo si cubre el 100 %
    /// de los caracteres visibles del cuadro (evita mezclar dos fuentes en vivo).
    ///
    /// El segundo valor explica brevemente el motivo cuando se usa aproximación.
    pub(in crate::app) fn resolve_live_pdf_font(
        &self,
        tb: &TextBoxEdit,
    ) -> (Option<&str>, Option<String>) {
        if !tb.preserve_original_font || !tb.spans.is_empty() {
            return (None, None);
        }
        let Some(src_name) = tb.source_font_name.as_deref() else {
            return (None, None);
        };
        let clean = woffices_core::clean_pdf_font_name(src_name);
        let Some(entry) = self.find_live_pdf_font(src_name) else {
            let msg = if woffices_ui::is_english() {
                format!("Approximate live font: “{clean}” is not embedded as usable TrueType.")
            } else {
                format!(
                    "Fuente aproximada en vivo: «{clean}» no está embebida como TrueType utilizable."
                )
            };
            return (None, Some(msg));
        };
        let missing = tb
            .text
            .chars()
            .find(|ch| !ch.is_whitespace() && !entry.covered_chars.contains(ch));
        if let Some(ch) = missing {
            let kind = if entry.is_subset {
                woffices_ui::tr("subconjunto", "subset")
            } else {
                woffices_ui::tr("fuente", "font")
            };
            let msg = if woffices_ui::is_english() {
                format!("Approximate live font: “{ch}” is missing from the PDF {kind} “{clean}”.")
            } else {
                format!(
                    "Fuente aproximada en vivo: «{ch}» no existe en el {kind} «{clean}» del PDF."
                )
            };
            return (None, Some(msg));
        }
        (Some(entry.family_key.as_str()), None)
    }

    /// Actualiza la caché de familias vivas por `op_id` solo si cambió el borrador
    /// o el conjunto de fuentes extraídas.
    pub(in crate::app) fn refresh_live_font_keys_cache(&mut self) {
        if !self.edit_mode || self.live_pdf_fonts.is_empty() {
            if !self.live_font_keys_cache.is_empty() {
                self.live_font_keys_cache.clear();
            }
            self.live_font_keys_cache_stamp = (u64::MAX, u64::MAX);
            return;
        }
        let stamp = (self.edit_draft.revision(), self.live_pdf_fonts_rev);
        if self.live_font_keys_cache_stamp == stamp {
            return;
        }
        self.live_font_keys_cache.clear();
        for (&id, op) in self
            .edit_draft
            .ids()
            .iter()
            .zip(self.edit_draft.operations())
        {
            if let EditOperation::TextBox(tb) = op
                && let (Some(key), _) = self.resolve_live_pdf_font(tb)
            {
                self.live_font_keys_cache.insert(id, key.to_owned());
            }
        }
        self.live_font_keys_cache_stamp = stamp;
    }

    /// Actualiza la caché de `TextureId` por `op_id` solo si cambiaron las texturas.
    pub(in crate::app) fn refresh_edit_img_ids_cache(&mut self) {
        let up_to_date = self.edit_img_ids_cache.len() == self.edit_image_textures.len()
            && self.edit_img_ids_cache.iter().all(|(id, tex)| {
                self.edit_image_textures
                    .get(id)
                    .is_some_and(|handle| handle.id() == *tex)
            });
        if up_to_date {
            return;
        }
        self.edit_img_ids_cache.clear();
        for (&id, handle) in &self.edit_image_textures {
            self.edit_img_ids_cache.insert(id, handle.id());
        }
    }

    /// Agrupa y cachea los bloques de párrafo editables de cada hoja cargada.
    pub(in crate::app) fn sync_detected_text_blocks(&mut self) {
        if !self.edit_mode {
            return;
        }
        for &(page, _) in &self.edit_page_rects {
            if self.cached_text_blocks.contains_key(&page) {
                continue;
            }
            if let Some(page_text) = self.page_texts.get(&page) {
                let blocks = group_page_text_blocks(page, page_text);
                self.cached_text_blocks.insert(page, blocks);
            }
        }
    }

    pub(in crate::app) fn hit_test_detected_block(
        &self,
        screen: egui::Pos2,
    ) -> Option<EditableTextBlock> {
        for &(page, page_rect) in &self.edit_page_rects {
            if !page_rect.contains(screen) {
                continue;
            }
            let Some(blocks) = self.cached_text_blocks.get(&page) else {
                continue;
            };
            for block in blocks {
                let already_replaced = self.edit_draft.operations().iter().any(|op| {
                    matches!(
                        op,
                        EditOperation::TextBox(tb)
                            if tb.page == page
                                && tb.original_rect.is_some_and(|orig| {
                                    (orig.x - block.rect.x).abs() < 1.5
                                        && (orig.y - block.rect.y).abs() < 1.5
                                        && (orig.width - block.rect.width).abs() < 1.5
                                })
                    )
                });
                if already_replaced {
                    continue;
                }
                let r = egui::Rect::from_min_size(
                    page_rect.min + egui::vec2(block.rect.x * self.zoom, block.rect.y * self.zoom),
                    egui::vec2(block.rect.width * self.zoom, block.rect.height * self.zoom),
                )
                .expand(3.0);
                if r.contains(screen) {
                    return Some(block.clone());
                }
            }
        }
        None
    }

    pub(in crate::app) fn apply_inline_or_block_style(
        &mut self,
        mutate: impl FnMut(&mut woffices_core::TextSpanStyle),
    ) {
        let Some((active_id, Some((start, end)))) = self
            .active_text_box
            .as_ref()
            .map(|a| (a.id, a.selected_chars))
        else {
            return;
        };
        if start >= end {
            return;
        }
        self.apply_style_to_active_textbox(|tb| {
            let def = woffices_core::TextSpanStyle::new(tb.family, tb.bold, tb.italic, tb.color)
                .with_decoration(tb.underline, tb.strikethrough)
                .with_script(tb.script);
            let collapsed = woffices_core::apply_style_to_char_range(
                &mut tb.spans,
                &tb.text,
                def,
                start,
                end,
                mutate,
            );
            if let Some(uniform) = collapsed {
                tb.family = uniform.family;
                tb.bold = uniform.bold;
                tb.italic = uniform.italic;
                tb.underline = uniform.underline;
                tb.strikethrough = uniform.strikethrough;
                tb.script = uniform.script;
                tb.color = uniform.color;
                tb.font_hint = None;
                tb.preserve_original_font = false;
            }
        });
        let _ = active_id;
    }

    pub(in crate::app) fn apply_list_prefix_to_active_textbox(
        &mut self,
        kind: woffices_core::PdfListKind,
    ) {
        self.apply_style_to_active_textbox(|tb| {
            let updated = woffices_core::toggle_list_prefix(&tb.text, kind);
            if updated == tb.text {
                return;
            }
            if !tb.spans.is_empty() {
                let def =
                    woffices_core::TextSpanStyle::new(tb.family, tb.bold, tb.italic, tb.color)
                        .with_decoration(tb.underline, tb.strikethrough)
                        .with_script(tb.script);
                woffices_core::sync_text_spans(&mut tb.spans, &tb.text, &updated, def);
            }
            tb.text = updated;
        });
        if let Some(active) = &mut self.active_text_box {
            active.pending_height_sync = true;
            active.focus_requested = true;
        }
    }

    pub(super) fn clear_active_textbox_format(&mut self) {
        let base = woffices_core::TextSpanStyle::new(
            PdfFontFamily::Helvetica,
            false,
            false,
            PdfColor::black(),
        );
        let has_inline_sel = self
            .active_text_box
            .as_ref()
            .filter(|a| Some(a.id) == self.selected_edit_id)
            .and_then(|a| a.selected_chars)
            .is_some_and(|(s, e)| s < e);
        if has_inline_sel {
            self.apply_inline_or_block_style(|st| *st = base);
        } else {
            self.apply_style_to_active_textbox(|tb| {
                tb.family = base.family;
                tb.bold = false;
                tb.italic = false;
                tb.underline = false;
                tb.strikethrough = false;
                tb.script = woffices_core::PdfTextScript::Normal;
                tb.letter_spacing = 0.0;
                tb.color = base.color;
                tb.spans.clear();
                tb.font_hint = None;
                tb.preserve_original_font = false;
            });
            if let Some(active) = &mut self.active_text_box {
                active.pending_height_sync = true;
                active.focus_requested = true;
            }
        }
        self.show_toast(woffices_ui::tr("Formato restablecido.", "Format cleared."));
    }

    pub(super) fn trigger_format_painter(&mut self, active_style: ActiveTextStyle) {
        if let Some(copied) = self.format_painter_style.take() {
            let has_inline_sel = self
                .active_text_box
                .as_ref()
                .filter(|a| Some(a.id) == self.selected_edit_id)
                .and_then(|a| a.selected_chars)
                .is_some_and(|(s, e)| s < e);
            if has_inline_sel {
                self.apply_inline_or_block_style(|st| *st = copied);
            } else {
                self.apply_style_to_active_textbox(|tb| {
                    tb.family = copied.family;
                    tb.bold = copied.bold;
                    tb.italic = copied.italic;
                    tb.underline = copied.underline;
                    tb.strikethrough = copied.strikethrough;
                    tb.script = copied.script;
                    tb.color = copied.color;
                    tb.spans.clear();
                    tb.font_hint = None;
                    tb.preserve_original_font = false;
                });
                if let Some(active) = &mut self.active_text_box {
                    active.focus_requested = true;
                }
            }
            self.show_toast(woffices_ui::tr("Formato aplicado.", "Format applied."));
        } else {
            self.format_painter_style = Some(
                woffices_core::TextSpanStyle::new(
                    active_style.family,
                    active_style.bold,
                    active_style.italic,
                    active_style.color,
                )
                .with_decoration(active_style.underline, active_style.strikethrough)
                .with_script(active_style.script),
            );
            self.show_toast(woffices_ui::tr(
                "Formato copiado. Vuelve a pulsar la brocha para aplicarlo.",
                "Format copied. Click the broom again to apply it.",
            ));
        }
    }

    pub(in crate::app) fn apply_style_to_active_textbox(
        &mut self,
        mutate: impl FnOnce(&mut TextBoxEdit),
    ) {
        let Some(sel_id) = self.selected_edit_id else {
            return;
        };
        let Some((_, EditOperation::TextBox(mut tb))) =
            self.edit_draft.find(sel_id).map(|(i, o)| (i, o.clone()))
        else {
            return;
        };
        let before = EditOperation::TextBox(tb.clone());
        mutate(&mut tb);
        let after = EditOperation::TextBox(tb);
        if self
            .active_text_box
            .as_ref()
            .is_some_and(|a| a.id == sel_id)
        {
            self.edit_draft.update_in_place(sel_id, after);
        } else {
            self.edit_draft.commit_replace(sel_id, before, after);
        }
    }

    pub(in crate::app) fn commit_active_text_box(&mut self) {
        let Some(active) = self.active_text_box.take() else {
            return;
        };
        let Some((_, current)) = self.edit_draft.find(active.id).map(|(i, o)| (i, o.clone()))
        else {
            return;
        };
        let is_empty_new = matches!(
            &current,
            EditOperation::TextBox(tb) if tb.original_rect.is_none() && tb.text.trim().is_empty()
        );
        let untouched_new = active.created_on_open
            && (current == active.initial
                || textbox_only_height_changed(&active.initial, &current));
        if is_empty_new || untouched_new {
            self.edit_draft.remove(active.id);
            if self.selected_edit_id == Some(active.id) {
                self.selected_edit_id = None;
            }
            return;
        }
        if !active.created_on_open
            && current != active.initial
            && !textbox_only_height_changed(&active.initial, &current)
        {
            self.edit_draft
                .commit_replace(active.id, active.initial, current);
        }
    }

    pub(in crate::app) fn cancel_active_text_box(&mut self) {
        let Some(active) = self.active_text_box.take() else {
            return;
        };
        if active.created_on_open {
            self.edit_draft.remove(active.id);
            if self.selected_edit_id == Some(active.id) {
                self.selected_edit_id = None;
            }
        } else {
            self.edit_draft.update_in_place(active.id, active.initial);
        }
    }

    pub(super) fn apply_text_style_actions(
        &mut self,
        active_style: ActiveTextStyle,
        actions: PendingTextStyleActions,
        update_defaults: bool,
        request_focus: bool,
    ) {
        let has_inline_sel = self
            .active_text_box
            .as_ref()
            .filter(|a| Some(a.id) == self.selected_edit_id)
            .and_then(|a| a.selected_chars)
            .is_some_and(|(s, e)| s < e);
        if let Some(fam) = actions.next_family {
            if update_defaults && !has_inline_sel {
                self.text_box_defaults.family = fam;
            }
            if has_inline_sel {
                self.apply_inline_or_block_style(|st| st.family = fam);
            } else {
                self.apply_style_to_active_textbox(|tb| {
                    tb.family = fam;
                    tb.spans.clear();
                    tb.font_hint = None;
                    tb.preserve_original_font = false;
                });
                if request_focus && let Some(active) = &mut self.active_text_box {
                    active.focus_requested = true;
                }
            }
        }
        if let Some(sz) = actions.next_size {
            if update_defaults {
                self.text_box_defaults.font_size = sz;
            }
            self.apply_style_to_active_textbox(|tb| tb.font_size = sz);
        }
        if actions.toggle_bold {
            let v = !active_style.bold;
            if update_defaults && !has_inline_sel {
                self.text_box_defaults.bold = v;
            }
            if has_inline_sel {
                self.apply_inline_or_block_style(|st| st.bold = v);
            } else {
                self.apply_style_to_active_textbox(|tb| {
                    tb.bold = v;
                    tb.spans.clear();
                    tb.font_hint = None;
                    tb.preserve_original_font = false;
                });
                if request_focus && let Some(active) = &mut self.active_text_box {
                    active.focus_requested = true;
                }
            }
        }
        if actions.toggle_italic {
            let v = !active_style.italic;
            if update_defaults && !has_inline_sel {
                self.text_box_defaults.italic = v;
            }
            if has_inline_sel {
                self.apply_inline_or_block_style(|st| st.italic = v);
            } else {
                self.apply_style_to_active_textbox(|tb| {
                    tb.italic = v;
                    tb.spans.clear();
                    tb.font_hint = None;
                    tb.preserve_original_font = false;
                });
                if request_focus && let Some(active) = &mut self.active_text_box {
                    active.focus_requested = true;
                }
            }
        }
        if actions.toggle_underline {
            let v = !active_style.underline;
            if update_defaults && !has_inline_sel {
                self.text_box_defaults.underline = v;
            }
            if has_inline_sel {
                self.apply_inline_or_block_style(|st| st.underline = v);
            } else {
                self.apply_style_to_active_textbox(|tb| {
                    tb.underline = v;
                    tb.spans.clear();
                });
                if request_focus && let Some(active) = &mut self.active_text_box {
                    active.focus_requested = true;
                }
            }
        }
        if actions.toggle_strikethrough {
            let v = !active_style.strikethrough;
            if update_defaults && !has_inline_sel {
                self.text_box_defaults.strikethrough = v;
            }
            if has_inline_sel {
                self.apply_inline_or_block_style(|st| st.strikethrough = v);
            } else {
                self.apply_style_to_active_textbox(|tb| {
                    tb.strikethrough = v;
                    tb.spans.clear();
                });
                if request_focus && let Some(active) = &mut self.active_text_box {
                    active.focus_requested = true;
                }
            }
        }
        if let Some(script) = actions.next_script {
            if has_inline_sel {
                self.apply_inline_or_block_style(|st| st.script = script);
            } else {
                self.apply_style_to_active_textbox(|tb| {
                    tb.script = script;
                    tb.spans.clear();
                });
                if request_focus && let Some(active) = &mut self.active_text_box {
                    active.pending_height_sync = true;
                    active.focus_requested = true;
                }
            }
        }
        if let Some(ls) = actions.next_letter_spacing {
            if update_defaults {
                self.text_box_defaults.letter_spacing = ls;
            }
            self.apply_style_to_active_textbox(|tb| tb.letter_spacing = ls);
            if request_focus && let Some(active) = &mut self.active_text_box {
                active.pending_height_sync = true;
                active.focus_requested = true;
            }
        }
        if let Some(kind) = actions.toggle_list {
            self.apply_list_prefix_to_active_textbox(kind);
        }
        if actions.do_format_painter {
            self.trigger_format_painter(active_style);
        }
        if actions.do_clear_format {
            self.clear_active_textbox_format();
        }
        if let Some(c) = actions.next_color {
            if update_defaults && !has_inline_sel {
                self.text_box_defaults.color = c;
            }
            if has_inline_sel {
                self.apply_inline_or_block_style(|st| st.color = c);
            } else {
                self.apply_style_to_active_textbox(|tb| {
                    tb.color = c;
                    tb.spans.clear();
                });
                if request_focus && let Some(active) = &mut self.active_text_box {
                    active.focus_requested = true;
                }
            }
        }
        if let Some(a) = actions.next_align {
            if update_defaults {
                self.text_box_defaults.align = a;
            }
            self.apply_style_to_active_textbox(|tb| tb.align = a);
        }
        if let Some(lh) = actions.next_line_height {
            if update_defaults {
                self.text_box_defaults.line_height = lh;
            }
            self.apply_style_to_active_textbox(|tb| tb.line_height = lh);
        }
        if let Some(ind) = actions.next_indent {
            if update_defaults {
                self.text_box_defaults.first_line_indent = ind;
            }
            self.apply_style_to_active_textbox(|tb| tb.first_line_indent = ind);
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct ActiveTextStyle {
    pub(super) family: PdfFontFamily,
    pub(super) font_size: f32,
    pub(super) bold: bool,
    pub(super) italic: bool,
    pub(super) underline: bool,
    pub(super) strikethrough: bool,
    pub(super) script: woffices_core::PdfTextScript,
    pub(super) letter_spacing: f32,
    pub(super) color: PdfColor,
    pub(super) align: PdfTextAlign,
    pub(super) line_height: f32,
    pub(super) first_line_indent: f32,
}

#[derive(Default)]
pub(super) struct PendingTextStyleActions {
    pub(super) next_family: Option<PdfFontFamily>,
    pub(super) next_size: Option<f32>,
    pub(super) toggle_bold: bool,
    pub(super) toggle_italic: bool,
    pub(super) toggle_underline: bool,
    pub(super) toggle_strikethrough: bool,
    pub(super) next_script: Option<woffices_core::PdfTextScript>,
    pub(super) next_letter_spacing: Option<f32>,
    pub(super) next_color: Option<PdfColor>,
    pub(super) next_align: Option<PdfTextAlign>,
    pub(super) next_line_height: Option<f32>,
    pub(super) next_indent: Option<f32>,
    pub(super) toggle_list: Option<woffices_core::PdfListKind>,
    pub(super) do_format_painter: bool,
    pub(super) do_clear_format: bool,
}

pub(super) fn active_text_style_for(
    tb: &TextBoxEdit,
    inline_range: Option<(usize, usize)>,
) -> ActiveTextStyle {
    let def = woffices_core::TextSpanStyle::new(tb.family, tb.bold, tb.italic, tb.color)
        .with_decoration(tb.underline, tb.strikethrough)
        .with_script(tb.script);
    let cur = if let Some((s, e)) = inline_range.filter(|(s, e)| s < e) {
        woffices_core::style_at_char_range(&tb.spans, &tb.text, def, s, e)
    } else {
        def
    };
    ActiveTextStyle {
        family: cur.family,
        font_size: tb.font_size,
        bold: cur.bold,
        italic: cur.italic,
        underline: cur.underline,
        strikethrough: cur.strikethrough,
        script: cur.script,
        letter_spacing: tb.letter_spacing,
        color: cur.color,
        align: tb.align,
        line_height: tb.line_height,
        first_line_indent: tb.first_line_indent,
    }
}

pub(super) fn render_inline_style_buttons(
    ui: &mut egui::Ui,
    active_style: ActiveTextStyle,
    actions: &mut PendingTextStyleActions,
) {
    if woffices_ui::ghost_button(ui, woffices_ui::icons::TEXT_B, active_style.bold)
        .on_hover_text(woffices_ui::tr("Negrita", "Bold"))
        .clicked()
    {
        actions.toggle_bold = true;
    }
    if woffices_ui::ghost_button(ui, woffices_ui::icons::TEXT_ITALIC, active_style.italic)
        .on_hover_text(woffices_ui::tr("Cursiva", "Italic"))
        .clicked()
    {
        actions.toggle_italic = true;
    }
    if woffices_ui::ghost_button(
        ui,
        woffices_ui::icons::TEXT_UNDERLINE,
        active_style.underline,
    )
    .on_hover_text(woffices_ui::tr("Subrayado", "Underline"))
    .clicked()
    {
        actions.toggle_underline = true;
    }
    if woffices_ui::ghost_button(
        ui,
        woffices_ui::icons::TEXT_STRIKETHROUGH,
        active_style.strikethrough,
    )
    .on_hover_text(woffices_ui::tr("Tachado", "Strikethrough"))
    .clicked()
    {
        actions.toggle_strikethrough = true;
    }
    if woffices_ui::ghost_button(
        ui,
        woffices_ui::icons::TEXT_SUPERSCRIPT,
        active_style.script == woffices_core::PdfTextScript::Superscript,
    )
    .on_hover_text(woffices_ui::tr("Superíndice", "Superscript"))
    .clicked()
    {
        actions.next_script = Some(
            if active_style.script == woffices_core::PdfTextScript::Superscript {
                woffices_core::PdfTextScript::Normal
            } else {
                woffices_core::PdfTextScript::Superscript
            },
        );
    }
    if woffices_ui::ghost_button(
        ui,
        woffices_ui::icons::TEXT_SUBSCRIPT,
        active_style.script == woffices_core::PdfTextScript::Subscript,
    )
    .on_hover_text(woffices_ui::tr("Subíndice", "Subscript"))
    .clicked()
    {
        actions.next_script = Some(
            if active_style.script == woffices_core::PdfTextScript::Subscript {
                woffices_core::PdfTextScript::Normal
            } else {
                woffices_core::PdfTextScript::Subscript
            },
        );
    }
}

const TEXT_COLOR_PRESETS: [(PdfColor, &str, &str); 8] = [
    (PdfColor::rgba(0.0, 0.0, 0.0, 1.0), "Negro", "Black"),
    (PdfColor::rgba(0.28, 0.33, 0.41, 1.0), "Pizarra", "Slate"),
    (PdfColor::rgba(0.75, 0.16, 0.16, 1.0), "Rojo", "Red"),
    (PdfColor::rgba(0.82, 0.39, 0.06, 1.0), "Naranja", "Orange"),
    (PdfColor::rgba(0.09, 0.48, 0.25, 1.0), "Verde", "Green"),
    (PdfColor::rgba(0.15, 0.39, 0.92, 1.0), "Azul", "Blue"),
    (PdfColor::rgba(0.39, 0.23, 0.72, 1.0), "Índigo", "Indigo"),
    (PdfColor::rgba(1.0, 1.0, 1.0, 1.0), "Blanco", "White"),
];

pub(super) fn render_text_color_picker(
    ui: &mut egui::Ui,
    color: PdfColor,
    popup_salt: &str,
    next_color: &mut Option<PdfColor>,
) {
    let popup_id = ui.make_persistent_id(popup_salt);
    let is_open = ui.memory(|m| m.is_popup_open(popup_id));
    let (rect, response) = ui.allocate_exact_size(egui::vec2(30.0, 22.0), egui::Sense::click());
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(woffices_ui::tr("Color del texto", "Text color"));
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if is_open || response.hovered() {
            p.rect_filled(
                rect,
                egui::Rounding::same(woffices_ui::theme::RADIUS_CONTROL),
                Theme::bg_hover(),
            );
        }
        if response.has_focus() {
            woffices_ui::theme::paint_focus_ring(
                p,
                rect,
                egui::Rounding::same(woffices_ui::theme::RADIUS_CONTROL),
            );
        }
        let cur = pdf_color_to_color32(color);
        p.text(
            egui::pos2(rect.left() + 10.5, rect.center().y - 1.5),
            egui::Align2::CENTER_CENTER,
            "A",
            egui::FontId::proportional(12.0),
            Theme::text_primary(),
        );
        let bar = egui::Rect::from_min_max(
            egui::pos2(rect.left() + 4.5, rect.bottom() - 5.0),
            egui::pos2(rect.left() + 16.5, rect.bottom() - 2.2),
        );
        p.rect_filled(bar, egui::Rounding::same(1.0), cur);
        p.rect_stroke(
            bar,
            egui::Rounding::same(1.0),
            egui::Stroke::new(0.75_f32, Theme::border_subtle()),
        );
        p.text(
            egui::pos2(rect.right() - 6.5, rect.center().y),
            egui::Align2::CENTER_CENTER,
            woffices_ui::icons::CARET_DOWN,
            egui::FontId::proportional(9.0),
            Theme::text_muted(),
        );
    }
    if response.clicked() {
        ui.memory_mut(|m| m.toggle_popup(popup_id));
    }

    let custom_open_id = popup_id.with("custom_open");
    if !is_open {
        ui.data_mut(|d| d.remove::<bool>(custom_open_id));
    }

    woffices_ui::styled_popup_below_widget(
        ui,
        popup_id,
        &response,
        egui::PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
            const PICKER_W: f32 = 196.0;
            const SWATCH_GAP: f32 = 6.0;
            const SWATCH_W: f32 = (PICKER_W - SWATCH_GAP * 3.0) / 4.0;
            let mut custom_open = ui
                .data(|d| d.get_temp::<bool>(custom_open_id))
                .unwrap_or(false);
            ui.set_min_width(PICKER_W);
            ui.set_max_width(PICKER_W);
            ui.spacing_mut().item_spacing = egui::vec2(SWATCH_GAP, 6.0);
            ui.label(
                Theme::semibold(woffices_ui::tr("COLOR DE TEXTO", "TEXT COLOR"), 9.5)
                    .color(Theme::text_muted()),
            );
            for row in TEXT_COLOR_PRESETS.chunks(4) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = SWATCH_GAP;
                    for &(preset, es_name, en_name) in row {
                        let active = (color.r - preset.r).abs() < 0.02
                            && (color.g - preset.g).abs() < 0.02
                            && (color.b - preset.b).abs() < 0.02;
                        let (sw_rect, sw_resp) = ui
                            .allocate_exact_size(egui::vec2(SWATCH_W, 22.0), egui::Sense::click());
                        let sw_resp = sw_resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(woffices_ui::tr(es_name, en_name));
                        if ui.is_rect_visible(sw_rect) {
                            let p = ui.painter();
                            let rounding = egui::Rounding::same(woffices_ui::theme::RADIUS_SM);
                            p.rect_filled(sw_rect, rounding, pdf_color_to_color32(preset));
                            let stroke = if active {
                                egui::Stroke::new(1.5_f32, Theme::accent())
                            } else if sw_resp.hovered() {
                                egui::Stroke::new(1.0_f32, Theme::text_secondary())
                            } else {
                                egui::Stroke::new(1.0_f32, egui::Color32::from_white_alpha(20))
                            };
                            p.rect_stroke(sw_rect, rounding, stroke);
                        }
                        if sw_resp.clicked() {
                            *next_color = Some(preset);
                            ui.memory_mut(|m| m.close_popup());
                        }
                    }
                });
            }
            woffices_ui::hairline_divider_spaced(ui, 2.0);
            let mut cur_c32 = pdf_color_to_color32(color);
            let (toggle_rect, toggle_resp) =
                ui.allocate_exact_size(egui::vec2(PICKER_W, 26.0), egui::Sense::click());
            let toggle_resp = toggle_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            if ui.is_rect_visible(toggle_rect) {
                let p = ui.painter();
                let rounding = egui::Rounding::same(woffices_ui::theme::RADIUS_SM);
                if custom_open || toggle_resp.hovered() {
                    p.rect_filled(
                        toggle_rect,
                        rounding,
                        if custom_open {
                            Theme::bg_hover()
                        } else {
                            Theme::bg_subtle()
                        },
                    );
                }
                p.text(
                    egui::pos2(toggle_rect.left() + 8.0, toggle_rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    woffices_ui::tr("Otro", "Custom"),
                    egui::FontId::proportional(11.5),
                    if custom_open {
                        Theme::text_primary()
                    } else {
                        Theme::text_secondary()
                    },
                );
                let caret = if custom_open {
                    woffices_ui::icons::CARET_UP
                } else {
                    woffices_ui::icons::CARET_DOWN
                };
                p.text(
                    egui::pos2(toggle_rect.right() - 8.0, toggle_rect.center().y),
                    egui::Align2::RIGHT_CENTER,
                    caret,
                    egui::FontId::proportional(10.0),
                    Theme::text_muted(),
                );
                let sw_rect = egui::Rect::from_center_size(
                    egui::pos2(toggle_rect.right() - 32.0, toggle_rect.center().y),
                    egui::vec2(22.0, 14.0),
                );
                p.rect_filled(sw_rect, egui::Rounding::same(4.0), cur_c32);
                p.rect_stroke(
                    sw_rect,
                    egui::Rounding::same(4.0),
                    egui::Stroke::new(1.0_f32, egui::Color32::from_white_alpha(28)),
                );
                let hex = format!("#{:02X}{:02X}{:02X}", cur_c32.r(), cur_c32.g(), cur_c32.b());
                p.text(
                    egui::pos2(sw_rect.left() - 8.0, toggle_rect.center().y),
                    egui::Align2::RIGHT_CENTER,
                    hex,
                    egui::FontId::monospace(10.0),
                    Theme::text_muted(),
                );
            }
            if toggle_resp.clicked() {
                custom_open = !custom_open;
                ui.data_mut(|d| d.insert_temp(custom_open_id, custom_open));
            }
            if custom_open {
                // Selector inline moderno: `color_edit_button_rgb` abre un segundo
                // `egui::popup` que cierra inmediatamente este panel en egui 0.29.
                if render_modern_inline_color_picker(ui, popup_id, PICKER_W, &mut cur_c32) {
                    *next_color = Some(PdfColor::rgba(
                        cur_c32.r() as f32 / 255.0,
                        cur_c32.g() as f32 / 255.0,
                        cur_c32.b() as f32 / 255.0,
                        1.0,
                    ));
                }
            }
        },
    );
}

/// Selector HSV compacto y moderno (cuadro SV + barra de tono + campo `#RRGGBB`)
/// que vive completamente dentro del popover padre sin abrir popups anidados.
fn render_modern_inline_color_picker(
    ui: &mut egui::Ui,
    popup_id: egui::Id,
    width: f32,
    color: &mut egui::Color32,
) -> bool {
    let mut changed = false;
    let hsv_id = popup_id.with("custom_hsv");
    let hex_id = popup_id.with("custom_hex");
    let derived = egui::ecolor::Hsva::from(*color);
    let mut hsv = ui
        .data(|d| d.get_temp::<[f32; 3]>(hsv_id))
        .unwrap_or([derived.h, derived.s, derived.v]);
    // Sincroniza si el color cambió externamente (p. ej. al pulsar otro párrafo).
    let roundtrip = egui::Color32::from(egui::ecolor::Hsva::new(hsv[0], hsv[1], hsv[2], 1.0));
    if roundtrip != *color {
        if derived.s > 0.001 && derived.v > 0.001 {
            hsv[0] = derived.h;
        }
        hsv[1] = derived.s;
        hsv[2] = derived.v;
    }

    ui.add_space(2.0);
    // 1. Lienzo de saturación/valor (196 × 118 px) con vértices bilineales exactos.
    let sv_h = 118.0_f32;
    let (sv_rect, sv_resp) =
        ui.allocate_exact_size(egui::vec2(width, sv_h), egui::Sense::click_and_drag());
    let sv_resp = sv_resp.on_hover_cursor(egui::CursorIcon::Crosshair);
    if (sv_resp.clicked() || sv_resp.dragged())
        && let Some(pos) = sv_resp.interact_pointer_pos()
    {
        hsv[1] = ((pos.x - sv_rect.left()) / sv_rect.width()).clamp(0.0, 1.0);
        hsv[2] = (1.0 - (pos.y - sv_rect.top()) / sv_rect.height()).clamp(0.0, 1.0);
        *color = egui::Color32::from(egui::ecolor::Hsva::new(hsv[0], hsv[1], hsv[2], 1.0));
        changed = true;
    }
    if ui.is_rect_visible(sv_rect) {
        let hue_pure = egui::Color32::from(egui::ecolor::Hsva::new(hsv[0], 1.0, 1.0, 1.0));
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(sv_rect.left_top(), egui::Color32::WHITE);
        mesh.colored_vertex(sv_rect.right_top(), hue_pure);
        mesh.colored_vertex(sv_rect.left_bottom(), egui::Color32::BLACK);
        mesh.colored_vertex(sv_rect.right_bottom(), egui::Color32::BLACK);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 3, 2);
        let p = ui.painter();
        p.add(egui::Shape::mesh(mesh));
        p.rect_stroke(
            sv_rect,
            egui::Rounding::same(2.0),
            egui::Stroke::new(1.0_f32, egui::Color32::from_white_alpha(24)),
        );
        let knob = egui::pos2(
            sv_rect.left() + hsv[1] * sv_rect.width(),
            sv_rect.top() + (1.0 - hsv[2]) * sv_rect.height(),
        );
        p.circle_filled(knob, 6.5, egui::Color32::from_black_alpha(120));
        p.circle_filled(knob, 5.5, *color);
        p.circle_stroke(knob, 5.5, egui::Stroke::new(1.5_f32, egui::Color32::WHITE));
    }

    ui.add_space(4.0);
    // 2. Barra de tono (Hue) limpia de ancho completo (196 × 10 px).
    let (hue_rect, hue_resp) =
        ui.allocate_exact_size(egui::vec2(width, 10.0), egui::Sense::click_and_drag());
    let hue_resp = hue_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if (hue_resp.clicked() || hue_resp.dragged())
        && let Some(pos) = hue_resp.interact_pointer_pos()
    {
        hsv[0] = ((pos.x - hue_rect.left()) / hue_rect.width()).clamp(0.0, 1.0);
        *color = egui::Color32::from(egui::ecolor::Hsva::new(hsv[0], hsv[1], hsv[2], 1.0));
        changed = true;
    }
    if ui.is_rect_visible(hue_rect) {
        let mut mesh = egui::Mesh::default();
        const STOPS: usize = 6;
        for i in 0..=STOPS {
            let t = i as f32 / STOPS as f32;
            let x = hue_rect.left() + t * hue_rect.width();
            let stop_color = egui::Color32::from(egui::ecolor::Hsva::new(t, 1.0, 1.0, 1.0));
            mesh.colored_vertex(egui::pos2(x, hue_rect.top()), stop_color);
            mesh.colored_vertex(egui::pos2(x, hue_rect.bottom()), stop_color);
            if i < STOPS {
                let b = (i * 2) as u32;
                mesh.add_triangle(b, b + 1, b + 2);
                mesh.add_triangle(b + 1, b + 3, b + 2);
            }
        }
        let p = ui.painter();
        p.add(egui::Shape::mesh(mesh));
        p.rect_stroke(
            hue_rect,
            egui::Rounding::same(2.0),
            egui::Stroke::new(1.0_f32, egui::Color32::from_white_alpha(20)),
        );
        let knob_x = hue_rect.left() + hsv[0] * hue_rect.width();
        let knob = egui::pos2(knob_x, hue_rect.center().y);
        let hue_col = egui::Color32::from(egui::ecolor::Hsva::new(hsv[0], 1.0, 1.0, 1.0));
        p.circle_filled(knob, 7.0, egui::Color32::from_black_alpha(120));
        p.circle_filled(knob, 6.0, hue_col);
        p.circle_stroke(knob, 6.0, egui::Stroke::new(1.5_f32, egui::Color32::WHITE));
    }

    ui.add_space(4.0);
    // 3. Entrada hexadecimal limpia con lectura RGB discreta a la derecha.
    let expected_hex = format!("#{:02X}{:02X}{:02X}", color.r(), color.g(), color.b());
    let mut hex_buf = ui
        .data(|d| d.get_temp::<String>(hex_id))
        .unwrap_or_else(|| expected_hex.clone());
    let hex_widget_id = popup_id.with("hex_input");
    let hex_focused = ui.memory(|m| m.has_focus(hex_widget_id));
    if !hex_focused || changed {
        hex_buf.clone_from(&expected_hex);
    }

    egui::Frame::none()
        .fill(Theme::bg_subtle())
        .stroke(egui::Stroke::new(
            1.0_f32,
            if hex_focused {
                Theme::accent()
            } else {
                Theme::border_subtle()
            },
        ))
        .rounding(egui::Rounding::same(woffices_ui::theme::RADIUS_SM))
        .inner_margin(egui::Margin::symmetric(8.0, 4.0))
        .show(ui, |ui| {
            ui.set_min_width(width - 16.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let edit = egui::TextEdit::singleline(&mut hex_buf)
                    .id(hex_widget_id)
                    .frame(false)
                    .desired_width(74.0)
                    .font(egui::FontId::monospace(11.0))
                    .text_color(Theme::text_primary());
                let resp = ui.add(edit);
                if resp.changed()
                    && let Some(parsed) = parse_hex_color(&hex_buf)
                {
                    *color = parsed;
                    let next = egui::ecolor::Hsva::from(parsed);
                    if next.s > 0.001 && next.v > 0.001 {
                        hsv[0] = next.h;
                    }
                    hsv[1] = next.s;
                    hsv[2] = next.v;
                    changed = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(format!("{},{},{}", color.r(), color.g(), color.b()))
                            .size(9.5)
                            .monospace()
                            .color(Theme::text_muted()),
                    );
                });
            });
        });

    ui.data_mut(|d| {
        d.insert_temp(hsv_id, hsv);
        d.insert_temp(hex_id, hex_buf);
    });
    changed
}

fn parse_hex_color(input: &str) -> Option<egui::Color32> {
    let raw = input.trim().trim_start_matches('#');
    if raw.len() != 6 || !raw.is_ascii() {
        return None;
    }
    let r = u8::from_str_radix(&raw[0..2], 16).ok()?;
    let g = u8::from_str_radix(&raw[2..4], 16).ok()?;
    let b = u8::from_str_radix(&raw[4..6], 16).ok()?;
    Some(egui::Color32::from_rgb(r, g, b))
}

pub(super) fn pdf_color_to_color32(color: PdfColor) -> egui::Color32 {
    let ch = |v: f32| {
        if v.is_finite() {
            (v.clamp(0.0, 1.0) * 255.0).round() as u8
        } else {
            0
        }
    };
    egui::Color32::from_rgb(ch(color.r), ch(color.g), ch(color.b))
}

fn hash_edit_operation(op: &EditOperation, hasher: &mut impl std::hash::Hasher) {
    use std::hash::Hash;

    let hash_f32 = |v: f32, h: &mut _| v.to_bits().hash(h);
    let hash_rect = |r: PdfRect, h: &mut _| {
        hash_f32(r.x, h);
        hash_f32(r.y, h);
        hash_f32(r.width, h);
        hash_f32(r.height, h);
    };
    let hash_color = |c: PdfColor, h: &mut _| {
        hash_f32(c.r, h);
        hash_f32(c.g, h);
        hash_f32(c.b, h);
        hash_f32(c.a, h);
    };
    let hash_pixels = |pixels: &[u8], w: u32, ht: u32, h: &mut _| {
        w.hash(h);
        ht.hash(h);
        pixels.len().hash(h);
        let step = pixels.len().div_ceil(64).max(1);
        for &b in pixels.iter().step_by(step) {
            b.hash(h);
        }
    };

    std::mem::discriminant(op).hash(hasher);
    match op {
        EditOperation::CoverRect {
            page,
            rect,
            color,
            rotation_deg,
        } => {
            page.hash(hasher);
            hash_rect(*rect, hasher);
            hash_color(*color, hasher);
            hash_f32(*rotation_deg, hasher);
        }
        EditOperation::RedactRect { page, rect } => {
            page.hash(hasher);
            hash_rect(*rect, hasher);
        }
        EditOperation::ReplaceText {
            page,
            rect,
            original,
            replacement,
        } => {
            page.hash(hasher);
            hash_rect(*rect, hasher);
            original.hash(hasher);
            replacement.hash(hasher);
        }
        EditOperation::AddText {
            page,
            x,
            y,
            text,
            font_size,
            color,
            family,
            bold,
            italic,
            rotation_deg,
        } => {
            page.hash(hasher);
            hash_f32(*x, hasher);
            hash_f32(*y, hasher);
            text.hash(hasher);
            hash_f32(*font_size, hasher);
            hash_color(*color, hasher);
            std::mem::discriminant(family).hash(hasher);
            bold.hash(hasher);
            italic.hash(hasher);
            hash_f32(*rotation_deg, hasher);
        }
        EditOperation::TextBox(tb) => {
            tb.page.hash(hasher);
            tb.original_rect.is_some().hash(hasher);
            if let Some(orig) = tb.original_rect {
                hash_rect(orig, hasher);
            }
            hash_color(tb.bg_color, hasher);
            hash_rect(tb.rect, hasher);
            tb.text.hash(hasher);
            tb.spans.len().hash(hasher);
            for span in &tb.spans {
                span.text.hash(hasher);
                std::mem::discriminant(&span.style.family).hash(hasher);
                span.style.bold.hash(hasher);
                span.style.italic.hash(hasher);
                span.style.underline.hash(hasher);
                span.style.strikethrough.hash(hasher);
                std::mem::discriminant(&span.style.script).hash(hasher);
                hash_color(span.style.color, hasher);
            }
            hash_f32(tb.font_size, hasher);
            hash_f32(tb.line_height, hasher);
            hash_f32(tb.first_line_indent, hasher);
            std::mem::discriminant(&tb.align).hash(hasher);
            hash_color(tb.color, hasher);
            std::mem::discriminant(&tb.family).hash(hasher);
            tb.bold.hash(hasher);
            tb.italic.hash(hasher);
            tb.underline.hash(hasher);
            tb.strikethrough.hash(hasher);
            std::mem::discriminant(&tb.script).hash(hasher);
            hash_f32(tb.letter_spacing, hasher);
            tb.font_hint
                .map(woffices_core::SystemFontHint::index)
                .hash(hasher);
            tb.preserve_original_font.hash(hasher);
            tb.source_font_name.hash(hasher);
            hash_f32(tb.rotation_deg, hasher);
        }
        EditOperation::InsertImage {
            page,
            rect,
            pixels,
            pixel_width,
            pixel_height,
            rotation_deg,
        } => {
            page.hash(hasher);
            hash_rect(*rect, hasher);
            hash_pixels(pixels, *pixel_width, *pixel_height, hasher);
            hash_f32(*rotation_deg, hasher);
        }
        EditOperation::TransformImage {
            page,
            original_rect,
            rect,
            quarter_turns,
            flip_x,
            flip_y,
            replacement,
            layer,
            rotation_deg,
        } => {
            page.hash(hasher);
            hash_rect(*original_rect, hasher);
            hash_rect(*rect, hasher);
            quarter_turns.hash(hasher);
            flip_x.hash(hasher);
            flip_y.hash(hasher);
            replacement.is_some().hash(hasher);
            if let Some(repl) = replacement {
                hash_pixels(&repl.pixels, repl.pixel_width, repl.pixel_height, hasher);
            }
            std::mem::discriminant(layer).hash(hasher);
            hash_f32(*rotation_deg, hasher);
        }
        EditOperation::Highlight { page, rects, color } => {
            page.hash(hasher);
            rects.len().hash(hasher);
            for &r in rects {
                hash_rect(r, hasher);
            }
            hash_color(*color, hasher);
        }
        EditOperation::TextMarkup {
            page,
            rects,
            kind,
            color,
        } => {
            page.hash(hasher);
            kind.hash(hasher);
            rects.len().hash(hasher);
            for &r in rects {
                hash_rect(r, hasher);
            }
            hash_color(*color, hasher);
        }
        EditOperation::StickyNote {
            page,
            rect,
            contents,
            color,
        } => {
            page.hash(hasher);
            hash_rect(*rect, hasher);
            contents.hash(hasher);
            hash_color(*color, hasher);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::hash_map::DefaultHasher;
    use std::hash::Hasher;

    fn hash_op(op: &EditOperation) -> u64 {
        let mut h = DefaultHasher::new();
        hash_edit_operation(op, &mut h);
        h.finish()
    }

    #[test]
    fn hash_edit_operation_distinguishes_transform_layer_and_textbox_text() {
        let img_behind = EditOperation::TransformImage {
            page: 0,
            original_rect: PdfRect::new(0.0, 0.0, 50.0, 50.0),
            rect: PdfRect::new(10.0, 10.0, 50.0, 50.0),
            quarter_turns: 0,
            flip_x: false,
            flip_y: false,
            replacement: None,
            layer: woffices_core::ImageLayer::BehindText,
            rotation_deg: 0.0,
        };
        let img_front = EditOperation::TransformImage {
            page: 0,
            original_rect: PdfRect::new(0.0, 0.0, 50.0, 50.0),
            rect: PdfRect::new(10.0, 10.0, 50.0, 50.0),
            quarter_turns: 0,
            flip_x: false,
            flip_y: false,
            replacement: None,
            layer: woffices_core::ImageLayer::Front,
            rotation_deg: 0.0,
        };
        assert_ne!(hash_op(&img_behind), hash_op(&img_front));
        assert_eq!(hash_op(&img_behind), hash_op(&img_behind));

        let tb_a = EditOperation::TextBox(TextBoxEdit {
            page: 1,
            original_rect: Some(PdfRect::new(10.0, 20.0, 100.0, 20.0)),
            bg_color: PdfColor::white(),
            rect: PdfRect::new(10.0, 20.0, 100.0, 20.0),
            text: "1.Setting up your unit".to_owned(),
            spans: Vec::new(),
            font_size: 19.2,
            line_height: 1.28,
            first_line_indent: 0.0,
            align: PdfTextAlign::Left,
            color: PdfColor::black(),
            family: PdfFontFamily::Courier,
            bold: false,
            italic: false,
            underline: false,
            strikethrough: false,
            script: woffices_core::PdfTextScript::Normal,
            letter_spacing: 0.0,
            font_hint: None,
            preserve_original_font: true,
            source_font_name: Some("BIIIXA+Supply-Light".to_owned()),
            rotation_deg: 0.0,
        });
        let mut tb_b_inner = match tb_a.clone() {
            EditOperation::TextBox(t) => t,
            _ => unreachable!(),
        };
        tb_b_inner.text.push_str(" ty");
        let tb_b = EditOperation::TextBox(tb_b_inner);
        assert_ne!(hash_op(&tb_a), hash_op(&tb_b));
    }

    #[test]
    fn clean_name_matching_finds_lowercased_subset_key() {
        let mut live = rustc_hash::FxHashMap::default();
        live.insert(
            "biiixa+supply-light".to_owned(),
            LivePdfFont {
                family_key: "pdf-live-test".to_owned(),
                clean_name_lower: "supply-light".to_owned(),
                ttf_bytes: Vec::new(),
                covered_chars: ['S', 'u', 'p', 'l', 'y'].into_iter().collect(),
                is_subset: true,
            },
        );
        let source = "Supply-Light";
        let lower = source.trim().trim_start_matches('/').to_ascii_lowercase();
        let clean = woffices_core::clean_pdf_font_name(&lower).to_ascii_lowercase();
        let matched = live.values().find(|entry| entry.clean_name_lower == clean);
        assert!(matched.is_some());
    }

    #[test]
    fn custom_text_color_picker_stays_open_inline_without_closing_popup() {
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let input = |events| egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            events,
            ..Default::default()
        };
        let click_at =
            |ctx: &egui::Context, pos: egui::Pos2, draw: &mut dyn FnMut(&egui::Context)| {
                let _ = ctx.run(
                    input(vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed: true,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ]),
                    &mut *draw,
                );
                let _ = ctx.run(
                    input(vec![egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    }]),
                    &mut *draw,
                );
            };
        let mut color = PdfColor::rgba(0.1, 0.1, 0.1, 1.0);
        let mut draw = |ctx: &egui::Context| {
            egui::TopBottomPanel::top("color_test_bar").show(ctx, |ui| {
                let mut next = None;
                render_text_color_picker(ui, color, "test_color_popup", &mut next);
                if let Some(c) = next {
                    color = c;
                }
            });
        };

        let out1 = ctx.run(input(vec![]), &mut draw);
        let trigger = out1
            .shapes
            .iter()
            .find_map(|c| match &c.shape {
                egui::Shape::Text(t) if t.galley.job.text == "A" => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .expect("no se encontró el botón A");
        click_at(&ctx, trigger, &mut draw);
        let out2 = ctx.run(input(vec![]), &mut draw);
        let otro = out2
            .shapes
            .iter()
            .find_map(|c| match &c.shape {
                egui::Shape::Text(t) if t.galley.job.text == "Otro" => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .expect("no se encontró la opción Otro");
        click_at(&ctx, otro, &mut draw);
        let out3 = ctx.run(input(vec![]), &mut draw);
        let still_open = ctx.memory(egui::Memory::any_popup_open);
        assert!(still_open, "el popup de color se cerró al abrir Otro");
        let texts: Vec<&str> = out3
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                _ => None,
            })
            .collect();
        assert!(
            texts.iter().any(|t| t.contains("COLOR DE TEXTO")),
            "el selector inline no se mantuvo visible: {texts:?}"
        );
    }
}
