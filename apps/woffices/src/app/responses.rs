//! Despacho de respuestas del hilo `pdf-render-worker` agrupado por dominio.

use std::time::Instant;

use eframe::egui::{self, Vec2};
use woffices_core::{DocumentInfo, ExtractedDocument, PageSize, RasterImage, RenderQuality};
use woffices_pdf::{RenderRequest, RenderResponse};
use woffices_ui::OutlineState;

use super::{
    BAND_PIXELS, MAX_BANDS, PageColorSample, PendingOverwrite, PendingUpload, PreviewIssueKind,
    PreviewStatus, Screen, Toast, WofficesApp,
};

impl WofficesApp {
    pub(super) fn drain_responses(&mut self, ctx: &egui::Context) {
        while let Ok(response) = self.responses.try_recv() {
            match response {
                RenderResponse::Opened { generation, info }
                    if generation == self.open_generation =>
                {
                    self.handle_opened_response(info);
                }
                RenderResponse::Rendered {
                    generation,
                    page,
                    quality,
                    data,
                } if generation == self.generation => {
                    self.handle_rendered_response(ctx, generation, page, quality, data);
                }
                RenderResponse::Text {
                    generation,
                    page,
                    text,
                } => {
                    self.handle_text_response(ctx, generation, page, text);
                }
                RenderResponse::PageObjects {
                    generation,
                    page,
                    objects,
                } => {
                    self.page_objects_pending.remove(&page);
                    if generation == self.generation {
                        self.page_objects.insert(page, objects);
                    } else if self.screen == Screen::Reader && page < self.total_pages {
                        self.page_objects_pending.insert(page);
                        let _ = self.requests.send(RenderRequest::PageObjects {
                            page,
                            generation: self.generation,
                        });
                    }
                    self.request_scroll_aware_repaint(ctx);
                }
                RenderResponse::DocumentAnnotations {
                    generation,
                    annotations,
                } if generation == self.generation => {
                    self.document_annotations = annotations;
                    self.document_annotations_loading = false;
                    self.request_scroll_aware_repaint(ctx);
                }
                RenderResponse::ExtractedImage {
                    generation,
                    page,
                    object_index,
                    image,
                } if generation == self.generation => {
                    self.handle_extracted_image(ctx, page, object_index, image);
                }
                RenderResponse::ExtractImageFailed {
                    generation,
                    page,
                    object_index,
                    message,
                } if generation == self.generation => {
                    self.pending_image_saves.retain(|pending| {
                        !(pending.page == page && pending.object_index == object_index)
                    });
                    self.pending_image_edits.retain(|pending| {
                        !(pending.page == page && pending.object_index == object_index)
                    });
                    self.show_toast(if woffices_ui::is_english() {
                        format!("Could not extract image: {message}")
                    } else {
                        format!("No se pudo extraer la imagen: {message}")
                    });
                    ctx.request_repaint();
                }
                RenderResponse::ExportedRegion {
                    generation, image, ..
                } if generation == self.generation => {
                    self.handle_exported_region(ctx, image);
                }
                RenderResponse::ExportRegionFailed {
                    generation,
                    message,
                    ..
                } if generation == self.generation => {
                    self.pending_region_export = None;
                    self.show_toast(if woffices_ui::is_english() {
                        format!("Could not export selection: {message}")
                    } else {
                        format!("No se pudo exportar la selección: {message}")
                    });
                    ctx.request_repaint();
                }
                RenderResponse::PreviewRendered {
                    generation,
                    revision,
                    page,
                    data,
                } if generation == self.generation && revision == self.preview_revision => {
                    self.handle_preview_rendered(ctx, page, data);
                }
                RenderResponse::PreviewFailed {
                    generation,
                    revision,
                    page,
                    message,
                } if generation == self.generation && revision == self.preview_revision => {
                    self.preview_page_ready.remove(&page);
                    self.preview_failed_pages.insert(page);
                    self.preview_status = PreviewStatus::Warning {
                        page,
                        detail: message,
                        kind: PreviewIssueKind::Failed,
                    };
                }
                RenderResponse::DocumentClosed { reply_id } => {
                    self.handle_document_closed(reply_id);
                }
                RenderResponse::PrintProgress {
                    job_id,
                    done,
                    total,
                } => {
                    if self.print_dialog.active_job_id == Some(job_id) {
                        self.print_dialog.progress = (done, total);
                    }
                }
                RenderResponse::PrintFinished {
                    job_id,
                    pages_printed,
                } => {
                    self.handle_print_finished(job_id, pages_printed);
                }
                RenderResponse::PrintCancelled { job_id } => {
                    if self.print_dialog.active_job_id == Some(job_id) {
                        self.print_dialog.clear_job();
                        self.show_toast(woffices_ui::tr(
                            "Impresión cancelada.",
                            "Printing cancelled.",
                        ));
                    }
                }
                RenderResponse::PrintFailed { job_id, message } => {
                    if self.print_dialog.active_job_id == Some(job_id) {
                        self.print_dialog.clear_job();
                        self.show_toast(if woffices_ui::is_english() {
                            format!("Could not print: {message}")
                        } else {
                            format!("No se pudo imprimir: {message}")
                        });
                    }
                }
                RenderResponse::Found {
                    generation,
                    query,
                    hits,
                } if generation == self.generation => {
                    self.handle_found_response(&query, hits);
                }
                RenderResponse::Cancelled {
                    generation,
                    page,
                    quality,
                } if generation == self.generation => {
                    if self.pending.get(&page) == Some(&quality) {
                        self.pending.remove(&page);
                    }
                    // Si la página cancelada sigue o vuelve a ser visible (p. ej. avance
                    // rápido en presentación), despertamos un fotograma para re-pedirla.
                    if self.screen == Screen::Reader {
                        ctx.request_repaint();
                    }
                }
                RenderResponse::TileRendered {
                    generation,
                    page,
                    zoom,
                    tile,
                } if !self.presentation_mode
                    && !self.book_mode
                    && self.tile_cache.matches_context(
                        generation,
                        zoom,
                        self.pixels_per_point.clamp(0.5, 4.0),
                    ) =>
                {
                    if tile.image.width > 0 && tile.image.height > 0 {
                        let image = egui::ColorImage::from_rgba_premultiplied(
                            [tile.image.width, tile.image.height],
                            &tile.image.rgba,
                        );
                        let texture = ctx.load_texture(
                            format!("pdf_tile_p{page}_{}_{}", tile.rect.x, tile.rect.y),
                            image,
                            egui::TextureOptions::LINEAR,
                        );
                        self.tile_cache.insert(
                            page,
                            tile.rect,
                            tile.full_width,
                            tile.full_height,
                            texture,
                        );
                        self.request_scroll_aware_repaint(ctx);
                    } else {
                        self.tile_cache.pending.remove(&(page, tile.rect));
                    }
                }
                RenderResponse::TileCancelled {
                    generation,
                    page,
                    rect,
                    skip_page,
                } if generation == self.generation => {
                    self.tile_cache.pending.remove(&(page, rect));
                    if skip_page {
                        self.tile_cache.mark_skipped(page);
                    }
                }
                RenderResponse::Error {
                    generation,
                    message,
                } if (self.is_loading && generation == self.open_generation)
                    || (!self.is_loading && generation == self.generation) =>
                {
                    self.error_message = Some(message);
                    self.is_loading = false;
                    if self.presentation_mode || self.book_mode {
                        ctx.request_repaint();
                    }
                }
                RenderResponse::Probed {
                    document_id,
                    metadata,
                } => {
                    self.probing.remove(&document_id);
                    self.apply_metadata(&document_id, &metadata);
                    self.refresh_library();
                }
                RenderResponse::ProbeFailed {
                    document_id,
                    message,
                } => {
                    self.probing.remove(&document_id);
                    self.mark_probe_failed(&document_id, &message);
                    self.refresh_library();
                }
                RenderResponse::ExtractedText {
                    document_id,
                    extracted,
                } => {
                    self.handle_extracted_text(document_id, extracted);
                }
                RenderResponse::ExtractFailed { document_id, .. } => {
                    self.extracting_text.remove(&document_id);
                    self.indexed_docs.insert(document_id);
                    self.refresh_library();
                }
                RenderResponse::OcrPageRendered {
                    document_id,
                    page,
                    width,
                    height,
                    gray8,
                    native_text,
                } => {
                    let now = crate::clock::now_rfc3339();
                    let events = self.ocr_scheduler.handle_rendered_page(
                        crate::ocr::RenderedOcrPage {
                            document_id,
                            page,
                            width,
                            height,
                            gray8,
                            native_text,
                        },
                        &self.config.ocr,
                        &now,
                    );
                    self.apply_ocr_events(events);
                    ctx.request_repaint();
                }
                RenderResponse::OcrPageFailed {
                    document_id,
                    message,
                    ..
                } => {
                    let event = self
                        .ocr_scheduler
                        .handle_render_failed(&document_id, message);
                    self.apply_ocr_events(vec![event]);
                    ctx.request_repaint();
                }
                RenderResponse::Thumbnail { document_id, image } => {
                    self.handle_library_thumbnail(ctx, document_id, image);
                }
                RenderResponse::ThumbnailFailed { document_id } => {
                    self.pending_thumbnails.remove(&document_id);
                    self.pending_thumbnail_hashes.remove(&document_id);
                    self.missed_disk_thumbnails.remove(&document_id);
                    self.failed_thumbnails.insert(document_id);
                }
                RenderResponse::PageThumbnail {
                    generation,
                    page,
                    image,
                } => {
                    self.handle_page_thumbnail(ctx, generation, page, image);
                }
                RenderResponse::PageThumbnailFailed { generation, page } => {
                    self.outline_thumbnails_pending.remove(&page);
                    if generation == self.generation {
                        self.outline_thumbnails_failed.insert(page);
                    }
                }
                // Respuesta de una generación ya descartada: se ignora.
                _ => {}
            }
        }
    }

