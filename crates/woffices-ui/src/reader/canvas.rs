use rustc_hash::FxHashMap;

use egui::{Color32, Rounding, Shadow, Stroke, TextureHandle, Vec2};
use woffices_core::{
    EditOperation, PageText, PdfColor, PdfRect, ReaderTheme, RenderQuality, TextHit, TextSelection,
};

use crate::reader::scroll::RowLayout;
use crate::theme::{Theme, paper_swatch};

/// Margen superior e inferior del escenario de lectura.
pub const CANVAS_TOP_MARGIN: f32 = 24.0;
/// Espacio inferior adicional para que la última hoja despeje la píldora HUD flotante.
pub const CANVAS_BOTTOM_MARGIN: f32 = 76.0;
/// Espacio limpio entre hojas consecutivas en vertical.
pub const PAGE_GAP: f32 = 20.0;
/// Separación horizontal entre la hoja izquierda y la derecha en modo libro.
pub const SPREAD_GAP: f32 = 16.0;

/// Franja de una hoja ya subida a la GPU.
///
/// Una hoja se sube por franjas para que ningún fotograma gaste decenas de
/// milisegundos copiando una textura entera; la hoja se ve mientras llega.
#[derive(Clone)]
pub struct PageBand {
    pub texture: TextureHandle,
    /// Alto de la franja en píxeles de pantalla.
    pub height: f32,
}

/// Recorte (*tile*) de alta resolución ya subido a la GPU para superponer en zoom alto.
#[derive(Clone)]
pub struct PageTileView {
    /// `[x, y, width, height]` en píxeles físicos dentro de la página completa.
    pub rect_px: [u32; 4],
    /// `[full_width, full_height]` de la página completa a la escala del *tile*.
    pub full_size_px: [u32; 2],
    /// Textura GPU del *tile*.
    pub texture: TextureHandle,
}

pub struct PageView {
    /// Franjas de arriba abajo; puede haber menos que la hoja completa
    /// mientras se está subiendo.
    pub bands: Vec<PageBand>,
    pub display_size: Vec2,
    /// Calidad de la última textura subida. `Fast` se sustituye por `Sharp`
    /// cuando el usuario deja de interactuar.
    pub quality: RenderQuality,
    /// Zoom lógico efectivo con el que se renderizó esta hoja (invariante a rotación).
    pub render_zoom: f32,
    /// Generación con la que se renderizó; si no coincide con la actual,
    /// la textura es solo un marcador de posición.
    pub generation: u64,
    /// Todas las franjas de la hoja ya están subidas.
    pub complete: bool,
}

/// Arrastre del puntero sobre el texto de una hoja.
///
/// La posición va en puntos PDF de la hoja: la UI la convierte en un índice de
/// carácter y decide si empieza una selección o mueve su extremo.
#[derive(Clone, Copy, Debug)]
pub struct TextDrag {
    pub page: usize,
    pub position: egui::Pos2,
    /// Primer fotograma del arrastre: el ancla de la selección se reinicia.
    pub started: bool,
}

/// Arrastre rectangular para seleccionar objetos de una página (Alt+arrastrar).
#[derive(Clone, Copy, Debug)]
pub struct ObjectDrag {
    pub page: usize,
    /// Inicio del rectángulo en puntos PDF.
    pub start: egui::Pos2,
    /// Posición actual del puntero en puntos PDF.
    pub current: egui::Pos2,
    /// `true` cuando el usuario soltó el botón.
    pub finished: bool,
}

/// Tipo de clic sobre el texto de una hoja.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextClickKind {
    /// Doble clic: una palabra.
    Word,
    /// Triple clic: un renglón.
    Line,
}

/// Clic repetido sobre el texto de una hoja.
#[derive(Clone, Copy, Debug)]
pub struct TextClick {
    pub page: usize,
    pub position: egui::Pos2,
    pub kind: TextClickKind,
}

pub struct CanvasOutput {
    pub scroll_offset: egui::Vec2,
    pub viewport_height: f32,
    pub viewport_width: f32,
    /// Arrastre de texto de este fotograma, si lo hubo.
    pub text_drag: Option<TextDrag>,
    /// Arrastre de seleccion de objetos (Alt+arrastrar), si lo hubo.
    pub object_drag: Option<ObjectDrag>,
    /// Doble o triple clic sobre el texto, si lo hubo.
    pub text_click: Option<TextClick>,
    /// Clic derecho sobre una hoja, en coordenadas de pantalla.
    pub context_menu: Option<egui::Pos2>,
    /// Rectángulos de las hojas visibles en coordenadas de pantalla, para
    /// convertir un clic en puntos PDF de la página.
    pub page_rects: Vec<(usize, egui::Rect)>,
    /// Píxeles por segundo que el documento debe desplazarse mientras se
    /// arrastra texto cerca del borde visible. Negativo sube, positivo baja.
    pub auto_scroll: Option<f32>,
}

/// Alto de la banda del borde que activa el desplazamiento automático.
pub const AUTO_SCROLL_BAND: f32 = 56.0;
/// Píxeles por segundo en el fondo de la banda (unos 14 px a 60 Hz).
pub const AUTO_SCROLL_MAX_SPEED: f32 = 840.0;

/// Velocidad de desplazamiento en píxeles por segundo según dónde esté el puntero.
///
/// Fuera de la banda devuelve 0; dentro crece con la profundidad, y si el
/// puntero sale de la ventana se toma como banda completa. La banda nunca ocupa
/// más de un cuarto del alto visible, para que en ventanas bajas quede centro.
/// La app multiplica el resultado por el tiempo real del fotograma, así que la
/// velocidad no depende de la tasa de refresco.
#[must_use]
pub fn auto_scroll_speed(pointer_y: f32, top: f32, bottom: f32) -> f32 {
    let height = (bottom - top).max(1.0);
    let band = AUTO_SCROLL_BAND.min(height * 0.25).max(1.0);
    if pointer_y < top + band {
        let depth = (top + band - pointer_y).clamp(0.0, band);
        -AUTO_SCROLL_MAX_SPEED * depth / band
    } else if pointer_y > bottom - band {
        let depth = (pointer_y - (bottom - band)).clamp(0.0, band);
        AUTO_SCROLL_MAX_SPEED * depth / band
    } else {
        0.0
    }
}

/// Datos del documento y render necesarios para dibujar el lienzo.
#[derive(Clone, Copy)]
pub struct CanvasDocument<'a> {
    pub layout: &'a RowLayout,
    pub page_sizes: &'a [Vec2],
    pub zoom: f32,
    pub views: &'a FxHashMap<usize, PageView>,
    /// *Tiles* de alta resolución superpuestos a la capa base en zoom alto.
    pub tiles: &'a FxHashMap<usize, Vec<PageTileView>>,
    /// `true` mientras hay un zoom progresivo en curso: omite el *pixel snapping*
    /// para evitar temblores y saltos de ±1 px entre fotogramas.
    pub zooming: bool,
    pub texts: &'a FxHashMap<usize, PageText>,
    pub total_pages: usize,
    pub page_theme: ReaderTheme,
}

/// Estado de selección, búsqueda y desplazamiento del lienzo.
#[derive(Clone, Copy)]
pub struct CanvasInteraction<'a> {
    pub selection: Option<TextSelection>,
    pub object_selections: &'a FxHashMap<usize, Vec<PdfRect>>,
    pub object_marquee: Option<(usize, PdfRect)>,
    pub find_hits: &'a [TextHit],
    pub find_active: Option<usize>,
    pub scroll_to_offset: Option<egui::Vec2>,
    pub scroll_top: egui::Vec2,
    pub viewport: egui::Vec2,
    pub scroll_velocity: f32,
}

/// Superposiciones y cachés del modo edición sobre el lienzo.
#[derive(Clone, Copy)]
pub struct CanvasEditState<'a> {
    pub overlays: &'a [EditOperation],
    pub ids: &'a [u64],
    pub selected_id: Option<u64>,
    pub selected_ids: &'a [u64],
    pub active_text_box_id: Option<u64>,
    pub show_content_borders: bool,
    pub detected_blocks: &'a FxHashMap<usize, Vec<woffices_core::EditableTextBlock>>,
    pub hovered_block: Option<(usize, PdfRect)>,
    pub image_textures: &'a FxHashMap<u64, egui::TextureId>,
    pub preview_textures: &'a FxHashMap<usize, egui::TextureId>,
    /// Familias `egui` dinámicas (fuentes reales extraídas del PDF) por `id` de overlay.
    pub live_font_keys: &'a FxHashMap<u64, String>,
    /// Líneas guía magnéticas activas `(page, vertical, pos_pdf)`.
    pub snap_guides: &'a [(usize, bool, f32)],
    /// Marquesina de multiselección activa `(page, rect_pdf)`.
    pub edit_marquee: Option<(usize, PdfRect)>,
}

struct SheetFrame<'a> {
    drag_origin_id: egui::Id,
    object_drag_id: egui::Id,
    pointer_pressed: bool,
    page_rects: &'a mut Vec<(usize, egui::Rect)>,
    result: &'a mut CanvasOutput,
}

