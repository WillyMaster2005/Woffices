//! Vista editorial de Modo libro (*Hojear*): pliegos centrados con portada
//! suelta opcional, pliegue central discreto y cantos proporcionales al progreso.

use egui::epaint::{Mesh, Vertex};
use egui::{Color32, Pos2, Rect, Rounding, Sense, Shadow, Stroke, Vec2};
use woffices_core::ReaderTheme;

use crate::reader::{PageView, PresentationAction, presentation_click_action};
use crate::theme::{Theme, paper_swatch};

/// Duración de la transición breve al girar de pliego (en milisegundos).
pub const BOOK_TURN_DURATION_MS: u64 = 140;

/// Margen horizontal reservado a cada lado del pliego y sus cantos.
const SPREAD_PADDING_X: f32 = 28.0;
/// Margen vertical reservado arriba y abajo del pliego.
const SPREAD_PADDING_Y: f32 = 10.0;
/// Paso entre trazos de canto lateral (en píxeles lógicos).
const EDGE_STEP_PX: f32 = 2.5;
/// Máximo de trazos de canto por lado (refleja el progreso sin ruido visual).
const MAX_EDGE_LEAVES: u8 = 5;
/// Semiancho de la sombra suave del lomo central (en píxeles lógicos).
const SPINE_HALF_WIDTH: f32 = 14.0;
/// Desplazamiento horizontal inicial de la animación corta de paso de pliego.
const TURN_SLIDE_PX: f32 = 22.0;
/// Escala mínima y máxima admitidas al ajustar el pliego al contenedor.
const MIN_FIT_ZOOM: f32 = 0.1;
const MAX_FIT_ZOOM: f32 = 6.0;

/// Modo de ajuste del pliego en Modo libro.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BookFit {
    /// Ajusta el pliego completo dentro del área visible (sin scroll vertical).
    #[default]
    Spread,
    /// Ajusta el pliego al ancho disponible para ampliar texto pequeño (scroll vertical).
    Width,
}

/// Índices de página (base 0) presentes en un pliego de libro.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BookSpread {
    /// Página izquierda (reverso), si existe en este pliego.
    pub left: Option<usize>,
    /// Página derecha (anverso), si existe en este pliego.
    pub right: Option<usize>,
}

impl BookSpread {
    /// Primera página válida del pliego.
    #[must_use]
    pub const fn first_page(self) -> Option<usize> {
        match (self.left, self.right) {
            (Some(p), _) | (None, Some(p)) => Some(p),
            (None, None) => None,
        }
    }

    /// Última página válida del pliego.
    #[must_use]
    pub const fn last_page(self) -> Option<usize> {
        match (self.left, self.right) {
            (_, Some(p)) | (Some(p), None) => Some(p),
            (None, None) => None,
        }
    }

    /// Indica si el pliego contiene exactamente una página visible.
    #[must_use]
    pub const fn is_single(self) -> bool {
        matches!((self.left, self.right), (Some(_), None) | (None, Some(_)))
    }
}

/// Acción de navegación disparada por clic o clic secundario sobre el libro.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BookAction {
    /// Retrocede al pliego anterior.
    PrevSpread,
    /// Avanza al pliego siguiente.
    NextSpread,
}

/// Estado instantáneo de la transición corta al pasar de pliego.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BookTurnState {
    /// `+1` al avanzar de pliego, `-1` al retroceder.
    pub direction: i8,
    /// Progreso normalizado en `[0.0, 1.0]`.
    pub progress: f32,
}

