use std::collections::HashMap;

use egui::{Margin, Rounding, Shadow, Stroke, TextureHandle, Vec2};
use woffices_core::RenderQuality;

use crate::theme::Theme;

/// Espacio reservado entre hojas: 8 px de aire + ~24 px de la pastilla.
pub const PAGE_GAP: f32 = 32.0;

pub struct PageView {
    pub texture: TextureHandle,
    pub display_size: Vec2,
    /// Calidad de la última textura subida. `Fast` se sustituye por `Sharp`
    /// cuando el usuario deja de interactuar.
    pub quality: RenderQuality,
    /// Generación con la que se renderizó; si no coincide con la actual,
    /// la textura es solo un marcador de posición.
    pub generation: u64,
}

pub struct CanvasOutput {
    pub scroll_offset: f32,
    pub viewport_height: f32,
    pub viewport_width: f32,
}

#[allow(clippy::too_many_arguments)]
pub fn render_canvas(
    ui: &mut egui::Ui,
    page_sizes: &[Vec2],
    zoom: f32,
    views: &HashMap<usize, PageView>,
    current_page: usize,
    total_pages: usize,
    scroll_to_offset: Option<f32>,
) -> CanvasOutput {
    let canvas_frame = egui::Frame::none().fill(Theme::bg_canvas());

    let mut result = CanvasOutput {
        scroll_offset: 0.0,
        viewport_height: ui.available_height(),
        viewport_width: ui.available_width(),
    };

    canvas_frame.show(ui, |ui| {
        let mut scroll = egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .drag_to_scroll(true);

        if let Some(offset) = scroll_to_offset {
            scroll = scroll.scroll_offset(egui::vec2(0.0, offset.max(0.0)));
        }

        let output = scroll.show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(18.0);

                for page in 0..total_pages {
                    let size = views.get(&page).map_or_else(
                        || page_sizes.get(page).copied().unwrap_or(Vec2::ZERO) * zoom,
                        |view| view.display_size,
                    );

                    let page_frame = egui::Frame::none()
                        .rounding(Rounding::same(6.0))
                        .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                        .shadow(Shadow {
                            offset: egui::vec2(0.0, 8.0),
                            blur: 28.0,
                            spread: 4.0,
                            color: egui::Color32::from_black_alpha(150),
                        });

                    page_frame.show(ui, |ui| {
                        ui.set_width(size.x);
                        ui.set_height(size.y);

                        if let Some(view) = views.get(&page) {
                            ui.image(egui::load::SizedTexture::new(view.texture.id(), size));
                        } else {
                            ui.centered_and_justified(|ui| {
                                ui.vertical_centered(|ui| {
                                    ui.spinner();
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "Preparando la página {}…",
                                            page + 1
                                        ))
                                        .size(11.0)
                                        .color(Theme::text_muted()),
                                    );
                                });
                            });
                        }
                    });

                    // La pastilla solo se dibuja en la página activa, pero el
                    // hueco se reserva siempre para que el scroll sea estable.
                    ui.add_space(8.0);
                    if page == current_page {
                        let pill = egui::Frame::none()
                            .fill(Theme::bg_card())
                            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                            .rounding(Rounding::same(20.0))
                            .inner_margin(Margin::symmetric(14.0, 3.0));

                        pill.show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "Página {} de {}  ·  {} %",
                                    page + 1,
                                    total_pages,
                                    (zoom * 100.0).round() as i32
                                ))
                                .size(11.5)
                                .monospace()
                                .color(Theme::text_muted()),
                            );
                        });
                    } else {
                        ui.add_space(24.0);
                    }
                }

                ui.add_space(18.0);
            });
        });

        result.scroll_offset = output.state.offset.y;
        result.viewport_height = output.inner_rect.height();
        result.viewport_width = output.inner_rect.width();
    });

    result
}