pub fn render_canvas(
    ui: &mut egui::Ui,
    doc: CanvasDocument<'_>,
    interaction: CanvasInteraction<'_>,
    edits: CanvasEditState<'_>,
) -> CanvasOutput {
    let CanvasDocument {
        layout,
        page_sizes,
        zoom,
        total_pages,
        ..
    } = doc;
    let CanvasInteraction {
        scroll_to_offset,
        scroll_top,
        viewport,
        ..
    } = interaction;
    let canvas_frame = egui::Frame::none().fill(Theme::bg_reader());

    let mut result = CanvasOutput {
        scroll_offset: egui::Vec2::ZERO,
        viewport_height: ui.available_height(),
        viewport_width: ui.available_width(),
        text_drag: None,
        object_drag: None,
        text_click: None,
        context_menu: None,
        page_rects: Vec::new(),
        auto_scroll: None,
    };

    // Sin hojas no hay nada que repartir: evita indexar una lista vacía.
    if total_pages == 0 {
        return result;
    }

    canvas_frame.show(ui, |ui| {
        // El arrastre con ratón es para seleccionar texto, no para desplazar:
        // `drag_to_scroll(true)` añadía inercia cinética al soltar el botón.
        let scope_id = ui.id();
        let mut scroll = egui::ScrollArea::both()
            .id_salt(scope_id.with("canvas_scroll"))
            .auto_shrink([false, false])
            .drag_to_scroll(false);

        if let Some(offset) = scroll_to_offset {
            let vw = if viewport.x > 1.0 {
                viewport.x
            } else {
                ui.available_width()
            };
            let vh = if viewport.y > 1.0 {
                viewport.y
            } else {
                ui.available_height()
            };
            // `ScrollArea::show` dibuja el contenido con `state.offset` antes de
            // recortarlo al final: recortamos aquí para evitar sacudidas de un fotograma.
            let max_x = (layout.max_width() + 36.0 - vw).max(0.0);
            let max_y = (layout.total_height() - vh).max(0.0);
            scroll = scroll.scroll_offset(egui::vec2(
                offset.x.clamp(0.0, max_x),
                offset.y.clamp(0.0, max_y),
            ));
        }

        let output = scroll.show(ui, |ui| {
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                // `RowLayout` ya contabiliza exactamente `CANVAS_TOP_MARGIN` y `PAGE_GAP`:
                // desactivamos `item_spacing.y` para no añadir `8 px` extra por fila visible.
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(CANVAS_TOP_MARGIN);

                let page_size =
                    |page: usize| page_sizes.get(page).copied().unwrap_or(Vec2::ZERO) * zoom;

                let row_count = layout.row_count();
                if row_count == 0 {
                    return;
                }

                let content_w = layout.max_width() + 36.0;
                let viewport_w = ui.available_width();
                // Asegura ancho desplazable; el margen izquierdo se calcula por fila.
                ui.set_min_width(content_w.max(viewport_w));

                let total_height = layout.total_height();
                let window_start = scroll_top.y - viewport.y * 0.75;
                let window_end = scroll_top.y + viewport.y * 1.75;
                let Some(visible_range) = layout.visible_rows(window_start, window_end) else {
                    return;
                };
                let first = *visible_range.start();
                let last = *visible_range.end();

                // Hueco de las filas de arriba, en un solo salto (`O(1)`).
                ui.add_space((layout.row_top(first) - CANVAS_TOP_MARGIN).max(0.0));

                // El arrastre de texto puede cruzar de una hoja a la siguiente:
                // se recuerda dónde empezó el gesto y se busca la hoja bajo el
                // puntero, aunque egui asigne el arrastre a la hoja de origen.
                let drag_origin_id = scope_id.with("reader_text_drag_origin");
                let object_drag_id = scope_id.with("reader_object_drag");
                let pointer_down = ui.input(|input| input.pointer.primary_down());
                let pointer_pressed = ui.input(|input| input.pointer.primary_pressed());
                let pointer_pos = ui.ctx().pointer_latest_pos();
                let visible_cap = (last - first + 1) * 2;
                let mut page_rects: Vec<(usize, egui::Rect)> = Vec::with_capacity(visible_cap);

                let mut frame = SheetFrame {
                    drag_origin_id,
                    object_drag_id,
                    pointer_pressed,
                    page_rects: &mut page_rects,
                    result: &mut result,
                };
                for row in first..=last {
                    let (left_page, right_page) = layout.row_pages(row);
                    let rsize = layout.row_size(row);
                    let avail_w = viewport_w.max(rsize.x + 36.0);
                    let margin_left = ((avail_w - rsize.x) / 2.0).max(18.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(margin_left);
                        render_page_sheet(
                            ui,
                            left_page,
                            page_size(left_page),
                            doc,
                            interaction,
                            edits,
                            &mut frame,
                        );
                        if let Some(rp) = right_page {
                            ui.add_space(SPREAD_GAP);
                            render_page_sheet(
                                ui,
                                rp,
                                page_size(rp),
                                doc,
                                interaction,
                                edits,
                                &mut frame,
                            );
                        }
                    });
                    ui.add_space(PAGE_GAP);
                }

                // Hueco de las filas de abajo, también en un solo salto (`O(1)`).
                let drawn_bottom = layout.row_top(last) + layout.row_size(last).y + PAGE_GAP;
                ui.add_space((total_height - drawn_bottom).max(0.0));

                let origin = ui.data(|data| data.get_temp::<usize>(drag_origin_id));
                let object_origin =
                    ui.data(|data| data.get_temp::<(usize, egui::Pos2)>(object_drag_id));
                if !pointer_down {
                    if origin.is_some() {
                        ui.data_mut(|data| data.remove_temp::<usize>(drag_origin_id));
                    }
                    if let Some((page, start)) = object_origin {
                        if let Some(pos) = pointer_pos
                            && let Some((_, rect)) =
                                page_rects.iter().find(|(p, _)| *p == page).copied()
                        {
                            let local = ((pos - rect.min).x / zoom).clamp(0.0, rect.width() / zoom);
                            let local_y =
                                ((pos - rect.min).y / zoom).clamp(0.0, rect.height() / zoom);
                            result.object_drag = Some(ObjectDrag {
                                page,
                                start,
                                current: egui::pos2(local, local_y),
                                finished: true,
                            });
                        }
                        ui.data_mut(|data| data.remove_temp::<(usize, egui::Pos2)>(object_drag_id));
                    }
                } else if let Some((page, start)) = object_origin {
                    if let Some(pos) = pointer_pos {
                        let (target_page, rect) = page_rects
                            .iter()
                            .find(|(_, rect)| rect.contains(pos))
                            .copied()
                            .or_else(|| page_rects.iter().find(|(p, _)| *p == page).copied())
                            .unwrap_or((
                                page,
                                egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::ZERO),
                            ));
                        let local_x = ((pos - rect.min).x / zoom).clamp(0.0, rect.width() / zoom);
                        let local_y = ((pos - rect.min).y / zoom).clamp(0.0, rect.height() / zoom);
                        result.object_drag = Some(ObjectDrag {
                            page: target_page,
                            start: if target_page == page {
                                start
                            } else {
                                egui::pos2(local_x, local_y)
                            },
                            current: egui::pos2(local_x, local_y),
                            finished: false,
                        });
                        let clip = ui.clip_rect();
                        let speed = auto_scroll_speed(pos.y, clip.top(), clip.bottom());
                        if speed != 0.0 {
                            result.auto_scroll = Some(speed);
                        }
                    }
                } else if origin.is_some()
                    && let Some(pos) = pointer_pos
                {
                    if let Some((page, rect)) = page_rects
                        .iter()
                        .find(|(_, rect)| rect.contains(pos))
                        .copied()
                    {
                        let local = pos - rect.min;
                        result.text_drag = Some(TextDrag {
                            page,
                            position: egui::pos2(local.x / zoom, local.y / zoom),
                            started: pointer_pressed,
                        });
                    }

                    let clip = ui.clip_rect();
                    let speed = auto_scroll_speed(pos.y, clip.top(), clip.bottom());
                    if speed != 0.0 {
                        result.auto_scroll = Some(speed);
                    }
                }
                result.page_rects = page_rects;
            });
        });

        result.scroll_offset = output.state.offset;
        result.viewport_height = output.inner_rect.height();
        result.viewport_width = output.inner_rect.width();
    });

    result
}

fn render_page_sheet(
    ui: &mut egui::Ui,
    page: usize,
    size: Vec2,
    doc: CanvasDocument<'_>,
    interaction: CanvasInteraction<'_>,
    edits: CanvasEditState<'_>,
    frame: &mut SheetFrame<'_>,
) {
    let CanvasDocument {
        zoom,
        views,
        tiles,
        zooming,
        texts,
        page_theme,
        ..
    } = doc;
    let CanvasInteraction {
        selection,
        object_selections,
        object_marquee,
        find_hits,
        find_active,
        scroll_velocity,
        ..
    } = interaction;
    let edit_overlays = edits.overlays;
    let preview_textures = edits.preview_textures;
    let drag_origin_id = frame.drag_origin_id;
    let object_drag_id = frame.object_drag_id;
    let pointer_pressed = frame.pointer_pressed;
    let page_rects = &mut *frame.page_rects;
    let result = &mut *frame.result;
    ui.vertical(|ui| {
        ui.set_min_width(size.x);
        ui.set_max_width(size.x);
        let (sheet_fill, sheet_border) = paper_swatch(page_theme);
        let shadow_color = Theme::shadow_color(38, 140);
        let motion = if Theme::reduce_motion() {
            0.0
        } else {
            (scroll_velocity / 2400.0).clamp(-1.0, 1.0)
        };
        let shadow_y = 6.0 - motion * 5.0;
        let shadow_blur = 24.0 + motion.abs() * 10.0;
        let page_frame = egui::Frame::none()
            .fill(if views.contains_key(&page) {
                Color32::TRANSPARENT
            } else {
                sheet_fill
            })
            // Las hojas PDF se mantienen con esquinas rectas de papel real para
            // dibujar cada franja sin `RectShape` (que mete *feathering* en las uniones).
            .rounding(Rounding::ZERO)
            .stroke(Stroke::new(1.0_f32, sheet_border))
            .shadow(Shadow {
                offset: egui::vec2(0.0, shadow_y),
                blur: shadow_blur,
                spread: 1.0,
                color: shadow_color,
            });

        page_frame.show(ui, |ui| {
            let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
            page_rects.push((page, rect));
            if pointer_pressed && response.is_pointer_button_down_on() {
                let alt = ui.input(|i| i.modifiers.alt);
                if alt {
                    let start = response.interact_pointer_pos().unwrap_or(rect.min);
                    let local = start - rect.min;
                    ui.data_mut(|data| {
                        data.insert_temp(
                            object_drag_id,
                            (page, egui::pos2(local.x / zoom, local.y / zoom)),
                        );
                        data.remove_temp::<usize>(drag_origin_id);
                    });
                } else {
                    ui.data_mut(|data| {
                        data.insert_temp(drag_origin_id, page);
                        data.remove_temp::<(usize, egui::Pos2)>(object_drag_id);
                    });
                }
            }
            if response.secondary_clicked()
                && let Some(pos) = response.interact_pointer_pos()
            {
                result.context_menu = Some(pos);
            }
            if (response.double_clicked() || response.triple_clicked())
                && let Some(pos) = response.interact_pointer_pos()
            {
                let local = pos - rect.min;
                result.text_click = Some(TextClick {
                    page,
                    position: egui::pos2(local.x / zoom, local.y / zoom),
                    kind: if response.triple_clicked() {
                        TextClickKind::Line
                    } else {
                        TextClickKind::Word
                    },
                });
            }

            if let Some(&preview_tex_id) = preview_textures.get(&page) {
                ui.painter().image(
                    preview_tex_id,
                    rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
                if let Some(selected) = selection
                    && let Some(text) = texts.get(&page)
                    && let Some((from, to)) = selected.range_in(page, text.chars.len())
                {
                    paint_selection(ui, rect, text, from, to, zoom, page_theme);
                }
                paint_find_hits(
                    ui,
                    page,
                    zoom,
                    find_hits,
                    find_active,
                    edit_overlays,
                    page_theme,
                );
                paint_object_selections(
                    ui,
                    rect,
                    page,
                    zoom,
                    object_selections,
                    object_marquee,
                    page_theme,
                );
                paint_edit_overlays(ui, rect, page, zoom, edits, true, page_theme);
            } else if let Some(view) = views.get(&page) {
                paint_page_bands(ui.painter(), rect, view, Color32::WHITE, !zooming);
                if let Some(page_tiles) = tiles.get(&page)
                    && !page_tiles.is_empty()
                {
                    paint_page_tiles(ui.painter(), rect, page_tiles, !zooming);
                }
                if let Some(selected) = selection
                    && let Some(text) = texts.get(&page)
                    && let Some((from, to)) = selected.range_in(page, text.chars.len())
                {
                    paint_selection(ui, rect, text, from, to, zoom, page_theme);
                }
                paint_find_hits(
                    ui,
                    page,
                    zoom,
                    find_hits,
                    find_active,
                    edit_overlays,
                    page_theme,
                );
                paint_object_selections(
                    ui,
                    rect,
                    page,
                    zoom,
                    object_selections,
                    object_marquee,
                    page_theme,
                );
                paint_edit_overlays(ui, rect, page, zoom, edits, false, page_theme);
            } else {
                let text_rect = egui::Rect::from_center_size(
                    rect.center(),
                    egui::vec2(rect.width().min(240.0), 18.0),
                );
                ui.put(
                    text_rect,
                    egui::Label::new(
                        egui::RichText::new(if crate::i18n::is_english() {
                            format!("Preparing page {}…", page + 1)
                        } else {
                            format!("Preparando la página {}…", page + 1)
                        })
                        .size(11.0)
                        .color(Theme::text_muted()),
                    )
                    .selectable(false),
                );
            }
        });
    });
}

/// Color de acento calibrado para superponerse a la hoja del lector.
///
/// En `Tinta`, la interfaz oscura usa gris claro (`#9aa4b5`), que lava el texto
/// negro sobre papel claro o sepia en lugar de sombrearlo; y la interfaz clara
/// usa grafito oscuro (`#2b303a`), que desaparece sobre hojas oscuras.
fn sheet_accent_for(
    preset: woffices_core::AccentPreset,
    light_ui: bool,
    page_theme: ReaderTheme,
) -> Color32 {
    let light_sheet = matches!(page_theme, ReaderTheme::Light | ReaderTheme::Sepia);
    if preset == woffices_core::AccentPreset::Ink {
        crate::theme::accent_colors(preset, light_sheet).accent
    } else {
        crate::theme::accent_colors(preset, light_ui).accent
    }
}

fn content_border_stroke_color(page_theme: ReaderTheme) -> Color32 {
    match page_theme {
        ReaderTheme::Light => Color32::from_rgba_unmultiplied(88, 96, 110, 175),
        ReaderTheme::Sepia => Color32::from_rgba_unmultiplied(104, 88, 66, 180),
        ReaderTheme::DarkSoft | ReaderTheme::DarkInverted => {
            Color32::from_rgba_unmultiplied(165, 174, 188, 140)
        }
    }
}

fn sheet_accent(page_theme: ReaderTheme) -> Color32 {
    sheet_accent_for(Theme::accent_preset(), Theme::is_light_mode(), page_theme)
}

/// Pinta la selección de texto sobre la hoja ya dibujada.
///
/// Las cajas llegan en puntos PDF con origen arriba a la izquierda: basta
/// multiplicar por el zoom y sumar el origen de la hoja.
fn paint_selection(
    ui: &egui::Ui,
    rect: egui::Rect,
    text: &PageText,
    start: usize,
    end: usize,
    zoom: f32,
    page_theme: ReaderTheme,
) {
    let accent = sheet_accent(page_theme);
    let alpha = if Theme::accent_preset() == woffices_core::AccentPreset::Ink {
        76
    } else {
        70
    };
    let color = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), alpha);
    let painter = ui.painter();

    for (x, y, width, height) in text.selection_boxes(start, end) {
        let box_rect = egui::Rect::from_min_size(
            rect.min + egui::vec2(x * zoom, y * zoom),
            egui::vec2(width * zoom, height * zoom),
        );
        painter.rect_filled(box_rect, Rounding::same(crate::theme::RADIUS_XS), color);
    }
}