/// Datos de solo lectura para renderizar el pliego activo.
pub struct BookViewState<'a> {
    /// Tamaño base en puntos PDF de la página izquierda, si existe.
    pub left_size: Option<Vec2>,
    /// Tamaño base en puntos PDF de la página derecha, si existe.
    pub right_size: Option<Vec2>,
    /// Franjas subidas a GPU para la página izquierda, si están listas.
    pub left_view: Option<&'a PageView>,
    /// Franjas subidas a GPU para la página derecha, si están listas.
    pub right_view: Option<&'a PageView>,
    /// Índice de pliego actual (base 0).
    pub spread: usize,
    /// Número total de pliegos del documento.
    pub spread_count: usize,
    /// Tema de papel para color de espera, lomo y cantos.
    pub page_theme: ReaderTheme,
    /// Modo de ajuste (pliego completo o ancho de ventana).
    pub fit: BookFit,
    /// Multiplicador adicional sobre el ajuste (`1.0` = ajuste exacto).
    pub zoom_multiplier: f32,
    /// Desplazamiento vertical dentro del pliego cuando excede el alto visible.
    pub scroll_y: f32,
    /// Si es `false` (p. ej. modal o paleta abierta), no consume clics.
    pub interactive: bool,
    /// Animación opcional de giro corto; `None` renderiza en reposo.
    pub turn: Option<BookTurnState>,
}

/// Salida del fotograma de Modo libro.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BookOutput {
    /// Acción disparada por el usuario, si la hubo.
    pub action: Option<BookAction>,
    /// Zoom lógico efectivo aplicado al pliego para solicitar nitidez a PDFium.
    pub effective_zoom: f32,
    /// Desplazamiento vertical recortado tras el cálculo de geometría.
    pub scroll_y: f32,
    /// Desplazamiento vertical máximo disponible para el pliego actual.
    pub max_scroll_y: f32,
}

/// Total de pliegos para `total_pages` respetando la opción de portada suelta.
#[must_use]
pub fn book_spread_count(total_pages: usize, standalone_cover: bool) -> usize {
    if total_pages == 0 {
        0
    } else if standalone_cover {
        1 + total_pages.saturating_sub(1).div_ceil(2)
    } else {
        total_pages.div_ceil(2)
    }
}

/// Páginas contenidas en el pliego `spread` (recortado al rango válido).
#[must_use]
pub fn book_spread_pages(spread: usize, total_pages: usize, standalone_cover: bool) -> BookSpread {
    if total_pages == 0 {
        return BookSpread {
            left: None,
            right: None,
        };
    }
    let max_spread = book_spread_count(total_pages, standalone_cover).saturating_sub(1);
    let idx = spread.min(max_spread);
    if standalone_cover {
        if idx == 0 {
            BookSpread {
                left: None,
                right: Some(0),
            }
        } else {
            let left = 1 + (idx - 1) * 2;
            let right = (left + 1 < total_pages).then_some(left + 1);
            BookSpread {
                left: Some(left),
                right,
            }
        }
    } else {
        let left = idx * 2;
        let right = (left + 1 < total_pages).then_some(left + 1);
        BookSpread {
            left: Some(left),
            right,
        }
    }
}

/// Índice de pliego que contiene a `page` (recortado a `0..total_pages`).
#[must_use]
pub fn book_page_spread(page: usize, total_pages: usize, standalone_cover: bool) -> usize {
    if total_pages == 0 {
        return 0;
    }
    let p = page.min(total_pages - 1);
    if standalone_cover {
        if p == 0 { 0 } else { 1 + (p - 1) / 2 }
    } else {
        p / 2
    }
}

/// Cantidad discreta de trazos de canto `(izquierda, derecha)` en `0..=5`.
#[must_use]
pub fn book_edge_counts(spread: usize, spread_count: usize) -> (u8, u8) {
    if spread_count <= 1 {
        return (0, 0);
    }
    let clamped = spread.min(spread_count - 1) as f32;
    let last = (spread_count - 1) as f32;
    let progress = clamped / last;
    let max_f = f32::from(MAX_EDGE_LEAVES);
    let left = (progress * max_f).round().clamp(0.0, max_f) as u8;
    let right = ((1.0 - progress) * max_f).round().clamp(0.0, max_f) as u8;
    (left, right)
}

/// Espacio horizontal reservado para `leaves` trazos de canto.
#[inline]
#[must_use]
pub fn book_edge_padding(leaves: u8) -> f32 {
    f32::from(leaves) * EDGE_STEP_PX
}

fn sanitize_page_size(size: Option<Vec2>) -> Option<Vec2> {
    size.filter(|s| s.x.is_finite() && s.y.is_finite() && s.x > 0.0 && s.y > 0.0)
}