    fn handle_opened_response(&mut self, info: DocumentInfo) {
        self.total_pages = info.total_pages;
        self.base_page_sizes = info
            .page_sizes
            .into_iter()
            .map(|size: PageSize| Vec2::new(size.width, size.height))
            .collect();
        self.page_sizes = self
            .base_page_sizes
            .iter()
            .copied()
            .map(|s| super::shortcuts::rotate_page_size(s, self.view_rotation_steps))
            .collect();
        self.outline = info.outline;
        self.outline_state = OutlineState::default();
        self.document_annotations.clear();
        self.document_annotations_loading = true;
        let _ = self.requests.send(RenderRequest::DocumentAnnotations {
            generation: self.generation,
        });
        self.current_page = 0;
        self.page_input = "1".to_string();
        self.scroll_offset = egui::Vec2::ZERO;
        self.prev_scroll_offset = egui::Vec2::ZERO;
        self.desired_scroll_offset = Some(egui::Vec2::ZERO);
        self.scroll_spring.stop();
        self.row_layout.invalidate();
        self.is_loading = false;
        self.error_message = None;
        self.note_opened(u32::try_from(self.total_pages).unwrap_or(u32::MAX));
        self.reload_bookmarks();
        if let Some(saved) = self.pending_restore.take() {
            self.restore_position(saved);
        }
        if let Some(link_page) = self.pending_link_page.take()
            && self.total_pages > 0
        {
            let target = link_page.min(self.total_pages - 1);
            self.goto_page(target);
        }
    }

