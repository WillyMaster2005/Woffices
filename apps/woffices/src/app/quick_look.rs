//! Controlador de *Quick Look* (`Espacio` en la biblioteca).
//!
//! Usa un proceso hijo `--pdf-worker` perezoso reutilizando [`SplitWorker`]: se
//! crea al abrir la vista rápida y se libera por completo al cerrarla, sin
//! afectar pestañas abiertas, historial reciente ni progreso de lectura.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use eframe::egui::{self, Vec2};
use woffices_core::{DocumentStatus, PageSize, ReaderTheme, RenderQuality};
use woffices_pdf::{RenderRequest, RenderResponse};
use woffices_ui::{QuickLookAction, QuickLookView, quick_look_modal_size, render_quick_look};

use super::split::SplitWorker;
use super::{WofficesApp, pack_range};

/// Enfriamiento mínimo entre pasos de página con rueda del ratón.
const WHEEL_COOLDOWN: Duration = Duration::from_millis(160);

/// Parámetros de renderizado que determinan si una textura precargada sigue vigente.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PageRenderSpec {
    zoom_bits: u32,
    ppp_bits: u32,
    theme: ReaderTheme,
    preserve_images: bool,
}

/// Textura de la página siguiente lista para promoverse con latencia cero.
struct PreloadedPage {
    page: usize,
    spec: PageRenderSpec,
    tex: egui::TextureHandle,
}

/// Estado efímero de la ventana flotante de *Quick Look*.
pub(super) struct QuickLookState {
    doc_id: String,
    path: PathBuf,
    worker: SplitWorker,
    generation: u64,
    open_generation: u64,
    page: usize,
    total_pages: usize,
    page_sizes: Vec<Vec2>,
    loading: bool,
    error: Option<String>,
    texture: Option<(usize, egui::TextureHandle)>,
    requested_page: Option<(usize, PageRenderSpec)>,
    preloaded: Option<PreloadedPage>,
    preload_requested: Option<(usize, PageRenderSpec)>,
    preload_generation: Option<u64>,
    last_wheel: Option<Instant>,
    /// Evita cerrar el modal en el mismo frame en que se abrió con `Espacio`
    /// (o por un clic/tecla ya procesado por la biblioteca).
    opened_this_frame: bool,
}

impl QuickLookState {
    fn clear_page_caches(&mut self) {
        self.texture = None;
        self.requested_page = None;
        self.preloaded = None;
        self.preload_requested = None;
        self.preload_generation = None;
    }
}

impl WofficesApp {
    /// Abre (o actualiza si ya está abierto) *Quick Look* para `id`.
    pub(super) fn open_quick_look(&mut self, id: &str) {
        let Some(record) = self.records.iter().find(|r| r.id == id) else {
            return;
        };
        let path = PathBuf::from(&record.path);
        if record.status == DocumentStatus::Missing || !path.is_file() {
            self.show_toast(woffices_ui::tr(
                "Archivo no encontrado en disco",
                "File not found on disk",
            ));
            return;
        }
        let doc_id = record.id.clone();

        if let Some(state) = self.quick_look.as_mut() {
            state.doc_id = doc_id;
            state.path = path.clone();
            state.generation += 1;
            state.open_generation = state.generation;
            state
                .worker
                .current_generation
                .store(state.generation, Ordering::Relaxed);
            state
                .worker
                .visible_range
                .store(pack_range(0, 0), Ordering::Relaxed);
            state.page = 0;
            state.total_pages = 0;
            state.page_sizes.clear();
            state.loading = true;
            state.error = None;
            state.clear_page_caches();
            let _ = state.worker.requests.send(RenderRequest::Open {
                path,
                generation: state.open_generation,
            });
            return;
        }

        let worker = match SplitWorker::spawn() {
            Ok(worker) => worker,
            Err(err) => {
                self.show_toast(err);
                return;
            }
        };
        let open_generation = 1_u64;
        let generation = 1_u64;
        worker
            .current_generation
            .store(generation, Ordering::Relaxed);
        worker
            .visible_range
            .store(pack_range(0, 0), Ordering::Relaxed);
        let _ = worker.requests.send(RenderRequest::Open {
            path: path.clone(),
            generation: open_generation,
        });
        self.quick_look = Some(QuickLookState {
            doc_id,
            path,
            worker,
            generation,
            open_generation,
            page: 0,
            total_pages: 0,
            page_sizes: Vec::new(),
            loading: true,
            error: None,
            texture: None,
            requested_page: None,
            preloaded: None,
            preload_requested: None,
            preload_generation: None,
            last_wheel: None,
            opened_this_frame: true,
        });
    }