/// Calcula el zoom que encaja el pliego completo dentro de `viewport`.
#[must_use]
pub fn book_fit_zoom(
    viewport: Vec2,
    left_size: Option<Vec2>,
    right_size: Option<Vec2>,
    edge_pad: f32,
) -> f32 {
    book_fit_zoom_for_mode(
        viewport,
        left_size,
        right_size,
        edge_pad,
        BookFit::Spread,
        1.0,
    )
}

/// Calcula el zoom según el modo de ajuste (`Spread` o `Width`) y un multiplicador.
#[must_use]
pub fn book_fit_zoom_for_mode(
    viewport: Vec2,
    left_size: Option<Vec2>,
    right_size: Option<Vec2>,
    edge_pad: f32,
    fit: BookFit,
    zoom_multiplier: f32,
) -> f32 {
    let left = sanitize_page_size(left_size);
    let right = sanitize_page_size(right_size);
    let base_w = left.map_or(0.0, |s| s.x) + right.map_or(0.0, |s| s.x);
    let base_h = left.map_or(0.0, |s| s.y).max(right.map_or(0.0, |s| s.y));
    if viewport.x <= 0.0 || viewport.y <= 0.0 || base_w <= 0.0 || base_h <= 0.0 {
        return 1.0;
    }
    let pad = if edge_pad.is_finite() {
        edge_pad.max(0.0)
    } else {
        0.0
    };
    let avail_w = (viewport.x - (SPREAD_PADDING_X + pad) * 2.0).max(1.0);
    let avail_h = (viewport.y - SPREAD_PADDING_Y * 2.0).max(1.0);
    let base = match fit {
        BookFit::Spread => (avail_w / base_w).min(avail_h / base_h),
        BookFit::Width => avail_w / base_w,
    };
    let mult = if zoom_multiplier.is_finite() {
        zoom_multiplier.clamp(0.8, 2.5)
    } else {
        1.0
    };
    let raw = base * mult;
    if raw.is_finite() {
        raw.clamp(MIN_FIT_ZOOM, MAX_FIT_ZOOM)
    } else {
        1.0
    }
}

/// Calcula los rectángulos de pantalla de ambas hojas pegadas al lomo central.
#[must_use]
pub fn book_spread_rects(
    screen: Rect,
    left_size: Option<Vec2>,
    right_size: Option<Vec2>,
    edge_pad: f32,
) -> (Option<Rect>, Option<Rect>, f32) {
    let (left, right, zoom, _, _) = book_spread_rects_with_fit(
        screen,
        left_size,
        right_size,
        edge_pad,
        BookFit::Spread,
        1.0,
        0.0,
    );
    (left, right, zoom)
}

/// Calcula los rectángulos del pliego aplicando modo de ajuste y desplazamiento vertical.
#[must_use]
pub fn book_spread_rects_with_fit(
    screen: Rect,
    left_size: Option<Vec2>,
    right_size: Option<Vec2>,
    edge_pad: f32,
    fit: BookFit,
    zoom_multiplier: f32,
    scroll_y: f32,
) -> (Option<Rect>, Option<Rect>, f32, f32, f32) {
    let left = sanitize_page_size(left_size);
    let right = sanitize_page_size(right_size);
    let zoom = book_fit_zoom_for_mode(screen.size(), left, right, edge_pad, fit, zoom_multiplier);
    let lw = left.map_or(0.0, |s| s.x * zoom);
    let rw = right.map_or(0.0, |s| s.x * zoom);
    let lh = left.map_or(0.0, |s| s.y * zoom);
    let rh = right.map_or(0.0, |s| s.y * zoom);
    let max_h = lh.max(rh);
    let total_content_h = max_h + SPREAD_PADDING_Y * 2.0;
    let max_scroll_y = (total_content_h - screen.height()).max(0.0);
    let clamped_scroll = if scroll_y.is_finite() {
        scroll_y.clamp(0.0, max_scroll_y)
    } else {
        0.0
    };
    let start_x = screen.center().x - (lw + rw) * 0.5;
    let top_y = if max_scroll_y <= 0.0 {
        screen.center().y - max_h * 0.5
    } else {
        screen.min.y + SPREAD_PADDING_Y - clamped_scroll
    };

    let left_rect = left.map(|_| {
        Rect::from_min_size(
            egui::pos2(start_x, top_y + (max_h - lh) * 0.5),
            Vec2::new(lw, lh),
        )
    });
    let right_rect = right.map(|_| {
        Rect::from_min_size(
            egui::pos2(start_x + lw, top_y + (max_h - rh) * 0.5),
            Vec2::new(rw, rh),
        )
    });
    (left_rect, right_rect, zoom, clamped_scroll, max_scroll_y)
}

