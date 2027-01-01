//! Caché de texturas de páginas, subida por franjas y prefetch visible.

use std::collections::HashSet;
use std::sync::atomic::Ordering;

use eframe::egui::{self, Vec2};
use woffices_core::RenderQuality;
use woffices_pdf::RenderRequest;
use woffices_ui::reader::{PageBand, PageView};

use super::{
    MIN_CACHED_PAGES, SHARP_DELAY, WofficesApp, adaptive_cache_pixel_budget, pack_range,
    plan_evictions,
};

impl WofficesApp {
    /// Las texturas siguen en pantalla como marcador de posición, pero se
    /// marcan como obsoletas para que se vuelvan a renderizar progresivamente.
    pub(super) fn invalidate_render_cache(&mut self) {
        self.bump_generation();
        self.pending.clear();
        self.upload_queue.clear();
        self.outline_thumbnails_pending.clear();
        self.tile_cache.clear();
        for view in self.page_views.values_mut() {
            view.generation = 0;
        }
        self.invalidate_split_theme_cache();
    }

    /// Descarta las miniaturas de páginas del panel de índice.
    pub(super) fn clear_outline_thumbnails(&mut self) {
        self.outline_thumbnails.clear();
        self.outline_thumbnails_pending.clear();
        self.outline_thumbnails_failed.clear();
    }

    /// Libera texturas y colas pesadas del lector al volver a la biblioteca,
    /// conservando posición, pestañas, marcadores y borrador de edición.
    pub(super) fn release_inactive_reader_caches(&mut self) {
        self.bump_generation();
        self.page_views.clear();
        self.page_color_samples.clear();
        self.tile_cache.clear();
        self.presentation_last_page = None;
        self.clear_outline_thumbnails();
        self.pending.clear();
        self.upload_queue.clear();
        self.text_queue.clear();
        self.texts_pending.clear();
        self.page_objects_pending.clear();
        self.preview_page_textures.clear();
        self.preview_page_ready.clear();
        self.preview_debounce_at = None;
        self.split.close();
        if !self.edit_draft.is_dirty()
            && let Some(worker) = self.preview_worker.as_ref()
        {
            worker.clear_cache();
        }
    }

    /// Píxeles de las texturas de una hoja, para el presupuesto de la caché.
    pub(super) fn view_pixels(view: &PageView) -> usize {
        view.bands
            .iter()
            .map(|band| band.texture.size()[0] * band.texture.size()[1])
            .sum()
    }