    fn handle_rendered_response(
        &mut self,
        ctx: &egui::Context,
        generation: u64,
        page: usize,
        quality: RenderQuality,
        data: woffices_core::RenderedPage,
    ) {
        if self.presentation_mode
            && (page < self.current_page.saturating_sub(1)
                || page > self.current_page.saturating_add(1))
        {
            if self.pending.get(&page) == Some(&quality) {
                self.pending.remove(&page);
            }
            return;
        }
        if self.book_mode
            && self
                .book_keep_window()
                .is_some_and(|(keep_min, keep_max, _)| page < keep_min || page > keep_max)
        {
            if self.pending.get(&page) == Some(&quality) {
                self.pending.remove(&page);
            }
            return;
        }
        // Una pasada rápida nunca debe pisar una nítida ya lista.
        if quality == RenderQuality::Fast
            && let Some(view) = self.page_views.get(&page)
            && view.generation == generation
            && view.quality == RenderQuality::Sharp
        {
            if self.pending.get(&page) == Some(&quality) {
                self.pending.remove(&page);
            }
            return;
        }
        if let Some(sample) =
            PageColorSample::from_rgba(data.image.width, data.image.height, &data.image.rgba)
        {
            let is_light = self.page_theme == woffices_core::ReaderTheme::Light;
            let already_light = self
                .page_color_samples
                .get(&page)
                .is_some_and(|(theme, _)| *theme == woffices_core::ReaderTheme::Light);
            if is_light || !already_light {
                self.page_color_samples
                    .insert(page, (self.page_theme, sample));
            }
        }
        let pixels = data.image.width * data.image.height;
        let bands = pixels.div_ceil(BAND_PIXELS).clamp(1, MAX_BANDS);
        self.upload_queue.push_back(PendingUpload {
            page,
            quality,
            generation,
            data: data.image,
            display_width: data.display_width,
            display_height: data.display_height,
            bands,
            next: 0,
            uploaded: Vec::new(),
        });
        self.request_scroll_aware_repaint(ctx);
    }

