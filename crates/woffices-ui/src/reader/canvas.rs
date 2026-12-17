use std::collections::HashMap;

use egui::{Color32, Rounding, Shadow, Stroke, TextureHandle, Vec2};
use woffices_core::{PageText, ReaderTheme, RenderQuality, TextHit, TextSelection};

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

pub struct PageView {
    /// Franjas de arriba abajo; puede haber menos que la hoja completa
    /// mientras se está subiendo.
    pub bands: Vec<PageBand>,
    pub display_size: Vec2,
    /// Calidad de la última textura subida. `Fast` se sustituye por `Sharp`
    /// cuando el usuario deja de interactuar.
    pub quality: RenderQuality,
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
    /// Doble o triple clic sobre el texto, si lo hubo.
    pub text_click: Option<TextClick>,
    /// Clic derecho sobre una hoja, en coordenadas de pantalla.
    pub context_menu: Option<egui::Pos2>,
    /// Píxeles que el documento debe desplazarse mientras se arrastra texto
    /// cerca del borde visible. Negativo sube, positivo baja.
    pub auto_scroll: Option<f32>,
}

/// Alto de la banda del borde que activa el desplazamiento automático.
pub const AUTO_SCROLL_BAND: f32 = 56.0;
/// Píxeles por fotograma en el fondo de la banda (unos 840 px por segundo).
pub const AUTO_SCROLL_MAX: f32 = 14.0;

