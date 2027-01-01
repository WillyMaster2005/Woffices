//! Estado, worker PDFium secundario perezoso y sincronización de la vista dividida.
//!
//! Cumple [ADR-0023](../../../../docs/woffices-docs/adr/0023-vista-dividida-lector.md):
//! - En modo «Mismo PDF» reutiliza el worker primario y las cachés ya cargadas.
//! - Solo cuando la ruta derecha difiere de la izquierda se lanza un segundo
//!   proceso hijo `--pdf-worker`, cerrado al instante al salir de la vista dividida.

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use eframe::egui::{self, Vec2};
use rustc_hash::FxHashMap;
use woffices_core::{PageSize, PageText, RenderQuality, TextPoint, TextSelection};
use woffices_pdf::{RenderRequest, RenderResponse, spawn_render_worker_process};
use woffices_ui::reader::{
    OMEGA_NAV, PageBand, PageView, RowLayout, ScrollSpring, TextClick, TextClickKind, TextDrag,
    WheelInput,
};
use woffices_ui::{
    SplitAction, SplitHeaderState, SplitSourceItem, Theme, clamp_split_ratio, render_canvas,
    render_split_divider, render_split_header, render_split_status,
};

use super::reader_render::prune_and_prioritize_uploads;
use super::{
    BAND_PIXELS, MAX_BANDS, MIN_CACHED_PAGES, PendingUpload, SHARP_DELAY, WofficesApp,
    adaptive_cache_pixel_budget, pack_range, plan_evictions,
};

/// Panel que tiene actualmente el foco de lectura/atajos.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum SplitFocus {
    #[default]
    Left,
    Right,
}

/// Proceso hijo `--pdf-worker` secundario, creado de forma perezosa solo en modo 2 PDFs.
pub(super) struct SplitWorker {
    pub(super) requests: Sender<RenderRequest>,
    pub(super) responses: Receiver<RenderResponse>,
    pub(super) current_generation: Arc<AtomicU64>,
    pub(super) visible_range: Arc<AtomicI64>,
    #[allow(dead_code)]
    search_generation: Arc<AtomicU64>,
    pub(super) repaint_ctx: Arc<OnceLock<egui::Context>>,
}

impl SplitWorker {
    pub(super) fn spawn() -> Result<Self, String> {
        let worker_exe = std::env::current_exe()
            .map_err(|e| format!("no se pudo localizar el ejecutable para --pdf-worker: {e}"))?;
        let (requests, request_receiver) = channel();
        let (response_sender, responses) = channel();
        let repaint_ctx: Arc<OnceLock<egui::Context>> = Arc::new(OnceLock::new());
        let worker_resp_tx = {
            let (raw_resp_tx, raw_resp_rx) = channel();
            let wakeup_ctx = Arc::clone(&repaint_ctx);
            let relay_tx = response_sender.clone();
            match std::thread::Builder::new()
                .name("pdf-split-resp-wakeup".to_owned())
                .spawn(move || {
                    while let Ok(resp) = raw_resp_rx.recv() {
                        if relay_tx.send(resp).is_err() {
                            break;
                        }
                        if let Some(ctx) = wakeup_ctx.get() {
                            ctx.request_repaint();
                        }
                    }
                }) {
                Ok(_) => raw_resp_tx,
                Err(_) => response_sender,
            }
        };
        let current_generation = Arc::new(AtomicU64::new(0));
        let visible_range = Arc::new(AtomicI64::new(0));
        let search_generation = Arc::new(AtomicU64::new(0));
        spawn_render_worker_process(
            worker_exe,
            vec!["--pdf-worker".to_owned()],
            request_receiver,
            worker_resp_tx,
            Arc::clone(&current_generation),
            Arc::clone(&visible_range),
            Arc::clone(&search_generation),
        )
        .map_err(|e| e.to_string())?;

        Ok(Self {
            requests,
            responses,
            current_generation,
            visible_range,
            search_generation,
            repaint_ctx,
        })
    }
}

/// Estado completo de un segundo PDF distinto abierto en el panel derecho.
pub(super) struct ExternalSplitDoc {
    pub(super) path: PathBuf,
    pub(super) title: String,
    pub(super) worker: SplitWorker,
    pub(super) generation: u64,
    pub(super) open_generation: u64,
    pub(super) loading: bool,
    pub(super) error: Option<String>,
    pub(super) total_pages: usize,
    pub(super) page_sizes: Vec<Vec2>,
    pub(super) page_views: FxHashMap<usize, PageView>,
    pub(super) page_texts: FxHashMap<usize, PageText>,
    pub(super) texts_pending: HashSet<usize>,
    pub(super) pending: FxHashMap<usize, RenderQuality>,
    pub(super) upload_queue: VecDeque<PendingUpload>,
    pub(super) pending_restore: Option<(usize, f32, f32)>,
    pub(super) zoom_settle_deadline: Option<Instant>,
    pub(super) last_interaction: Instant,
}

impl ExternalSplitDoc {
    fn bump_generation(&mut self) {
        self.generation += 1;
        self.worker
            .current_generation
            .store(self.generation, Ordering::Relaxed);
        self.last_interaction = Instant::now();
    }

    fn invalidate_render_cache(&mut self) {
        self.bump_generation();
        self.pending.clear();
        self.upload_queue.clear();
        for view in self.page_views.values_mut() {
            view.generation = 0;
        }
    }

    fn view_pixels(view: &PageView) -> usize {
        view.bands
            .iter()
            .map(|band| band.texture.size()[0] * band.texture.size()[1])
            .sum()
    }
}

/// Estado del panel derecho de la vista dividida del lector.
pub(super) struct SplitPaneState {
    pub(super) active: bool,
    pub(super) split_ratio: f32,
    pub(super) focus: SplitFocus,
    pub(super) sync_scroll: bool,
    pub(super) sync_delta_y: f32,
    pub(super) last_left_y: f32,
    pub(super) last_right_y: f32,
    pub(super) zoom: f32,
    pub(super) current_page: usize,
    pub(super) scroll_offset: Vec2,
    pub(super) prev_scroll_offset: Vec2,
    pub(super) desired_scroll_offset: Option<Vec2>,
    pub(super) scroll_spring: ScrollSpring,
    pub(super) pending_wheel_events: Vec<(egui::MouseWheelUnit, Vec2)>,
    pub(super) row_layout: RowLayout,
    pub(super) viewport_width: f32,
    pub(super) viewport_height: f32,
    pub(super) canvas_rect: egui::Rect,
    pub(super) page_rects: Vec<(usize, egui::Rect)>,
    pub(super) selection: Option<TextSelection>,
    pub(super) external: Option<ExternalSplitDoc>,
}