    fn handle_text_response(
        &mut self,
        ctx: &egui::Context,
        generation: u64,
        page: usize,
        text: woffices_core::PageText,
    ) {
        self.texts_pending.remove(&page);
        if generation == self.generation {
            let effective_text = if text.chars.is_empty()
                && let Some(doc_id) = self.current_document_id.as_deref()
                && let Some(size) = self.page_sizes.get(page)
                && let Ok(page_u32) = u32::try_from(page)
                && let Some(words) = self
                    .texts
                    .as_ref()
                    .and_then(|ts| ts.get_ocr_words(doc_id, page_u32).ok().flatten())
                && !words.is_empty()
            {
                woffices_core::ocr_words_to_page_text(&words, size.x, size.y)
            } else {
                text
            };
            self.cached_text_blocks.remove(&page);
            self.page_texts.insert(page, effective_text);
            if let Some(selection) = self.pending_copy
                && !self.request_missing_text(selection)
            {
                self.pending_copy = None;
                self.write_selection(ctx, selection);
            }
        } else if self.screen == Screen::Reader && page < self.total_pages {
            self.texts_pending.insert(page);
            let _ = self.requests.send(RenderRequest::Text {
                page,
                generation: self.generation,
            });
        }
        self.pump_text_requests();
    }

    fn handle_extracted_image(
        &mut self,
        ctx: &egui::Context,
        page: usize,
        object_index: usize,
        image: RasterImage,
    ) {
        if let Some(pos) = self
            .pending_image_saves
            .iter()
            .position(|pending| pending.page == page && pending.object_index == object_index)
        {
            let pending = self.pending_image_saves.remove(pos);
            let text = match Self::save_rgba_png(&pending.path, &image) {
                Ok(()) => {
                    if woffices_ui::is_english() {
                        format!("Image saved: {}", pending.path.display())
                    } else {
                        format!("Imagen guardada: {}", pending.path.display())
                    }
                }
                Err(message) => {
                    if woffices_ui::is_english() {
                        format!("Could not save image: {message}")
                    } else {
                        format!("No se pudo guardar la imagen: {message}")
                    }
                }
            };
            self.toast = Some(Toast {
                text,
                since: Instant::now(),
            });
            ctx.request_repaint();
        } else if let Some(pos) = self
            .pending_image_edits
            .iter()
            .position(|pending| pending.page == page && pending.object_index == object_index)
        {
            let pending = self.pending_image_edits.remove(pos);
            self.finish_edit_existing_image(ctx, pending, image);
            ctx.request_repaint();
        }
    }

    fn handle_exported_region(&mut self, ctx: &egui::Context, image: RasterImage) {
        let Some(path) = self.pending_region_export.take() else {
            return;
        };
        let text = match Self::save_rgba_png(&path, &image) {
            Ok(()) => {
                if woffices_ui::is_english() {
                    format!("Image exported: {}", path.display())
                } else {
                    format!("Imagen exportada: {}", path.display())
                }
            }
            Err(message) => {
                if woffices_ui::is_english() {
                    format!("Could not export image: {message}")
                } else {
                    format!("No se pudo exportar la imagen: {message}")
                }
            }
        };
        self.toast = Some(Toast {
            text,
            since: Instant::now(),
        });
        ctx.request_repaint();
    }