/// Desplazamiento por fotograma según dónde esté el puntero.
///
/// Fuera de la banda devuelve 0; dentro crece con la profundidad, y si el
/// puntero sale de la ventana se toma como banda completa. La banda nunca ocupa
/// más de un cuarto del alto visible, para que en ventanas bajas quede centro.
#[must_use]
pub fn auto_scroll_speed(pointer_y: f32, top: f32, bottom: f32) -> f32 {
    let height = (bottom - top).max(1.0);
    let band = AUTO_SCROLL_BAND.min(height * 0.25).max(1.0);
    if pointer_y < top + band {
        let depth = (top + band - pointer_y).clamp(0.0, band);
        -AUTO_SCROLL_MAX * depth / band
    } else if pointer_y > bottom - band {
        let depth = (pointer_y - (bottom - band)).clamp(0.0, band);
        AUTO_SCROLL_MAX * depth / band
    } else {
        0.0
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_canvas(
    ui: &mut egui::Ui,
    page_sizes: &[Vec2],
    zoom: f32,
    views: &HashMap<usize, PageView>,
    texts: &HashMap<usize, PageText>,
    selection: Option<TextSelection>,
    current_page: usize,
    total_pages: usize,
    page_theme: ReaderTheme,
    two_page: bool,
    scroll_to_offset: Option<egui::Vec2>,
    find_hits: &[TextHit],
    find_active: Option<usize>,
    scroll_top: egui::Vec2,
    viewport: egui::Vec2,
    scroll_velocity: f32,
) -> CanvasOutput {
    let _ = current_page;
    let canvas_frame = egui::Frame::none().fill(Theme::bg_reader());

    let mut result = CanvasOutput {
        scroll_offset: egui::Vec2::ZERO,
        viewport_height: ui.available_height(),
        viewport_width: ui.available_width(),
        text_drag: None,
        text_click: None,
        context_menu: None,
        auto_scroll: None,
    };

    // Sin hojas no hay nada que repartir: evita indexar una lista vacía.
    if total_pages == 0 {
        return result;
    }

    canvas_frame.show(ui, |ui| {
        // El arrastre con ratón es para seleccionar texto, no para desplazar:
        // `drag_to_scroll(true)` añadía inercia cinética al soltar el botón.
        let mut scroll = egui::ScrollArea::both()
            .auto_shrink([false, false])
            .drag_to_scroll(false);

        if let Some(offset) = scroll_to_offset {
            scroll = scroll.scroll_offset(egui::vec2(offset.x.max(0.0), offset.y.max(0.0)));
        }

        let output = scroll.show(ui, |ui| {
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.add_space(CANVAS_TOP_MARGIN);

                let page_size = |page: usize| {
                    views.get(&page).map_or_else(
                        || page_sizes.get(page).copied().unwrap_or(Vec2::ZERO) * zoom,
                        |view| view.display_size,
                    )
                };

                let row_count = if two_page {
                    total_pages.div_ceil(2)
                } else {
                    total_pages
                };
                let row_pages = |row: usize| -> (usize, Option<usize>) {
                    if two_page {
                        let left = row * 2;
                        let right = (left + 1 < total_pages).then_some(left + 1);
                        (left, right)
                    } else {
                        (row, None)
                    }
                };
                let row_size = |row: usize| -> Vec2 {
                    let (left, right) = row_pages(row);
                    let ls = page_size(left);
                    if let Some(r) = right {
                        let rs = page_size(r);
                        Vec2::new(ls.x + SPREAD_GAP + rs.x, ls.y.max(rs.y))
                    } else {
                        ls
                    }
                };

                let max_w = (0..row_count)
                    .map(&row_size)
                    .fold(0.0_f32, |acc, size| acc.max(size.x));
                let content_w = max_w + 36.0;
                let viewport_w = ui.available_width();
                // Asegura ancho desplazable; el margen izquierdo se calcula por fila.
                ui.set_min_width(content_w.max(viewport_w));

                let mut tops = Vec::with_capacity(row_count);
                let mut y = CANVAS_TOP_MARGIN;
                for row in 0..row_count {
                    tops.push(y);
                    y += row_size(row).y + PAGE_GAP;
                }
                let total_height = y + CANVAS_BOTTOM_MARGIN;

                let window_start = scroll_top.y - viewport.y;
                let window_end = scroll_top.y + viewport.y * 2.0;
                let mut first = 0;
                while first + 1 < row_count && tops[first + 1] + row_size(first).y < window_start {
                    first += 1;
                }
                let mut last = row_count.saturating_sub(1);
                while last > first && tops[last] > window_end {
                    last -= 1;
                }

                // Hueco de las filas de arriba, en un solo salto.
                ui.add_space(tops[first] - CANVAS_TOP_MARGIN);

                // El arrastre de texto puede cruzar de una hoja a la siguiente:
                // se recuerda dónde empezó el gesto y se busca la hoja bajo el
                // puntero, aunque egui asigne el arrastre a la hoja de origen.
                let drag_origin_id = egui::Id::new("reader_text_drag_origin");
                let pointer_down = ui.input(|input| input.pointer.primary_down());
                let pointer_pressed = ui.input(|input| input.pointer.primary_pressed());
                let pointer_pos = ui.ctx().pointer_latest_pos();
                let mut page_rects: Vec<(usize, egui::Rect)> = Vec::new();

                for row in first..=last {
                    let (left_page, right_page) = row_pages(row);
                    let rsize = row_size(row);
                    let avail_w = viewport_w.max(rsize.x + 36.0);
                    let margin_left = ((avail_w - rsize.x) / 2.0).max(18.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(margin_left);
                        render_page_sheet(
                            ui,
                            left_page,
                            page_size(left_page),
                            zoom,
                            views,
                            texts,
                            selection,
                            page_theme,
                            find_hits,
                            find_active,
                            drag_origin_id,
                            pointer_pressed,
                            &mut page_rects,
                            &mut result,
                        );
                        if let Some(rp) = right_page {
                            ui.add_space(SPREAD_GAP);
                            render_page_sheet(
                                ui,
                                rp,
                                page_size(rp),
                                zoom,
                                views,
                                texts,
                                selection,
                                page_theme,
                                find_hits,
                                find_active,
                                drag_origin_id,
                                pointer_pressed,
                                &mut page_rects,
                                &mut result,
                            );
                        }
                    });
                    ui.add_space(PAGE_GAP);
                }

                // Hueco de las filas de abajo, también en un solo salto.
                let drawn_bottom = tops[last] + row_size(last).y + PAGE_GAP;
                ui.add_space((total_height - drawn_bottom).max(0.0));

                let origin = ui.data(|data| data.get_temp::<usize>(drag_origin_id));
                if !pointer_down {
                    if origin.is_some() {
                        ui.data_mut(|data| data.remove_temp::<usize>(drag_origin_id));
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

                    // Con el puntero en el borde, el documento se mueve solo y
                    // la selección sigue creciendo bajo el cursor.
                    let clip = ui.clip_rect();
                    let speed = auto_scroll_speed(pos.y, clip.top(), clip.bottom());
                    if speed != 0.0 {
                        result.auto_scroll = Some(speed);
                    }
                }
                if !Theme::reduce_motion() && scroll_velocity.abs() > 120.0 {
                    let intensity = ((scroll_velocity.abs() - 120.0) / 2200.0).clamp(0.0, 1.0);
                    let dir = scroll_velocity.signum();
                    let painter = ui.painter();
                    let base_color = Theme::bg_canvas();
                    for &(_, rect) in &page_rects {
                        let edge_h = (6.0 + 14.0 * intensity).min(rect.height() * 0.25);
                        let edge_rect = if dir > 0.0 {
                            egui::Rect::from_min_max(
                                egui::pos2(rect.left(), rect.top() - edge_h),
                                egui::pos2(rect.right(), rect.top()),
                            )
                        } else {
                            egui::Rect::from_min_max(
                                egui::pos2(rect.left(), rect.bottom()),
                                egui::pos2(rect.right(), rect.bottom() + edge_h),
                            )
                        };
                        let color = base_color.linear_multiply((0.18 * intensity).clamp(0.0, 0.2));
                        painter.rect_filled(
                            edge_rect,
                            Rounding::same(crate::theme::RADIUS_CONTROL),
                            color,
                        );
                    }
                }
            });
        });

        result.scroll_offset = output.state.offset;
        result.viewport_height = output.inner_rect.height();
        result.viewport_width = output.inner_rect.width();
    });

    result
}