impl Default for SplitPaneState {
    fn default() -> Self {
        Self {
            active: false,
            split_ratio: 0.5,
            focus: SplitFocus::Left,
            sync_scroll: false,
            sync_delta_y: 0.0,
            last_left_y: 0.0,
            last_right_y: 0.0,
            zoom: 1.0,
            current_page: 0,
            scroll_offset: Vec2::ZERO,
            prev_scroll_offset: Vec2::ZERO,
            desired_scroll_offset: None,
            scroll_spring: ScrollSpring::new(),
            pending_wheel_events: Vec::new(),
            row_layout: RowLayout::default(),
            viewport_width: 500.0,
            viewport_height: 700.0,
            canvas_rect: egui::Rect::NOTHING,
            page_rects: Vec::new(),
            selection: None,
            external: None,
        }
    }
}

impl SplitPaneState {
    pub(super) fn close(&mut self) {
        self.active = false;
        self.focus = SplitFocus::Left;
        self.sync_scroll = false;
        self.pending_wheel_events.clear();
        self.scroll_spring.stop();
        self.selection = None;
        self.canvas_rect = egui::Rect::NOTHING;
        self.page_rects.clear();
        self.external = None;
    }

    pub(super) fn reset_view(&mut self, page: usize, zoom: f32, scroll: Vec2) {
        self.current_page = page;
        self.zoom = zoom.clamp(0.25, 4.0);
        self.scroll_offset = scroll;
        self.prev_scroll_offset = scroll;
        self.desired_scroll_offset = Some(scroll);
        self.scroll_spring.stop();
        self.row_layout.invalidate();
        self.selection = None;
    }
}

/// Calcula el desfase vertical inicial `right_y - left_y` al activar sincronización.
pub(super) fn compute_sync_delta(left_y: f32, right_y: f32) -> f32 {
    if left_y.is_finite() && right_y.is_finite() {
        right_y - left_y
    } else {
        0.0
    }
}

/// Determina qué panel debe seguir al otro cuando `sync_scroll` está activo.
///
/// Devuelve `Some((mover_derecho, nueva_y))` únicamente si el panel emisor se
/// movió `> 0.5 px` desde el último fotograma y el seguidor necesita corregirse.
pub(super) fn next_sync_scroll(
    left_y: f32,
    right_y: f32,
    last_left_y: f32,
    last_right_y: f32,
    sync_delta_y: f32,
    left_max_y: f32,
    right_max_y: f32,
) -> Option<(bool, f32)> {
    let left_delta = (left_y - last_left_y).abs();
    let right_delta = (right_y - last_right_y).abs();
    if left_delta <= 0.5 && right_delta <= 0.5 {
        return None;
    }
    if left_delta >= right_delta {
        let target = (left_y + sync_delta_y).clamp(0.0, right_max_y.max(0.0));
        ((target - right_y).abs() > 0.5).then_some((true, target))
    } else {
        let target = (right_y - sync_delta_y).clamp(0.0, left_max_y.max(0.0));
        ((target - left_y).abs() > 0.5).then_some((false, target))
    }
}

fn display_title_for_path(path: &Path) -> String {
    path.file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("PDF")
        .to_owned()
}

fn clamp_pane_offset(layout: &RowLayout, viewport_w: f32, viewport_h: f32, pos: Vec2) -> Vec2 {
    let max_y = (layout.total_height() - viewport_h).max(0.0);
    let max_x = (layout.max_width() + 36.0 - viewport_w).max(0.0);
    egui::vec2(pos.x.clamp(0.0, max_x), pos.y.clamp(0.0, max_y))
}

fn pane_page_top(layout: &RowLayout, page: usize) -> f32 {
    if page == 0 {
        0.0
    } else {
        (layout.row_top(page) - 12.0).max(0.0)
    }
}

impl WofficesApp {
    /// Calcula el zoom ajustado al semi-ancho cuando una página recortaría al abrir Vista dividida.
    fn split_half_fit_zoom(&self, page_index: usize, current_zoom: f32) -> f32 {
        let Some(size) = self.page_sizes.get(page_index) else {
            return current_zoom;
        };
        let half_w = (self.viewport_width * self.split.split_ratio).max(200.0);
        let avail = (half_w - 56.0).max(160.0);
        if size.x * current_zoom > avail {
            (avail / size.x.max(1.0)).clamp(0.25, 4.0)
        } else {
            current_zoom
        }
    }

    /// Alterna la vista dividida del lector (`Ctrl + \`).
    pub(super) fn toggle_split_view(&mut self) {
        if self.total_pages == 0 {
            return;
        }
        if self.edit_mode {
            self.show_toast(
                woffices_ui::tr(
                    "Sal de Editar para abrir Vista dividida",
                    "Exit Edit mode to open Split view",
                )
                .to_owned(),
            );
            return;
        }
        if self.book_mode {
            self.exit_book_mode();
        }
        if self.split.active {
            self.split.close();
            self.split.sync_scroll = false;
            return;
        }
        if self.book_mode {
            self.exit_book_mode();
        }
        let fit_zoom = self.split_half_fit_zoom(self.current_page, self.zoom);
        if (fit_zoom - self.zoom).abs() > 0.01 {
            self.set_zoom(fit_zoom, None);
        }
        self.split.active = true;
        self.split.external = None;
        self.split.focus = SplitFocus::Right;
        self.split
            .reset_view(self.current_page, fit_zoom, self.scroll_offset);
        self.split.last_left_y = self.scroll_offset.y;
        self.split.last_right_y = self.scroll_offset.y;
        self.mark_interacted();
    }