    fn handle_preview_rendered(
        &mut self,
        ctx: &egui::Context,
        page: usize,
        data: woffices_core::RenderedPage,
    ) {
        let size = [data.image.width, data.image.height];
        let max_tex = ctx.input(|i| i.max_texture_side).min(8192);
        let expected_len = size[0].checked_mul(size[1]).and_then(|n| n.checked_mul(4));
        if size[0] > 0
            && size[1] > 0
            && size[0] <= max_tex
            && size[1] <= max_tex
            && expected_len == Some(data.image.rgba.len())
        {
            let image = egui::ColorImage::from_rgba_premultiplied(size, &data.image.rgba);
            // Reutiliza el mismo handle GL por página (previene corrupción en Intel OpenGL).
            if let Some(handle) = self.preview_page_textures.get_mut(&page) {
                handle.set(image, egui::TextureOptions::LINEAR);
            } else {
                let handle = ctx.load_texture(
                    format!("edit_preview_p{page}"),
                    image,
                    egui::TextureOptions::LINEAR,
                );
                self.preview_page_textures.insert(page, handle);
            }
            self.preview_page_ready.insert(page);
            self.preview_failed_pages.remove(&page);
            let dirty_pages = self.collect_dirty_preview_pages();
            if self.active_text_box.is_none()
                && self.overlay_drag.is_none()
                && let Some(next_page) = self.next_unsynced_preview_page(&dirty_pages)
            {
                self.schedule_preview_page(ctx, next_page);
            } else if self.preview_failed_pages.is_empty() {
                self.preview_status = PreviewStatus::Synced;
            }
        } else {
            self.preview_page_ready.remove(&page);
            self.preview_failed_pages.insert(page);
            self.preview_status = PreviewStatus::Warning {
                page,
                detail: woffices_ui::tr(
                    "La vista previa superó el tamaño máximo de textura.",
                    "Preview exceeded the maximum texture size.",
                )
                .to_owned(),
                kind: PreviewIssueKind::Failed,
            };
        }
        ctx.request_repaint();
    }

    fn handle_document_closed(&mut self, reply_id: u64) {
        let matches_pending =
            self.pending_overwrite
                .as_ref()
                .is_some_and(|pending| match pending {
                    PendingOverwrite::Edits { reply_id: rid, .. }
                    | PendingOverwrite::PageOp { reply_id: rid, .. }
                    | PendingOverwrite::AnnotOp { reply_id: rid, .. } => *rid == reply_id,
                });
        if matches_pending && let Some(pending) = self.pending_overwrite.take() {
            self.start_pending_overwrite(pending);
        }
    }

    fn handle_print_finished(&mut self, job_id: u64, pages_printed: usize) {
        if self.print_dialog.active_job_id == Some(job_id) {
            self.print_dialog.clear_job();
            self.print_dialog.open = false;
            self.show_toast(if woffices_ui::is_english() {
                format!("Sent {pages_printed} page(s) to printer.")
            } else {
                format!("{pages_printed} página(s) enviada(s) a la impresora.")
            });
        }
    }

    fn handle_found_response(&mut self, query: &str, mut hits: Vec<woffices_core::TextHit>) {
        if self.find.open && self.find_requested.as_deref() == Some(query) {
            if let Some(doc_id) = self.current_document_id.as_deref()
                && let Some(texts) = self.texts.as_ref()
                && let Ok(ocr_pages) = texts.document_ocr_words(doc_id)
                && !ocr_pages.is_empty()
            {
                let native_pages: std::collections::HashSet<usize> =
                    hits.iter().map(|h| h.page).collect();
                for (page_u32, words) in ocr_pages {
                    let page = usize::try_from(page_u32).unwrap_or(usize::MAX);
                    if native_pages.contains(&page) {
                        continue;
                    }
                    let Some(size) = self.page_sizes.get(page) else {
                        continue;
                    };
                    hits.extend(woffices_core::find_in_ocr_words(
                        page, &words, size.x, size.y, query,
                    ));
                }
                hits.sort_by(|a, b| {
                    a.page
                        .cmp(&b.page)
                        .then_with(|| a.y.total_cmp(&b.y))
                        .then_with(|| a.x.total_cmp(&b.x))
                });
            }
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
        }
    }