#[allow(clippy::too_many_arguments)]
fn render_page_sheet(
    ui: &mut egui::Ui,
    page: usize,
    size: Vec2,
    zoom: f32,
    views: &HashMap<usize, PageView>,
    texts: &HashMap<usize, PageText>,
    selection: Option<TextSelection>,
    page_theme: ReaderTheme,
    find_hits: &[TextHit],
    find_active: Option<usize>,
    drag_origin_id: egui::Id,
    pointer_pressed: bool,
    page_rects: &mut Vec<(usize, egui::Rect)>,
    result: &mut CanvasOutput,
) {
    ui.vertical(|ui| {
        ui.set_min_width(size.x);
        ui.set_max_width(size.x);
        let (sheet_fill, sheet_border) = paper_swatch(page_theme);
        let shadow_color = if Theme::is_light_mode() {
            Color32::from_rgba_unmultiplied(42, 34, 24, 38)
        } else {
            Color32::from_black_alpha(140)
        };
        let page_frame = egui::Frame::none()
            .fill(if views.contains_key(&page) {
                Color32::TRANSPARENT
            } else {
                sheet_fill
            })
            .rounding(Rounding::same(crate::theme::RADIUS_XS))
            .stroke(Stroke::new(1.0_f32, sheet_border))
            .shadow(Shadow {
                offset: egui::vec2(0.0, 6.0),
                blur: 24.0,
                spread: 1.0,
                color: shadow_color,
            });

        page_frame.show(ui, |ui| {
            let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
            page_rects.push((page, rect));
            if pointer_pressed && response.is_pointer_button_down_on() {
                ui.data_mut(|data| data.insert_temp(drag_origin_id, page));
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

            if let Some(view) = views.get(&page) {
                let mut top = rect.min.y;
                for band in &view.bands {
                    let band_rect = egui::Rect::from_min_size(
                        egui::pos2(rect.min.x, top),
                        egui::vec2(size.x, band.height),
                    );
                    ui.painter().image(
                        band.texture.id(),
                        band_rect,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    top += band.height;
                }
                if let Some(selected) = selection
                    && let Some(text) = texts.get(&page)
                    && let Some((from, to)) = selected.range_in(page, text.chars.len())
                {
                    paint_selection(ui, rect, text, from, to, zoom);
                }
                paint_find_hits(ui, page, zoom, find_hits, find_active);
            } else {
                let text_rect = egui::Rect::from_center_size(
                    rect.center(),
                    egui::vec2(rect.width().min(240.0), 18.0),
                );
                ui.put(
                    text_rect,
                    egui::Label::new(
                        egui::RichText::new(format!("Preparando la página {}…", page + 1))
                            .size(11.0)
                            .color(Theme::text_muted()),
                    )
                    .selectable(false),
                );
            }
        });
    });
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
) {
    let accent = Theme::accent();
    let color = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 70);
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
fn paint_find_hits(ui: &egui::Ui, page: usize, zoom: f32, hits: &[TextHit], active: Option<usize>) {
    if hits.is_empty() {
        return;
    }

    let accent = Theme::accent();
    let origin = ui.min_rect().min;
    let painter = ui.painter();

    for (index, hit) in hits.iter().enumerate() {
        if hit.page != page {
            continue;
        }
        let is_active = active == Some(index);
        let rect = egui::Rect::from_min_size(
            origin + egui::vec2(hit.x * zoom, hit.y * zoom),
            egui::vec2(hit.width * zoom, hit.height * zoom),
        );
        let alpha = if is_active { 110 } else { 55 };
        painter.rect_filled(
            rect,
            Rounding::same(crate::theme::RADIUS_XS),
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), alpha),
        );
        if is_active {
            painter.rect_stroke(
                rect,
                Rounding::same(crate::theme::RADIUS_XS),
                Stroke::new(1.0_f32, accent),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AUTO_SCROLL_MAX, auto_scroll_speed};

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
        assert!((at_top + AUTO_SCROLL_MAX).abs() < 0.001);

        let near_bottom = auto_scroll_speed(950.0, 0.0, 1000.0);
        let at_bottom = auto_scroll_speed(1000.0, 0.0, 1000.0);
        assert!(near_bottom > 0.0);
        assert!(at_bottom > near_bottom);
        assert!((at_bottom - AUTO_SCROLL_MAX).abs() < 0.001);
    }

    #[test]
    fn auto_scroll_outside_the_window_uses_the_full_band() {
        assert!((auto_scroll_speed(-40.0, 0.0, 1000.0) + AUTO_SCROLL_MAX).abs() < 0.001);
        assert!((auto_scroll_speed(1200.0, 0.0, 1000.0) - AUTO_SCROLL_MAX).abs() < 0.001);
    }

    #[test]
    fn auto_scroll_keeps_a_middle_in_short_windows() {
        // 120 px de alto: la banda es de 30 px por lado y el centro sigue quieto.
        assert_eq!(auto_scroll_speed(60.0, 0.0, 120.0), 0.0);
        assert!(auto_scroll_speed(10.0, 0.0, 120.0) < 0.0);
        assert!(auto_scroll_speed(110.0, 0.0, 120.0) > 0.0);
    }
}