    /// Sube una sola franja por fotograma.
    ///
    /// Una textura de hoja completa bloqueaba el hilo de interfaz decenas de
    /// milisegundos y se sentía como un tirón al deslizar. Al trocearla, el
    /// peor fotograma cuesta una fracción y la hoja aparece mientras llega.
    pub(super) fn upload_pending_bands(&mut self, ctx: &egui::Context) {
        let window = if self.presentation_mode {
            Some((
                self.current_page.saturating_sub(1),
                self.current_page.saturating_add(1),
                self.current_page,
            ))
        } else if self.book_mode {
            self.book_keep_window()
        } else {
            None
        };
        prune_and_prioritize_window(
            &mut self.upload_queue,
            &mut self.pending,
            self.generation,
            window,
        );

        let mut finished = false;
        let mut more = false;
        if let Some(job) = self.upload_queue.front_mut() {
            // Una pasada rápida que llegó tarde no debe pisar la nítida.
            let superseded = job.quality == RenderQuality::Fast
                && self.page_views.get(&job.page).is_some_and(|view| {
                    view.generation == self.generation && view.quality == RenderQuality::Sharp
                });

            let width = job.data.width;
            let total_rows = job.data.height;
            if superseded || width == 0 || total_rows == 0 {
                finished = true;
            } else {
                let display_size = self.page_sizes.get(job.page).map_or_else(
                    || Vec2::new(job.display_width, job.display_height),
                    |s| *s * self.zoom,
                );
                let render_zoom = self.page_sizes.get(job.page).map_or(self.zoom, |s| {
                    let base_area = s.x * s.y;
                    let render_area = job.display_width * job.display_height;
                    if base_area > 0.0 && render_area > 0.0 {
                        (render_area / base_area).sqrt()
                    } else {
                        self.zoom
                    }
                });
                let rows = total_rows.div_ceil(job.bands).max(1);
                let start = job.next * rows;
                let end = (start + rows).min(total_rows);
                let band_height = display_size.y * (end - start) as f32 / total_rows as f32;
                let slice = &job.data.rgba[start * width * 4..end * width * 4];
                let image = egui::ColorImage::from_rgba_premultiplied([width, end - start], slice);
                let texture = ctx.load_texture(
                    format!("pdf_page_{}_b{}", job.page, job.next),
                    image,
                    egui::TextureOptions::LINEAR,
                );
                // La hoja anterior sigue en pantalla hasta que la pasada nueva
                // está completa. Antes la primera franja la borraba y la hoja
                // quedaba en blanco unos fotogramas: eso era el parpadeo.
                let has_view = self.page_views.contains_key(&job.page);
                job.uploaded.push(PageBand {
                    texture,
                    height: band_height,
                });
                job.next += 1;

                if job.next >= job.bands {
                    finished = true;
                    let bands = std::mem::take(&mut job.uploaded);
                    self.page_views.insert(
                        job.page,
                        PageView {
                            bands,
                            display_size,
                            quality: job.quality,
                            render_zoom,
                            generation: job.generation,
                            complete: true,
                        },
                    );
                } else if !has_view {
                    // Primera vez que se ve esta hoja: se muestra ya la primera
                    // franja en vez de esperar a tenerla entera.
                    self.page_views.insert(
                        job.page,
                        PageView {
                            bands: job.uploaded.clone(),
                            display_size,
                            quality: job.quality,
                            render_zoom,
                            generation: job.generation,
                            complete: false,
                        },
                    );
                    more = true;
                } else {
                    more = true;
                }
            }
        }

        if finished
            && let Some(job) = self.upload_queue.pop_front()
            && self.pending.get(&job.page) == Some(&job.quality)
        {
            self.pending.remove(&job.page);
        }
        // Si terminó la última franja del frente pero quedan más páginas en cola
        // (p. ej. tras avanzar rápido con flechas en presentación), seguimos
        // repintando hasta vaciar la cola en vez de quedar en blanco esperando input.
        if more || !self.upload_queue.is_empty() {
            self.request_scroll_aware_repaint(ctx);
        }
    }

