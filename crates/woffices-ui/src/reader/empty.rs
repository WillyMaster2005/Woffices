use egui::{self, Color32, Margin, Rounding, Stroke};

use crate::icons;
use crate::theme::Theme;

pub fn render_empty_state(ui: &mut egui::Ui) -> bool {
    let mut open_clicked = false;

    ui.vertical_centered(|ui| {
        ui.add_space(60.0);

        let outer_frame = egui::Frame::none()
            .fill(Theme::bg_card())
            .stroke(Stroke::new(1.0_f32, Theme::border_card()))
            .rounding(Rounding::same(crate::theme::RADIUS_LG))
            .shadow(egui::Shadow {
                offset: egui::vec2(0.0, 10.0),
                blur: 24.0_f32,
                spread: 0.0_f32,
                color: Color32::from_black_alpha(120),
            })
            .inner_margin(Margin::symmetric(48.0, 40.0));

        outer_frame.show(ui, |ui| {
            ui.set_max_width(560.0);

            let badge_frame = egui::Frame::none()
                .fill(Theme::badge_bg())
                .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                .rounding(Rounding::same(crate::theme::RADIUS_PILL))
                .inner_margin(Margin::symmetric(12.0, 4.0));

            badge_frame.show(ui, |ui| {
                ui.label(
                    egui::RichText::new("WOFFICES DOCS · LECTOR LOCAL")
                        .size(10.0)
                        .strong()
                        .color(Theme::accent_text()),
                );
            });

            ui.add_space(20.0);

            let icon_circle = egui::Frame::none()
                .fill(Theme::accent_subtle())
                .stroke(Stroke::new(1.5_f32, Theme::accent()))
                .rounding(Rounding::same(crate::theme::RADIUS_PILL))
                .inner_margin(Margin::same(16.0));

            // Tamaño fijo: sin él, la etiqueta ocupa todo el ancho y el
            // círculo se convierte en una píldora.
            icon_circle.show(ui, |ui| {
                ui.add_sized(
                    egui::Vec2::splat(38.0),
                    egui::Label::new(
                        egui::RichText::new(icons::FILE_PDF)
                            .size(30.0)
                            .color(Theme::text_primary()),
                    ),
                );
            });

            ui.add_space(16.0);

            ui.label(
                egui::RichText::new("Abrir un documento")
                    .size(24.0)
                    .strong()
                    .color(Theme::text_primary()),
            );

            ui.add_space(8.0);

            ui.label(
                egui::RichText::new(
                    "Lectura continua, temas de hoja y render nativo. Los archivos se leen en su sitio: no se copian ni se envían a ningún servidor.",
                )
                .size(14.0)
                .color(Theme::text_muted()),
            );

            ui.add_space(28.0);

            let btn = egui::Button::new(
                egui::RichText::new("Seleccionar archivo PDF")
                    .size(14.0)
                    .color(Color32::WHITE)
                    .strong(),
            )
            .fill(Theme::accent_fill())
            .rounding(Rounding::same(crate::theme::RADIUS_CARD))
            .min_size(egui::vec2(240.0, 42.0));

            if ui
                .add(btn)
                .on_hover_text("Abrir el selector nativo de Windows")
                .clicked()
            {
                open_clicked = true;
            }

            ui.add_space(12.0);

            ui.label(
                egui::RichText::new("o arrastra y suelta el archivo aquí")
                    .size(12.0)
                    .italics()
                    .color(Theme::text_muted()),
            );

            ui.add_space(32.0);
            ui.separator();
            ui.add_space(20.0);

            ui.label(
                egui::RichText::new("ATAJOS DE LECTURA")
                    .size(10.5)
                    .strong()
                    .color(Theme::text_muted()),
            );

            ui.add_space(8.0);

            ui.horizontal_wrapped(|ui| {
                ui.style_mut().spacing.item_spacing = egui::vec2(12.0, 6.0);

                render_shortcut_pill(ui, "Ctrl + O", "Abrir");
                render_shortcut_pill(ui, "Ctrl +/−", "Zoom");
                render_shortcut_pill(ui, "Ctrl + 0", "100 %");
                render_shortcut_pill(ui, "← / →", "Páginas");
                render_shortcut_pill(ui, "Home / End", "Inicio / fin");
            });
        });
    });

    open_clicked
}

fn render_shortcut_pill(ui: &mut egui::Ui, key: &str, action: &str) {
    ui.horizontal(|ui| {
        ui.style_mut().spacing.item_spacing = egui::vec2(4.0, 0.0);

        let kbd_frame = egui::Frame::none()
            .fill(Theme::bg_subtle())
            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
            .rounding(Rounding::same(crate::theme::RADIUS_SM))
            .inner_margin(Margin::symmetric(6.0, 2.0));

        kbd_frame.show(ui, |ui| {
            ui.label(
                egui::RichText::new(key)
                    .size(11.0)
                    .monospace()
                    .strong()
                    .color(Theme::text_primary()),
            );
        });

        ui.label(
            egui::RichText::new(action)
                .size(11.5)
                .color(Theme::text_muted()),
        );
    });
}