/// Pinta las coincidencias de la búsqueda sobre la hoja ya dibujada.
///
/// Las cajas llegan en puntos PDF con origen arriba a la izquierda, así que
/// solo hay que multiplicar por el zoom y sumar el origen de la página.
fn paint_find_hits(
    ui: &egui::Ui,
    page: usize,
    zoom: f32,
    hits: &[TextHit],
    active: Option<usize>,
    edit_overlays: &[EditOperation],
    page_theme: ReaderTheme,
) {
    if hits.is_empty() {
        return;
    }

    let accent = sheet_accent(page_theme);
    let origin = ui.min_rect().min;
    let painter = ui.painter();

    for (index, hit) in hits.iter().enumerate() {
        if hit.page != page {
            continue;
        }
        // Oculta coincidencias de búsqueda viejas dentro de bloques ya reemplazados.
        let hit_cx = hit.x + hit.width * 0.5;
        let hit_cy = hit.y + hit.height * 0.5;
        let inside_edited_textbox = edit_overlays.iter().any(|op| {
            let EditOperation::TextBox(tb) = op else {
                return false;
            };
            if tb.page != page {
                return false;
            }
            let covers = |r: PdfRect| {
                hit_cx >= r.x - 1.5
                    && hit_cx <= r.x + r.width + 1.5
                    && hit_cy >= r.y - 1.5
                    && hit_cy <= r.y + r.height + 1.5
            };
            tb.original_rect.is_some_and(covers) || covers(tb.rect)
        });
        if inside_edited_textbox {
            continue;
        }
        let is_active = active == Some(index);
        let rect = egui::Rect::from_min_size(
            origin + egui::vec2(hit.x * zoom, hit.y * zoom),
            egui::vec2(hit.width * zoom, hit.height * zoom),
        );
        let alpha = if is_active { 125 } else { 65 };
        painter.rect_filled(
            rect,
            Rounding::same(crate::theme::RADIUS_XS),
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), alpha),
        );
        if is_active {
            painter.rect_stroke(
                rect,
                Rounding::same(crate::theme::RADIUS_XS),
                Stroke::new(1.5_f32, accent),
            );
        }
    }
}

fn paint_object_selections(
    ui: &egui::Ui,
    page_rect: egui::Rect,
    page: usize,
    zoom: f32,
    object_selections: &FxHashMap<usize, Vec<PdfRect>>,
    object_marquee: Option<(usize, PdfRect)>,
    page_theme: ReaderTheme,
) {
    let painter = ui.painter();
    let origin = page_rect.min;
    let accent = sheet_accent(page_theme);
    let badge_text_color = if Theme::accent_preset() == woffices_core::AccentPreset::Ink {
        Color32::from_rgb(242, 244, 247)
    } else {
        accent
    };

    if let Some(rects) = object_selections.get(&page) {
        let fill = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 45);
        for (idx, rect) in rects.iter().enumerate() {
            let r = pdf_rect_to_screen(origin, *rect, zoom);
            painter.rect_filled(r, Rounding::same(crate::theme::RADIUS_XS), fill);
            painter.rect_stroke(
                r,
                Rounding::same(crate::theme::RADIUS_XS),
                Stroke::new(1.5_f32, accent),
            );
            if idx == 0 {
                let label = if rects.len() == 1 {
                    "Objeto seleccionado".to_owned()
                } else {
                    format!("{} objetos seleccionados", rects.len())
                };
                let galley = ui.fonts(|f| {
                    f.layout_no_wrap(label, egui::FontId::proportional(10.0), badge_text_color)
                });
                let label_pos =
                    egui::pos2(r.left() + 4.0, (r.top() - 14.0).max(page_rect.top() + 2.0));
                let bg = egui::Rect::from_min_size(
                    label_pos - egui::vec2(3.0, 2.0),
                    galley.size() + egui::vec2(6.0, 4.0),
                );
                painter.rect_filled(
                    bg,
                    Rounding::same(crate::theme::RADIUS_XS),
                    Color32::from_rgba_unmultiplied(15, 23, 42, 160),
                );
                painter.galley(label_pos, galley, badge_text_color);
            }
        }
    }

    if let Some((marquee_page, rect)) = object_marquee
        && marquee_page == page
    {
        let r = pdf_rect_to_screen(origin, rect, zoom);
        let fill = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 25);
        painter.rect_filled(r, Rounding::same(crate::theme::RADIUS_XS), fill);
        painter.rect_stroke(
            r,
            Rounding::same(crate::theme::RADIUS_XS),
            Stroke::new(
                1.0_f32,
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 180),
            ),
        );
    }
}
/// Rectángulo en pantalla de una operación de edición para dibujo y *hit-testing*.
#[must_use]
pub fn edit_operation_screen_rect(
    origin: egui::Pos2,
    op: &EditOperation,
    zoom: f32,
) -> Option<egui::Rect> {
    match op {
        EditOperation::CoverRect { rect, .. }
        | EditOperation::RedactRect { rect, .. }
        | EditOperation::ReplaceText { rect, .. }
        | EditOperation::InsertImage { rect, .. }
        | EditOperation::TransformImage { rect, .. }
        | EditOperation::StickyNote { rect, .. } => Some(pdf_rect_to_screen(origin, *rect, zoom)),
        EditOperation::Highlight { rects, .. } | EditOperation::TextMarkup { rects, .. } => {
            let mut union = egui::Rect::NOTHING;
            for r in rects {
                union = union.union(pdf_rect_to_screen(origin, *r, zoom));
            }
            union.is_positive().then_some(union)
        }
        EditOperation::TextBox(tb) => Some(pdf_rect_to_screen(origin, tb.rect, zoom)),
        EditOperation::AddText {
            x,
            y,
            text,
            font_size,
            family,
            ..
        } => {
            let line_count = text.split('\n').count().max(1);
            let max_chars = text
                .split('\n')
                .map(|line| line.chars().count())
                .max()
                .unwrap_or(1)
                .max(1);
            let glyph_ratio = if family.is_monospace() { 0.62 } else { 0.56 };
            let w_pdf = (max_chars as f32 * font_size * glyph_ratio).max(28.0);
            let h_pdf = (line_count as f32 * font_size * 1.2).max(*font_size);
            Some(egui::Rect::from_min_size(
                origin + egui::vec2(*x * zoom, (*y - *font_size) * zoom),
                egui::vec2(w_pdf * zoom, h_pdf * zoom),
            ))
        }
        _ => None,
    }
}

/// Asa interactiva de un cuadro de texto editable (8 puntos o borde para mover).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BoxHandle {
    None,
    Border,
    Rotate,
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

/// Longitud en píxeles del tallo vertical entre el borde superior y el asa de rotación.
pub const ROTATE_STEM_LENGTH: f32 = 24.0;
/// Radio visual en píxeles del asa circular de rotación.
pub const ROTATE_HANDLE_RADIUS: f32 = 9.5;

/// Rota `point` en sentido horario (pantalla Y-abajo) alrededor de `center`.
#[must_use]
pub fn rotate_point_around(point: egui::Pos2, center: egui::Pos2, angle_rad: f32) -> egui::Pos2 {
    let (sin, cos) = angle_rad.sin_cos();
    let dx = point.x - center.x;
    let dy = point.y - center.y;
    egui::pos2(
        center.x + dx * cos - dy * sin,
        center.y + dx * sin + dy * cos,
    )
}

/// Devuelve `(inicio_tallo, centro_asa)` del control circular de rotación.
#[must_use]
pub fn edit_textbox_rotate_handle(rect: egui::Rect, rotation_deg: f32) -> (egui::Pos2, egui::Pos2) {
    let center = rect.center();
    let top_mid = egui::pos2(center.x, rect.top());
    let rot_center = egui::pos2(center.x, rect.top() - ROTATE_STEM_LENGTH);
    if rotation_deg.abs() <= 0.01 {
        return (top_mid, rot_center);
    }
    let angle_rad = rotation_deg.to_radians();
    (
        rotate_point_around(top_mid, center, angle_rad),
        rotate_point_around(rot_center, center, angle_rad),
    )
}

/// Rectángulo envolvente en pantalla de un cuadro rotado alrededor de su centro.
fn rotated_bounding_rect(rect: egui::Rect, rotation_deg: f32) -> egui::Rect {
    if rotation_deg.abs() <= 0.01 {
        return rect;
    }
    let center = rect.center();
    let angle_rad = rotation_deg.to_radians();
    let corners = [
        rotate_point_around(rect.left_top(), center, angle_rad),
        rotate_point_around(rect.right_top(), center, angle_rad),
        rotate_point_around(rect.right_bottom(), center, angle_rad),
        rotate_point_around(rect.left_bottom(), center, angle_rad),
    ];
    egui::Rect::from_points(&corners)
}

/// Devuelve `true` si `pos` cae dentro de `rect` (expandido) rotado `rotation_deg`.
#[must_use]
pub fn textbox_contains_rotated(
    rect: egui::Rect,
    rotation_deg: f32,
    pos: egui::Pos2,
    expand: f32,
) -> bool {
    let local_pos = if rotation_deg.abs() <= 0.01 {
        pos
    } else {
        rotate_point_around(pos, rect.center(), -rotation_deg.to_radians())
    };
    rect.expand(expand).contains(local_pos)
}

/// Cursor apropiado para cada asa o borde de un `TextBox` considerando su rotación.
#[must_use]
pub fn box_handle_cursor(handle: BoxHandle, rotation_deg: f32) -> egui::CursorIcon {
    let base_deg = match handle {
        BoxHandle::None => return egui::CursorIcon::Default,
        BoxHandle::Border => return egui::CursorIcon::Move,
        BoxHandle::Rotate => return egui::CursorIcon::Grab,
        BoxHandle::Left | BoxHandle::Right => 0.0,
        BoxHandle::TopLeft | BoxHandle::BottomRight => 45.0,
        BoxHandle::Top | BoxHandle::Bottom => 90.0,
        BoxHandle::TopRight | BoxHandle::BottomLeft => 135.0,
    };
    let eff = (base_deg + rotation_deg).rem_euclid(180.0);
    if !(22.5..157.5).contains(&eff) {
        egui::CursorIcon::ResizeHorizontal
    } else if eff < 67.5 {
        egui::CursorIcon::ResizeNwSe
    } else if eff < 112.5 {
        egui::CursorIcon::ResizeVertical
    } else {
        egui::CursorIcon::ResizeNeSw
    }
}

/// Determina qué asa (incluyendo rotación) o borde toca `pos` en un `TextBox` rotado.
#[must_use]
pub fn box_handle_at_rotated(rect: egui::Rect, rotation_deg: f32, pos: egui::Pos2) -> BoxHandle {
    let (_, rot_center) = edit_textbox_rotate_handle(rect, rotation_deg);
    if pos.distance(rot_center) <= ROTATE_HANDLE_RADIUS + 4.5 {
        return BoxHandle::Rotate;
    }
    let local_pos = if rotation_deg.abs() <= 0.01 {
        pos
    } else {
        rotate_point_around(pos, rect.center(), -rotation_deg.to_radians())
    };
    box_handle_at(rect, local_pos)
}

/// Devuelve los 8 tiradores de esquina y punto medio alrededor de `rect`.
#[must_use]
pub fn edit_textbox_handles(rect: egui::Rect) -> [(BoxHandle, egui::Rect); 8] {
    let s = egui::vec2(8.0, 8.0);
    [
        (
            BoxHandle::TopLeft,
            egui::Rect::from_center_size(rect.left_top(), s),
        ),
        (
            BoxHandle::Top,
            egui::Rect::from_center_size(egui::pos2(rect.center().x, rect.top()), s),
        ),
        (
            BoxHandle::TopRight,
            egui::Rect::from_center_size(rect.right_top(), s),
        ),
        (
            BoxHandle::Right,
            egui::Rect::from_center_size(egui::pos2(rect.right(), rect.center().y), s),
        ),
        (
            BoxHandle::BottomRight,
            egui::Rect::from_center_size(rect.right_bottom(), s),
        ),
        (
            BoxHandle::Bottom,
            egui::Rect::from_center_size(egui::pos2(rect.center().x, rect.bottom()), s),
        ),
        (
            BoxHandle::BottomLeft,
            egui::Rect::from_center_size(rect.left_bottom(), s),
        ),
        (
            BoxHandle::Left,
            egui::Rect::from_center_size(egui::pos2(rect.left(), rect.center().y), s),
        ),
    ]
}

/// Determina qué asa o borde de un `TextBox` toca `pos` (el interior se reserva para escribir).
#[must_use]
pub fn box_handle_at(rect: egui::Rect, pos: egui::Pos2) -> BoxHandle {
    for (handle, hrect) in edit_textbox_handles(rect) {
        if hrect.expand(4.0).contains(pos) {
            return handle;
        }
    }
    if rect.expand(6.0).contains(pos) && !rect.shrink(6.0).contains(pos) {
        return BoxHandle::Border;
    }
    BoxHandle::None
}