    /// Pasada rápida para lo visible ya; pasada nítida cuando el usuario se detiene.
    ///
    /// `target` es el desplazamiento al que se dirige la vista en este fotograma
    /// (un salto o el avance de la rueda); si es `None`, se usa el visible.
    pub(super) fn request_visible_pages(&mut self, target: Option<egui::Vec2>) {
        if self.total_pages == 0 || self.page_sizes.len() != self.total_pages {
            return;
        }
        self.ensure_row_layout();

        let viewport = self.viewport_height.max(200.0);
        let offset = target.unwrap_or(self.scroll_offset).y.max(0.0);
        let Some(visible_rows) = self.row_layout.visible_rows(offset, offset + viewport) else {
            return;
        };
        let first = self.row_pages(*visible_rows.start()).0;
        let (last_left, last_right) = self.row_pages(*visible_rows.end());
        let last = last_right.unwrap_or(last_left);

        // Prefetch direccional según la velocidad del resorte: cuando se baja o
        // sube deprisa, adelantamos 2 páginas extra en el sentido de la marcha.
        let vel = self.scroll_spring.velocity_y();
        let lead_back = if vel < -900.0 { 2 } else { 1 };
        let lead_fwd = if vel > 900.0 { 2 } else { 1 };

        let keep_min = first.saturating_sub(3);
        let keep_max = (last + 3).min(self.total_pages - 1);
        let from = first.saturating_sub(lead_back);
        let to = (last + lead_fwd).min(self.total_pages - 1);
        let split_ranges = self.same_doc_split_ranges();
        let (vis_min, vis_max) = match split_ranges {
            Some((_, _, sf, st)) => (from.min(sf), to.max(st)),
            None => (from, to),
        };
        let in_keep = |page: usize| {
            (keep_min..=keep_max).contains(&page)
                || split_ranges
                    .is_some_and(|(sk_min, sk_max, _, _)| (sk_min..=sk_max).contains(&page))
        };

        // Publicar el rango ANTES de encolar: el worker lo usa para descartar.
        self.visible_range
            .store(pack_range(vis_min, vis_max), Ordering::Relaxed);

        self.page_views.retain(|&page, _| in_keep(page));
        self.pending.retain(|&page, _| in_keep(page));

        // El texto y los objetos de las hojas visibles se piden tambien.
        for page in from..=to {
            self.queue_text(page);
            self.request_page_objects(page);
        }
        if let Some((_, _, sf, st)) = split_ranges {
            for page in sf..=st {
                self.queue_text(page);
            }
        }

        // Se descartan las páginas más lejanas hasta caber en el presupuesto.
        // Las visibles y las vecinas pedidas (`vis_min..=vis_max`) se quedan: expulsar
        // una vecina hacía que se volviera a pedir y a subir en bucle.
        let views: Vec<(usize, usize)> = self
            .page_views
            .iter()
            .map(|(&page, view)| (page, Self::view_pixels(view)))
            .collect();
        let pixel_budget = adaptive_cache_pixel_budget(
            self.pixels_per_point,
            self.viewport_width,
            self.viewport_height,
        );
        let protected = if let Some((_, _, sf, st)) = split_ranges {
            // En vista dividida del mismo PDF protegemos también las páginas visibles
            // del panel derecho para que no se expulsen mutuamente.
            let mut protected_views = Vec::new();
            for page in plan_evictions(
                &views,
                from..=to,
                first..=last,
                pixel_budget,
                MIN_CACHED_PAGES,
            ) {
                if !(sf..=st).contains(&page) {
                    protected_views.push(page);
                }
            }
            protected_views
        } else {
            plan_evictions(
                &views,
                from..=to,
                first..=last,
                pixel_budget,
                MIN_CACHED_PAGES,
            )
        };
        for page in protected {
            self.page_views.remove(&page);
            self.page_color_samples.remove(&page);
        }

        // Si las visibles ya llenan el presupuesto, las vecinas no se piden:
        // solo servirían para subirse y volver a expulsarse una y otra vez.
        let visible_pixels: usize = self
            .page_views
            .iter()
            .filter(|entry| (first..=last).contains(entry.0))
            .map(|(_, view)| Self::view_pixels(view))
            .sum();
        let prefetch_allowed = visible_pixels <= pixel_budget;

        let idle = self.last_interaction.elapsed() >= SHARP_DELAY;
        let generation = self.generation;
        let mut wanted: Vec<(usize, usize, RenderQuality)> = Vec::new(); // (prioridad, página, calidad)
        let queued: HashSet<usize> = self.upload_queue.iter().map(|job| job.page).collect();

        let mut push_wanted = |page: usize, is_visible: bool, anchor: usize| {
            if !is_visible && !prefetch_allowed {
                return;
            }
            let view_state = self.page_views.get(&page);
            let has_fresh_complete =
                view_state.is_some_and(|view| view.generation == generation && view.complete);
            let is_fast = view_state.is_some_and(|view| view.quality == RenderQuality::Fast);
            if let Some(quality) = next_render_quality(
                has_fresh_complete,
                is_fast,
                idle,
                self.pending.get(&page).copied(),
                queued.contains(&page),
            ) && !wanted.iter().any(|(_, p, _)| *p == page)
            {
                wanted.push((page.abs_diff(anchor), page, quality));
            }
        };

        for page in from..=to {
            push_wanted(page, (first..=last).contains(&page), self.current_page);
        }
        if let Some((_, _, sf, st)) = split_ranges {
            for page in sf..=st {
                push_wanted(page, true, self.split.current_page);
            }
        }

        // La página actual primero: es la que el usuario está leyendo.
        wanted.sort_by_key(|(priority, _, _)| *priority);

        for (_, page, quality) in wanted {
            let page_zoom = if !self.presentation_mode
                && !self.book_mode
                && let Some(&size) = self.page_sizes.get(page)
                && super::tiles::should_use_tiles(
                    size,
                    self.zoom,
                    self.pixels_per_point,
                    self.view_rotation_steps,
                ) {
                super::tiles::base_layer_zoom(size, self.zoom, self.pixels_per_point)
            } else {
                self.zoom
            };
            let _ = self.requests.send(RenderRequest::Render {
                page,
                zoom: page_zoom,
                pixels_per_point: self.pixels_per_point,
                theme: self.page_theme,
                preserve_images: self.preserve_images_for_theme(self.page_theme),
                quality,
                rotation_quarter_turns: self.view_rotation_steps,
                generation,
            });
            self.pending.insert(page, quality);
        }

        self.request_visible_tiles(first, last, generation);
    }