/// Dibuja una hoja con sus franjas de textura escaladas al rectángulo dado.
fn paint_page_bands(
    painter: &egui::Painter,
    rect: Rect,
    view: Option<&PageView>,
    placeholder: Color32,
    tint: Color32,
) {
    painter.rect_filled(rect, Rounding::ZERO, placeholder);
    let Some(view) = view else {
        return;
    };
    let total_tex_h: f32 = view
        .bands
        .iter()
        .map(|band| band.texture.size()[1] as f32)
        .sum();
    if total_tex_h <= 0.0 {
        return;
    }
    let mut y = rect.min.y;
    for (idx, band) in view.bands.iter().enumerate() {
        let next_y = if idx + 1 == view.bands.len() && view.complete {
            rect.max.y
        } else {
            y + rect.height() * (band.texture.size()[1] as f32 / total_tex_h)
        };
        let band_rect =
            Rect::from_min_max(egui::pos2(rect.min.x, y), egui::pos2(rect.max.x, next_y));
        painter.image(
            band.texture.id(),
            band_rect,
            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            tint,
        );
        y = next_y;
    }
}

/// Pinta la sombra sutil del pliegue central usando un único `Mesh` liviano.
fn paint_spine_shadow(
    painter: &egui::Painter,
    left_rect: Rect,
    right_rect: Rect,
    page_theme: ReaderTheme,
    opacity: f32,
) {
    let top = left_rect.min.y.max(right_rect.min.y);
    let bottom = left_rect.max.y.min(right_rect.max.y);
    if bottom <= top {
        return;
    }
    let spine_x = left_rect.max.x;
    let half = SPINE_HALF_WIDTH.min(left_rect.width().min(right_rect.width()) * 0.25);
    let is_light_sheet = matches!(page_theme, ReaderTheme::Light | ReaderTheme::Sepia);
    let peak_alpha = ((if is_light_sheet { 22.0 } else { 76.0 }) * opacity).round() as u8;
    let line_alpha = ((if is_light_sheet { 20.0 } else { 58.0 }) * opacity).round() as u8;

    let outer = Color32::TRANSPARENT;
    let center = Color32::from_black_alpha(peak_alpha);
    let mut mesh = Mesh::default();
    let uv = Pos2::ZERO;
    mesh.vertices.extend_from_slice(&[
        Vertex {
            pos: egui::pos2(spine_x - half, top),
            uv,
            color: outer,
        },
        Vertex {
            pos: egui::pos2(spine_x, top),
            uv,
            color: center,
        },
        Vertex {
            pos: egui::pos2(spine_x + half, top),
            uv,
            color: outer,
        },
        Vertex {
            pos: egui::pos2(spine_x - half, bottom),
            uv,
            color: outer,
        },
        Vertex {
            pos: egui::pos2(spine_x, bottom),
            uv,
            color: center,
        },
        Vertex {
            pos: egui::pos2(spine_x + half, bottom),
            uv,
            color: outer,
        },
    ]);
    mesh.indices
        .extend_from_slice(&[0, 1, 3, 1, 4, 3, 1, 2, 4, 2, 5, 4]);
    painter.add(egui::Shape::mesh(mesh));
    painter.vline(
        spine_x,
        top..=bottom,
        Stroke::new(1.0_f32, Color32::from_black_alpha(line_alpha)),
    );
}