    /// Abre una ruta en el panel derecho (mismo PDF si coincide con el izquierdo).
    pub(super) fn open_path_in_split(&mut self, path: PathBuf, restore: Option<(usize, f32, f32)>) {
        if self.total_pages == 0 {
            self.open_file(&path);
            return;
        }
        if self.edit_mode {
            self.show_toast(
                woffices_ui::tr(
                    "Sal de Editar para abrir Vista dividida",
                    "Exit Edit mode to open Split view",
                )
                .to_owned(),
            );
            return;
        }
        if self.book_mode {
            self.exit_book_mode();
        }
        let same_as_left = self.current_path.as_ref().is_some_and(|left| {
            left.display()
                .to_string()
                .eq_ignore_ascii_case(&path.display().to_string())
        });
        if same_as_left {
            let was_active = self.split.active;
            self.split.active = true;
            self.split.external = None;
            self.split.focus = SplitFocus::Right;
            if let Some((p, z, y)) = restore {
                self.split
                    .reset_view(p.min(self.total_pages - 1), z, egui::vec2(0.0, y));
            } else {
                let target_zoom = if was_active {
                    self.zoom
                } else {
                    let fit = self.split_half_fit_zoom(self.current_page, self.zoom);
                    if (fit - self.zoom).abs() > 0.01 {
                        self.set_zoom(fit, None);
                    }
                    fit
                };
                self.split
                    .reset_view(self.current_page, target_zoom, self.scroll_offset);
            }
            self.refresh_split_sync_baseline();
            return;
        }
        if !self.split.active {
            let fit = self.split_half_fit_zoom(self.current_page, self.zoom);
            if (fit - self.zoom).abs() > 0.01 {
                self.set_zoom(fit, None);
            }
        }
        self.open_external_in_split(path, restore);
    }

    fn open_external_in_split(&mut self, path: PathBuf, restore: Option<(usize, f32, f32)>) {
        let worker = match SplitWorker::spawn() {
            Ok(worker) => worker,
            Err(err) => {
                self.show_toast(err);
                return;
            }
        };
        let title = self
            .all_documents
            .iter()
            .find(|d| d.path.eq_ignore_ascii_case(&path.display().to_string()))
            .map_or_else(|| display_title_for_path(&path), |d| d.title.clone());
        let ext = ExternalSplitDoc {
            path: path.clone(),
            title,
            worker,
            generation: 1,
            open_generation: 1,
            loading: true,
            error: None,
            total_pages: 0,
            page_sizes: Vec::new(),
            page_views: FxHashMap::default(),
            page_texts: FxHashMap::default(),
            texts_pending: HashSet::new(),
            pending: FxHashMap::default(),
            upload_queue: VecDeque::new(),
            pending_restore: restore,
            zoom_settle_deadline: None,
            last_interaction: Instant::now(),
        };
        ext.worker
            .current_generation
            .store(ext.generation, Ordering::Relaxed);
        let _ = ext.worker.requests.send(RenderRequest::Open {
            path,
            generation: ext.open_generation,
        });
        self.split.active = true;
        self.split.focus = SplitFocus::Right;
        self.split.reset_view(0, 1.0, Vec2::ZERO);
        self.split.external = Some(ext);
        self.refresh_split_sync_baseline();
    }

    pub(super) fn open_split_file_dialog(&mut self) {
        if self.edit_mode {
            self.show_toast(
                woffices_ui::tr(
                    "Sal de Editar para abrir Vista dividida",
                    "Exit Edit mode to open Split view",
                )
                .to_owned(),
            );
            return;
        }
        if self.book_mode {
            self.exit_book_mode();
        }
        if let Some(path) = rfd::FileDialog::new()
            .set_title(woffices_ui::tr(
                "Abrir otro PDF en panel derecho",
                "Open another PDF in right pane",
            ))
            .add_filter("PDF", &["pdf"])
            .pick_file()
        {
            self.open_path_in_split(path, None);
        }
    }

    pub(super) fn toggle_split_sync(&mut self) {
        if !self.split.active {
            return;
        }
        self.split.sync_scroll = !self.split.sync_scroll;
        if self.split.sync_scroll {
            self.refresh_split_sync_baseline();
        }
    }

    fn refresh_split_sync_baseline(&mut self) {
        self.split.last_left_y = self.scroll_offset.y;
        self.split.last_right_y = self.split.scroll_offset.y;
        self.split.sync_delta_y =
            compute_sync_delta(self.scroll_offset.y, self.split.scroll_offset.y);
    }

    pub(super) fn swap_split_panes(&mut self) {
        if !self.split.active || self.total_pages == 0 {
            return;
        }
        let left_state = (self.current_page, self.zoom, self.scroll_offset);
        let right_state = (
            self.split.current_page,
            self.split.zoom,
            self.split.scroll_offset,
        );
        self.scroll_spring.stop();
        self.split.scroll_spring.stop();

        if let Some(ext) = self.split.external.as_ref() {
            let Some(left_path) = self.current_path.clone() else {
                return;
            };
            let right_path = ext.path.clone();
            // Si el PDF derecho ya está abierto en una pestaña, activamos esa pestaña
            // en lugar de pisar la pestaña del PDF izquierdo.
            let right_tab_idx = self.tabs.items().iter().position(|tab| {
                tab.path
                    .display()
                    .to_string()
                    .eq_ignore_ascii_case(&right_path.display().to_string())
            });
            if let Some(idx) = right_tab_idx {
                self.tabs.set_active(idx);
            } else {
                self.tabs
                    .replace_active(crate::tabs::Tab::new(right_path.clone()));
            }
            self.persist_tabs();
            self.load_active(
                &right_path,
                Some((right_state.0, right_state.1, right_state.2.y)),
            );
            self.default_zoom_pending = false;
            self.pending_restore = Some((right_state.0, right_state.1, right_state.2.y));
            // Llamamos directo a `open_external_in_split` porque `load_active` acaba de
            // dejar `self.total_pages = 0` mientras el nuevo PDF izquierdo se abre.
            self.open_external_in_split(
                left_path,
                Some((left_state.0, left_state.1, left_state.2.y)),
            );
            self.split.sync_delta_y = -self.split.sync_delta_y;
        } else {
            self.current_page = right_state.0.min(self.total_pages - 1);
            self.zoom = right_state.1.clamp(0.25, 4.0);
            self.scroll_offset = right_state.2;
            self.prev_scroll_offset = right_state.2;
            self.desired_scroll_offset = Some(right_state.2);
            self.row_layout.invalidate();
            self.split.reset_view(
                left_state.0.min(self.total_pages - 1),
                left_state.1,
                left_state.2,
            );
            self.split.sync_delta_y = -self.split.sync_delta_y;
        }
        self.split.last_left_y = self.scroll_offset.y;
        self.split.last_right_y = self.split.scroll_offset.y;
    }