    /// Solicita *tiles* `512×512` a escala física 1:1 para las hojas visibles
    /// que superen [`woffices_pdf::TILE_ACTIVATE_PIXELS`].
    fn request_visible_tiles(&mut self, first: usize, last: usize, generation: u64) {
        if self.presentation_mode || self.book_mode {
            self.tile_cache.clear();
            return;
        }
        // Durante un zoom progresivo mantenemos escalando suavemente los tiles y
        // la capa base actuales sin descartarlos ni re-pedirlos hasta que se asiente.
        if self.zoom_settle_deadline.is_some() {
            return;
        }
        let any_tiled = (first..=last).any(|page| {
            self.page_sizes.get(page).is_some_and(|&size| {
                super::tiles::should_use_tiles(
                    size,
                    self.zoom,
                    self.pixels_per_point,
                    self.view_rotation_steps,
                )
            })
        });
        if !any_tiled {
            self.tile_cache.clear();
            return;
        }

        let ppp = self.pixels_per_point.clamp(0.5, 4.0);
        let zoom = self.zoom.clamp(0.25, 4.0);
        self.tile_cache.sync_context(generation, self.zoom, ppp);
        let tick = self.tile_cache.next_tick();
        let preserve_images = self.preserve_images_for_theme(self.page_theme);
        let mut in_flight = self.tile_cache.pending.len();

        for page in first..=last {
            if self.tile_cache.is_skipped(page) {
                continue;
            }
            let Some(&size) = self.page_sizes.get(page) else {
                continue;
            };
            if !super::tiles::should_use_tiles(size, zoom, ppp, self.view_rotation_steps) {
                continue;
            }
            let Some(&(_, page_rect)) = self.edit_page_rects.iter().find(|(p, _)| *p == page)
            else {
                continue;
            };
            let inter = page_rect.intersect(self.canvas_rect);
            if !inter.is_positive() {
                continue;
            }
            let scale = zoom * ppp;
            let full_w = (size.x.max(1.0) * scale).round().max(1.0) as u32;
            let full_h = (size.y.max(1.0) * scale).round().max(1.0) as u32;
            let sx = full_w as f32 / page_rect.width().max(1.0);
            let sy = full_h as f32 / page_rect.height().max(1.0);
            let vis = super::tiles::plan_visible_tiles(
                full_w,
                full_h,
                (inter.min.x - page_rect.min.x) * sx,
                (inter.min.y - page_rect.min.y) * sy,
                (inter.max.x - page_rect.min.x) * sx,
                (inter.max.y - page_rect.min.y) * sy,
                woffices_pdf::TILE_SIZE_PX,
                1,
            );
            for rect in vis {
                if self.tile_cache.touch_if_present(page, rect, tick)
                    || self.tile_cache.pending.contains(&(page, rect))
                {
                    continue;
                }
                if in_flight >= super::tiles::MAX_TILES_IN_FLIGHT {
                    return;
                }
                let _ = self.requests.send(RenderRequest::RenderTile {
                    page,
                    rect,
                    zoom: self.zoom,
                    pixels_per_point: ppp,
                    theme: self.page_theme,
                    preserve_images,
                    rotation_quarter_turns: self.view_rotation_steps,
                    generation,
                });
                self.tile_cache.pending.insert((page, rect));
                in_flight += 1;
            }
        }
    }

