use eframe::egui;
use crate::theme::ImpeccableTheme;

const ROW_HEIGHT: f32 = 44.0;

pub fn render_sidebar(
    ui: &mut egui::Ui,
    total_pages: usize,
    current_page: usize,
) -> Option<usize> {
    let mut selected_page = None;

    ui.vertical(|ui| {
        ui.add_space(8.0);

        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("📑 ÍNDICE")
                    .size(11.0)
                    .strong()
                    .color(ImpeccableTheme::TEXT_MUTED),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(format!("{} págs", total_pages))
                        .size(11.0)
                        .color(ImpeccableTheme::TEXT_MUTED),
                );
            });
        });

        ui.add_space(4.0);
        ui.separator();
        ui.add_space(4.0);

        // Solo se construyen las filas visibles: escala bien con PDFs grandes.
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, ROW_HEIGHT, total_pages, |ui, row_range| {
                ui.style_mut().spacing.item_spacing = egui::vec2(0.0, 4.0);

                for p in row_range {
                    let is_current = p == current_page;

                    let (bg, border, text_color) = if is_current {
                        (
                            ImpeccableTheme::ACCENT_SUBTLE,
                            egui::Stroke::new(1.5_f32, ImpeccableTheme::ACCENT),
                            ImpeccableTheme::ACCENT_HOVER,
                        )
                    } else {
                        (
                            ImpeccableTheme::BG_CARD,
                            egui::Stroke::new(1.0_f32, ImpeccableTheme::BORDER_SUBTLE),
                            ImpeccableTheme::TEXT_SECONDARY,
                        )
                    };

                    let card_frame = egui::Frame::none()
                        .fill(bg)
                        .stroke(border)
                        .rounding(egui::Rounding::same(6.0))
                        .inner_margin(egui::Margin::symmetric(10.0, 8.0));

                    let response = card_frame.show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(if is_current { "▶" } else { "📄" })
                                    .size(11.0)
                                    .color(text_color),
                            );
                            ui.label(
                                egui::RichText::new(format!("Página {:02}", p + 1))
                                    .size(12.0)
                                    .strong()
                                    .color(if is_current {
                                        egui::Color32::WHITE
                                    } else {
                                        text_color
                                    }),
                            );
                        });
                    });

                    let card_response = ui.interact(
                        response.response.rect,
                        ui.id().with(p),
                        egui::Sense::click(),
                    );

                    if card_response.clicked() {
                        selected_page = Some(p);
                    }
                }
            });
    });

    selected_page
}