    fn handle_extracted_text(&mut self, document_id: String, extracted: ExtractedDocument) {
        self.extracting_text.remove(&document_id);
        let now = crate::clock::now_rfc3339();
        let mut persisted = true;
        if let Some(texts) = self.texts.as_ref()
            && let Err(error) =
                texts.put_document(&document_id, &extracted.pages, extracted.scanned, &now)
        {
            persisted = false;
            self.library_error = Some(format!("No se pudo guardar el texto extraído: {error}"));
        }
        if let Some(catalog) = self.catalog.as_ref()
            && let Ok(Some(mut record)) = catalog.get_document(&document_id)
        {
            record.text_chars = extracted.total_chars;
            record.scanned = extracted.scanned;
            record.updated_at = now;
            if let Err(error) = catalog.upsert_document(&record) {
                persisted = false;
                self.library_error = Some(format!(
                    "No se pudo actualizar la ficha tras extraer texto: {error}"
                ));
            } else if let Some(index) = self.search_index.as_ref() {
                let pages = extracted.pages.iter().map(|p| (p.page, p.text.as_str()));
                if let Err(error) =
                    index.index_document(&record.id, &record.title, &record.tags, pages, true)
                {
                    persisted = false;
                    self.library_error =
                        Some(format!("No se pudo indexar el texto extraído: {error}"));
                }
            }
        }
        if persisted {
            self.indexed_docs.insert(document_id.clone());
        }
        if self.config.ocr.auto_queue_scanned
            && extracted.scanned
            && self.ocr_scheduler.capabilities.has_any_engine()
        {
            self.enqueue_ocr_doc(&document_id, false);
        }
        self.refresh_library();
    }

    pub(super) fn drain_thumb_cache(&mut self, ctx: &egui::Context) {
        let mut received = false;
        let mut disconnected = false;
        while let Some(cache) = self.thumb_cache.as_ref() {
            let event = match cache.try_recv() {
                Ok(event) => event,
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            };
            received = true;
            match event {
                crate::thumb_cache::ThumbCacheEvent::Hit {
                    document_id,
                    content_hash,
                    image,
                } => {
                    self.pending_disk_thumbnails.remove(&document_id);
                    self.missed_disk_thumbnails.remove(&document_id);
                    let hash_key = content_hash.to_ascii_lowercase();
                    if let Some(existing) = self.hash_thumbnails.get(&hash_key) {
                        let existing_id = existing.id();
                        self.thumb_tick = self.thumb_tick.wrapping_add(1);
                        let tick = self.thumb_tick;
                        self.thumbnail_ids.insert(document_id.clone(), existing_id);
                        self.record_hash_alias(document_id, content_hash, hash_key, tick);
                        continue;
                    }
                    let edge_colors = super::thumbnails::sample_edge_colors(&image);
                    let color_image = egui::ColorImage::from_rgba_premultiplied(
                        [image.width, image.height],
                        &image.rgba,
                    );
                    let texture = ctx.load_texture(
                        format!("thumb_{hash_key}"),
                        color_image,
                        egui::TextureOptions::LINEAR,
                    );
                    if let Some(colors) = edge_colors {
                        self.library_view
                            .thumbnail_mats
                            .insert(texture.id(), colors);
                    }
                    let min_keep = self
                        .library_view
                        .visible_doc_range
                        .len()
                        .max(self.search_view.visible_doc_range.len())
                        + 32;
                    self.insert_thumbnail(document_id, Some(content_hash), texture, min_keep);
                }
                crate::thumb_cache::ThumbCacheEvent::Miss { document_id, .. } => {
                    self.pending_disk_thumbnails.remove(&document_id);
                    self.missed_disk_thumbnails.insert(document_id);
                }
                crate::thumb_cache::ThumbCacheEvent::Stats(stats) => {
                    self.settings.thumb_cache_stats = Some((stats.files, stats.bytes));
                }
                crate::thumb_cache::ThumbCacheEvent::Cleared { removed, stats } => {
                    self.settings.thumb_cache_stats = Some((stats.files, stats.bytes));
                    self.thumbnails.clear();
                    self.hash_thumbnails.clear();
                    self.hash_thumbnail_docs.clear();
                    self.thumbnail_ids.clear();
                    self.library_view.thumbnail_mats.clear();
                    self.thumbnail_hashes.clear();
                    self.thumbnail_lru.clear();
                    self.pending_disk_thumbnails.clear();
                    self.missed_disk_thumbnails.clear();
                    self.failed_thumbnails.clear();
                    self.show_toast(if woffices_ui::is_english() {
                        format!("Cover cache cleared ({removed} file(s) removed).")
                    } else {
                        format!("Caché de portadas vaciada ({removed} archivo(s) eliminado(s)).")
                    });
                }
            }
        }
        if disconnected {
            self.thumb_cache = None;
            self.pending_disk_thumbnails.clear();
        }
        if received {
            if self.screen == Screen::Library {
                woffices_ui::request_smooth_repaint(ctx, self.update_started_at);
            } else {
                ctx.request_repaint();
            }
        } else if !self.pending_disk_thumbnails.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
    }