    /// Pide la página actual y precarga la siguiente a calidad nítida para el
    /// modo presentación (`F5`), sin alterar el zoom guardado del lector.
    pub(super) fn request_presentation_page(&mut self, presentation_zoom: f32) {
        if self.total_pages == 0 || self.page_sizes.len() != self.total_pages {
            return;
        }
        let current = self.current_page.min(self.total_pages - 1);
        let next = (current + 1).min(self.total_pages - 1);
        let keep_min = current.saturating_sub(1);
        let keep_max = next;

        self.visible_range
            .store(pack_range(current, next), Ordering::Relaxed);
        let fallback_page = self.presentation_last_page;
        self.page_views.retain(|&page, _| {
            (keep_min..=keep_max).contains(&page) || fallback_page == Some(page)
        });
        self.pending
            .retain(|&page, _| (keep_min..=keep_max).contains(&page));

        let generation = self.generation;
        let queued: HashSet<usize> = self.upload_queue.iter().map(|job| job.page).collect();
        let targets = if next > current {
            [Some(current), Some(next)]
        } else {
            [Some(current), None]
        };

        for page in targets.into_iter().flatten() {
            let ready_sharp = self.page_views.get(&page).is_some_and(|view| {
                view.generation == generation
                    && view.complete
                    && view.quality == RenderQuality::Sharp
                    && (view.render_zoom - presentation_zoom).abs() < 0.02
            });
            if ready_sharp
                || self.pending.get(&page) == Some(&RenderQuality::Sharp)
                || queued.contains(&page)
            {
                continue;
            }
            let _ = self.requests.send(RenderRequest::Render {
                page,
                zoom: presentation_zoom,
                pixels_per_point: self.pixels_per_point,
                theme: self.page_theme,
                preserve_images: self.preserve_images_for_theme(self.page_theme),
                quality: RenderQuality::Sharp,
                rotation_quarter_turns: self.view_rotation_steps,
                generation,
            });
            self.pending.insert(page, RenderQuality::Sharp);
        }
    }
    /// Rango de páginas válidas `(keep_min, keep_max, priority)` en Modo libro.
    pub(super) fn book_keep_window(&self) -> Option<(usize, usize, usize)> {
        if self.total_pages == 0 {
            return None;
        }
        let spread_count =
            woffices_ui::book_spread_count(self.total_pages, self.book_standalone_cover);
        if spread_count == 0 {
            return None;
        }
        let idx = woffices_ui::book_page_spread(
            self.current_page,
            self.total_pages,
            self.book_standalone_cover,
        );
        let cur = woffices_ui::book_spread_pages(idx, self.total_pages, self.book_standalone_cover);
        let prev = woffices_ui::book_spread_pages(
            idx.saturating_sub(1),
            self.total_pages,
            self.book_standalone_cover,
        );
        let next = woffices_ui::book_spread_pages(
            (idx + 1).min(spread_count - 1),
            self.total_pages,
            self.book_standalone_cover,
        );
        let keep_min = prev.first_page().or_else(|| cur.first_page())?;
        let keep_max = next.last_page().or_else(|| cur.last_page())?;
        let priority = cur.first_page()?;
        Some((keep_min, keep_max, priority))
    }

