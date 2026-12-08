use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Vec2};

use crate::color_filter::PageTheme;
use crate::engine::{
    spawn_render_worker, PdfEngine, RenderQuality, RenderRequest, RenderResponse,
};
use crate::theme::ImpeccableTheme;
use crate::ui::canvas::{render_canvas, CanvasOutput, PageView, PAGE_GAP};
use crate::ui::empty_state::render_empty_state;
use crate::ui::sidebar::render_sidebar;
use crate::ui::toolbar::{render_toolbar, ToolbarAction, PAGE_INPUT_ID};

const MAX_CACHED_PAGES: usize = 24;
/// Espera antes de sustituir la pasada rápida por la nítida.
const SHARP_DELAY: Duration = Duration::from_millis(160);

/// Empaqueta `(primera, última)` página visible en un `AtomicI64`.
fn pack_range(first: usize, last: usize) -> i64 {
    ((first as i64) << 32) | (last as i64 & 0xffff_ffff)
}

pub struct PdfViewerApp {
    requests: Sender<RenderRequest>,
    responses: Receiver<RenderResponse>,
    /// Espejos de los átomos compartidos con el hilo de render.
    current_generation: Arc<AtomicU64>,
    visible_range: Arc<AtomicI64>,
    init_error: Option<String>,
    error_message: Option<String>,
    current_path: Option<PathBuf>,
    current_page: usize,
    total_pages: usize,
    page_sizes: Vec<Vec2>,
    zoom: f32,
    page_theme: PageTheme,
    sidebar_open: bool,
    page_views: HashMap<usize, PageView>,
    /// Calidad pendiente por página (solo una a la vez para evitar carreras).
    pending: HashMap<usize, RenderQuality>,
    page_input: String,
    generation: u64,
    is_loading: bool,
    scroll_offset: f32,
    prev_scroll_offset: f32,
    viewport_height: f32,
    viewport_width: f32,
    desired_scroll_offset: Option<f32>,
    last_interaction: Instant,
}

impl Default for PdfViewerApp {
    fn default() -> Self {
        let (requests, request_rx) = channel();
        let (response_tx, responses) = channel();

        let current_generation = Arc::new(AtomicU64::new(0));
        let visible_range = Arc::new(AtomicI64::new(0));

        let mut init_error = None;
        let engine = match PdfEngine::init() {
            Ok(engine) => Some(engine),
            Err(err) => {
                init_error = Some(err);
                None
            }
        };
        spawn_render_worker(
            engine,
            request_rx,
            response_tx,
            Arc::clone(&current_generation),
            Arc::clone(&visible_range),
        );

        Self {
            requests,
            responses,
            current_generation,
            visible_range,
            init_error,
            error_message: None,
            current_path: None,
            current_page: 0,
            total_pages: 0,
            page_sizes: Vec::new(),
            zoom: 1.0,
            page_theme: PageTheme::DarkSoft,
            sidebar_open: false,
            page_views: HashMap::new(),
            pending: HashMap::new(),
            page_input: "1".to_string(),
            generation: 0,
            is_loading: false,
            scroll_offset: 0.0,
            prev_scroll_offset: 0.0,
            viewport_height: 700.0,
            viewport_width: 1000.0,
            desired_scroll_offset: None,
            last_interaction: Instant::now(),
        }
    }
}

impl PdfViewerApp {
    fn bump_generation(&mut self) {
        self.generation += 1;
        self.current_generation
            .store(self.generation, Ordering::Relaxed);
        self.mark_interacted();
    }

    fn mark_interacted(&mut self) {
        self.last_interaction = Instant::now();
    }

    pub fn open_file<P: AsRef<Path>>(&mut self, path: P) {
        self.bump_generation();
        self.page_views.clear();
        self.pending.clear();
        self.visible_range.store(pack_range(0, 0), Ordering::Relaxed);
        self.total_pages = 0;
        self.page_sizes.clear();
        self.current_page = 0;
        self.page_input = "1".to_string();
        self.scroll_offset = 0.0;
        self.prev_scroll_offset = 0.0;
        self.desired_scroll_offset = Some(0.0);
        self.is_loading = true;
        self.error_message = None;
        self.current_path = Some(path.as_ref().to_path_buf());

        let _ = self.requests.send(RenderRequest::Open {
            path: path.as_ref().to_path_buf(),
            generation: self.generation,
        });
    }