/// Dibuja trazos finos laterales que sugieren el grosor restante a cada lado.
fn paint_page_edges(
    painter: &egui::Painter,
    book_rect: Rect,
    left_leaves: u8,
    right_leaves: u8,
    page_theme: ReaderTheme,
    opacity: f32,
) {
    let is_light_sheet = matches!(page_theme, ReaderTheme::Light | ReaderTheme::Sepia);
    let base_alpha = if is_light_sheet { 72.0 } else { 52.0 };
    let (paper, _) = paper_swatch(page_theme);
    let edge_color = Color32::from_rgba_unmultiplied(
        paper
            .r()
            .saturating_sub(if is_light_sheet { 36 } else { 0 }),
        paper
            .g()
            .saturating_sub(if is_light_sheet { 36 } else { 0 }),
        paper
            .b()
            .saturating_sub(if is_light_sheet { 36 } else { 0 }),
        (base_alpha * opacity).round() as u8,
    );
    let stroke = Stroke::new(1.0_f32, edge_color);
    let top = book_rect.min.y + 3.0;
    let bottom = book_rect.max.y - 3.0;
    if bottom <= top {
        return;
    }
    for i in 1..=left_leaves {
        let x = book_rect.min.x - f32::from(i) * EDGE_STEP_PX;
        painter.vline(
            x,
            (top + f32::from(i) * 0.5)..=(bottom - f32::from(i) * 0.5),
            stroke,
        );
    }
    for i in 1..=right_leaves {
        let x = book_rect.max.x + f32::from(i) * EDGE_STEP_PX;
        painter.vline(
            x,
            (top + f32::from(i) * 0.5)..=(bottom - f32::from(i) * 0.5),
            stroke,
        );
    }
}