    /// Pide en calidad nítida el pliego actual (prioritario) y precarga los
    /// pliegos vecinos dentro de un presupuesto máximo de 3 pliegos (≤ 6 hojas).
    pub(super) fn request_book_spread(&mut self, book_zoom: f32) {
        if self.total_pages == 0 || self.page_sizes.len() != self.total_pages {
            return;
        }
        let Some((keep_min, keep_max, _)) = self.book_keep_window() else {
            return;
        };
        let spread_count =
            woffices_ui::book_spread_count(self.total_pages, self.book_standalone_cover);
        let idx = woffices_ui::book_page_spread(
            self.current_page,
            self.total_pages,
            self.book_standalone_cover,
        );
        let cur = woffices_ui::book_spread_pages(idx, self.total_pages, self.book_standalone_cover);
        let next = (idx + 1 < spread_count).then(|| {
            woffices_ui::book_spread_pages(idx + 1, self.total_pages, self.book_standalone_cover)
        });
        let prev = (idx > 0).then(|| {
            woffices_ui::book_spread_pages(idx - 1, self.total_pages, self.book_standalone_cover)
        });

        self.visible_range.store(
            pack_range(cur.first_page().unwrap_or(0), cur.last_page().unwrap_or(0)),
            Ordering::Relaxed,
        );
        self.page_views
            .retain(|&page, _| (keep_min..=keep_max).contains(&page));
        self.pending
            .retain(|&page, _| (keep_min..=keep_max).contains(&page));

        let generation = self.generation;
        let queued: HashSet<usize> = self.upload_queue.iter().map(|job| job.page).collect();
        let mut targets: Vec<usize> = Vec::with_capacity(6);
        for spread in [Some(cur), next, prev].into_iter().flatten() {
            for page in [spread.left, spread.right].into_iter().flatten() {
                if !targets.contains(&page) {
                    targets.push(page);
                }
            }
        }
        for page in targets {
            let ready_sharp = self.page_views.get(&page).is_some_and(|view| {
                view.generation == generation
                    && view.complete
                    && view.quality == RenderQuality::Sharp
                    && (view.render_zoom - book_zoom).abs() < 0.02
            });
            if ready_sharp
                || self.pending.get(&page) == Some(&RenderQuality::Sharp)
                || queued.contains(&page)
            {
                continue;
            }
            let _ = self.requests.send(RenderRequest::Render {
                page,
                zoom: book_zoom,
                pixels_per_point: self.pixels_per_point,
                theme: self.page_theme,
                preserve_images: self.preserve_images_for_theme(self.page_theme),
                quality: RenderQuality::Sharp,
                rotation_quarter_turns: self.view_rotation_steps,
                generation,
            });
            self.pending.insert(page, RenderQuality::Sharp);
        }
    }
}

/// Descarta subidas obsoletas (otra generación o fuera de la ventana activa) y
/// prioriza `priority_page` si el frente aún no ha subido franjas.
pub(super) fn prune_and_prioritize_window(
    queue: &mut std::collections::VecDeque<super::PendingUpload>,
    pending: &mut rustc_hash::FxHashMap<usize, RenderQuality>,
    generation: u64,
    window: Option<(usize, usize, usize)>,
) {
    queue.retain(|job| {
        let out_of_window = window
            .is_some_and(|(keep_min, keep_max, _)| job.page < keep_min || job.page > keep_max);
        let stale = job.generation != generation || out_of_window;
        if stale && pending.get(&job.page) == Some(&job.quality) {
            pending.remove(&job.page);
        }
        !stale
    });

    if let Some((_, _, priority_page)) = window
        && queue
            .front()
            .is_some_and(|job| job.next == 0 && job.page != priority_page)
        && let Some(pos) = queue.iter().position(|job| job.page == priority_page)
        && let Some(job) = queue.remove(pos)
    {
        queue.push_front(job);
    }
}