    fn handle_library_thumbnail(
        &mut self,
        ctx: &egui::Context,
        document_id: String,
        image: RasterImage,
    ) {
        self.pending_thumbnails.remove(&document_id);
        let content_hash = self.pending_thumbnail_hashes.remove(&document_id);
        let min_keep = self
            .library_view
            .visible_doc_range
            .len()
            .max(self.search_view.visible_doc_range.len())
            + 32;
        if let Some(hash) = content_hash.filter(|h| !h.is_empty()) {
            let hash_key = hash.to_ascii_lowercase();
            if let Some(existing) = self.hash_thumbnails.get(&hash_key) {
                let existing_id = existing.id();
                self.thumb_tick = self.thumb_tick.wrapping_add(1);
                let tick = self.thumb_tick;
                self.thumbnail_ids.insert(document_id.clone(), existing_id);
                self.record_hash_alias(document_id, hash, hash_key, tick);
            } else {
                let edge_colors = super::thumbnails::sample_edge_colors(&image);
                let color_image = egui::ColorImage::from_rgba_premultiplied(
                    [image.width, image.height],
                    &image.rgba,
                );
                let texture = ctx.load_texture(
                    format!("thumb_{hash_key}"),
                    color_image,
                    egui::TextureOptions::LINEAR,
                );
                if let Some(colors) = edge_colors {
                    self.library_view
                        .thumbnail_mats
                        .insert(texture.id(), colors);
                }
                self.insert_thumbnail(document_id, Some(hash.clone()), texture, min_keep);
                if let Some(cache) = self.thumb_cache.as_ref() {
                    cache.save(hash, image);
                }
            }
        } else {
            let edge_colors = super::thumbnails::sample_edge_colors(&image);
            let color_image =
                egui::ColorImage::from_rgba_premultiplied([image.width, image.height], &image.rgba);
            let texture = ctx.load_texture(
                format!("thumb_{document_id}"),
                color_image,
                egui::TextureOptions::LINEAR,
            );
            if let Some(colors) = edge_colors {
                self.library_view
                    .thumbnail_mats
                    .insert(texture.id(), colors);
            }
            self.insert_thumbnail(document_id, None, texture, min_keep);
        }
        ctx.request_repaint();
    }

    fn handle_page_thumbnail(
        &mut self,
        ctx: &egui::Context,
        generation: u64,
        page: usize,
        image: RasterImage,
    ) {
        self.outline_thumbnails_pending.remove(&page);
        if generation == self.generation {
            let color_image =
                egui::ColorImage::from_rgba_premultiplied([image.width, image.height], &image.rgba);
            let texture = ctx.load_texture(
                format!("outline_page_{page}"),
                color_image,
                egui::TextureOptions::LINEAR,
            );
            self.outline_thumbnails.insert(page, texture);
            ctx.request_repaint();
        }
    }
}