    pub(super) fn set_split_zoom(&mut self, next_zoom: f32, anchor_screen: Option<egui::Pos2>) {
        let next_zoom = next_zoom.clamp(0.25, 4.0);
        let old_zoom = self.split.zoom;
        if (next_zoom - old_zoom).abs() < 0.001 {
            return;
        }
        let ratio = next_zoom / old_zoom.max(0.001);
        let (local_x, local_y) = if let Some(pos) = anchor_screen {
            let local = pos - self.split.canvas_rect.min;
            (
                local.x.clamp(0.0, self.split.viewport_width.max(1.0)),
                local.y.clamp(0.0, self.split.viewport_height.max(1.0)),
            )
        } else {
            (
                self.split.viewport_width * 0.5,
                self.split.viewport_height * 0.5,
            )
        };
        if let Some(ext) = &self.split.external {
            self.split
                .row_layout
                .ensure(&ext.page_sizes, ext.total_pages, old_zoom, false);
        } else {
            self.split
                .row_layout
                .ensure(&self.page_sizes, self.total_pages, old_zoom, false);
        }
        let base_scroll = self
            .split
            .desired_scroll_offset
            .unwrap_or(self.split.scroll_offset);
        let next_scroll_x = self.split.row_layout.anchor_scroll_x(
            base_scroll.x,
            local_x,
            self.split.viewport_width,
            old_zoom,
            next_zoom,
        );
        let next_scroll_y =
            self.split
                .row_layout
                .anchor_scroll_y(base_scroll.y, local_y, old_zoom, next_zoom);
        self.split.zoom = next_zoom;
        if let Some(ext) = &self.split.external {
            self.split
                .row_layout
                .ensure(&ext.page_sizes, ext.total_pages, next_zoom, false);
        } else {
            self.split
                .row_layout
                .ensure(&self.page_sizes, self.total_pages, next_zoom, false);
        }
        let max_x = (self.split.row_layout.max_width() + 36.0 - self.split.viewport_width).max(0.0);
        let max_y = (self.split.row_layout.total_height() - self.split.viewport_height).max(0.0);
        self.split.desired_scroll_offset = Some(egui::vec2(
            next_scroll_x.clamp(0.0, max_x),
            next_scroll_y.clamp(0.0, max_y),
        ));
        if let Some(ext) = self.split.external.as_mut() {
            for (&page, view) in &mut ext.page_views {
                if let Some(size) = ext.page_sizes.get(page) {
                    view.display_size = *size * next_zoom;
                }
                for band in &mut view.bands {
                    band.height *= ratio;
                }
            }
            ext.zoom_settle_deadline = Some(Instant::now() + Duration::from_millis(140));
            ext.last_interaction = Instant::now();
        }
    }

    pub(super) fn split_total_pages(&self) -> usize {
        if let Some(ext) = &self.split.external {
            ext.total_pages
        } else {
            self.total_pages
        }
    }

    pub(super) fn goto_split_page(&mut self, page: usize) {
        let total = self.split_total_pages();
        if page >= total {
            return;
        }
        self.split.current_page = page;
        let target_y = pane_page_top(&self.split.row_layout, page);
        let target = clamp_pane_offset(
            &self.split.row_layout,
            self.split.viewport_width,
            self.split.viewport_height,
            egui::vec2(self.split.scroll_offset.x, target_y),
        );
        self.split.scroll_spring.glide_to(target, OMEGA_NAV);
        if let Some(ext) = self.split.external.as_mut() {
            ext.last_interaction = Instant::now();
        } else {
            self.mark_interacted();
        }
    }

    pub(super) fn fit_split_width(&mut self) {
        let page_sizes = if let Some(ext) = &self.split.external {
            &ext.page_sizes
        } else {
            &self.page_sizes
        };
        let Some(size) = page_sizes.get(self.split.current_page) else {
            return;
        };
        let avail = (self.split.viewport_width - 56.0).max(160.0);
        self.set_split_zoom(avail / size.x.max(1.0), None);
    }