    pub fn open_file_dialog(&mut self) {
        let file = rfd::FileDialog::new()
            .add_filter("Documento PDF (*.pdf)", &["pdf"])
            .set_title("Seleccionar documento PDF")
            .pick_file();

        if let Some(path) = file {
            self.open_file(path);
        }
    }

    /// Las texturas siguen en pantalla como marcador de posición, pero se
    /// marcan como obsoletas para que se vuelvan a renderizar progresivamente.
    fn invalidate_render_cache(&mut self) {
        self.bump_generation();
        self.pending.clear();
        for view in self.page_views.values_mut() {
            view.generation = 0;
        }
    }

    fn set_zoom(&mut self, next_zoom: f32) {
        let next_zoom = next_zoom.clamp(0.25, 4.0);
        if (next_zoom - self.zoom).abs() < 0.001 {
            return;
        }

        // Ancla el zoom en el punto visible de la página actual.
        if !self.page_sizes.is_empty() && self.current_page < self.total_pages {
            let anchor = self.current_page;
            let height_before = self.page_sizes[anchor].y * self.zoom;
            let fraction = if height_before > 0.0 {
                ((self.scroll_offset - self.page_top(anchor, self.zoom)) / height_before)
                    .clamp(0.0, 1.0)
            } else {
                0.0
            };
            let top_after = self.page_top(anchor, next_zoom);
            self.desired_scroll_offset =
                Some(top_after + fraction * self.page_sizes[anchor].y * next_zoom);
        }

        self.zoom = next_zoom;
        // Actualizamos el tamaño lógico ya para que el layout no salte; la
        // textura antigua se estira unos milisegundos hasta la pasada rápida.
        for (&page, view) in self.page_views.iter_mut() {
            if let Some(size) = self.page_sizes.get(page) {
                view.display_size = *size * next_zoom;
            }
        }
        self.invalidate_render_cache();
    }

    fn page_top(&self, page: usize, zoom: f32) -> f32 {
        self.page_sizes
            .iter()
            .take(page)
            .map(|size| size.y * zoom + PAGE_GAP)
            .sum()
    }

    fn goto_page(&mut self, page: usize) {
        if page >= self.total_pages {
            return;
        }
        self.current_page = page;
        self.page_input = (page + 1).to_string();
        self.desired_scroll_offset = Some(self.page_top(page, self.zoom));
        self.mark_interacted();
    }

    fn drain_responses(&mut self, ctx: &egui::Context) {
        while let Ok(response) = self.responses.try_recv() {
            match response {
                RenderResponse::Opened { generation, info } if generation == self.generation => {
                    self.total_pages = info.total_pages;
                    self.page_sizes = info
                        .page_sizes
                        .into_iter()
                        .map(|(w, h)| Vec2::new(w, h))
                        .collect();
                    self.current_page = 0;
                    self.page_input = "1".to_string();
                    self.scroll_offset = 0.0;
                    self.prev_scroll_offset = 0.0;
                    self.desired_scroll_offset = Some(0.0);
                    self.is_loading = false;
                    self.error_message = None;
                }
                RenderResponse::Rendered {
                    generation,
                    page,
                    quality,
                    data,
                } if generation == self.generation => {
                    // Una pasada rápida nunca debe pisar una nítida ya lista.
                    if quality == RenderQuality::Fast {
                        if let Some(view) = self.page_views.get(&page) {
                            if view.generation == generation
                                && view.quality == RenderQuality::Sharp
                            {
                                continue;
                            }
                        }
                    }

                    self.pending.remove(&page);
                    let image = egui::ColorImage::from_rgba_unmultiplied(
                        [data.width, data.height],
                        &data.rgba,
                    );
                    let display_size = Vec2::new(data.display_size.0, data.display_size.1);

                    if let Some(view) = self.page_views.get_mut(&page) {
                        view.texture.set(image, egui::TextureOptions::LINEAR);
                        view.display_size = display_size;
                        view.quality = quality;
                        view.generation = generation;
                    } else {
                        let texture = ctx.load_texture(
                            format!("pdf_page_{}", page),
                            image,
                            egui::TextureOptions::LINEAR,
                        );
                        self.page_views.insert(
                            page,
                            PageView {
                                texture,
                                display_size,
                                quality,
                                generation,
                            },
                        );
                    }
                }
                RenderResponse::Cancelled {
                    generation,
                    page,
                    quality,
                } if generation == self.generation => {
                    // El worker la descartó por estar fuera de pantalla.
                    if self.pending.get(&page) == Some(&quality) {
                        self.pending.remove(&page);
                    }
                }
                RenderResponse::Error { generation, message } if generation == self.generation => {
                    self.error_message = Some(message);
                    self.is_loading = false;
                }
                // Respuesta de una generación ya descartada: se ignora.
                _ => {}
            }
        }
    }