const MAX_DASHES_PER_EDGE: usize = 48;
const MAX_SCREEN_EXTENT: f32 = 32_768.0;

#[inline]
fn finite_clamp(value: f32, fallback: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

#[inline]
fn is_sane_screen_rect(rect: egui::Rect) -> bool {
    rect.is_finite()
        && rect.width() >= 0.0
        && rect.height() >= 0.0
        && rect.width() <= MAX_SCREEN_EXTENT
        && rect.height() <= MAX_SCREEN_EXTENT
}

pub fn draw_dashed_rect(
    painter: &egui::Painter,
    rect: egui::Rect,
    stroke: Stroke,
    dash: f32,
    gap: f32,
) {
    if !is_sane_screen_rect(rect)
        || rect.width() <= 0.0
        || rect.height() <= 0.0
        || !dash.is_finite()
        || dash <= 0.0
        || !gap.is_finite()
        || gap < 0.0
    {
        return;
    }
    let clip = painter.clip_rect().expand(stroke.width.max(1.0));
    if !clip.intersects(rect) {
        return;
    }
    let edges = [
        (rect.left_top(), rect.right_top()),
        (rect.right_top(), rect.right_bottom()),
        (rect.right_bottom(), rect.left_bottom()),
        (rect.left_bottom(), rect.left_top()),
    ];
    let base_step = dash + gap;
    let dash_ratio = dash / base_step;
    for (a, b) in edges {
        let delta = b - a;
        let len = delta.length();
        if !len.is_finite() || len <= 0.5 {
            continue;
        }
        // Limita los segmentos por arista para evitar explosiones de vértices en `egui_glow`
        // (p. ej. zoom alto o páginas densas en GPUs integradas Intel).
        let step = base_step.max(len / MAX_DASHES_PER_EDGE as f32);
        let eff_dash = (step * dash_ratio).max(1.0);
        let dir = delta / len;
        for i in 0..MAX_DASHES_PER_EDGE {
            let t = i as f32 * step;
            if t >= len {
                break;
            }
            let p0 = a + dir * t;
            let p1 = a + dir * (t + eff_dash).min(len);
            if egui::Rect::from_two_pos(p0, p1).intersects(clip) {
                painter.line_segment([p0, p1], stroke);
            }
        }
    }
}

/// Rectángulo interactivo del asa de redimensionado (esquina inferior derecha).
#[must_use]
pub fn edit_resize_handle_rect(rect: egui::Rect) -> egui::Rect {
    egui::Rect::from_center_size(rect.right_bottom(), egui::vec2(10.0, 10.0))
}

/// Rectángulo interactivo del asa inferior derecha para un objeto rotado.
#[must_use]
pub fn edit_resize_handle_rect_rotated(rect: egui::Rect, rotation_deg: f32) -> egui::Rect {
    let corner = if rotation_deg.is_finite() && rotation_deg.abs() > 0.01 {
        rotate_point_around(
            rect.right_bottom(),
            rect.center(),
            rotation_deg.to_radians(),
        )
    } else {
        rect.right_bottom()
    };
    egui::Rect::from_center_size(corner, egui::vec2(10.0, 10.0))
}

/// Dibuja el tallo vertical y el botón circular de rotación encima de `sel_rect`.
fn paint_rotate_handle(
    ui: &egui::Ui,
    painter: &egui::Painter,
    sel_rect: egui::Rect,
    draw_deg: f32,
) {
    let accent = Theme::accent();
    let (stem_start, rot_center) = edit_textbox_rotate_handle(sel_rect, draw_deg);
    let hovered_rot = ui
        .ctx()
        .pointer_hover_pos()
        .is_some_and(|p| p.distance(rot_center) <= ROTATE_HANDLE_RADIUS + 4.5);
    painter.line_segment(
        [stem_start, rot_center],
        Stroke::new(1.2_f32, accent.gamma_multiply(0.85)),
    );
    painter.circle(
        rot_center,
        ROTATE_HANDLE_RADIUS,
        if hovered_rot {
            Color32::from_rgb(
                ((u16::from(Color32::WHITE.r()) * 4 + u16::from(accent.r())) / 5) as u8,
                ((u16::from(Color32::WHITE.g()) * 4 + u16::from(accent.g())) / 5) as u8,
                ((u16::from(Color32::WHITE.b()) * 4 + u16::from(accent.b())) / 5) as u8,
            )
        } else {
            Color32::WHITE
        },
        Stroke::new(if hovered_rot { 1.7_f32 } else { 1.2_f32 }, accent),
    );
    painter.text(
        rot_center,
        egui::Align2::CENTER_CENTER,
        crate::icons::ARROW_CLOCKWISE,
        egui::FontId::proportional(12.0),
        accent,
    );
}

fn paint_rect_outline_rotated(
    painter: &egui::Painter,
    rect: egui::Rect,
    rotation_deg: f32,
    stroke: Stroke,
) {
    if !rotation_deg.is_finite() || rotation_deg.abs() <= 0.01 {
        painter.rect_stroke(rect, Rounding::ZERO, stroke);
        return;
    }
    let center = rect.center();
    let angle_rad = rotation_deg.to_radians();
    let corners = vec![
        rotate_point_around(rect.left_top(), center, angle_rad),
        rotate_point_around(rect.right_top(), center, angle_rad),
        rotate_point_around(rect.right_bottom(), center, angle_rad),
        rotate_point_around(rect.left_bottom(), center, angle_rad),
    ];
    painter.add(egui::Shape::closed_line(corners, stroke));
}

fn paint_edit_overlays(
    ui: &egui::Ui,
    page_rect: egui::Rect,
    page: usize,
    zoom: f32,
    edits: CanvasEditState<'_>,
    synced_preview: bool,
    page_theme: ReaderTheme,
) {
    let CanvasEditState {
        overlays,
        ids: edit_ids,
        selected_id: selected_edit_id,
        selected_ids: selected_edit_ids,
        active_text_box_id,
        show_content_borders,
        detected_blocks,
        hovered_block,
        image_textures: edit_image_textures,
        preview_textures: _,
        live_font_keys,
        snap_guides,
        edit_marquee,
    } = edits;
    if !page_rect.is_finite() || !zoom.is_finite() || zoom <= 0.0 {
        return;
    }
    let painter = ui.painter();
    let clip = painter.clip_rect().expand(64.0);
    let origin = page_rect.min;
    if show_content_borders && let Some(blocks) = detected_blocks.get(&page) {
        let base_stroke_color = content_border_stroke_color(page_theme);
        for block in blocks {
            let already_replaced = overlays.iter().any(|op| {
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
            let r = pdf_rect_to_screen(origin, block.rect, zoom).expand(2.0);
            if !is_sane_screen_rect(r) || !clip.intersects(r) {
                continue;
            }
            let is_hovered = hovered_block.is_some_and(|(hp, hr)| {
                hp == page && (hr.x - block.rect.x).abs() < 1.0 && (hr.y - block.rect.y).abs() < 1.0
            });
            let stroke = if is_hovered {
                Stroke::new(1.2_f32, sheet_accent(page_theme))
            } else {
                Stroke::new(1.0_f32, base_stroke_color)
            };
            draw_dashed_rect(painter, r, stroke, 6.0, 4.0);
        }
    }
    if overlays.is_empty() {
        return;
    }
    let (paper_bg, _) = paper_swatch(page_theme);
    let luminance = u16::from(paper_bg.r()) + u16::from(paper_bg.g()) + u16::from(paper_bg.b());
    let paper_ink = if luminance > 384 {
        Color32::from_rgb(24, 24, 28)
    } else {
        Color32::from_rgb(240, 242, 246)
    };
    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    for (idx, op) in overlays.iter().enumerate() {
        let op_id = edit_ids.get(idx).copied();
        let is_selected = selected_edit_id.is_some() && op_id == selected_edit_id;
        let is_multi_selected =
            !is_selected && op_id.is_some_and(|id| selected_edit_ids.contains(&id));
        let mut drawn_rect: Option<egui::Rect> = None;
        let mut drawn_rotation: f32 = 0.0;
        let mut drawn_rotatable: bool = false;
        match op {
            EditOperation::CoverRect {
                page: p,
                rect,
                color,
                rotation_deg,
            } if *p == page => {
                let r = pdf_rect_to_screen(origin, *rect, zoom);
                if !is_sane_screen_rect(r) {
                    continue;
                }
                let vis = rotated_bounding_rect(r, *rotation_deg);
                if !synced_preview && clip.intersects(vis) {
                    let outline = Stroke::new(1.0_f32, Theme::accent().gamma_multiply(0.55));
                    if rotation_deg.is_finite() && rotation_deg.abs() > 0.01 {
                        let center = r.center();
                        let angle_rad = rotation_deg.to_radians();
                        let pts = vec![
                            rotate_point_around(r.left_top(), center, angle_rad),
                            rotate_point_around(r.right_top(), center, angle_rad),
                            rotate_point_around(r.right_bottom(), center, angle_rad),
                            rotate_point_around(r.left_bottom(), center, angle_rad),
                        ];
                        painter.add(egui::Shape::convex_polygon(pts, pdf_color(*color), outline));
                    } else {
                        painter.rect_filled(r, Rounding::ZERO, pdf_color(*color));
                        painter.rect_stroke(r, Rounding::ZERO, outline);
                    }
                }
                drawn_rect = Some(r);
                drawn_rotation = *rotation_deg;
                drawn_rotatable = true;
            }
            EditOperation::RedactRect { page: p, rect } if *p == page => {
                let r = pdf_rect_to_screen(origin, *rect, zoom);
                if !is_sane_screen_rect(r) {
                    continue;
                }
                if !synced_preview && clip.intersects(r) {
                    // Oculta de inmediato el objeto/texto con el tono del papel
                    // para reflejar el borrado en tiempo real antes de que PDFium re-renderice.
                    painter.rect_filled(r.expand(0.5), Rounding::ZERO, paper_bg);
                    let danger = Theme::danger();
                    // Forma distintiva: doble trazo fino, además del color y del texto.
                    painter.rect_stroke(
                        r,
                        Rounding::ZERO,
                        Stroke::new(1.25_f32, danger.gamma_multiply(0.75)),
                    );
                    painter.rect_stroke(
                        r.shrink(2.0),
                        Rounding::ZERO,
                        Stroke::new(1.0_f32, Theme::danger_fill().gamma_multiply(0.55)),
                    );
                    if r.width() > 52.0 && r.height() > 14.0 {
                        painter.text(
                            r.min + egui::vec2(4.0, 2.0),
                            egui::Align2::LEFT_TOP,
                            crate::i18n::tr("ELIMINAR", "REMOVE"),
                            egui::FontId::proportional(9.0),
                            Theme::danger_fill(),
                        );
                    }
                }
                drawn_rect = Some(r);
            }
            EditOperation::ReplaceText {
                page: p,
                rect,
                replacement,
                ..
            } if *p == page => {
                let r = pdf_rect_to_screen(origin, *rect, zoom);
                if !is_sane_screen_rect(r) {
                    continue;
                }
                let cover = r.expand(1.0);
                if !synced_preview && clip.intersects(cover) {
                    // Cubierta opaca con el tono de la hoja para evitar el doble texto fantasma.
                    let accent = Theme::accent();
                    painter.rect_filled(cover, Rounding::ZERO, paper_bg);
                    painter.rect_stroke(
                        cover,
                        Rounding::ZERO,
                        Stroke::new(1.0_f32, accent.gamma_multiply(0.75)),
                    );
                    let font_size = finite_clamp(r.height() * 0.86, 11.0, 6.0, 96.0);
                    painter.text(
                        egui::pos2(r.left() + 1.5, r.center().y),
                        egui::Align2::LEFT_CENTER,
                        replacement,
                        egui::FontId::proportional(font_size),
                        paper_ink,
                    );
                }
                drawn_rect = Some(cover);
            }
            EditOperation::AddText {
                page: p,
                x,
                y,
                text,
                font_size,
                color,
                family,
                bold,
                italic,
                rotation_deg,
            } if *p == page => {
                if !x.is_finite() || !y.is_finite() {
                    continue;
                }
                let safe_font = finite_clamp(*font_size, 11.0, 6.0, 72.0);
                let box_rect = edit_operation_screen_rect(origin, op, zoom)
                    .filter(|r| is_sane_screen_rect(*r));
                let is_rotated = rotation_deg.is_finite() && rotation_deg.abs() > 0.01;
                if !synced_preview {
                    let px_size = finite_clamp(safe_font * zoom, 11.0, 6.0, 160.0);
                    let line_step = px_size * 1.2;
                    let font_id = Theme::pdf_editor_font(*family, *bold, *italic, px_size);
                    let synthetic_bold =
                        *bold && !Theme::has_pdf_editor_font(*family, true, *italic);
                    let fg = theme_pdf_color(*color, page_theme);
                    let pivot = box_rect.map(|r| r.center());
                    let angle_rad = rotation_deg.to_radians();
                    let (sin, cos) = angle_rad.sin_cos();
                    for (line_idx, line) in text.split('\n').enumerate() {
                        let pos = origin
                            + egui::vec2(
                                *x * zoom,
                                (*y - safe_font) * zoom + line_idx as f32 * line_step,
                            );
                        if !pos.is_finite() {
                            continue;
                        }
                        if is_rotated && let Some(center) = pivot {
                            let galley =
                                painter.layout_no_wrap(line.to_owned(), font_id.clone(), fg);
                            let rot_pos = rotate_point_around(pos, center, angle_rad);
                            painter.add(
                                egui::epaint::TextShape::new(
                                    rot_pos,
                                    std::sync::Arc::clone(&galley),
                                    fg,
                                )
                                .with_angle(angle_rad),
                            );
                            if synthetic_bold {
                                painter.add(
                                    egui::epaint::TextShape::new(
                                        rot_pos + egui::vec2(0.45 * cos, 0.45 * sin),
                                        galley,
                                        fg,
                                    )
                                    .with_angle(angle_rad),
                                );
                            }
                        } else {
                            painter.text(pos, egui::Align2::LEFT_TOP, line, font_id.clone(), fg);
                            if synthetic_bold {
                                painter.text(
                                    pos + egui::vec2(0.45, 0.0),
                                    egui::Align2::LEFT_TOP,
                                    line,
                                    font_id.clone(),
                                    fg,
                                );
                            }
                        }
                    }
                }
                drawn_rect = box_rect;
                drawn_rotation = *rotation_deg;
                drawn_rotatable = true;
                if is_selected
                    && !is_rotated
                    && (*bold || *italic)
                    && let Some(r) = drawn_rect
                {
                    let style_tag = match (*bold, *italic) {
                        (true, true) => "B I",
                        (true, false) => "B",
                        _ => "I",
                    };
                    painter.text(
                        egui::pos2(r.left(), r.top() - 12.0),
                        egui::Align2::LEFT_TOP,
                        style_tag,
                        egui::FontId::monospace(9.0),
                        Theme::accent_text(),
                    );
                }
            }
            EditOperation::TextBox(tb) if tb.page == page => {
                let is_active_typing = active_text_box_id.is_some() && op_id == active_text_box_id;
                let r = pdf_rect_to_screen(origin, tb.rect, zoom);
                if !is_sane_screen_rect(r) {
                    continue;
                }
                if is_active_typing {
                    // Siempre tapa el texto previo (tanto del PDF original como de
                    // una vista previa ya sincronizada) detrás del TextEdit activo.
                    let cover_color = theme_pdf_color(tb.bg_color, page_theme);
                    if let Some(orig) = tb.original_rect {
                        let cover = pdf_rect_to_screen(origin, orig, zoom).expand(2.0);
                        if is_sane_screen_rect(cover) && clip.intersects(cover) {
                            painter.rect_filled(cover, Rounding::ZERO, cover_color);
                        }
                    }
                    if clip.intersects(r.expand(4.0)) {
                        painter.rect_filled(r.expand(2.0), Rounding::ZERO, cover_color);
                    }
                } else if !synced_preview
                    && clip.intersects(rotated_bounding_rect(r, tb.rotation_deg).expand(4.0))
                {
                    let cover_color = theme_pdf_color(tb.bg_color, page_theme);
                    if let Some(orig) = tb.original_rect {
                        let cover = pdf_rect_to_screen(origin, orig, zoom).expand(1.5);
                        if is_sane_screen_rect(cover) && clip.intersects(cover) {
                            painter.rect_filled(cover, Rounding::ZERO, cover_color);
                        }
                    }
                    {
                        let safe_font = finite_clamp(tb.font_size, 11.0, 6.0, 72.0);
                        let px_size = finite_clamp(safe_font * zoom, 11.0, 7.0, 160.0);
                        let safe_lh = finite_clamp(tb.line_height, 1.3, 1.05, 2.5);
                        let step = px_size * safe_lh;
                        let box_w = r.width().clamp(24.0, 4096.0);
                        let spans_match = !tb.spans.is_empty()
                            && tb.spans.iter().map(|s| s.text.len()).sum::<usize>()
                                == tb.text.len();
                        let live_font_key = if tb.preserve_original_font && !spans_match {
                            op_id.and_then(|id| live_font_keys.get(&id).map(String::as_str))
                        } else {
                            None
                        };
                        let active_hint = if tb.preserve_original_font && !spans_match {
                            tb.font_hint
                        } else {
                            None
                        };
                        let (font_id, synthetic_italic, synthetic_bold) =
                            if let Some(key) = live_font_key {
                                (
                                    egui::FontId::new(
                                        px_size,
                                        egui::FontFamily::Name(key.to_owned().into()),
                                    ),
                                    false,
                                    false,
                                )
                            } else {
                                (
                                    Theme::pdf_editor_font_hinted(
                                        tb.family,
                                        tb.bold,
                                        tb.italic,
                                        active_hint,
                                        px_size,
                                    ),
                                    tb.italic
                                        && !Theme::has_pdf_editor_font_hinted(
                                            tb.family,
                                            tb.bold,
                                            true,
                                            active_hint,
                                        ),
                                    tb.bold
                                        && !Theme::has_pdf_editor_font_hinted(
                                            tb.family,
                                            true,
                                            tb.italic,
                                            active_hint,
                                        ),
                                )
                            };
                        let fg = theme_pdf_color(tb.color, page_theme);
                        let leading_space = if tb.align == woffices_core::PdfTextAlign::Left {
                            finite_clamp(tb.first_line_indent, 0.0, 0.0, 48.0) * zoom
                        } else {
                            0.0
                        };
                        let mut job = egui::text::LayoutJob::default();
                        job.wrap.max_width = box_w;
                        job.halign = egui::Align::LEFT;
                        job.justify = tb.align == woffices_core::PdfTextAlign::Justify;
                        let dec_stroke_w = (px_size * 0.065).max(0.8);
                        let tracking_px = finite_clamp(tb.letter_spacing, 0.0, -1.0, 10.0) * zoom;
                        if spans_match {
                            for (idx, span) in tb.spans.iter().enumerate() {
                                let span_px = px_size * span.style.script.size_scale();
                                let span_font = Theme::pdf_editor_font(
                                    span.style.family,
                                    span.style.bold,
                                    span.style.italic,
                                    span_px,
                                );
                                let span_syn_italic = span.style.italic
                                    && !Theme::has_pdf_editor_font(
                                        span.style.family,
                                        span.style.bold,
                                        true,
                                    );
                                let span_fg = theme_pdf_color(span.style.color, page_theme);
                                let span_dec_w = (span_px * 0.065).max(0.7);
                                let valign = match span.style.script {
                                    woffices_core::PdfTextScript::Normal => egui::Align::BOTTOM,
                                    woffices_core::PdfTextScript::Superscript => egui::Align::TOP,
                                    woffices_core::PdfTextScript::Subscript => egui::Align::BOTTOM,
                                };
                                job.append(
                                    &span.text,
                                    if idx == 0 { leading_space } else { 0.0 },
                                    egui::TextFormat {
                                        font_id: span_font,
                                        extra_letter_spacing: tracking_px,
                                        color: span_fg,
                                        italics: span_syn_italic,
                                        underline: if span.style.underline {
                                            egui::Stroke::new(span_dec_w, span_fg)
                                        } else {
                                            egui::Stroke::NONE
                                        },
                                        strikethrough: if span.style.strikethrough {
                                            egui::Stroke::new(span_dec_w, span_fg)
                                        } else {
                                            egui::Stroke::NONE
                                        },
                                        line_height: Some(step),
                                        valign,
                                        ..Default::default()
                                    },
                                );
                            }
                        } else {
                            let scaled_px = px_size * tb.script.size_scale();
                            let scaled_font = egui::FontId::new(scaled_px, font_id.family.clone());
                            let valign = match tb.script {
                                woffices_core::PdfTextScript::Superscript => egui::Align::TOP,
                                _ => egui::Align::BOTTOM,
                            };
                            job.append(
                                &tb.text,
                                leading_space,
                                egui::TextFormat {
                                    font_id: scaled_font,
                                    extra_letter_spacing: tracking_px,
                                    color: fg,
                                    italics: synthetic_italic,
                                    underline: if tb.underline {
                                        egui::Stroke::new(dec_stroke_w, fg)
                                    } else {
                                        egui::Stroke::NONE
                                    },
                                    strikethrough: if tb.strikethrough {
                                        egui::Stroke::new(dec_stroke_w, fg)
                                    } else {
                                        egui::Stroke::NONE
                                    },
                                    line_height: Some(step),
                                    valign,
                                    ..Default::default()
                                },
                            );
                        }
                        let mut galley = painter.layout_job(job);
                        align_galley_rows(&mut galley, box_w, tb.align);
                        let is_rotated =
                            tb.rotation_deg.is_finite() && tb.rotation_deg.abs() > 0.01;
                        if is_rotated {
                            let angle_rad = tb.rotation_deg.to_radians();
                            let pivot = r.center();
                            let rotated_min = rotate_point_around(r.min, pivot, angle_rad);
                            if synthetic_bold && !spans_match {
                                let (sin, cos) = angle_rad.sin_cos();
                                let bold_shift = egui::vec2(0.45 * cos, 0.45 * sin);
                                painter.add(
                                    egui::epaint::TextShape::new(
                                        rotated_min,
                                        std::sync::Arc::clone(&galley),
                                        fg,
                                    )
                                    .with_angle(angle_rad),
                                );
                                painter.add(
                                    egui::epaint::TextShape::new(
                                        rotated_min + bold_shift,
                                        galley,
                                        fg,
                                    )
                                    .with_angle(angle_rad),
                                );
                            } else {
                                painter.add(
                                    egui::epaint::TextShape::new(rotated_min, galley, fg)
                                        .with_angle(angle_rad),
                                );
                            }
                        } else if synthetic_bold && !spans_match {
                            painter.galley(r.min, std::sync::Arc::clone(&galley), fg);
                            painter.galley(r.min + egui::vec2(0.45, 0.0), galley, fg);
                        } else {
                            painter.galley(r.min, galley, fg);
                        }
                    }
                }
                if is_selected || is_active_typing {
                    let sel_rect = r.expand(2.0);
                    let draw_deg = if is_active_typing || !tb.rotation_deg.is_finite() {
                        0.0
                    } else {
                        tb.rotation_deg
                    };
                    let vis_bounds = rotated_bounding_rect(sel_rect, draw_deg)
                        .expand(ROTATE_STEM_LENGTH + ROTATE_HANDLE_RADIUS + 8.0);
                    if is_sane_screen_rect(sel_rect) && clip.intersects(vis_bounds) {
                        let accent = Theme::accent();
                        let center = sel_rect.center();
                        let angle_rad = draw_deg.to_radians();
                        let stroke = Stroke::new(1.5_f32, accent);
                        if draw_deg.abs() <= 0.01 {
                            painter.rect_stroke(sel_rect, Rounding::ZERO, stroke);
                            for (_, hrect) in edit_textbox_handles(sel_rect) {
                                painter.rect(
                                    hrect,
                                    Rounding::same(2.0),
                                    Color32::WHITE,
                                    Stroke::new(1.2_f32, accent),
                                );
                            }
                        } else {
                            let corners = vec![
                                rotate_point_around(sel_rect.left_top(), center, angle_rad),
                                rotate_point_around(sel_rect.right_top(), center, angle_rad),
                                rotate_point_around(sel_rect.right_bottom(), center, angle_rad),
                                rotate_point_around(sel_rect.left_bottom(), center, angle_rad),
                            ];
                            painter.add(egui::Shape::closed_line(corners, stroke));
                            for (_, hrect) in edit_textbox_handles(sel_rect) {
                                let pts = vec![
                                    rotate_point_around(hrect.left_top(), center, angle_rad),
                                    rotate_point_around(hrect.right_top(), center, angle_rad),
                                    rotate_point_around(hrect.right_bottom(), center, angle_rad),
                                    rotate_point_around(hrect.left_bottom(), center, angle_rad),
                                ];
                                painter.add(egui::Shape::convex_polygon(
                                    pts,
                                    Color32::WHITE,
                                    Stroke::new(1.2_f32, accent),
                                ));
                            }
                        }
                        // Tallo y botón circular de rotación con icono Phosphor Regular.
                        paint_rotate_handle(ui, painter, sel_rect, draw_deg);
                    }
                } else if show_content_borders {
                    if tb.rotation_deg.is_finite() && tb.rotation_deg.abs() > 0.01 {
                        let sel_rect = r.expand(2.0);
                        let center = sel_rect.center();
                        let angle_rad = tb.rotation_deg.to_radians();
                        let corners = vec![
                            rotate_point_around(sel_rect.left_top(), center, angle_rad),
                            rotate_point_around(sel_rect.right_top(), center, angle_rad),
                            rotate_point_around(sel_rect.right_bottom(), center, angle_rad),
                            rotate_point_around(sel_rect.left_bottom(), center, angle_rad),
                        ];
                        painter.add(egui::Shape::closed_line(
                            corners,
                            Stroke::new(1.0_f32, sheet_accent(page_theme).gamma_multiply(0.55)),
                        ));
                    } else {
                        draw_dashed_rect(
                            painter,
                            r.expand(2.0),
                            Stroke::new(1.0_f32, sheet_accent(page_theme).gamma_multiply(0.65)),
                            6.0,
                            4.0,
                        );
                    }
                }
                drawn_rect = None;
            }
            EditOperation::TransformImage {
                page: p,
                original_rect,
                rect,
                quarter_turns,
                flip_x,
                flip_y,
                rotation_deg,
                ..
            } if *p == page => {
                let r = pdf_rect_to_screen(origin, *rect, zoom);
                if !is_sane_screen_rect(r) {
                    continue;
                }
                let vis = rotated_bounding_rect(r, *rotation_deg);
                if !synced_preview
                    && clip.intersects(vis.union(pdf_rect_to_screen(origin, *original_rect, zoom)))
                {
                    let orig_r = pdf_rect_to_screen(origin, *original_rect, zoom);
                    if is_sane_screen_rect(orig_r) {
                        painter.rect_filled(orig_r, Rounding::ZERO, paper_bg);
                    }
                    if let Some(id) = op_id
                        && let Some(&tex_id) = edit_image_textures.get(&id)
                    {
                        paint_rotated_image(
                            painter,
                            tex_id,
                            r,
                            *quarter_turns,
                            *flip_x,
                            *flip_y,
                            *rotation_deg,
                        );
                    } else {
                        painter.rect_filled(
                            r,
                            Rounding::same(crate::theme::RADIUS_XS),
                            Theme::accent().gamma_multiply(0.12),
                        );
                    }
                }
                if is_selected {
                    let sel_rect = r.expand(2.0);
                    paint_rect_outline_rotated(
                        painter,
                        sel_rect,
                        *rotation_deg,
                        Stroke::new(1.5_f32, Theme::accent()),
                    );
                    let handle = edit_resize_handle_rect_rotated(sel_rect, *rotation_deg);
                    painter.rect_filled(handle, Rounding::same(2.0), Theme::accent());
                    paint_rotate_handle(ui, painter, sel_rect, *rotation_deg);
                } else if !synced_preview && clip.intersects(vis) {
                    paint_rect_outline_rotated(
                        painter,
                        r,
                        *rotation_deg,
                        Stroke::new(1.0_f32, Theme::accent().gamma_multiply(0.55)),
                    );
                }
            }
            EditOperation::InsertImage {
                page: p,
                rect,
                rotation_deg,
                ..
            } if *p == page => {
                let r = pdf_rect_to_screen(origin, *rect, zoom);
                if !is_sane_screen_rect(r) {
                    continue;
                }
                let vis = rotated_bounding_rect(r, *rotation_deg);
                if !synced_preview && clip.intersects(vis) {
                    if let Some(id) = op_id
                        && let Some(&tex_id) = edit_image_textures.get(&id)
                    {
                        if rotation_deg.is_finite() && rotation_deg.abs() > 0.01 {
                            paint_rotated_image(painter, tex_id, r, 0, false, false, *rotation_deg);
                        } else {
                            painter.image(tex_id, r, uv, Color32::WHITE);
                        }
                    } else {
                        painter.rect_filled(
                            r,
                            Rounding::same(crate::theme::RADIUS_XS),
                            Theme::accent().gamma_multiply(0.12),
                        );
                    }
                    paint_rect_outline_rotated(
                        painter,
                        r,
                        *rotation_deg,
                        Stroke::new(
                            1.0_f32,
                            Theme::accent().gamma_multiply(if is_selected { 0.95 } else { 0.45 }),
                        ),
                    );
                }
                drawn_rect = Some(r);
                drawn_rotation = *rotation_deg;
                drawn_rotatable = true;
            }
            EditOperation::Highlight {
                page: p,
                rects,
                color,
            } if *p == page => {
                let mut union = egui::Rect::NOTHING;
                let base = pdf_color(*color);
                let fill = Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), 98);
                for rect in rects {
                    let r = pdf_rect_to_screen(origin, *rect, zoom);
                    if !is_sane_screen_rect(r) {
                        continue;
                    }
                    union = union.union(r);
                    if !synced_preview && clip.intersects(r) {
                        painter.rect_filled(r, Rounding::same(2.0), fill);
                    }
                }
                drawn_rect = union.is_positive().then_some(union);
            }
            EditOperation::TextMarkup {
                page: p,
                rects,
                kind,
                color,
            } if *p == page => {
                let mut union = egui::Rect::NOTHING;
                let base = pdf_color(*color);
                for rect in rects {
                    let r = pdf_rect_to_screen(origin, *rect, zoom);
                    if !is_sane_screen_rect(r) {
                        continue;
                    }
                    union = union.union(r);
                    if !synced_preview && clip.intersects(r) {
                        match kind {
                            woffices_core::MarkupKind::Highlight => {
                                let fill = Color32::from_rgba_unmultiplied(
                                    base.r(),
                                    base.g(),
                                    base.b(),
                                    98,
                                );
                                painter.rect_filled(r, Rounding::same(2.0), fill);
                            }
                            woffices_core::MarkupKind::Underline => {
                                let thickness = (r.height() * 0.08).clamp(1.0, 2.5);
                                let y = r.bottom() - thickness;
                                painter.hline(r.x_range(), y, Stroke::new(thickness, base));
                            }
                            woffices_core::MarkupKind::StrikeOut => {
                                let thickness = (r.height() * 0.08).clamp(1.0, 2.5);
                                let y = r.center().y;
                                painter.hline(r.x_range(), y, Stroke::new(thickness, base));
                            }
                        }
                    }
                }
                drawn_rect = union.is_positive().then_some(union);
            }
            EditOperation::StickyNote {
                page: p,
                rect,
                contents,
                color,
            } if *p == page => {
                let r = pdf_rect_to_screen(origin, *rect, zoom);
                if !is_sane_screen_rect(r) {
                    continue;
                }
                if !synced_preview && clip.intersects(r) {
                    let fill = pdf_color(*color);
                    let border = Color32::from_rgb(
                        fill.r().saturating_sub(55),
                        fill.g().saturating_sub(55),
                        fill.b().saturating_sub(55),
                    );
                    painter.rect(r, Rounding::same(3.0), fill, Stroke::new(1.0_f32, border));
                    let ink = Color32::from_rgb(38, 32, 16);
                    painter.text(
                        r.center(),
                        egui::Align2::CENTER_CENTER,
                        crate::icons::NOTE,
                        egui::FontId::proportional((r.height() * 0.65).clamp(10.0, 18.0)),
                        ink,
                    );
                    if !contents.is_empty() && is_selected {
                        let normalized: String =
                            contents.split_whitespace().collect::<Vec<_>>().join(" ");
                        if !normalized.is_empty() {
                            let mut chars = normalized.chars();
                            let head: String = chars.by_ref().take(48).collect();
                            let preview = if chars.next().is_some() {
                                format!("{head}…")
                            } else {
                                head
                            };
                            let fill_lum =
                                u16::from(fill.r()) + u16::from(fill.g()) + u16::from(fill.b());
                            let text_ink = if fill_lum > 384 {
                                ink
                            } else {
                                Color32::from_rgb(248, 250, 252)
                            };
                            let galley = painter.layout_no_wrap(
                                preview,
                                egui::FontId::proportional(10.5),
                                text_ink,
                            );
                            let pad = egui::vec2(6.0, 3.0);
                            let box_rect = egui::Rect::from_min_size(
                                egui::pos2(r.right() + 5.0, r.top()),
                                galley.size() + pad * 2.0,
                            );
                            if is_sane_screen_rect(box_rect) && clip.intersects(box_rect) {
                                let tint = Color32::from_rgba_unmultiplied(
                                    fill.r().saturating_add(24),
                                    fill.g().saturating_add(24),
                                    fill.b().saturating_add(24),
                                    245,
                                );
                                painter.rect(
                                    box_rect,
                                    Rounding::same(4.0),
                                    tint,
                                    Stroke::new(1.0_f32, border),
                                );
                                painter.galley(box_rect.min + pad, galley, text_ink);
                            }
                        }
                    }
                }
                drawn_rect = Some(r);
            }
            _ => {}
        }

        if is_selected && let Some(r) = drawn_rect {
            let sel_rect = r.expand(2.0);
            paint_rect_outline_rotated(
                painter,
                sel_rect,
                drawn_rotation,
                Stroke::new(1.5_f32, Theme::accent()),
            );
            let handle = edit_resize_handle_rect_rotated(sel_rect, drawn_rotation);
            painter.rect(
                handle,
                Rounding::same(2.0),
                Theme::accent_fill(),
                Stroke::new(1.0_f32, Color32::WHITE),
            );
            if drawn_rotatable {
                paint_rotate_handle(ui, painter, sel_rect, drawn_rotation);
            }
        } else if is_multi_selected && let Some(r) = drawn_rect {
            let sel_rect = r.expand(2.0);
            paint_rect_outline_rotated(
                painter,
                sel_rect,
                drawn_rotation,
                Stroke::new(1.25_f32, Theme::accent().gamma_multiply(0.85)),
            );
        }
    }

    // Guías magnéticas de alineación activas durante el arrastre.
    for &(guide_page, vertical, pos_pdf) in snap_guides {
        if guide_page != page {
            continue;
        }
        let stroke = Stroke::new(1.0_f32, Theme::accent());
        if vertical {
            let x = origin.x + pos_pdf * zoom;
            painter.vline(x, page_rect.y_range(), stroke);
        } else {
            let y = origin.y + pos_pdf * zoom;
            painter.hline(page_rect.x_range(), y, stroke);
        }
    }

    // Marquesina de multiselección de overlays.
    if let Some((marquee_page, rect)) = edit_marquee
        && marquee_page == page
        && rect.is_visible()
    {
        let r = pdf_rect_to_screen(origin, rect, zoom);
        if is_sane_screen_rect(r) {
            painter.rect_filled(r, Rounding::same(2.0), Theme::accent().gamma_multiply(0.12));
            draw_dashed_rect(painter, r, Stroke::new(1.0_f32, Theme::accent()), 4.0, 3.0);
        }
    }
}

/// Alinea cada fila de un [`egui::Galley`] dentro de `[0, box_w]`.
///
/// Evita el comportamiento de `LayoutJob::halign` en `epaint`, que posiciona
/// `Center` en `[-w/2, +w/2]` y `RIGHT` en `[-w, 0]`, recortando el texto por
/// el borde izquierdo dentro de `egui::TextEdit`.
pub fn align_galley_rows(
    galley: &mut std::sync::Arc<egui::Galley>,
    box_w: f32,
    align: woffices_core::PdfTextAlign,
) {
    if matches!(
        align,
        woffices_core::PdfTextAlign::Left | woffices_core::PdfTextAlign::Justify
    ) || !box_w.is_finite()
        || box_w <= 0.0
    {
        return;
    }
    let g = std::sync::Arc::make_mut(galley);
    let mut union_rect = egui::Rect::NOTHING;
    let mut union_mesh = egui::Rect::NOTHING;
    for row in &mut g.rows {
        let row_w = row.rect.width().max(0.0);
        let dx = match align {
            woffices_core::PdfTextAlign::Left | woffices_core::PdfTextAlign::Justify => 0.0,
            woffices_core::PdfTextAlign::Center => ((box_w - row_w) * 0.5).max(0.0),
            woffices_core::PdfTextAlign::Right => (box_w - row_w).max(0.0),
        };
        if dx.abs() > 0.01 {
            let delta = egui::vec2(dx, 0.0);
            row.rect = row.rect.translate(delta);
            for glyph in &mut row.glyphs {
                glyph.pos += delta;
            }
            row.visuals.mesh.translate(delta);
            if row.visuals.mesh_bounds.is_positive() {
                row.visuals.mesh_bounds = row.visuals.mesh_bounds.translate(delta);
            }
        }
        union_rect = union_rect.union(row.rect);
        if row.visuals.mesh_bounds.is_positive() {
            union_mesh = union_mesh.union(row.visuals.mesh_bounds);
        }
    }
    if union_rect.is_positive() {
        union_rect.min.x = 0.0;
        union_rect.max.x = union_rect.max.x.max(box_w);
        g.rect = union_rect;
    }
    if union_mesh.is_positive() {
        g.mesh_bounds = union_mesh;
    }
}

fn paint_rotated_image(
    painter: &egui::Painter,
    tex_id: egui::TextureId,
    rect: egui::Rect,
    quarter_turns: u8,
    flip_x: bool,
    flip_y: bool,
    rotation_deg: f32,
) {
    let mut uvs = match quarter_turns % 4 {
        0 => [
            egui::pos2(0.0, 0.0),
            egui::pos2(1.0, 0.0),
            egui::pos2(1.0, 1.0),
            egui::pos2(0.0, 1.0),
        ],
        1 => [
            egui::pos2(0.0, 1.0),
            egui::pos2(0.0, 0.0),
            egui::pos2(1.0, 0.0),
            egui::pos2(1.0, 1.0),
        ],
        2 => [
            egui::pos2(1.0, 1.0),
            egui::pos2(0.0, 1.0),
            egui::pos2(0.0, 0.0),
            egui::pos2(1.0, 0.0),
        ],
        _ => [
            egui::pos2(1.0, 0.0),
            egui::pos2(1.0, 1.0),
            egui::pos2(0.0, 1.0),
            egui::pos2(0.0, 0.0),
        ],
    };
    if flip_x {
        uvs.swap(0, 1);
        uvs.swap(3, 2);
    }
    if flip_y {
        uvs.swap(0, 3);
        uvs.swap(1, 2);
    }
    let rotated = rotation_deg.is_finite() && rotation_deg.abs() > 0.01;
    let center = rect.center();
    let angle_rad = rotation_deg.to_radians();
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ];
    let mut mesh = egui::Mesh::with_texture(tex_id);
    for (raw_pos, uv) in corners.into_iter().zip(uvs) {
        let pos = if rotated {
            rotate_point_around(raw_pos, center, angle_rad)
        } else {
            raw_pos
        };
        mesh.vertices.push(egui::epaint::Vertex {
            pos,
            uv,
            color: Color32::WHITE,
        });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

fn pdf_rect_to_screen(origin: egui::Pos2, rect: PdfRect, zoom: f32) -> egui::Rect {
    egui::Rect::from_min_size(
        origin + egui::vec2(rect.x * zoom, rect.y * zoom),
        egui::vec2(rect.width * zoom, rect.height * zoom),
    )
}

fn pdf_color(color: PdfColor) -> Color32 {
    let to_u8 = |v: f32| (finite_clamp(v, 0.0, 0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(
        to_u8(color.r),
        to_u8(color.g),
        to_u8(color.b),
        to_u8(color.a),
    )
}

/// Adapta un color real del PDF al tema de hoja activo para que los overlays y
/// el cuadro de edición mantengan el mismo contraste que el documento renderizado.
fn theme_pdf_color(color: PdfColor, theme: ReaderTheme) -> Color32 {
    let raw = pdf_color(color);
    let mapped = woffices_core::map_rgb_for_reader_theme([raw.r(), raw.g(), raw.b()], theme);
    Color32::from_rgba_unmultiplied(mapped[0], mapped[1], mapped[2], raw.a())
}

/// Pinta las franjas de una [`PageView`] respetando su altura proporcional real
/// aunque la subida esté incompleta (`complete == false`).
///
/// Cuando `snap_pixels` es `true` (zoom estabilizado), alinea a la rejilla física
/// 1:1 para nitidez máxima; durante zoom progresivo se desactiva para evitar temblores.
pub(super) fn paint_page_bands(
    painter: &egui::Painter,
    rect: egui::Rect,
    view: &PageView,
    tint: Color32,
    snap_pixels: bool,
) {
    let ppp = painter.ctx().pixels_per_point().max(1.0);
    let page_rect = if snap_pixels {
        let total_tex_w = view.bands.first().map_or(0, |b| b.texture.size()[0]);
        let total_tex_h = if view.complete {
            view.bands.iter().map(|b| b.texture.size()[1]).sum()
        } else {
            0
        };
        align_page_rect_to_pixels(rect, total_tex_w, total_tex_h, ppp)
    } else {
        rect
    };
    let scale_y = if view.display_size.y > 1.0 {
        page_rect.height() / view.display_size.y
    } else {
        1.0
    };
    let mut cum_height = 0.0_f32;
    let band_count = view.bands.len();
    for (band_idx, band) in view.bands.iter().enumerate() {
        let y0 = if band_idx == 0 {
            page_rect.min.y
        } else if snap_pixels {
            snap_to_pixel(page_rect.min.y + cum_height * scale_y, ppp)
        } else {
            page_rect.min.y + cum_height * scale_y
        };
        cum_height += band.height;
        let y1 = if view.complete && band_idx + 1 == band_count {
            page_rect.max.y
        } else if snap_pixels {
            band_bottom_y(
                page_rect.min.y,
                page_rect.max.y,
                cum_height,
                scale_y,
                ppp,
                false,
            )
        } else {
            (page_rect.min.y + cum_height * scale_y).min(page_rect.max.y)
        };
        let band_rect = egui::Rect::from_min_max(
            egui::pos2(page_rect.min.x, y0),
            egui::pos2(page_rect.max.x, y1.max(y0)),
        );
        // `painter.image` usa un `Mesh` directo sin *feathering* de bordes,
        // evitando líneas horizontales visibles entre franjas contiguas.
        painter.image(
            band.texture.id(),
            band_rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            tint,
        );
    }
}

/// Pinta los *tiles* nítidos 1:1 sobre la capa base, recortados al área de la hoja.
fn paint_page_tiles(
    painter: &egui::Painter,
    rect: egui::Rect,
    tiles: &[PageTileView],
    snap_pixels: bool,
) {
    let ppp = painter.ctx().pixels_per_point().max(1.0);
    let clip_painter = painter.with_clip_rect(rect);
    for tile in tiles {
        let [fw, fh] = tile.full_size_px;
        if fw == 0 || fh == 0 {
            continue;
        }
        let [tx, ty, tw, th] = tile.rect_px;
        let page_rect = if snap_pixels {
            align_page_rect_to_pixels(rect, fw as usize, fh as usize, ppp)
        } else {
            rect
        };
        let sx = page_rect.width() / fw as f32;
        let sy = page_rect.height() / fh as f32;
        let raw_x0 = page_rect.min.x + tx as f32 * sx;
        let raw_y0 = page_rect.min.y + ty as f32 * sy;
        let raw_x1 = page_rect.min.x + (tx + tw) as f32 * sx;
        let raw_y1 = page_rect.min.y + (ty + th) as f32 * sy;
        let x0 = if snap_pixels {
            snap_to_pixel(raw_x0, ppp)
        } else {
            raw_x0
        };
        let y0 = if snap_pixels {
            snap_to_pixel(raw_y0, ppp)
        } else {
            raw_y0
        };
        let x1 = if tx.saturating_add(tw) >= fw {
            page_rect.max.x
        } else if snap_pixels {
            snap_to_pixel(raw_x1, ppp).min(page_rect.max.x)
        } else {
            raw_x1.min(page_rect.max.x)
        };
        let y1 = if ty.saturating_add(th) >= fh {
            page_rect.max.y
        } else if snap_pixels {
            snap_to_pixel(raw_y1, ppp).min(page_rect.max.y)
        } else {
            raw_y1.min(page_rect.max.y)
        };
        let tile_rect =
            egui::Rect::from_min_max(egui::pos2(x0, y0), egui::pos2(x1.max(x0), y1.max(y0)));
        clip_painter.image(
            tile.texture.id(),
            tile_rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
}

fn snap_to_pixel(v: f32, ppp: f32) -> f32 {
    (v * ppp).round() / ppp
}

/// Alinea el origen de la hoja a la rejilla física (`ppp`) y, cuando la textura
/// está cerca de escala 1:1 (±1.5 px físicos), conserva su tamaño exacto en
/// texels para evitar mezcla bilineal en trazos finos y subpíxeles ClearType.
fn align_page_rect_to_pixels(
    rect: egui::Rect,
    total_tex_w: usize,
    total_tex_h: usize,
    ppp: f32,
) -> egui::Rect {
    let x0 = snap_to_pixel(rect.min.x, ppp);
    let y0 = snap_to_pixel(rect.min.y, ppp);
    let target_w_px = rect.width() * ppp;
    let target_h_px = rect.height() * ppp;
    let near_one_to_one = total_tex_w > 0
        && total_tex_h > 0
        && (total_tex_w as f32 - target_w_px).abs() <= 1.5
        && (total_tex_h as f32 - target_h_px).abs() <= 1.5;
    if near_one_to_one {
        egui::Rect::from_min_size(
            egui::pos2(x0, y0),
            egui::vec2(total_tex_w as f32 / ppp, total_tex_h as f32 / ppp),
        )
    } else {
        let x1 = snap_to_pixel(rect.max.x, ppp).max(x0);
        let y1 = snap_to_pixel(rect.max.y, ppp).max(y0);
        egui::Rect::from_min_max(egui::pos2(x0, y0), egui::pos2(x1, y1))
    }
}

fn band_bottom_y(
    rect_min_y: f32,
    rect_max_y: f32,
    cum_height: f32,
    scale_y: f32,
    ppp: f32,
    snap_to_page_bottom: bool,
) -> f32 {
    if snap_to_page_bottom {
        rect_max_y
    } else {
        snap_to_pixel(rect_min_y + cum_height * scale_y, ppp).min(rect_max_y)
    }
}

#[cfg(test)]
mod tests {
    use super::{AUTO_SCROLL_MAX_SPEED, auto_scroll_speed};

    #[test]
    fn auto_scroll_is_zero_in_the_middle() {
        assert_eq!(auto_scroll_speed(500.0, 0.0, 1000.0), 0.0);
        assert_eq!(auto_scroll_speed(100.0, 0.0, 1000.0), 0.0);
        assert_eq!(auto_scroll_speed(900.0, 0.0, 1000.0), 0.0);
    }

    #[test]
    fn auto_scroll_grows_towards_the_edges() {
        let near_top = auto_scroll_speed(50.0, 0.0, 1000.0);
        let at_top = auto_scroll_speed(0.0, 0.0, 1000.0);
        assert!(near_top < 0.0);
        assert!(at_top < near_top);
        assert!((at_top + AUTO_SCROLL_MAX_SPEED).abs() < 0.001);

        let near_bottom = auto_scroll_speed(950.0, 0.0, 1000.0);
        let at_bottom = auto_scroll_speed(1000.0, 0.0, 1000.0);
        assert!(near_bottom > 0.0);
        assert!(at_bottom > near_bottom);
        assert!((at_bottom - AUTO_SCROLL_MAX_SPEED).abs() < 0.001);
    }

    #[test]
    fn auto_scroll_outside_the_window_uses_the_full_band() {
        assert!((auto_scroll_speed(-40.0, 0.0, 1000.0) + AUTO_SCROLL_MAX_SPEED).abs() < 0.001);
        assert!((auto_scroll_speed(1200.0, 0.0, 1000.0) - AUTO_SCROLL_MAX_SPEED).abs() < 0.001);
    }

    #[test]
    fn auto_scroll_keeps_a_middle_in_short_windows() {
        // 120 px de alto: la banda es de 30 px por lado y el centro sigue quieto.
        assert_eq!(auto_scroll_speed(60.0, 0.0, 120.0), 0.0);
        assert!(auto_scroll_speed(10.0, 0.0, 120.0) < 0.0);
        assert!(auto_scroll_speed(110.0, 0.0, 120.0) > 0.0);
    }

    #[test]
    fn ink_sheet_accent_adapts_to_light_and_dark_paper() {
        use woffices_core::{AccentPreset, ReaderTheme};

        let on_light_from_dark =
            super::sheet_accent_for(AccentPreset::Ink, false, ReaderTheme::Light);
        let on_sepia_from_dark =
            super::sheet_accent_for(AccentPreset::Ink, false, ReaderTheme::Sepia);
        let on_dark_from_light =
            super::sheet_accent_for(AccentPreset::Ink, true, ReaderTheme::DarkSoft);

        assert_eq!(
            on_light_from_dark,
            crate::theme::accent_colors(AccentPreset::Ink, true).accent
        );
        assert_eq!(on_sepia_from_dark, on_light_from_dark);
        assert_eq!(
            on_dark_from_light,
            crate::theme::accent_colors(AccentPreset::Ink, false).accent
        );
        assert!(
            on_light_from_dark.r() < 80,
            "debe ser grafito oscuro sobre hoja clara"
        );
        assert!(
            on_dark_from_light.r() > 140,
            "debe ser pizarra clara sobre hoja oscura"
        );
    }

    #[test]
    fn content_border_stroke_contrasts_with_sheet_theme() {
        use crate::theme::Theme;
        use egui::Color32;
        use woffices_core::ReaderTheme;

        let luma = |c: Color32| {
            0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b())
        };
        let prev_light = Theme::is_light_mode();
        // Simula UI en modo oscuro (el caso del bug reportado).
        Theme::set_light_mode(false);
        for theme in [
            ReaderTheme::Light,
            ReaderTheme::Sepia,
            ReaderTheme::DarkSoft,
            ReaderTheme::DarkInverted,
        ] {
            let (paper, _) = crate::theme::paper_swatch(theme);
            let stroke = super::content_border_stroke_color(theme);
            let alpha = f32::from(stroke.a()) / 255.0;
            let blended = Color32::from_rgb(
                (f32::from(stroke.r()) * alpha + f32::from(paper.r()) * (1.0 - alpha)) as u8,
                (f32::from(stroke.g()) * alpha + f32::from(paper.g()) * (1.0 - alpha)) as u8,
                (f32::from(stroke.b()) * alpha + f32::from(paper.b()) * (1.0 - alpha)) as u8,
            );
            let delta = (luma(blended) - luma(paper)).abs();
            let min_delta = match theme {
                ReaderTheme::Light | ReaderTheme::Sepia => 60.0,
                ReaderTheme::DarkSoft | ReaderTheme::DarkInverted => 45.0,
            };
            assert!(
                delta >= min_delta,
                "contraste insuficiente ({delta:.1}) en hoja {theme:?}"
            );
        }
        Theme::set_light_mode(prev_light);
    }

    #[test]
    fn replace_text_overlay_paints_opaque_paper_cover() {
        let ops = [super::EditOperation::ReplaceText {
            page: 0,
            rect: super::PdfRect::new(10.0, 20.0, 80.0, 14.0),
            original: "Viejo".to_owned(),
            replacement: "Nuevo".to_owned(),
        }];
        let ctx = egui::Context::default();
        super::Theme::apply(&ctx);
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let page_rect =
                    egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(400.0, 600.0));
                let empty_blocks = super::FxHashMap::default();
                let empty_img_tex = super::FxHashMap::default();
                let empty_preview_tex = super::FxHashMap::default();
                super::paint_edit_overlays(
                    ui,
                    page_rect,
                    0,
                    1.0,
                    super::CanvasEditState {
                        overlays: &ops,
                        ids: &[1],
                        selected_id: Some(1),
                        selected_ids: &[],
                        active_text_box_id: None,
                        show_content_borders: false,
                        detected_blocks: &empty_blocks,
                        hovered_block: None,
                        image_textures: &empty_img_tex,
                        preview_textures: &empty_preview_tex,
                        live_font_keys: &super::FxHashMap::default(),
                        snap_guides: &[],
                        edit_marquee: None,
                    },
                    false,
                    super::ReaderTheme::Light,
                );
            });
        });

        let has_opaque_fill = output.shapes.iter().any(|clipped| match &clipped.shape {
            egui::Shape::Rect(rect) => rect.fill.a() == 255 && rect.rect.width() >= 80.0,
            _ => false,
        });
        assert!(
            has_opaque_fill,
            "ReplaceText debe cubrir el texto original de forma opaca"
        );
        let has_text = output.shapes.iter().any(|clipped| match &clipped.shape {
            egui::Shape::Text(text) => text.galley.job.text == "Nuevo",
            _ => false,
        });
        assert!(has_text, "faltó el texto de reemplazo");
    }

    #[test]
    fn draw_dashed_rect_skips_non_finite_and_caps_segments() {
        let ctx = egui::Context::default();
        super::Theme::apply(&ctx);
        let stroke = egui::Stroke::new(1.0_f32, egui::Color32::WHITE);
        let count_segments = |rect: egui::Rect| {
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    super::draw_dashed_rect(ui.painter(), rect, stroke, 4.0, 3.0);
                });
            });
            output
                .shapes
                .iter()
                .filter(|clipped| matches!(clipped.shape, egui::Shape::LineSegment { .. }))
                .count()
        };

        let nan_rect =
            egui::Rect::from_min_size(egui::pos2(f32::NAN, 10.0), egui::vec2(200.0, 100.0));
        assert_eq!(count_segments(nan_rect), 0);

        let inf_rect =
            egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(f32::INFINITY, 100.0));
        assert_eq!(count_segments(inf_rect), 0);

        let huge_rect =
            egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(20_000.0, 20_000.0));
        let segs = count_segments(huge_rect);
        assert!(
            segs <= super::MAX_DASHES_PER_EDGE * 4,
            "demasiados segmentos: {segs}"
        );
    }

    #[test]
    fn active_textbox_covers_synced_preview_and_redact_hides_opaquely() {
        let tb = woffices_core::TextBoxEdit {
            page: 0,
            original_rect: Some(super::PdfRect::new(10.0, 20.0, 120.0, 24.0)),
            bg_color: super::PdfColor::white(),
            rect: super::PdfRect::new(10.0, 20.0, 140.0, 24.0),
            text: "Hola".to_owned(),
            spans: Vec::new(),
            font_size: 14.0,
            line_height: 1.25,
            first_line_indent: 0.0,
            align: woffices_core::PdfTextAlign::Left,
            color: super::PdfColor::black(),
            family: woffices_core::PdfFontFamily::Helvetica,
            bold: false,
            italic: false,
            underline: false,
            strikethrough: false,
            script: woffices_core::PdfTextScript::Normal,
            letter_spacing: 0.0,
            font_hint: None,
            preserve_original_font: true,
            source_font_name: None,
            rotation_deg: 0.0,
        };
        let ops = [
            super::EditOperation::TextBox(tb),
            super::EditOperation::RedactRect {
                page: 0,
                rect: super::PdfRect::new(20.0, 80.0, 90.0, 90.0),
            },
        ];
        let ctx = egui::Context::default();
        super::Theme::apply(&ctx);

        // Con `synced_preview = true`, el TextBox activo igual debe pintar fondo opaco.
        let synced_out = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let page_rect =
                    egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(400.0, 600.0));
                let empty_blocks = super::FxHashMap::default();
                let empty_img_tex = super::FxHashMap::default();
                let empty_preview_tex = super::FxHashMap::default();
                super::paint_edit_overlays(
                    ui,
                    page_rect,
                    0,
                    1.0,
                    super::CanvasEditState {
                        overlays: &ops,
                        ids: &[1, 2],
                        selected_id: Some(1),
                        selected_ids: &[],
                        active_text_box_id: Some(1),
                        show_content_borders: false,
                        detected_blocks: &empty_blocks,
                        hovered_block: None,
                        image_textures: &empty_img_tex,
                        preview_textures: &empty_preview_tex,
                        live_font_keys: &super::FxHashMap::default(),
                        snap_guides: &[],
                        edit_marquee: None,
                    },
                    true,
                    super::ReaderTheme::Light,
                );
            });
        });
        assert!(
            synced_out
                .shapes
                .iter()
                .any(|clipped| match &clipped.shape {
                    egui::Shape::Rect(rect) => rect.fill.a() == 255 && rect.rect.width() >= 140.0,
                    _ => false,
                }),
            "TextBox activo debe cubrir la vista previa sincronizada detrás del TextEdit"
        );

        // Con `synced_preview = false`, RedactRect debe ocultar de inmediato con fondo opaco.
        let pending_out = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let page_rect =
                    egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(400.0, 600.0));
                let empty_blocks = super::FxHashMap::default();
                let empty_img_tex = super::FxHashMap::default();
                let empty_preview_tex = super::FxHashMap::default();
                super::paint_edit_overlays(
                    ui,
                    page_rect,
                    0,
                    1.0,
                    super::CanvasEditState {
                        overlays: &ops,
                        ids: &[1, 2],
                        selected_id: None,
                        selected_ids: &[],
                        active_text_box_id: None,
                        show_content_borders: false,
                        detected_blocks: &empty_blocks,
                        hovered_block: None,
                        image_textures: &empty_img_tex,
                        preview_textures: &empty_preview_tex,
                        live_font_keys: &super::FxHashMap::default(),
                        snap_guides: &[],
                        edit_marquee: None,
                    },
                    false,
                    super::ReaderTheme::Light,
                );
            });
        });
        assert!(
            pending_out
                .shapes
                .iter()
                .any(|clipped| match &clipped.shape {
                    egui::Shape::Rect(rect) => rect.fill.a() == 255 && rect.rect.height() >= 90.0,
                    _ => false,
                }),
            "RedactRect debe ocultar de forma opaca el objeto mientras sincroniza"
        );
    }

    #[test]
    fn box_handle_cursor_and_rotate_hit_test_follow_rotation() {
        use super::{
            BoxHandle, box_handle_at_rotated, box_handle_cursor, edit_textbox_rotate_handle,
        };
        let rect = egui::Rect::from_min_size(egui::pos2(100.0, 100.0), egui::vec2(120.0, 40.0));
        assert_eq!(
            box_handle_cursor(BoxHandle::Border, 0.0),
            egui::CursorIcon::Move
        );
        assert_eq!(
            box_handle_cursor(BoxHandle::Rotate, 0.0),
            egui::CursorIcon::Grab
        );
        assert_eq!(
            box_handle_cursor(BoxHandle::Left, 0.0),
            egui::CursorIcon::ResizeHorizontal
        );
        assert_eq!(
            box_handle_cursor(BoxHandle::Left, 90.0),
            egui::CursorIcon::ResizeVertical
        );
        assert_eq!(
            box_handle_cursor(BoxHandle::Top, 0.0),
            egui::CursorIcon::ResizeVertical
        );
        assert_eq!(
            box_handle_cursor(BoxHandle::TopLeft, 0.0),
            egui::CursorIcon::ResizeNwSe
        );
        assert_eq!(
            box_handle_cursor(BoxHandle::TopRight, 0.0),
            egui::CursorIcon::ResizeNeSw
        );
        let (_, rot_0) = edit_textbox_rotate_handle(rect, 0.0);
        assert_eq!(box_handle_at_rotated(rect, 0.0, rot_0), BoxHandle::Rotate);
        let (_, rot_90) = edit_textbox_rotate_handle(rect, 90.0);
        assert_eq!(box_handle_at_rotated(rect, 90.0, rot_90), BoxHandle::Rotate);
        assert!(rot_90.x > rect.center().x);
    }

    #[test]
    fn partial_band_keeps_proportional_height_instead_of_stretching() {
        use super::band_bottom_y;
        // Primera franja de 300 pt sobre una hoja de 900 pt con `complete = false`:
        // debe terminar en y=350 (50 + 300), no estirarse hasta y=950.
        assert_eq!(band_bottom_y(50.0, 950.0, 300.0, 1.0, 1.0, false), 350.0);
        // Al completarse la última franja (`complete = true`), ajusta exacto a `rect.max.y`.
        assert_eq!(band_bottom_y(50.0, 950.0, 899.6, 1.0, 1.0, true), 950.0);
        // Nunca debe rebasar `rect.max.y` por redondeo.
        assert_eq!(band_bottom_y(50.0, 950.0, 901.0, 1.0, 1.0, false), 950.0);
        // Presentación/libro con escala distinta de 1.0 (hoja de 1200 pt escalada a 600 pt).
        assert_eq!(band_bottom_y(20.0, 620.0, 400.0, 0.5, 1.0, false), 220.0);
    }

    #[test]
    fn align_page_rect_snaps_origin_and_locks_one_to_one_texel_size() {
        use super::align_page_rect_to_pixels;
        // Origen fraccional y tamaño a ±0.4 px de la textura (ppp = 1.0): fija 1:1 exacto.
        let rect = egui::Rect::from_min_size(egui::pos2(123.37, 45.62), egui::vec2(595.4, 841.7));
        let snapped = align_page_rect_to_pixels(rect, 595, 842, 1.0);
        assert_eq!(snapped.min, egui::pos2(123.0, 46.0));
        assert_eq!(snapped.size(), egui::vec2(595.0, 842.0));

        // HiDPI 1.25x: alinea a múltiplos de 0.8 pt (1 px físico).
        let hidpi = egui::Rect::from_min_size(egui::pos2(10.2, 20.5), egui::vec2(400.0, 600.0));
        let snapped_hidpi = align_page_rect_to_pixels(hidpi, 500, 750, 1.25);
        assert!((snapped_hidpi.min.x - 10.4).abs() < 1e-4);
        assert!((snapped_hidpi.min.y - 20.8).abs() < 1e-4);
        assert!((snapped_hidpi.width() - 400.0).abs() < 1e-4);
        assert!((snapped_hidpi.height() - 600.0).abs() < 1e-4);

        // Escala distinta (p. ej. presentación o Fast): no encoge la hoja al tamaño de textura.
        let scaled = egui::Rect::from_min_size(egui::pos2(10.3, 20.7), egui::vec2(800.3, 1131.6));
        let snapped_scaled = align_page_rect_to_pixels(scaled, 595, 842, 1.0);
        assert_eq!(snapped_scaled.min, egui::pos2(10.0, 21.0));
        assert_eq!(snapped_scaled.max, egui::pos2(811.0, 1152.0));
    }
}
