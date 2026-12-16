use egui::{self, Margin, Rounding, Stroke};

use crate::theme::Theme;

const ROW_HEIGHT: f32 = 44.0;

pub fn render_outline(ui: &mut egui::Ui, total_pages: usize, current_page: usize) -> Option<usize> {
    let mut selected_page = None;

    ui.vertical(|ui| {
        ui.add_space(8.0);

        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("ÍNDICE")
                    .size(11.0)
                    .strong()
                    .color(Theme::text_muted()),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(format!("{total_pages} págs"))
                        .size(11.0)
                        .color(Theme::text_muted()),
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

                for page in row_range {
                    let is_current = page == current_page;

                    let (background, border, text_color) = if is_current {
                        (
                            Theme::accent_subtle(),
                            Stroke::new(1.5_f32, Theme::accent()),
                            Theme::text_primary(),
                        )
                    } else {
                        (
                            Theme::bg_card(),
                            Stroke::new(1.0_f32, Theme::border_subtle()),
                            Theme::text_secondary(),
                        )
                    };

                    let card_frame = egui::Frame::none()
                        .fill(background)
                        .stroke(border)
                        .rounding(Rounding::same(crate::theme::RADIUS_CONTROL))
                        .inner_margin(Margin::symmetric(10.0, 8.0));

                    let response = card_frame.show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(if is_current { "›" } else { "·" })
                                    .size(11.0)
                                    .color(if is_current {
                                        Theme::accent_text()
                                    } else {
                                        Theme::text_muted()
                                    }),
                            );
                            ui.label(
                                egui::RichText::new(format!("Página {:02}", page + 1))
                                    .size(12.0)
                                    .strong()
                                    .color(text_color),
                            );
                        });
                    });

                    let card_response = ui.interact(
                        response.response.rect,
                        ui.id().with(page),
                        egui::Sense::click(),
                    );

                    if card_response.clicked() {
                        selected_page = Some(page);
                    }
                }
            });
    });

    selected_page
}
