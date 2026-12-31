//! Vista limpia de modo presentación (`F5`): una página ajustada al alto o
//! ancho de la pantalla completa, sin barra superior, sin panel lateral y sin HUD.

use egui::{Color32, Pos2, Rect, Rounding, Sense, Vec2};
use woffices_core::ReaderTheme;

use crate::reader::PageView;
use crate::theme::paper_swatch;

/// Fondo mate en modo claro para conservar el efecto de proyección sin deslumbrar.
const LIGHT_MODE_STAGE_BG: Color32 = Color32::from_rgb(0x14, 0x12, 0x10);
/// Porcentaje izquierdo de la pantalla que retrocede de página al hacer clic primario.
const PREV_CLICK_FRACTION: f32 = 0.20;
/// Escala mínima y máxima admitidas al ajustar una página al monitor.
const MIN_FIT_ZOOM: f32 = 0.1;
const MAX_FIT_ZOOM: f32 = 6.0;

/// Modo de ajuste de la página durante una presentación.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PresentationFit {
    /// Ajusta la hoja completa dentro del monitor (alto y ancho).
    #[default]
    Page,
    /// Ajusta la hoja al ancho del monitor y permite desplazar verticalmente.
    Width,
}

/// Acción disparada por clic o rueda sobre el escenario de presentación.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentationAction {
    /// Retrocede a la página anterior.
    PrevPage,
    /// Avanza a la página siguiente.
    NextPage,
}

/// Datos de solo lectura para dibujar la diapositiva activa.
pub struct PresentationState<'a> {
    /// Tamaño base de la página en puntos PDF.
    pub page_size: Vec2,
    /// Franjas ya subidas a GPU para la página actual, si están listas.
    pub view: Option<&'a PageView>,
    /// Ajuste activo (página completa o ancho).
    pub fit: PresentationFit,
    /// Desplazamiento vertical actual (solo relevante en [`PresentationFit::Width`]).
    pub scroll_y: f32,
    /// Tema de papel para el color de espera mientras llegan las franjas.
    pub page_theme: ReaderTheme,
    /// Si es `false` (por ejemplo con la paleta `Ctrl+K` abierta), no consume clics.
    pub interactive: bool,
}

/// Salida del fotograma de presentación.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PresentationOutput {
    /// Acción de navegación disparada por el usuario, si la hubo.
    pub action: Option<PresentationAction>,
    /// Desplazamiento vertical recortado tras el dibujo.
    pub scroll_y: f32,
    /// Zoom lógico efectivo aplicado a la página para pedir nitidez exacta a PDFium.
    pub effective_zoom: f32,
}

/// Calcula el factor de zoom que ajusta `page_size` a `viewport` según `fit`.
#[must_use]
pub fn presentation_fit_zoom(viewport: Vec2, page_size: Vec2, fit: PresentationFit) -> f32 {
    if viewport.x <= 0.0 || viewport.y <= 0.0 || page_size.x <= 0.0 || page_size.y <= 0.0 {
        return 1.0;
    }
    let scale_x = viewport.x / page_size.x;
    let scale_y = viewport.y / page_size.y;
    let raw = match fit {
        PresentationFit::Page => scale_x.min(scale_y),
        PresentationFit::Width => scale_x,
    };
    if raw.is_finite() {
        raw.clamp(MIN_FIT_ZOOM, MAX_FIT_ZOOM)
    } else {
        1.0
    }
}

/// Calcula el rectángulo de pantalla de la página y el desplazamiento vertical válido.
#[must_use]
pub fn presentation_page_rect(
    screen: Rect,
    page_size: Vec2,
    fit: PresentationFit,
    scroll_y: f32,
) -> (Rect, f32, f32) {
    let zoom = presentation_fit_zoom(screen.size(), page_size, fit);
    let draw_size = if page_size.x > 0.0 && page_size.y > 0.0 {
        page_size * zoom
    } else {
        Vec2::ZERO
    };
    let max_scroll_y = (draw_size.y - screen.height()).max(0.0);
    let clamped_scroll = match fit {
        PresentationFit::Page => 0.0,
        PresentationFit::Width => scroll_y.clamp(0.0, max_scroll_y),
    };
    let x = screen.center().x - draw_size.x * 0.5;
    let y = if draw_size.y <= screen.height() {
        screen.center().y - draw_size.y * 0.5
    } else {
        screen.min.y - clamped_scroll
    };
    let rect = Rect::from_min_size(egui::pos2(x, y), draw_size);
    (rect, clamped_scroll, max_scroll_y)
}

/// Traduce un clic primario en pantalla a navegación anterior/siguiente.
#[must_use]
pub fn presentation_click_action(screen: Rect, pointer_pos: Pos2) -> PresentationAction {
    if screen.width() > 0.0 && pointer_pos.x <= screen.min.x + screen.width() * PREV_CLICK_FRACTION
    {
        PresentationAction::PrevPage
    } else {
        PresentationAction::NextPage
    }
}