/// Decide la calidad que conviene solicitar para una página.
///
/// Cuando el usuario ya está quieto (`idle = true`), pide [`RenderQuality::Sharp`]
/// directamente en vez de pasar primero por [`RenderQuality::Fast`] y mostrar un
/// destello borroso de 160 ms.
pub(super) fn next_render_quality(
    has_fresh_complete: bool,
    is_fast: bool,
    idle: bool,
    pending: Option<RenderQuality>,
    queued: bool,
) -> Option<RenderQuality> {
    if queued {
        return None;
    }
    if !has_fresh_complete {
        let desired = if idle {
            RenderQuality::Sharp
        } else {
            RenderQuality::Fast
        };
        if pending == Some(desired) || pending == Some(RenderQuality::Sharp) {
            return None;
        }
        return Some(desired);
    }
    if is_fast && idle && pending.is_none() {
        return Some(RenderQuality::Sharp);
    }
    None
}

/// Descarta subidas obsoletas (otra generación o fuera de la ventana de
/// presentación) y prioriza la página actual si el frente aún no ha subido franjas.
pub(super) fn prune_and_prioritize_uploads(
    queue: &mut std::collections::VecDeque<super::PendingUpload>,
    pending: &mut rustc_hash::FxHashMap<usize, RenderQuality>,
    generation: u64,
    presentation_current: Option<usize>,
) {
    prune_and_prioritize_window(
        queue,
        pending,
        generation,
        presentation_current.map(|c| (c.saturating_sub(1), c.saturating_add(1), c)),
    );
}

/// Elige la diapositiva a pintar en presentación (`F5`), conservando la última
/// completa mientras la actual aún se está renderizando para evitar parpadeos.
pub(super) fn resolve_presentation_slide_index(
    current_page: usize,
    current_complete: bool,
    last_complete_page: Option<usize>,
    fallback_complete: bool,
) -> (usize, Option<usize>) {
    if current_complete {
        return (current_page, Some(current_page));
    }
    if let Some(prev) = last_complete_page
        && fallback_complete
    {
        return (prev, Some(prev));
    }
    (current_page, last_complete_page)
}

#[cfg(test)]
mod tests {
    use super::{next_render_quality, resolve_presentation_slide_index};
    use woffices_core::RenderQuality;

    #[test]
    fn idle_missing_page_requests_sharp_directly_while_scrolling_uses_fast() {
        assert_eq!(
            next_render_quality(false, false, true, None, false),
            Some(RenderQuality::Sharp)
        );
        assert_eq!(
            next_render_quality(false, false, false, None, false),
            Some(RenderQuality::Fast)
        );
        // No degrada una pasada Sharp en vuelo al volver a desplazarse.
        assert_eq!(
            next_render_quality(false, false, false, Some(RenderQuality::Sharp), false),
            None
        );
        // Si estaba en vuelo una Fast y el usuario se detuvo, pide Sharp.
        assert_eq!(
            next_render_quality(false, false, true, Some(RenderQuality::Fast), false),
            Some(RenderQuality::Sharp)
        );
        // Si ya está lista y nítida, o en cola de subida, no repite peticiones.
        assert_eq!(next_render_quality(true, false, true, None, false), None);
        assert_eq!(
            next_render_quality(true, true, true, None, false),
            Some(RenderQuality::Sharp)
        );
        assert_eq!(next_render_quality(false, false, true, None, true), None);
    }

    #[test]
    fn resolve_presentation_slide_keeps_previous_complete_frame_until_ready() {
        // La actual ya está completa: muestra la actual y actualiza el respaldo.
        assert_eq!(
            resolve_presentation_slide_index(5, true, Some(2), true),
            (5, Some(5))
        );
        // Salto rápido 2 -> 50: mientras 50 no está completa, retiene la 2.
        assert_eq!(
            resolve_presentation_slide_index(50, false, Some(2), true),
            (2, Some(2))
        );
        // Sin respaldo válido (primera apertura o caché vacía): cae a la actual.
        assert_eq!(
            resolve_presentation_slide_index(50, false, None, false),
            (50, None)
        );
        assert_eq!(
            resolve_presentation_slide_index(50, false, Some(2), false),
            (50, Some(2))
        );
    }
}