    /// Cierra *Quick Look*, destruyendo su proceso hijo y liberando la textura GPU.
    pub(super) fn close_quick_look(&mut self) {
        self.quick_look = None;
    }

    /// Atiende respuestas del worker, atajos de teclado y dibuja el modal si está abierto.
    pub(super) fn tick_quick_look(&mut self, ctx: &egui::Context) {
        if self.quick_look.is_none() || self.overlays.any_open() {
            return;
        }

        // Si se abrió en este mismo frame (p. ej. con `Espacio` desde la
        // biblioteca), ignorar los eventos de teclado ya consumidos para evitar
        // que se abra y se cierre al instante.
        let just_opened = self
            .quick_look
            .as_mut()
            .is_some_and(|state| std::mem::take(&mut state.opened_this_frame));
        if just_opened {
            ctx.request_repaint();
        }

        // Teclas propias de Quick Look.
        let mut key_action: Option<QuickLookAction> = None;
        let mut wheel_step: isize = 0;
        ctx.input(|input| {
            if !just_opened {
                for event in &input.events {
                    if let egui::Event::Key {
                        key,
                        pressed: true,
                        repeat,
                        modifiers,
                        ..
                    } = event
                        && let Some(action) = quick_look_key_action(*key, *modifiers, *repeat)
                    {
                        key_action = Some(action);
                    }
                }
            }
            for event in &input.events {
                if let egui::Event::MouseWheel { delta, .. } = event
                    && delta.y != 0.0
                {
                    wheel_step = if delta.y < 0.0 { 1 } else { -1 };
                }
            }
        });

        let mut close_now = false;
        let mut open_target: Option<(PathBuf, usize)> = None;
        let mut copy_target: Option<(PathBuf, usize)> = None;
        let mut details_id: Option<String> = None;
        let mut doc_step: isize = 0;

        let ppp = ctx.pixels_per_point().max(1.0);
        let stage_size = quick_look_modal_size(ctx.screen_rect().size()) - Vec2::new(40.0, 128.0);
        let page_theme = self.page_theme;
        let preserve_images = self.preserve_images_for_theme(page_theme);

        let Some(state) = self.quick_look.as_mut() else {
            return;
        };
        let _ = state.worker.repaint_ctx.get_or_init(|| ctx.clone());

        // Drenar respuestas del proceso hijo secundario.
        while let Ok(resp) = state.worker.responses.try_recv() {
            match resp {
                RenderResponse::Opened { generation, info }
                    if generation == state.open_generation =>
                {
                    state.total_pages = info.total_pages;
                    state.page_sizes = info
                        .page_sizes
                        .into_iter()
                        .map(|s: PageSize| Vec2::new(s.width, s.height))
                        .collect();
                    state.page = 0;
                    state.loading = false;
                    state.error = None;
                    state.clear_page_caches();
                }
                RenderResponse::Error { generation, .. }
                    if state.preload_generation == Some(generation) =>
                {
                    // Un fallo en precarga no interrumpe la página visible; si el
                    // usuario avanza a ella, se pedirá normalmente y mostrará el error.
                    state.preload_generation = None;
                }
                RenderResponse::Cancelled { generation, .. }
                    if state.preload_generation == Some(generation) =>
                {
                    state.preload_generation = None;
                }
                RenderResponse::Error {
                    generation,
                    message,
                } if (state.loading && generation == state.open_generation)
                    || (!state.loading && generation == state.generation) =>
                {
                    state.loading = false;
                    state.error = Some(message);
                }
                RenderResponse::Rendered {
                    generation,
                    page,
                    data,
                    ..
                } if state.preload_generation == Some(generation)
                    && state
                        .preload_requested
                        .is_some_and(|(target, _)| target == page) =>
                {
                    if let Some((target, spec)) = state.preload_requested
                        && target == page
                        && data.image.width > 0
                        && data.image.height > 0
                    {
                        let image = egui::ColorImage::from_rgba_premultiplied(
                            [data.image.width, data.image.height],
                            &data.image.rgba,
                        );
                        let tex = ctx.load_texture(
                            format!("quick_look_preload_p{page}"),
                            image,
                            egui::TextureOptions::LINEAR,
                        );
                        state.preloaded = Some(PreloadedPage { page, spec, tex });
                    }
                    state.preload_generation = None;
                }
                RenderResponse::Rendered {
                    generation,
                    page,
                    data,
                    ..
                } if generation == state.generation && page == state.page => {
                    if data.image.width > 0 && data.image.height > 0 {
                        let image = egui::ColorImage::from_rgba_premultiplied(
                            [data.image.width, data.image.height],
                            &data.image.rgba,
                        );
                        let tex = ctx.load_texture(
                            format!("quick_look_p{page}"),
                            image,
                            egui::TextureOptions::LINEAR,
                        );
                        state.texture = Some((page, tex));
                    }
                    state.loading = false;
                }
                _ => {}
            }
        }

        // Promover precarga o pedir render nítido de la página visible cuando falte o cambie.
        if state.total_pages > 0 && state.error.is_none() {
            let size = state
                .page_sizes
                .get(state.page)
                .copied()
                .unwrap_or(Vec2::new(612.0, 792.0));
            let zoom = quick_look_page_zoom(stage_size, size);
            let spec = PageRenderSpec {
                zoom_bits: zoom.to_bits(),
                ppp_bits: ppp.to_bits(),
                theme: page_theme,
                preserve_images,
            };

            match resolve_current_page_action(
                state.page,
                spec,
                state.requested_page,
                state.preloaded.as_ref().map(|p| (p.page, p.spec)),
                state.preload_requested,
                state.preload_generation,
            ) {
                CurrentPageAction::Keep => {}
                CurrentPageAction::PromotePreloaded => {
                    if let Some(preloaded) = state.preloaded.take() {
                        state.texture = Some((preloaded.page, preloaded.tex));
                        state.requested_page = Some((state.page, spec));
                        state.preload_requested = None;
                        state.preload_generation = None;
                        state.loading = false;
                    }
                }
                CurrentPageAction::AdoptInFlight(in_flight_gen) => {
                    state.generation = in_flight_gen;
                    state.requested_page = Some((state.page, spec));
                    state.preload_requested = None;
                    state.preload_generation = None;
                    state
                        .worker
                        .visible_range
                        .store(pack_range(state.page, state.page), Ordering::Relaxed);
                }
                CurrentPageAction::RequestRender => {
                    state.generation += 1;
                    state.preload_generation = None;
                    state.preload_requested = None;
                    state
                        .worker
                        .current_generation
                        .store(state.generation, Ordering::Relaxed);
                    state
                        .worker
                        .visible_range
                        .store(pack_range(state.page, state.page), Ordering::Relaxed);
                    let _ = state.worker.requests.send(RenderRequest::Render {
                        page: state.page,
                        zoom,
                        pixels_per_point: ppp,
                        theme: page_theme,
                        preserve_images,
                        quality: RenderQuality::Sharp,
                        rotation_quarter_turns: 0,
                        generation: state.generation,
                    });
                    state.requested_page = Some((state.page, spec));
                }
            }

            // Cuando la página actual ya está lista en GPU, precargar `page + 1` en segundo plano.
            let current_ready = state
                .texture
                .as_ref()
                .is_some_and(|(p, _)| *p == state.page)
                && state.requested_page == Some((state.page, spec));
            if current_ready
                && let Some(next_page) = next_preload_page(state.page, state.total_pages)
            {
                let next_size = state
                    .page_sizes
                    .get(next_page)
                    .copied()
                    .unwrap_or(Vec2::new(612.0, 792.0));
                let next_zoom = quick_look_page_zoom(stage_size, next_size);
                let next_spec = PageRenderSpec {
                    zoom_bits: next_zoom.to_bits(),
                    ppp_bits: ppp.to_bits(),
                    theme: page_theme,
                    preserve_images,
                };
                let already_cached = state
                    .preloaded
                    .as_ref()
                    .is_some_and(|p| p.page == next_page && p.spec == next_spec);
                let already_requested = state.preload_requested == Some((next_page, next_spec));
                if !already_cached && !already_requested {
                    state.generation += 1;
                    let preload_gen = state.generation;
                    state
                        .worker
                        .current_generation
                        .store(preload_gen, Ordering::Relaxed);
                    state
                        .worker
                        .visible_range
                        .store(pack_range(state.page, next_page), Ordering::Relaxed);
                    let _ = state.worker.requests.send(RenderRequest::Render {
                        page: next_page,
                        zoom: next_zoom,
                        pixels_per_point: ppp,
                        theme: page_theme,
                        preserve_images,
                        quality: RenderQuality::Sharp,
                        rotation_quarter_turns: 0,
                        generation: preload_gen,
                    });
                    state.preload_requested = Some((next_page, next_spec));
                    state.preload_generation = Some(preload_gen);
                }
            }
        }

        let Some(doc_index) = self.visible_indices.iter().position(|&idx| {
            self.all_documents
                .get(idx)
                .is_some_and(|d| d.id == state.doc_id)
        }) else {
            self.close_quick_look();
            return;
        };
        let Some(&doc_pos) = self.visible_indices.get(doc_index) else {
            self.close_quick_look();
            return;
        };
        let Some(doc) = self.all_documents.get(doc_pos) else {
            self.close_quick_look();
            return;
        };
        let page_size = state
            .page_sizes
            .get(state.page)
            .copied()
            .unwrap_or(Vec2::new(612.0, 792.0));
        let tex_id = state
            .texture
            .as_ref()
            .filter(|(p, _)| *p == state.page)
            .map(|(_, tex)| tex.id());

        let ui_action = render_quick_look(
            ctx,
            QuickLookView {
                doc,
                doc_index,
                doc_count: self.visible_indices.len(),
                page: state.page,
                total_pages: state.total_pages,
                loading: state.loading,
                error: state.error.as_deref(),
                page_texture: tex_id,
                page_size,
                page_theme,
            },
        );

        let effective = ui_action.or(key_action);
        if wheel_step != 0 && effective.is_none() {
            let ready = state
                .last_wheel
                .is_none_or(|last| last.elapsed() >= WHEEL_COOLDOWN);
            if ready {
                state.last_wheel = Some(Instant::now());
                step_page(state, wheel_step);
                ctx.request_repaint();
            }
        }

        match effective {
            Some(QuickLookAction::Close) => close_now = true,
            Some(QuickLookAction::PrevPage) => {
                step_page(state, -1);
                ctx.request_repaint();
            }
            Some(QuickLookAction::NextPage) => {
                step_page(state, 1);
                ctx.request_repaint();
            }
            Some(QuickLookAction::JumpToPage(target)) => {
                if jump_to_page(&mut state.page, state.total_pages, target) {
                    ctx.request_repaint();
                }
            }
            Some(QuickLookAction::PrevDoc) => doc_step = -1,
            Some(QuickLookAction::NextDoc) => doc_step = 1,
            Some(QuickLookAction::OpenInTab) => {
                open_target = Some((state.path.clone(), state.page));
            }
            Some(QuickLookAction::CopyLink) => {
                copy_target = Some((state.path.clone(), state.page));
            }
            Some(QuickLookAction::ShowDetails) => {
                details_id = Some(state.doc_id.clone());
            }
            None => {}
        }

        if close_now {
            self.close_quick_look();
        } else if let Some((path, page)) = open_target {
            self.close_quick_look();
            self.open_in_new_tab_at(path, Some(page));
        } else if let Some((path, page)) = copy_target {
            if let Some(uri) = crate::platform::build_deep_link_uri(&path, page) {
                ctx.copy_text(uri);
                let one_based = page.saturating_add(1);
                self.show_toast(if woffices_ui::is_english() {
                    format!("Link copied (p. {one_based})")
                } else {
                    format!("Enlace copiado (pág. {one_based})")
                });
            }
        } else if let Some(id) = details_id {
            self.close_quick_look();
            self.library_view.selection = vec![id];
        } else if doc_step != 0 {
            let next_id = next_visible_id(
                &self.all_documents,
                &self.visible_indices,
                doc_index,
                doc_step,
            );
            if let Some(id) = next_id {
                self.open_quick_look(&id);
                ctx.request_repaint();
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CurrentPageAction {
    Keep,
    PromotePreloaded,
    AdoptInFlight(u64),
    RequestRender,
}

fn quick_look_page_zoom(stage_size: Vec2, page_size: Vec2) -> f32 {
    if page_size.x > 0.0 && page_size.y > 0.0 {
        (stage_size.x.max(120.0) / page_size.x)
            .min(stage_size.y.max(120.0) / page_size.y)
            .clamp(0.25, 2.5)
    } else {
        1.0
    }
}

const fn next_preload_page(current_page: usize, total_pages: usize) -> Option<usize> {
    let next = current_page.saturating_add(1);
    if next < total_pages { Some(next) } else { None }
}

fn resolve_current_page_action(
    page: usize,
    spec: PageRenderSpec,
    requested_page: Option<(usize, PageRenderSpec)>,
    preloaded: Option<(usize, PageRenderSpec)>,
    preload_requested: Option<(usize, PageRenderSpec)>,
    preload_generation: Option<u64>,
) -> CurrentPageAction {
    if requested_page == Some((page, spec)) {
        return CurrentPageAction::Keep;
    }
    if preloaded == Some((page, spec)) {
        return CurrentPageAction::PromotePreloaded;
    }
    if preload_requested == Some((page, spec))
        && let Some(in_flight_gen) = preload_generation
    {
        return CurrentPageAction::AdoptInFlight(in_flight_gen);
    }
    CurrentPageAction::RequestRender
}

fn step_page(state: &mut QuickLookState, delta: isize) {
    if state.total_pages == 0 {
        return;
    }
    let max_page = state.total_pages - 1;
    let next = if delta >= 0 {
        state
            .page
            .saturating_add(delta.unsigned_abs())
            .min(max_page)
    } else {
        state.page.saturating_sub(delta.unsigned_abs())
    };
    if next != state.page {
        state.page = next;
    }
}

fn jump_to_page(current: &mut usize, total_pages: usize, target: usize) -> bool {
    if total_pages == 0 {
        return false;
    }
    let clamped = target.min(total_pages - 1);
    if clamped == *current {
        return false;
    }
    *current = clamped;
    true
}

fn next_visible_id(
    all_documents: &[woffices_ui::LibraryDocument],
    visible_indices: &[usize],
    current_index: usize,
    delta: isize,
) -> Option<String> {
    if visible_indices.is_empty() {
        return None;
    }
    let next = if delta >= 0 {
        current_index
            .saturating_add(delta.unsigned_abs())
            .min(visible_indices.len() - 1)
    } else {
        current_index.saturating_sub(delta.unsigned_abs())
    };
    (next != current_index)
        .then(|| {
            visible_indices
                .get(next)
                .and_then(|&idx| all_documents.get(idx))
        })
        .flatten()
        .map(|doc| doc.id.clone())
}

fn quick_look_key_action(
    key: egui::Key,
    modifiers: egui::Modifiers,
    repeat: bool,
) -> Option<QuickLookAction> {
    if key == egui::Key::Escape {
        return (!repeat).then_some(QuickLookAction::Close);
    }
    if modifiers.ctrl || modifiers.alt {
        return None;
    }
    match key {
        egui::Key::Space => (!repeat).then_some(QuickLookAction::Close),
        egui::Key::Enter => (!repeat).then_some(QuickLookAction::OpenInTab),
        egui::Key::ArrowRight | egui::Key::PageDown => Some(QuickLookAction::NextPage),
        egui::Key::ArrowLeft | egui::Key::PageUp => Some(QuickLookAction::PrevPage),
        egui::Key::ArrowDown => Some(QuickLookAction::NextDoc),
        egui::Key::ArrowUp => Some(QuickLookAction::PrevDoc),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_look_key_action_ignores_repeat_for_close_and_open_but_keeps_navigation() {
        let plain = egui::Modifiers::NONE;
        assert_eq!(
            quick_look_key_action(egui::Key::Space, plain, false),
            Some(QuickLookAction::Close)
        );
        assert_eq!(quick_look_key_action(egui::Key::Space, plain, true), None);
        assert_eq!(
            quick_look_key_action(egui::Key::Escape, plain, false),
            Some(QuickLookAction::Close)
        );
        assert_eq!(quick_look_key_action(egui::Key::Escape, plain, true), None);
        assert_eq!(
            quick_look_key_action(egui::Key::Enter, plain, false),
            Some(QuickLookAction::OpenInTab)
        );
        assert_eq!(quick_look_key_action(egui::Key::Enter, plain, true), None);
        assert_eq!(
            quick_look_key_action(egui::Key::ArrowRight, plain, true),
            Some(QuickLookAction::NextPage)
        );
        assert_eq!(
            quick_look_key_action(egui::Key::ArrowDown, plain, true),
            Some(QuickLookAction::NextDoc)
        );
    }

    #[test]
    fn jump_to_page_clamps_bounds_and_skips_noop() {
        let mut page = 0;
        assert!(!jump_to_page(&mut page, 0, 5));
        assert_eq!(page, 0);
        assert!(jump_to_page(&mut page, 10, 99));
        assert_eq!(page, 9);
        assert!(!jump_to_page(&mut page, 10, 9));
        assert!(jump_to_page(&mut page, 10, 3));
        assert_eq!(page, 3);
    }

    #[test]
    fn preload_resolution_promotes_ready_adopts_in_flight_and_ignores_stale_spec() {
        let spec_a = PageRenderSpec {
            zoom_bits: 1.0_f32.to_bits(),
            ppp_bits: 1.0_f32.to_bits(),
            theme: ReaderTheme::Light,
            preserve_images: false,
        };
        let spec_b = PageRenderSpec {
            theme: ReaderTheme::DarkSoft,
            ..spec_a
        };

        assert_eq!(next_preload_page(0, 0), None);
        assert_eq!(next_preload_page(0, 1), None);
        assert_eq!(next_preload_page(0, 3), Some(1));
        assert_eq!(next_preload_page(2, 3), None);

        assert_eq!(
            resolve_current_page_action(1, spec_a, Some((1, spec_a)), None, None, None),
            CurrentPageAction::Keep
        );
        assert_eq!(
            resolve_current_page_action(
                1,
                spec_a,
                Some((0, spec_a)),
                Some((1, spec_a)),
                Some((1, spec_a)),
                None,
            ),
            CurrentPageAction::PromotePreloaded
        );
        assert_eq!(
            resolve_current_page_action(
                1,
                spec_a,
                Some((0, spec_a)),
                None,
                Some((1, spec_a)),
                Some(7),
            ),
            CurrentPageAction::AdoptInFlight(7)
        );
        // Si cambió el tema o el zoom, se descarta la precarga y se vuelve a pedir.
        assert_eq!(
            resolve_current_page_action(
                1,
                spec_b,
                Some((0, spec_a)),
                Some((1, spec_a)),
                Some((1, spec_a)),
                Some(7),
            ),
            CurrentPageAction::RequestRender
        );
    }
}