/// Dibuja la página activa a pantalla completa sin ningún control flotante.
pub fn render_presentation(ui: &mut egui::Ui, state: PresentationState<'_>) -> PresentationOutput {
    let screen = ui.max_rect();
    let sense = if state.interactive {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.allocate_rect(screen, sense);
    let painter = ui.painter().with_clip_rect(screen);
    let stage_bg = if crate::theme::Theme::is_light_mode() {
        LIGHT_MODE_STAGE_BG
    } else {
        crate::theme::Theme::bg_reader()
    };
    painter.rect_filled(screen, Rounding::ZERO, stage_bg);

    let effective_zoom = presentation_fit_zoom(screen.size(), state.page_size, state.fit);
    let (page_rect, clamped_scroll, _) =
        presentation_page_rect(screen, state.page_size, state.fit, state.scroll_y);

    if page_rect.width() > 0.0 && page_rect.height() > 0.0 {
        let (placeholder, _) = paper_swatch(state.page_theme);
        painter.rect_filled(page_rect, Rounding::ZERO, placeholder);

        if let Some(view) = state.view {
            let total_tex_h: f32 = view
                .bands
                .iter()
                .map(|band| band.texture.size()[1] as f32)
                .sum();
            if total_tex_h > 0.0 {
                let mut y = page_rect.min.y;
                for (idx, band) in view.bands.iter().enumerate() {
                    let next_y = if idx + 1 == view.bands.len() && view.complete {
                        page_rect.max.y
                    } else {
                        y + page_rect.height() * (band.texture.size()[1] as f32 / total_tex_h)
                    };
                    let band_rect = Rect::from_min_max(
                        egui::pos2(page_rect.min.x, y),
                        egui::pos2(page_rect.max.x, next_y),
                    );
                    painter.image(
                        band.texture.id(),
                        band_rect,
                        Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    y = next_y;
                }
            }
        }
    }

    let action = if !state.interactive {
        None
    } else if response.secondary_clicked() {
        Some(PresentationAction::PrevPage)
    } else if response.clicked() {
        response
            .interact_pointer_pos()
            .map(|pos| presentation_click_action(screen, pos))
            .or(Some(PresentationAction::NextPage))
    } else {
        None
    };

    PresentationOutput {
        action,
        scroll_y: clamped_scroll,
        effective_zoom,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contain_fit_centers_portrait_page_on_landscape_screen() {
        let screen = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1920.0, 1080.0));
        let page = egui::vec2(600.0, 800.0);
        let (rect, scroll_y, max_scroll) =
            presentation_page_rect(screen, page, PresentationFit::Page, 250.0);

        assert!((rect.height() - 1080.0).abs() < 0.01);
        assert!((rect.width() - 810.0).abs() < 0.01);
        assert!((rect.center().x - 960.0).abs() < 0.01);
        assert_eq!(scroll_y, 0.0);
        assert_eq!(max_scroll, 0.0);
    }

    #[test]
    fn width_fit_scrolls_and_clamps_tall_page() {
        let screen = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1000.0, 600.0));
        let page = egui::vec2(500.0, 800.0);
        let (rect, scroll_y, max_scroll) =
            presentation_page_rect(screen, page, PresentationFit::Width, 9999.0);

        assert!((rect.width() - 1000.0).abs() < 0.01);
        assert!((rect.height() - 1600.0).abs() < 0.01);
        assert!((max_scroll - 1000.0).abs() < 0.01);
        assert!((scroll_y - 1000.0).abs() < 0.01);
        assert!((rect.min.y + 1000.0).abs() < 0.01);
    }

    #[test]
    fn zero_page_size_never_produces_nan() {
        let screen = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1280.0, 720.0));
        let zoom = presentation_fit_zoom(screen.size(), Vec2::ZERO, PresentationFit::Page);
        let (rect, scroll_y, max_scroll) =
            presentation_page_rect(screen, Vec2::ZERO, PresentationFit::Width, 50.0);
        assert!(zoom.is_finite());
        assert_eq!(rect.size(), Vec2::ZERO);
        assert_eq!(scroll_y, 0.0);
        assert_eq!(max_scroll, 0.0);
    }

    #[test]
    fn click_left_band_goes_back_and_main_area_advances() {
        let screen = Rect::from_min_size(egui::pos2(100.0, 0.0), egui::vec2(1000.0, 600.0));
        assert_eq!(
            presentation_click_action(screen, egui::pos2(150.0, 300.0)),
            PresentationAction::PrevPage
        );
        assert_eq!(
            presentation_click_action(screen, egui::pos2(300.0, 300.0)),
            PresentationAction::PrevPage
        );
        assert_eq!(
            presentation_click_action(screen, egui::pos2(301.0, 300.0)),
            PresentationAction::NextPage
        );
        assert_eq!(
            presentation_click_action(screen, egui::pos2(900.0, 300.0)),
            PresentationAction::NextPage
        );
    }
}