    pub(super) fn drain_split_responses(&mut self, ctx: &egui::Context) {
        let Some(ext) = self.split.external.as_mut() else {
            return;
        };
        let _ = ext.worker.repaint_ctx.get_or_init(|| ctx.clone());
        let mut need_repaint = false;
        while let Ok(resp) = ext.worker.responses.try_recv() {
            match resp {
                RenderResponse::Opened { generation, info }
                    if generation == ext.open_generation =>
                {
                    ext.total_pages = info.total_pages;
                    ext.page_sizes = info
                        .page_sizes
                        .into_iter()
                        .map(|s: PageSize| Vec2::new(s.width, s.height))
                        .collect();
                    ext.loading = false;
                    ext.error = None;
                    ext.page_views.clear();
                    ext.page_texts.clear();
                    ext.pending.clear();
                    ext.upload_queue.clear();
                    ext.texts_pending.clear();
                    if let Some((p, z, y)) = ext.pending_restore.take() {
                        let clamped_p = p.min(ext.total_pages.saturating_sub(1));
                        self.split.current_page = clamped_p;
                        self.split.zoom = if z.is_finite() {
                            z.clamp(0.25, 4.0)
                        } else {
                            1.0
                        };
                        let scroll = egui::vec2(0.0, y.max(0.0));
                        self.split.scroll_offset = scroll;
                        self.split.prev_scroll_offset = scroll;
                        self.split.desired_scroll_offset = Some(scroll);
                    } else {
                        self.split.current_page = 0;
                        self.split.scroll_offset = Vec2::ZERO;
                        self.split.prev_scroll_offset = Vec2::ZERO;
                        self.split.desired_scroll_offset = Some(Vec2::ZERO);
                    }
                    self.split.row_layout.invalidate();
                    need_repaint = true;
                }
                RenderResponse::Rendered {
                    generation,
                    page,
                    quality,
                    data,
                } if generation == ext.generation => {
                    if quality == RenderQuality::Fast
                        && ext.page_views.get(&page).is_some_and(|v| {
                            v.generation == generation && v.quality == RenderQuality::Sharp
                        })
                    {
                        if ext.pending.get(&page) == Some(&quality) {
                            ext.pending.remove(&page);
                        }
                        continue;
                    }
                    let pixels = data.image.width * data.image.height;
                    let bands = pixels.div_ceil(BAND_PIXELS).clamp(1, MAX_BANDS);
                    ext.upload_queue.push_back(PendingUpload {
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
                    need_repaint = true;
                }
                RenderResponse::Text {
                    generation,
                    page,
                    text,
                } => {
                    ext.texts_pending.remove(&page);
                    if generation == ext.generation {
                        ext.page_texts.insert(page, text);
                    }
                }
                RenderResponse::Cancelled {
                    generation,
                    page,
                    quality,
                } if generation == ext.generation => {
                    if ext.pending.get(&page) == Some(&quality) {
                        ext.pending.remove(&page);
                    }
                    need_repaint = true;
                }
                RenderResponse::Error {
                    generation,
                    message,
                } if (ext.loading && generation == ext.open_generation)
                    || (!ext.loading && generation == ext.generation) =>
                {
                    ext.loading = false;
                    ext.error = Some(message);
                    need_repaint = true;
                }
                _ => {}
            }
        }
        if need_repaint {
            if self.split.scroll_spring.is_active() {
                woffices_ui::request_smooth_repaint(ctx, self.update_started_at);
            } else {
                ctx.request_repaint();
            }
        }
    }

    pub(super) fn upload_split_pending_bands(&mut self, ctx: &egui::Context) {
        let Some(ext) = self.split.external.as_mut() else {
            return;
        };
        prune_and_prioritize_uploads(
            &mut ext.upload_queue,
            &mut ext.pending,
            ext.generation,
            None,
        );
        let mut finished = false;
        let mut more = false;
        if let Some(job) = ext.upload_queue.front_mut() {
            let superseded = job.quality == RenderQuality::Fast
                && ext.page_views.get(&job.page).is_some_and(|v| {
                    v.generation == ext.generation && v.quality == RenderQuality::Sharp
                });
            let width = job.data.width;
            let total_rows = job.data.height;
            if superseded || width == 0 || total_rows == 0 {
                finished = true;
            } else {
                let display_size = ext.page_sizes.get(job.page).map_or_else(
                    || Vec2::new(job.display_width, job.display_height),
                    |s| *s * self.split.zoom,
                );
                let rows = total_rows.div_ceil(job.bands).max(1);
                let start = job.next * rows;
                let end = (start + rows).min(total_rows);
                let band_height = display_size.y * (end - start) as f32 / total_rows as f32;
                let slice = &job.data.rgba[start * width * 4..end * width * 4];
                let image = egui::ColorImage::from_rgba_premultiplied([width, end - start], slice);
                let texture = ctx.load_texture(
                    format!("split_pdf_page_{}_b{}", job.page, job.next),
                    image,
                    egui::TextureOptions::LINEAR,
                );
                let has_view = ext.page_views.contains_key(&job.page);
                job.uploaded.push(PageBand {
                    texture,
                    height: band_height,
                });
                job.next += 1;
                let render_zoom = ext.page_sizes.get(job.page).map_or(self.split.zoom, |s| {
                    let base_area = s.x * s.y;
                    let render_area = job.display_width * job.display_height;
                    if base_area > 0.0 && render_area > 0.0 {
                        (render_area / base_area).sqrt()
                    } else {
                        self.split.zoom
                    }
                });
                if job.next >= job.bands {
                    finished = true;
                    let bands = std::mem::take(&mut job.uploaded);
                    ext.page_views.insert(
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
                    ext.page_views.insert(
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
            && let Some(job) = ext.upload_queue.pop_front()
            && ext.pending.get(&job.page) == Some(&job.quality)
        {
            ext.pending.remove(&job.page);
        }
        if more || !ext.upload_queue.is_empty() {
            if self.split.scroll_spring.is_active() {
                woffices_ui::request_smooth_repaint(ctx, self.update_started_at);
            } else {
                ctx.request_repaint();
            }
        }
    }

    pub(super) fn invalidate_split_theme_cache(&mut self) {
        if let Some(ext) = self.split.external.as_mut() {
            ext.invalidate_render_cache();
        }
    }

    /// Devuelve el rango `(keep_min..=keep_max, from..=to)` que necesita el panel
    /// derecho cuando comparte el documento con el panel izquierdo.
    pub(super) fn same_doc_split_ranges(&mut self) -> Option<(usize, usize, usize, usize)> {
        if !self.split.active || self.split.external.is_some() || self.total_pages == 0 {
            return None;
        }
        self.split
            .row_layout
            .ensure(&self.page_sizes, self.total_pages, self.split.zoom, false);
        let viewport = self.split.viewport_height.max(200.0);
        let offset = self
            .split
            .desired_scroll_offset
            .unwrap_or(self.split.scroll_offset)
            .y
            .max(0.0);
        let visible = self
            .split
            .row_layout
            .visible_rows(offset, offset + viewport)?;
        let first = *visible.start();
        let last = *visible.end();
        let keep_min = first.saturating_sub(2);
        let keep_max = (last + 2).min(self.total_pages - 1);
        let from = first.saturating_sub(1);
        let to = (last + 1).min(self.total_pages - 1);
        Some((keep_min, keep_max, from, to))
    }

    fn request_external_split_visible_pages(&mut self, target: Option<Vec2>) {
        let preserve_images = self.preserve_images_for_theme(self.page_theme);
        let Some(ext) = self.split.external.as_mut() else {
            return;
        };
        if ext.total_pages == 0 || ext.page_sizes.len() != ext.total_pages {
            return;
        }
        self.split
            .row_layout
            .ensure(&ext.page_sizes, ext.total_pages, self.split.zoom, false);
        let viewport = self.split.viewport_height.max(200.0);
        let offset = target.unwrap_or(self.split.scroll_offset).y.max(0.0);
        let Some(visible) = self
            .split
            .row_layout
            .visible_rows(offset, offset + viewport)
        else {
            return;
        };
        let first = *visible.start();
        let last = *visible.end();
        let keep_min = first.saturating_sub(2);
        let keep_max = (last + 2).min(ext.total_pages - 1);
        let from = first.saturating_sub(1);
        let to = (last + 1).min(ext.total_pages - 1);

        ext.worker
            .visible_range
            .store(pack_range(from, to), Ordering::Relaxed);
        ext.page_views
            .retain(|&p, _| (keep_min..=keep_max).contains(&p));
        ext.pending
            .retain(|&p, _| (keep_min..=keep_max).contains(&p));

        let views: Vec<(usize, usize)> = ext
            .page_views
            .iter()
            .map(|(&p, v)| (p, ExternalSplitDoc::view_pixels(v)))
            .collect();
        let budget = adaptive_cache_pixel_budget(
            self.pixels_per_point,
            self.split.viewport_width,
            self.split.viewport_height,
        );
        for page in plan_evictions(&views, from..=to, first..=last, budget, MIN_CACHED_PAGES) {
            ext.page_views.remove(&page);
        }

        let idle = ext.last_interaction.elapsed() >= SHARP_DELAY;
        let generation = ext.generation;
        let queued: HashSet<usize> = ext.upload_queue.iter().map(|j| j.page).collect();

        for page in from..=to {
            if !ext.page_texts.contains_key(&page) && !ext.texts_pending.contains(&page) {
                ext.texts_pending.insert(page);
                let _ = ext
                    .worker
                    .requests
                    .send(RenderRequest::Text { page, generation });
            }
            let view_state = ext.page_views.get(&page);
            let has_fresh_complete =
                view_state.is_some_and(|v| v.generation == generation && v.complete);
            let is_fast = view_state.is_some_and(|v| v.quality == RenderQuality::Fast);
            if let Some(quality) = super::reader_render::next_render_quality(
                has_fresh_complete,
                is_fast,
                idle,
                ext.pending.get(&page).copied(),
                queued.contains(&page),
            ) {
                let _ = ext.worker.requests.send(RenderRequest::Render {
                    page,
                    zoom: self.split.zoom,
                    pixels_per_point: self.pixels_per_point,
                    theme: self.page_theme,
                    preserve_images,
                    quality,
                    rotation_quarter_turns: 0,
                    generation,
                });
                ext.pending.insert(page, quality);
            }
        }
    }

    pub(super) fn step_split_wheel_scroll(&mut self, ctx: &egui::Context) -> Option<Vec2> {
        let events = std::mem::take(&mut self.split.pending_wheel_events);
        let max_y = (self.split.row_layout.total_height() - self.split.viewport_height).max(0.0);
        let max_x = (self.split.row_layout.max_width() + 36.0 - self.split.viewport_width).max(0.0);
        let now_secs = ctx.input(|i| i.time);
        if !events.is_empty() {
            self.split.focus = SplitFocus::Right;
            for (unit, delta) in events {
                if delta == Vec2::ZERO {
                    continue;
                }
                self.split.scroll_spring.push_wheel_event(
                    self.split.scroll_offset,
                    WheelInput {
                        unit,
                        delta,
                        viewport_height: self.split.viewport_height,
                        wheel_scroll_lines: self.wheel_scroll_lines,
                        now_secs,
                    },
                    |pos| egui::vec2(pos.x.clamp(0.0, max_x), pos.y.clamp(0.0, max_y)),
                );
            }
            woffices_ui::theme::note_external_scroll(ctx);
            if let Some(ext) = self.split.external.as_mut() {
                ext.last_interaction = Instant::now();
            } else {
                self.mark_interacted();
            }
        }
        let dt = ctx.input(|i| i.stable_dt);
        let next = self.split.scroll_spring.step(
            self.split.scroll_offset,
            dt,
            self.pixels_per_point,
            Theme::reduce_motion(),
            |pos| egui::vec2(pos.x.clamp(0.0, max_x), pos.y.clamp(0.0, max_y)),
        );
        if self.split.scroll_spring.is_active() {
            woffices_ui::theme::note_external_scroll(ctx);
            woffices_ui::request_smooth_repaint(ctx, self.update_started_at);
        }
        next
    }

    pub(super) fn apply_split_sync_scroll(&mut self) {
        if !self.split.active || !self.split.sync_scroll {
            return;
        }
        let left_max_y = (self.row_layout.total_height() - self.viewport_height).max(0.0);
        let right_max_y =
            (self.split.row_layout.total_height() - self.split.viewport_height).max(0.0);
        if let Some((move_right, target_y)) = next_sync_scroll(
            self.scroll_offset.y,
            self.split.scroll_offset.y,
            self.split.last_left_y,
            self.split.last_right_y,
            self.split.sync_delta_y,
            left_max_y,
            right_max_y,
        ) {
            if move_right {
                self.split.scroll_spring.stop();
                self.split.desired_scroll_offset =
                    Some(egui::vec2(self.split.scroll_offset.x, target_y));
                self.split.scroll_offset.y = target_y;
            } else {
                self.scroll_spring.stop();
                self.desired_scroll_offset = Some(egui::vec2(self.scroll_offset.x, target_y));
                self.scroll_offset.y = target_y;
            }
        }
        self.split.last_left_y = self.scroll_offset.y;
        self.split.last_right_y = self.split.scroll_offset.y;
    }

    pub(super) fn copy_split_selection(&mut self, ctx: &egui::Context) {
        let Some(selection) = self.split.selection else {
            return;
        };
        let texts = if let Some(ext) = &self.split.external {
            &ext.page_texts
        } else {
            &self.page_texts
        };
        let (start, end) = selection.ordered();
        let mut parts: Vec<String> = Vec::new();
        for page in start.page..=end.page {
            let Some(text) = texts.get(&page) else {
                continue;
            };
            let Some((from, to)) = selection.range_in(page, text.chars.len()) else {
                continue;
            };
            let part = text.text_between(from, to);
            if !part.trim().is_empty() {
                parts.push(part);
            }
        }
        if !parts.is_empty() {
            ctx.copy_text(parts.join("\n"));
            self.show_toast(woffices_ui::tr("Texto copiado", "Text copied"));
        }
    }

    pub(super) fn render_split_right_pane(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if let Some(deadline) = self
            .split
            .external
            .as_ref()
            .and_then(|e| e.zoom_settle_deadline)
        {
            let now = Instant::now();
            if now >= deadline {
                if let Some(ext) = self.split.external.as_mut() {
                    ext.zoom_settle_deadline = None;
                    ext.invalidate_render_cache();
                }
            } else {
                ctx.request_repaint_after(deadline.saturating_duration_since(now));
            }
        }

        let current_path_str = self
            .current_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let active_right_str = self
            .split
            .external
            .as_ref()
            .map(|e| e.path.display().to_string());

        let tab_entries: Vec<(String, String, bool)> = self
            .tabs
            .items()
            .iter()
            .filter_map(|tab| {
                let p = tab.path.display().to_string();
                if p.eq_ignore_ascii_case(&current_path_str) {
                    return None;
                }
                let active = active_right_str
                    .as_deref()
                    .is_some_and(|cur| cur.eq_ignore_ascii_case(&p));
                let title = self
                    .all_documents
                    .iter()
                    .find(|doc| doc.path.eq_ignore_ascii_case(&p))
                    .map(|doc| woffices_ui::clean_display_title(&doc.title).to_owned())
                    .unwrap_or_else(|| woffices_ui::clean_display_title(&tab.title()).to_owned());
                Some((title, p, active))
            })
            .collect();
        let recent_entries: Vec<(String, String, bool)> = self
            .all_documents
            .iter()
            .filter(|doc| {
                !doc.path.eq_ignore_ascii_case(&current_path_str)
                    && !tab_entries
                        .iter()
                        .any(|(_, tp, _)| tp.eq_ignore_ascii_case(&doc.path))
            })
            .take(6)
            .map(|doc| {
                let active = active_right_str
                    .as_deref()
                    .is_some_and(|cur| cur.eq_ignore_ascii_case(&doc.path));
                (doc.title.clone(), doc.path.clone(), active)
            })
            .collect();

        let tabs_ui: Vec<SplitSourceItem<'_>> = tab_entries
            .iter()
            .map(|(title, path, active)| SplitSourceItem {
                id: path.as_str(),
                title: title.as_str(),
                path: path.as_str(),
                active: *active,
            })
            .collect();
        let recents_ui: Vec<SplitSourceItem<'_>> = recent_entries
            .iter()
            .map(|(title, path, active)| SplitSourceItem {
                id: path.as_str(),
                title: title.as_str(),
                path: path.as_str(),
                active: *active,
            })
            .collect();

        let (title, same_doc, total_pages, loading, error) = match &self.split.external {
            Some(ext) => (
                ext.title.clone(),
                false,
                ext.total_pages,
                ext.loading,
                ext.error.clone(),
            ),
            None => (
                woffices_ui::tr("Mismo PDF", "Same PDF").to_owned(),
                true,
                self.total_pages,
                false,
                None,
            ),
        };

        let header_action = render_split_header(
            ui,
            SplitHeaderState {
                title: &title,
                same_document: same_doc,
                current_page: self.split.current_page,
                total_pages,
                zoom: self.split.zoom,
                sync_scroll: self.split.sync_scroll,
                focused: self.split.focus == SplitFocus::Right,
                loading,
                error: error.as_deref(),
            },
            &tabs_ui,
            &recents_ui,
        );

        let body_rect = ui.available_rect_before_wrap();
        if ui.input(|i| i.pointer.any_pressed())
            && let Some(pos) = ui.input(|i| i.pointer.interact_pos())
            && body_rect.contains(pos)
            && !ctx
                .layer_id_at(pos)
                .is_some_and(|layer| layer.order != egui::Order::Background)
        {
            self.split.focus = SplitFocus::Right;
        }

        if let Some(ext) = &self.split.external {
            self.split
                .row_layout
                .ensure(&ext.page_sizes, ext.total_pages, self.split.zoom, false);
        } else {
            self.split.row_layout.ensure(
                &self.page_sizes,
                self.total_pages,
                self.split.zoom,
                false,
            );
        }

        let scroll_to = self.split.desired_scroll_offset.take();
        if scroll_to.is_some() {
            self.split.scroll_spring.stop();
        }
        let animated = self.step_split_wheel_scroll(&ctx);
        let target_scroll = scroll_to.or(animated);

        if self.split.external.is_some() {
            self.request_external_split_visible_pages(target_scroll);
        }

        if total_pages > 0 {
            let (sizes, views, texts) = match &self.split.external {
                Some(ext) => (&ext.page_sizes, &ext.page_views, &ext.page_texts),
                None => (&self.page_sizes, &self.page_views, &self.page_texts),
            };
            let empty_objs = FxHashMap::default();
            let empty_imgs = FxHashMap::default();
            let empty_previews = FxHashMap::default();
            let empty_fonts = FxHashMap::default();
            let empty_blocks = FxHashMap::default();
            let output = ui
                .push_id("split_right_canvas", |ui| {
                    let empty_tiles = FxHashMap::default();
                    let split_zooming = self
                        .split
                        .external
                        .as_ref()
                        .is_some_and(|ext| ext.zoom_settle_deadline.is_some());
                    render_canvas(
                        ui,
                        woffices_ui::CanvasDocument {
                            layout: &self.split.row_layout,
                            page_sizes: sizes,
                            zoom: self.split.zoom,
                            views,
                            tiles: &empty_tiles,
                            zooming: split_zooming,
                            texts,
                            total_pages,
                            page_theme: self.page_theme,
                        },
                        woffices_ui::CanvasInteraction {
                            selection: self.split.selection,
                            object_selections: &empty_objs,
                            object_marquee: None,
                            find_hits: &[],
                            find_active: None,
                            scroll_to_offset: target_scroll,
                            scroll_top: target_scroll.unwrap_or(self.split.scroll_offset),
                            viewport: egui::vec2(
                                self.split.viewport_width,
                                self.split.viewport_height,
                            ),
                            scroll_velocity: self.split.scroll_spring.velocity_y(),
                        },
                        woffices_ui::CanvasEditState {
                            overlays: &[],
                            ids: &[],
                            selected_id: None,
                            selected_ids: &[],
                            active_text_box_id: None,
                            show_content_borders: false,
                            detected_blocks: &empty_blocks,
                            hovered_block: None,
                            image_textures: &empty_imgs,
                            preview_textures: &empty_previews,
                            live_font_keys: &empty_fonts,
                            snap_guides: &[],
                            edit_marquee: None,
                        },
                    )
                })
                .inner;
            self.split.scroll_offset = output.scroll_offset;
            self.split.prev_scroll_offset = output.scroll_offset;
            self.split.viewport_width = output.viewport_width;
            self.split.viewport_height = output.viewport_height;
            self.split.page_rects = output.page_rects;
            self.split.canvas_rect = body_rect;
            if scroll_to.is_none() && self.split.row_layout.row_count() > 0 {
                self.split.current_page = self
                    .split
                    .row_layout
                    .row_at_y(self.split.scroll_offset.y + 4.0)
                    .min(total_pages - 1);
            }
            if let Some(drag) = output.text_drag {
                self.handle_split_text_drag(drag);
            }
            if let Some(click) = output.text_click {
                self.handle_split_text_click(click);
            }
        } else {
            self.split.canvas_rect = body_rect;
            render_split_status(ui, loading, error.as_deref());
        }

        if let Some(action) = header_action {
            self.handle_split_action(action);
        }
    }

    fn handle_split_action(&mut self, action: SplitAction) {
        match action {
            SplitAction::SelectSameDocument => {
                if let Some(path) = self.current_path.clone() {
                    self.open_path_in_split(path, None);
                }
            }
            SplitAction::SelectDocument(path) => self.open_path_in_split(PathBuf::from(path), None),
            SplitAction::BrowseFile => self.open_split_file_dialog(),
            SplitAction::PrevPage => {
                if self.split.current_page > 0 {
                    self.goto_split_page(self.split.current_page - 1);
                }
            }
            SplitAction::NextPage => {
                let next = self.split.current_page + 1;
                if next < self.split_total_pages() {
                    self.goto_split_page(next);
                }
            }
            SplitAction::ZoomIn => self.set_split_zoom(self.split.zoom + 0.15, None),
            SplitAction::ZoomOut => self.set_split_zoom(self.split.zoom - 0.15, None),
            SplitAction::ResetZoom => self.set_split_zoom(1.0, None),
            SplitAction::FitWidth => self.fit_split_width(),
            SplitAction::ToggleSync => self.toggle_split_sync(),
            SplitAction::SwapPanes => self.swap_split_panes(),
            SplitAction::Close => self.split.close(),
        }
    }

    fn handle_split_text_drag(&mut self, drag: TextDrag) {
        let texts = if let Some(ext) = &self.split.external {
            &ext.page_texts
        } else {
            &self.page_texts
        };
        let Some(index) = texts
            .get(&drag.page)
            .and_then(|text| text.char_at(drag.position.x, drag.position.y))
        else {
            return;
        };
        let point = TextPoint::new(drag.page, index);
        if drag.started || self.split.selection.is_none() {
            self.split.selection = Some(TextSelection {
                anchor: point,
                focus: point,
            });
        } else if let Some(selection) = &mut self.split.selection {
            selection.focus = point;
        }
    }

    fn handle_split_text_click(&mut self, click: TextClick) {
        let texts = if let Some(ext) = &self.split.external {
            &ext.page_texts
        } else {
            &self.page_texts
        };
        let Some(text) = texts.get(&click.page) else {
            return;
        };
        let Some(index) = text.char_at(click.position.x, click.position.y) else {
            return;
        };
        let range = match click.kind {
            TextClickKind::Word => text.word_at(index),
            TextClickKind::Line => text.line_at(index),
        };
        if let Some((from, to)) = range {
            self.split.selection = Some(TextSelection {
                anchor: TextPoint::new(click.page, from),
                focus: TextPoint::new(click.page, to),
            });
        }
    }

    /// Reparte el área central entre el panel izquierdo, el divisor y el derecho.
    pub(super) fn split_pane_rects(
        full: egui::Rect,
        ratio: f32,
    ) -> (egui::Rect, egui::Rect, egui::Rect) {
        let clamped = clamp_split_ratio(ratio);
        let div_w = woffices_ui::SPLIT_DIVIDER_HIT_WIDTH;
        let usable = (full.width() - div_w).max(200.0);
        let left_w = (usable * clamped).clamp(100.0, (usable - 100.0).max(100.0));
        let left_rect =
            egui::Rect::from_min_max(full.min, egui::pos2(full.left() + left_w, full.max.y));
        let divider_rect = egui::Rect::from_min_max(
            egui::pos2(left_rect.right(), full.top()),
            egui::pos2(left_rect.right() + div_w, full.max.y),
        );
        let right_rect =
            egui::Rect::from_min_max(egui::pos2(divider_rect.right(), full.top()), full.max);
        (left_rect, divider_rect, right_rect)
    }

    /// Dibuja el divisor arrastrable y actualiza `split.split_ratio`.
    pub(super) fn draw_split_divider(
        &mut self,
        ui: &mut egui::Ui,
        divider_rect: egui::Rect,
        full_rect: egui::Rect,
    ) {
        let (_, next_ratio) =
            render_split_divider(ui, divider_rect, full_rect, self.split.split_ratio);
        self.split.split_ratio = next_ratio;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_scroll_preserves_initial_offset_in_both_directions_and_clamps() {
        let delta = compute_sync_delta(200.0, 800.0);
        assert!((delta - 600.0).abs() < 1e-4);

        // El panel izquierdo baja 150 px: el derecho sube a 950.
        assert_eq!(
            next_sync_scroll(350.0, 800.0, 200.0, 800.0, delta, 2000.0, 2000.0),
            Some((true, 950.0))
        );
        // El panel derecho baja 200 px: el izquierdo baja a 400.
        assert_eq!(
            next_sync_scroll(200.0, 1000.0, 200.0, 800.0, delta, 2000.0, 2000.0),
            Some((false, 400.0))
        );
        // Sin movimiento relevante no genera bucle de retroalimentación.
        assert_eq!(
            next_sync_scroll(200.2, 800.1, 200.0, 800.0, delta, 2000.0, 2000.0),
            None
        );
        // Recorta a 0.0 si el desfase daría negativo.
        assert_eq!(
            next_sync_scroll(200.0, 100.0, 200.0, 800.0, delta, 2000.0, 2000.0),
            Some((false, 0.0))
        );
    }

    #[test]
    fn split_pane_rects_partition_width_without_overlap() {
        let full = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1207.0, 800.0));
        let (left, div, right) = WofficesApp::split_pane_rects(full, 0.5);
        assert!((left.right() - div.left()).abs() < 1e-3);
        assert!((div.right() - right.left()).abs() < 1e-3);
        assert!((right.right() - full.right()).abs() < 1e-3);
        assert!((left.width() - 600.0).abs() < 1e-3);
        assert!((right.width() - 600.0).abs() < 1e-3);
    }

    #[test]
    fn split_state_close_clears_focus_sync_and_external_doc() {
        let mut state = SplitPaneState {
            active: true,
            focus: SplitFocus::Right,
            sync_scroll: true,
            ..SplitPaneState::default()
        };
        state.close();
        assert!(!state.active);
        assert_eq!(state.focus, SplitFocus::Left);
        assert!(!state.sync_scroll);
        assert!(state.external.is_none());
    }
}
