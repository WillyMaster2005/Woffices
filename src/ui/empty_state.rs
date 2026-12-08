use eframe::egui;
use crate::theme::ImpeccableTheme;

pub fn render_empty_state(ui: &mut egui::Ui) -> bool {
    let mut open_clicked = false;

    ui.vertical_centered(|ui| {
        ui.add_space(60.0);

        // Contenedor principal hero card
        let outer_frame = egui::Frame::none()
            .fill(ImpeccableTheme::BG_CARD)
            .stroke(egui::Stroke::new(1.0_f32, ImpeccableTheme::BORDER_CARD))
            .rounding(egui::Rounding::same(16.0))
            .shadow(egui::Shadow {
                offset: egui::vec2(0.0, 10.0),
                blur: 24.0_f32,
                spread: 0.0_f32,
                color: egui::Color32::from_black_alpha(120),
            })
            .inner_margin(egui::Margin::symmetric(48.0, 40.0));

        outer_frame.show(ui, |ui| {
            ui.set_max_width(560.0);

            // Badge superior de tecnología
            let badge_frame = egui::Frame::none()
                .fill(ImpeccableTheme::BADGE_BG)
                .stroke(egui::Stroke::new(1.0_f32, ImpeccableTheme::BORDER_SUBTLE))
                .rounding(egui::Rounding::same(20.0))
                .inner_margin(egui::Margin::symmetric(12.0, 4.0));

            badge_frame.show(ui, |ui| {
                ui.label(
                    egui::RichText::new("⚡ RUST NATIVE • GPU ACCELERATED • IMPECCABLE")
                        .size(10.0)
                        .strong()
                        .color(ImpeccableTheme::ACCENT_HOVER)
                );
            });

            ui.add_space(20.0);

            // Icono con círculo contenedor
            let icon_circle = egui::Frame::none()
                .fill(ImpeccableTheme::ACCENT_SUBTLE)
                .stroke(egui::Stroke::new(1.5_f32, ImpeccableTheme::ACCENT))
                .rounding(egui::Rounding::same(36.0))
                .inner_margin(egui::Margin::same(16.0));

            icon_circle.show(ui, |ui| {
                ui.label(
                    egui::RichText::new("📄")
                        .size(36.0)
                );
            });

            ui.add_space(16.0);

            ui.label(
                egui::RichText::new("Visor de Documentos PDF")
                    .size(24.0)
                    .strong()
                    .color(ImpeccableTheme::TEXT_PRIMARY)
            );

            ui.add_space(8.0);

            ui.label(
                egui::RichText::new("Lectura nocturna ergonómica, renderizado de alta fidelidad y modo oscuro calibrado para proteger tu vista.")
                    .size(14.0)
                    .color(ImpeccableTheme::TEXT_MUTED)
            );

            ui.add_space(28.0);

            // Botón de acción principal
            let btn = egui::Button::new(
                egui::RichText::new("📂  Seleccionar archivo PDF")
                    .size(14.0)
                    .color(egui::Color32::WHITE)
                    .strong()
            )
            .fill(ImpeccableTheme::ACCENT)
            .rounding(egui::Rounding::same(8.0))
            .min_size(egui::vec2(240.0, 42.0));

            if ui.add(btn).on_hover_text("Abrir selector nativo de Windows").clicked() {
                open_clicked = true;
            }

            ui.add_space(12.0);

            ui.label(
                egui::RichText::new("o simplemente arrastra y suelta tu archivo aquí")
                    .size(12.0)
                    .italics()
                    .color(ImpeccableTheme::TEXT_MUTED)
            );

            ui.add_space(32.0);
            ui.separator();
            ui.add_space(20.0);

            // Atajos de teclado en formato de teclas físicas (KBD Pills)
            ui.label(
                egui::RichText::new("ATAJOS RÁPIDOS DE LECTURA")
                    .size(10.5)
                    .strong()
                    .color(ImpeccableTheme::TEXT_MUTED)
            );

            ui.add_space(8.0);

            ui.horizontal_wrapped(|ui| {
                ui.style_mut().spacing.item_spacing = egui::vec2(12.0, 6.0);

                render_shortcut_pill(ui, "Ctrl + O", "Abrir");
                render_shortcut_pill(ui, "Ctrl + / -", "Zoom");
                render_shortcut_pill(ui, "Ctrl + 0", "100%");
                render_shortcut_pill(ui, "← / →", "Páginas");
                render_shortcut_pill(ui, "Home / End", "Inicio/Fin");
            });
        });
    });

    open_clicked
}

fn render_shortcut_pill(ui: &mut egui::Ui, key: &str, action: &str) {
    ui.horizontal(|ui| {
        ui.style_mut().spacing.item_spacing = egui::vec2(4.0, 0.0);

        let kbd_frame = egui::Frame::none()
            .fill(ImpeccableTheme::BG_SUBTLE)
            .stroke(egui::Stroke::new(1.0_f32, ImpeccableTheme::BORDER_SUBTLE))
            .rounding(egui::Rounding::same(4.0))
            .inner_margin(egui::Margin::symmetric(6.0, 2.0));

        kbd_frame.show(ui, |ui| {
            ui.label(
                egui::RichText::new(key)
                    .size(11.0)
                    .monospace()
                    .strong()
                    .color(ImpeccableTheme::TEXT_PRIMARY)
            );
        });

        ui.label(
            egui::RichText::new(action)
                .size(11.5)
                .color(ImpeccableTheme::TEXT_MUTED)
        );
    });
}