    /// Pasada rápida para lo visible ya; pasada nítida cuando el usuario se detiene.
    fn request_visible_pages(&mut self) {
        if self.total_pages == 0 || self.page_sizes.len() != self.total_pages {
            return;
        }

        let viewport = self.viewport_height.max(200.0);
        let offset = self.scroll_offset.max(0.0);
        let mut first = None;
        let mut last = 0usize;
        let mut y = 0.0;

        for page in 0..self.total_pages {
            let height = self.page_sizes[page].y * self.zoom;
            if first.is_none() && y + height >= offset {
                first = Some(page);
            }
            if y <= offset + viewport {
                last = page;
            }
            y += height + PAGE_GAP;
        }

        let first = first.unwrap_or(self.total_pages - 1).min(self.total_pages - 1);
        let keep_min = first.saturating_sub(3);
        let keep_max = (last + 3).min(self.total_pages - 1);
        let from = first.saturating_sub(1);
        let to = (last + 1).min(self.total_pages - 1);

        // Publicar el rango ANTES de encolar: el worker lo usa para descartar.
        self.visible_range
            .store(pack_range(from, to), Ordering::Relaxed);

        self.page_views
            .retain(|&page, _| (keep_min..=keep_max).contains(&page));
        self.pending
            .retain(|&page, _| (keep_min..=keep_max).contains(&page));

        if self.page_views.len() > MAX_CACHED_PAGES {
            let center = (first + last) / 2;
            let mut keys: Vec<usize> = self.page_views.keys().copied().collect();
            keys.sort_by_key(|page| page.abs_diff(center));
            for page in keys.into_iter().skip(MAX_CACHED_PAGES) {
                self.page_views.remove(&page);
            }
        }

        let idle = self.last_interaction.elapsed() >= SHARP_DELAY;
        let generation = self.generation;
        let mut wanted: Vec<(usize, usize, RenderQuality)> = Vec::new(); // (prioridad, página, calidad)

        for page in from..=to {
            let view_state = self.page_views.get(&page);

            let needs_fast = match view_state {
                None => true,
                Some(view) => view.generation != generation,
            };

            if needs_fast {
                if self.pending.get(&page) != Some(&RenderQuality::Fast) {
                    wanted.push((page.abs_diff(self.current_page), page, RenderQuality::Fast));
                }
                continue;
            }

            let is_fast = view_state.is_some_and(|v| v.quality == RenderQuality::Fast);
            if is_fast && idle && !self.pending.contains_key(&page) {
                wanted.push((page.abs_diff(self.current_page), page, RenderQuality::Sharp));
            }
        }

        // La página actual primero: es la que el usuario está leyendo.
        wanted.sort_by_key(|(priority, _, _)| *priority);

        for (_, page, quality) in wanted {
            let _ = self.requests.send(RenderRequest::Render {
                page,
                zoom: self.zoom,
                theme: self.page_theme,
                quality,
                generation,
            });
            self.pending.insert(page, quality);
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let editing_page = ctx.memory(|m| m.focused() == Some(egui::Id::new(PAGE_INPUT_ID)));
        let mut consume_wheel = false;

        ctx.input(|i| {
            if i.modifiers.ctrl && i.key_pressed(egui::Key::O) {
                self.open_file_dialog();
            }

            if self.total_pages == 0 {
                return;
            }

            if i.modifiers.ctrl && i.raw_scroll_delta.y != 0.0 {
                let delta = i.raw_scroll_delta.y.clamp(-300.0, 300.0);
                let next = self.zoom * (delta * 0.0015).exp();
                self.set_zoom(next);
                consume_wheel = true;
            }

            if i.modifiers.ctrl
                && (i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals))
            {
                let zoom = self.zoom + 0.15;
                self.set_zoom(zoom);
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::Minus) {
                let zoom = self.zoom - 0.15;
                self.set_zoom(zoom);
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::Num0) {
                self.set_zoom(1.0);
            }

            if editing_page {
                return;
            }

            if (i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::PageDown))
                && self.current_page + 1 < self.total_pages
            {
                let page = self.current_page + 1;
                self.goto_page(page);
            }
            if (i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::PageUp))
                && self.current_page > 0
            {
                let page = self.current_page - 1;
                self.goto_page(page);
            }
            if i.key_pressed(egui::Key::Home) && self.current_page > 0 {
                self.goto_page(0);
            }
            if i.key_pressed(egui::Key::End) && self.current_page + 1 < self.total_pages {
                let page = self.total_pages - 1;
                self.goto_page(page);
            }
        });

        if consume_wheel {
            // Evita que la rueda con Ctrl también desplace el ScrollArea.
            ctx.input_mut(|i| {
                i.smooth_scroll_delta = Vec2::ZERO;
            });
        }

        ctx.input(|i| {
            if let Some(file) = i.raw.dropped_files.first() {
                if let Some(path) = &file.path {
                    let is_pdf = path
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"));
                    if is_pdf {
                        self.open_file(path);
                    } else {
                        self.error_message =
                            Some("El archivo soltado no es un PDF (.pdf)".to_string());
                    }
                }
            }
        });
    }

    fn handle_toolbar_action(&mut self, action: ToolbarAction) {
        match action {
            ToolbarAction::OpenFile => self.open_file_dialog(),
            ToolbarAction::ToggleSidebar => self.sidebar_open = !self.sidebar_open,
            ToolbarAction::PrevPage => {
                if self.current_page > 0 {
                    let page = self.current_page - 1;
                    self.goto_page(page);
                }
            }
            ToolbarAction::NextPage => {
                if self.current_page + 1 < self.total_pages {
                    let page = self.current_page + 1;
                    self.goto_page(page);
                }
            }
            ToolbarAction::FirstPage => self.goto_page(0),
            ToolbarAction::LastPage => {
                if self.total_pages > 0 {
                    self.goto_page(self.total_pages - 1);
                }
            }
            ToolbarAction::SetPage(page) => self.goto_page(page),
            ToolbarAction::ZoomIn => {
                let zoom = self.zoom + 0.15;
                self.set_zoom(zoom);
            }
            ToolbarAction::ZoomOut => {
                let zoom = self.zoom - 0.15;
                self.set_zoom(zoom);
            }
            ToolbarAction::ResetZoom => self.set_zoom(1.0),
            ToolbarAction::FitWidth => {
                if let Some(width) = self.page_sizes.get(self.current_page) {
                    let available = (self.viewport_width - 80.0).max(200.0);
                    let zoom = available / width.x.max(1.0);
                    self.set_zoom(zoom);
                    self.desired_scroll_offset = Some(self.page_top(self.current_page, self.zoom));
                }
            }
            ToolbarAction::ChangeTheme(theme) => {
                self.page_theme = theme;
                self.invalidate_render_cache();
            }
        }
    }
}