/// Dibuja el pliego actual centrado sobre el fondo del lector.
pub fn render_book(ui: &mut egui::Ui, state: BookViewState<'_>) -> BookOutput {
    let screen = ui.max_rect();
    let sense = if state.interactive {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.allocate_rect(screen, sense);
    let painter = ui.painter().with_clip_rect(screen);
    painter.rect_filled(screen, Rounding::ZERO, Theme::bg_reader());

    let (left_leaves, right_leaves) = book_edge_counts(state.spread, state.spread_count);
    let edge_pad = book_edge_padding(left_leaves.max(right_leaves));
    let (raw_left, raw_right, effective_zoom, clamped_scroll, max_scroll_y) =
        book_spread_rects_with_fit(
            screen,
            state.left_size,
            state.right_size,
            edge_pad,
            state.fit,
            state.zoom_multiplier,
            state.scroll_y,
        );

    let (shift_x, opacity) = match state.turn {
        Some(turn) => {
            let p = turn.progress.clamp(0.0, 1.0);
            let eased = 1.0 - (1.0 - p).powi(3);
            let dir = if turn.direction >= 0 { 1.0 } else { -1.0 };
            (dir * TURN_SLIDE_PX * (1.0 - eased), 0.86 + 0.14 * eased)
        }
        None => (0.0, 1.0),
    };
    let offset = Vec2::new(shift_x, 0.0);
    let left_rect = raw_left.map(|r| r.translate(offset));
    let right_rect = raw_right.map(|r| r.translate(offset));

    let book_rect = match (left_rect, right_rect) {
        (Some(l), Some(r)) => Some(l.union(r)),
        (Some(l), None) => Some(l),
        (None, Some(r)) => Some(r),
        (None, None) => None,
    };

    if let Some(bounds) = book_rect {
        let shadow_color = Theme::shadow_color(38, 150).linear_multiply(opacity);
        painter.add(
            Shadow {
                offset: Vec2::new(0.0, 8.0),
                blur: 24.0,
                spread: 0.0,
                color: shadow_color,
            }
            .as_shape(bounds, Rounding::ZERO),
        );

        paint_page_edges(
            &painter,
            bounds,
            left_leaves,
            right_leaves,
            state.page_theme,
            opacity,
        );
    }

    let (placeholder_raw, _) = paper_swatch(state.page_theme);
    let placeholder = placeholder_raw.linear_multiply(opacity);
    let tint = Color32::WHITE.linear_multiply(opacity);

    if let Some(rect) = left_rect {
        paint_page_bands(&painter, rect, state.left_view, placeholder, tint);
    }
    if let Some(rect) = right_rect {
        paint_page_bands(&painter, rect, state.right_view, placeholder, tint);
    }
    if let (Some(l), Some(r)) = (left_rect, right_rect) {
        paint_spine_shadow(&painter, l, r, state.page_theme, opacity);
    }
    if let Some(bounds) = book_rect {
        let border_alpha = if matches!(state.page_theme, ReaderTheme::Light | ReaderTheme::Sepia) {
            28.0
        } else {
            42.0
        };
        painter.rect_stroke(
            bounds,
            Rounding::ZERO,
            Stroke::new(
                1.0_f32,
                Theme::border_card().linear_multiply(opacity * (border_alpha / 42.0)),
            ),
        );
    }

    let action = if !state.interactive {
        None
    } else if response.secondary_clicked() {
        Some(BookAction::PrevSpread)
    } else if response.clicked() {
        let mapped = response
            .interact_pointer_pos()
            .map(|pos| presentation_click_action(screen, pos))
            .unwrap_or(PresentationAction::NextPage);
        Some(match mapped {
            PresentationAction::PrevPage => BookAction::PrevSpread,
            PresentationAction::NextPage => BookAction::NextSpread,
        })
    } else {
        None
    };

    BookOutput {
        action,
        effective_zoom,
        scroll_y: clamped_scroll,
        max_scroll_y,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spread_math_with_and_without_standalone_cover() {
        assert_eq!(book_spread_count(0, true), 0);
        assert_eq!(book_spread_count(0, false), 0);
        assert_eq!(
            book_spread_pages(0, 0, true),
            BookSpread {
                left: None,
                right: None
            }
        );

        assert_eq!(book_spread_count(1, true), 1);
        assert_eq!(
            book_spread_pages(0, 1, true),
            BookSpread {
                left: None,
                right: Some(0)
            }
        );

        // 4 páginas con portada suelta: [1], [2,3], [4]
        assert_eq!(book_spread_count(4, true), 3);
        assert_eq!(
            book_spread_pages(0, 4, true),
            BookSpread {
                left: None,
                right: Some(0)
            }
        );
        assert_eq!(
            book_spread_pages(1, 4, true),
            BookSpread {
                left: Some(1),
                right: Some(2)
            }
        );
        assert_eq!(
            book_spread_pages(2, 4, true),
            BookSpread {
                left: Some(3),
                right: None
            }
        );

        // 5 páginas sin portada suelta: [1,2], [3,4], [5]
        assert_eq!(book_spread_count(5, false), 3);
        assert_eq!(
            book_spread_pages(0, 5, false),
            BookSpread {
                left: Some(0),
                right: Some(1)
            }
        );
        assert_eq!(
            book_spread_pages(2, 5, false),
            BookSpread {
                left: Some(4),
                right: None
            }
        );

        // Invariante de ida y vuelta para ambos modos.
        for total in [1, 2, 3, 4, 5, 10, 157] {
            for cover in [true, false] {
                for p in 0..total {
                    let s = book_page_spread(p, total, cover);
                    let spread = book_spread_pages(s, total, cover);
                    assert!(
                        spread.left == Some(p) || spread.right == Some(p),
                        "total={total} cover={cover} p={p} -> s={s} ({spread:?})"
                    );
                }
            }
        }
    }

    #[test]
    fn edge_counts_track_progress_and_handle_single_spread() {
        assert_eq!(book_edge_counts(0, 0), (0, 0));
        assert_eq!(book_edge_counts(0, 1), (0, 0));
        assert_eq!(book_edge_counts(0, 5), (0, 5));
        assert_eq!(book_edge_counts(2, 5), (3, 3));
        assert_eq!(book_edge_counts(4, 5), (5, 0));
        assert_eq!(book_edge_counts(99, 5), (5, 0));
    }

    #[test]
    fn mixed_page_sizes_fit_inside_viewport_without_clipping() {
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 720.0));
        let landscape = Vec2::new(842.0, 595.0);
        let portrait = Vec2::new(595.0, 842.0);
        let pad = book_edge_padding(5);
        let (left, right, zoom) = book_spread_rects(screen, Some(landscape), Some(portrait), pad);
        let left = left.expect("left rect");
        let right = right.expect("right rect");
        assert!(zoom.is_finite() && zoom > 0.0);
        assert!((left.max.x - right.min.x).abs() < 0.01);
        assert!(left.min.x >= screen.min.x);
        assert!(right.max.x <= screen.max.x);
        assert!(left.min.y >= screen.min.y && right.min.y >= screen.min.y);
        assert!(left.max.y <= screen.max.y && right.max.y <= screen.max.y);

        // Tamaños cero o NaN no deben romper el cálculo ni devolver NaN.
        let (none_l, none_r, fallback) = book_spread_rects(
            screen,
            Some(Vec2::ZERO),
            Some(Vec2::new(f32::NAN, 10.0)),
            pad,
        );
        assert!(none_l.is_none() && none_r.is_none());
        assert_eq!(fallback, 1.0);
    }

    #[test]
    fn single_page_spread_is_horizontally_centered() {
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0));
        let page = Vec2::new(600.0, 800.0);
        let pad = book_edge_padding(5);
        let (cover_l, cover_r, _) = book_spread_rects(screen, None, Some(page), pad);
        assert!(cover_l.is_none());
        let cover_r = cover_r.expect("cover rect");
        assert!((cover_r.center().x - screen.center().x).abs() < 0.01);

        let (back_l, back_r, _) = book_spread_rects(screen, Some(page), None, pad);
        assert!(back_r.is_none());
        let back_l = back_l.expect("back cover rect");
        assert!((back_l.center().x - screen.center().x).abs() < 0.01);
    }

    #[test]
    fn book_render_respects_interactive_flag_and_click_sides() {
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));

        let click_at = |x: f32, interactive: bool| -> Option<BookAction> {
            let draw_state = |ui: &mut egui::Ui| {
                render_book(
                    ui,
                    BookViewState {
                        left_size: Some(Vec2::new(500.0, 700.0)),
                        right_size: Some(Vec2::new(500.0, 700.0)),
                        left_view: None,
                        right_view: None,
                        spread: 1,
                        spread_count: 5,
                        page_theme: ReaderTheme::DarkSoft,
                        fit: BookFit::Spread,
                        zoom_multiplier: 1.0,
                        scroll_y: 0.0,
                        interactive,
                        turn: None,
                    },
                )
                .action
            };
            let mut out = None;
            // Frame inicial para registrar el rectángulo antes del puntero.
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let _ = draw_state(ui);
                    });
                },
            );
            let move_ev = egui::RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::PointerMoved(egui::pos2(x, 350.0))],
                ..Default::default()
            };
            let _ = ctx.run(move_ev, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let _ = draw_state(ui);
                });
            });
            let press = egui::RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::PointerButton {
                    pos: egui::pos2(x, 350.0),
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            };
            let _ = ctx.run(press, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let _ = draw_state(ui);
                });
            });
            let release = egui::RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::PointerButton {
                    pos: egui::pos2(x, 350.0),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            };
            let _ = ctx.run(release, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    out = draw_state(ui);
                });
            });
            out
        };

        assert_eq!(click_at(100.0, true), Some(BookAction::PrevSpread));
        assert_eq!(click_at(700.0, true), Some(BookAction::NextSpread));
        assert_eq!(click_at(700.0, false), None);
    }

    #[test]
    fn width_fit_enlarges_spread_and_clamps_vertical_scroll() {
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1920.0, 900.0));
        let page = Vec2::new(612.0, 792.0);
        let pad = book_edge_padding(5);
        let spread_zoom = book_fit_zoom_for_mode(
            screen.size(),
            Some(page),
            Some(page),
            pad,
            BookFit::Spread,
            1.0,
        );
        let (_, _, width_zoom, clamped, max_scroll) = book_spread_rects_with_fit(
            screen,
            Some(page),
            Some(page),
            pad,
            BookFit::Width,
            1.0,
            9999.0,
        );
        assert!(width_zoom > spread_zoom * 1.3);
        assert!(max_scroll > 0.0);
        assert!((clamped - max_scroll).abs() < 0.01);
    }
}
