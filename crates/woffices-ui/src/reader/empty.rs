//! Estado vacío editorial del lector (sin tarjetas anidadas).

use egui::{Color32, Margin, RichText, Rounding, Stroke};

use crate::icons;
use crate::theme::{RADIUS_CARD, RADIUS_CONTROL, Theme, kbd_pill, paint_focus_ring};

/// Dibuja la pantalla vacía del lector y devuelve `true` si se pidió abrir un PDF.
pub fn render_empty_state(ui: &mut egui::Ui) -> bool {
    let mut open_clicked = false;

    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.16).clamp(36.0, 96.0));

        let card = egui::Frame::none()
            .fill(Theme::bg_surface())
            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
            .rounding(Rounding::same(RADIUS_CARD))
            .inner_margin(Margin::symmetric(44.0, 36.0));

        card.show(ui, |ui| {
            ui.set_max_width(480.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(icons::BOOK_OPEN)
                        .size(28.0)
                        .color(Theme::accent_text()),
                );
                ui.add_space(10.0);
                ui.label(
                    RichText::new("SALA DE LECTURA LOCAL")
                        .size(9.5)
                        .strong()
                        .color(Theme::text_muted()),
                );
                ui.add_space(6.0);
                ui.label(
                    Theme::display("Abrir un documento", 26.0)
                        .strong()
                        .color(Theme::text_primary()),
                );
                ui.add_space(8.0);
                ui.label(
                    RichText::new(
                        "Lectura continua, apariencia de papel calibrada y privacidad total. \
                         Los PDFs permanecen en su carpeta original.",
                    )
                    .size(13.0)
                    .color(Theme::text_secondary()),
                );
                ui.add_space(24.0);

                let btn = egui::Button::new(
                    RichText::new(format!("{}  Seleccionar archivo PDF", icons::FOLDER_OPEN))
                        .size(13.0)
                        .strong()
                        .color(Color32::WHITE),
                )
                .fill(Theme::accent_fill())
                .rounding(Rounding::same(RADIUS_CONTROL))
                .min_size(egui::vec2(224.0, 38.0));

                let resp = ui
                    .add(btn)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Abrir el selector nativo de archivos (Ctrl O)");
                if resp.has_focus() {
                    paint_focus_ring(ui.painter(), resp.rect, Rounding::same(RADIUS_CONTROL));
                }
                if resp.clicked() {
                    open_clicked = true;
                }

                ui.add_space(10.0);
                ui.label(
                    RichText::new("o arrastra un PDF directamente sobre la ventana")
                        .size(11.5)
                        .color(Theme::text_muted()),
                );

                ui.add_space(16.0);
                crate::theme::hairline_divider_spaced(ui, 4.0);
                ui.add_space(10.0);

                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(14.0, 6.0);
                    shortcut_hint(ui, "Ctrl O", "Abrir");
                    shortcut_hint(ui, "Ctrl F", "Buscar");
                    shortcut_hint(ui, "Ctrl +/−", "Zoom");
                    shortcut_hint(ui, "I", "Índice");
                });
            });
        });
    });

    open_clicked
}

fn shortcut_hint(ui: &mut egui::Ui, key: &str, action: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        kbd_pill(ui, key);
        ui.label(RichText::new(action).size(11.0).color(Theme::text_muted()));
    });
}