impl eframe::App for PdfViewerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Detectar movimiento/rueda/ratón para retractar la pasada nítida.
        let scroll_moved = (self.scroll_offset - self.prev_scroll_offset).abs() > 0.5;
        let pointer_active = ctx.input(|i| {
            i.pointer.any_down()
                || i.smooth_scroll_delta != Vec2::ZERO
                || i.raw_scroll_delta != Vec2::ZERO
        });
        if scroll_moved || pointer_active {
            self.mark_interacted();
        }
        self.prev_scroll_offset = self.scroll_offset;

        self.drain_responses(ctx);

        let page_input_focused =
            ctx.memory(|m| m.focused() == Some(egui::Id::new(PAGE_INPUT_ID)));
        if !page_input_focused && self.total_pages > 0 {
            self.page_input = (self.current_page + 1).to_string();
        }

        self.handle_shortcuts(ctx);

        let has_document = self.total_pages > 0;
        let doc_name = self
            .current_path
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .map(str::to_string);

        let action = egui::TopBottomPanel::top("top_toolbar")
            .frame(
                egui::Frame::none()
                    .fill(ImpeccableTheme::BG_SURFACE)
                    .stroke(egui::Stroke::new(1.0_f32, ImpeccableTheme::BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(14.0, 10.0)),
            )
            .show(ctx, |ui| {
                render_toolbar(
                    ui,
                    has_document,
                    doc_name.as_deref(),
                    self.current_page,
                    self.total_pages,
                    self.zoom,
                    self.page_theme,
                    self.sidebar_open,
                    &mut self.page_input,
                )
            })
            .inner;

        if let Some(action) = action {
            self.handle_toolbar_action(action);
        }

        egui::TopBottomPanel::bottom("bottom_status_bar")
            .frame(
                egui::Frame::none()
                    .fill(ImpeccableTheme::BG_SURFACE)
                    .stroke(egui::Stroke::new(1.0_f32, ImpeccableTheme::BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(14.0, 6.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some(err) = self.init_error.as_deref().or(self.error_message.as_deref()) {
                        ui.colored_label(
                            egui::Color32::from_rgb(248, 113, 113),
                            format!("⚠ {}", err),
                        );
                    } else if self.is_loading {
                        ui.label(
                            egui::RichText::new("Abriendo documento…")
                                .size(11.5)
                                .color(ImpeccableTheme::TEXT_SECONDARY),
                        );
                    } else if has_document {
                        ui.label(
                            egui::RichText::new(format!(
                                "Desplazamiento continuo  •  Página {} de {}  •  Zoom {}%",
                                self.current_page + 1,
                                self.total_pages,
                                (self.zoom * 100.0).round() as i32
                            ))
                            .size(11.5)
                            .color(ImpeccableTheme::TEXT_SECONDARY),
                        );
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "⚡ PDFium 64-bit • {}",
                                        self.page_theme.label()
                                    ))
                                    .size(11.0)
                                    .color(ImpeccableTheme::TEXT_MUTED),
                                );
                            },
                        );
                    } else {
                        ui.label(
                            egui::RichText::new("Listo • Esperando documento PDF")
                                .size(11.5)
                                .color(ImpeccableTheme::TEXT_MUTED),
                        );
                    }
                });
            });

        if has_document && self.sidebar_open {
            egui::SidePanel::left("left_sidebar")
                .resizable(false)
                .default_width(170.0)
                .frame(
                    egui::Frame::none()
                        .fill(ImpeccableTheme::BG_SURFACE)
                        .stroke(egui::Stroke::new(1.0_f32, ImpeccableTheme::BORDER_SUBTLE))
                        .inner_margin(egui::Margin::symmetric(8.0, 8.0)),
                )
                .show(ctx, |ui| {
                    if let Some(selected) =
                        render_sidebar(ui, self.total_pages, self.current_page)
                    {
                        self.goto_page(selected);
                    }
                });
        }

        // Calcular visibilidad con el viewport de la última frame; se corrige abajo.
        self.request_visible_pages();

        let scroll_to = self.desired_scroll_offset.take();
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(ImpeccableTheme::BG_CANVAS))
            .show(ctx, |ui| {
                if has_document {
                    let output: CanvasOutput = render_canvas(
                        ui,
                        &self.page_sizes,
                        self.zoom,
                        &self.page_views,
                        self.current_page,
                        self.total_pages,
                        scroll_to,
                    );
                    self.scroll_offset = output.scroll_offset;
                    self.viewport_height = output.viewport_height;
                    self.viewport_width = output.viewport_width;
                } else if render_empty_state(ui) {
                    self.open_file_dialog();
                }
            });

        // En modo continuo el indicador sigue a la hoja que encabeza el viewport.
        if has_document && scroll_to.is_none() {
            let mut visible_page = self.current_page;
            let mut y = 0.0;
            for page in 0..self.total_pages {
                let height = self.page_sizes[page].y * self.zoom;
                if y + height > self.scroll_offset + 4.0 {
                    visible_page = page;
                    break;
                }
                y += height + PAGE_GAP;
            }
            if visible_page != self.current_page {
                self.current_page = visible_page;
            }
        }
    }
}
