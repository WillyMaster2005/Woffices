use egui::{self, Color32, Margin, Rounding, Stroke};
use woffices_core::ReaderTheme;

use crate::icons;
use crate::theme::Theme;

pub const PAGE_INPUT_ID: &str = "page_jump_input";

pub enum ToolbarAction {
    /// Vuelve a la biblioteca sin cerrar el documento.
    Back,
    OpenFile,
    ToggleSidebar,
    PrevPage,
    NextPage,
    FirstPage,
    LastPage,
    SetPage(usize),
    ZoomIn,
    ZoomOut,
    ResetZoom,
    FitWidth,
    ChangeTheme(ReaderTheme),
}

#[allow(clippy::too_many_arguments)]
pub fn render_toolbar(
    ui: &mut egui::Ui,
    has_document: bool,
    doc_name: Option<&str>,
    current_page: usize,
    total_pages: usize,
    zoom: f32,
    current_theme: ReaderTheme,
    sidebar_open: bool,
    page_input: &mut String,
) -> Option<ToolbarAction> {
    let mut triggered_action = None;

    ui.horizontal(|ui| {
        ui.style_mut().spacing.item_spacing = egui::vec2(8.0, 0.0);

        // La vuelta a la biblioteca va siempre visible, también sin documento.
        let back_btn = egui::Button::new(
            egui::RichText::new(format!("{}  Biblioteca", icons::ARROW_LEFT))
                .size(12.0)
                .color(Theme::text_primary()),
        )
        .fill(Theme::bg_card())
        .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
        .rounding(Rounding::same(6.0));
        if ui
            .add(back_btn)
            .on_hover_text("Volver a la biblioteca (Esc)")
            .clicked()
        {
            triggered_action = Some(ToolbarAction::Back);
        }

        let open_btn = egui::Button::new(
            egui::RichText::new("Abrir PDF")
                .size(13.0)
                .color(Color32::WHITE)
                .strong(),
        )
        .fill(Theme::accent_fill())
        .rounding(Rounding::same(6.0));

        if ui
            .add(open_btn)
            .on_hover_text("Abrir archivo PDF (Ctrl+O)")
            .clicked()
        {
            triggered_action = Some(ToolbarAction::OpenFile);
        }

        if has_document {
            let sidebar_fill = if sidebar_open {
                Theme::accent_subtle()
            } else {
                Theme::bg_card()
            };
            let sidebar_stroke = if sidebar_open {
                Stroke::new(1.0_f32, Theme::accent())
            } else {
                Stroke::new(1.0_f32, Theme::border_subtle())
            };

            let sidebar_btn = egui::Button::new(
                egui::RichText::new(format!(
                    "{}  {}",
                    icons::LIST,
                    if sidebar_open {
                        "Ocultar índice"
                    } else {
                        "Índice"
                    }
                ))
                .size(12.0)
                .color(if sidebar_open {
                    Theme::accent_text()
                } else {
                    Theme::text_primary()
                }),
            )
            .fill(sidebar_fill)
            .stroke(sidebar_stroke)
            .rounding(Rounding::same(6.0));

            if ui.add(sidebar_btn).clicked() {
                triggered_action = Some(ToolbarAction::ToggleSidebar);
            }

            ui.add(egui::Separator::default().vertical());

            // Navegación de páginas con salto numérico directo.
            ui.scope(|ui| {
                ui.style_mut().spacing.item_spacing = egui::vec2(2.0, 0.0);

                let first_btn = egui::Button::new(icons::CARET_DOUBLE_LEFT)
                    .fill(Theme::bg_card())
                    .rounding(Rounding::same(4.0));
                if ui
                    .add_enabled(current_page > 0, first_btn)
                    .on_hover_text("Primera página (Home)")
                    .clicked()
                {
                    triggered_action = Some(ToolbarAction::FirstPage);
                }

                let prev_btn = egui::Button::new(icons::CARET_LEFT)
                    .fill(Theme::bg_card())
                    .rounding(Rounding::same(4.0));
                if ui
                    .add_enabled(current_page > 0, prev_btn)
                    .on_hover_text("Página anterior (← / RePág)")
                    .clicked()
                {
                    triggered_action = Some(ToolbarAction::PrevPage);
                }

                let page_badge = egui::Frame::none()
                    .fill(Theme::bg_card())
                    .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                    .rounding(Rounding::same(5.0))
                    .inner_margin(Margin::symmetric(8.0, 3.0));

                page_badge.show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.style_mut().spacing.item_spacing = egui::vec2(2.0, 0.0);
                        let input = egui::TextEdit::singleline(page_input)
                            .id(egui::Id::new(PAGE_INPUT_ID))
                            .desired_width(30.0)
                            .char_limit(5)
                            .font(egui::TextStyle::Monospace);
                        let response = ui.add(input);
                        let commit = response.lost_focus()
                            || (response.has_focus()
                                && ui.input(|input| input.key_pressed(egui::Key::Enter)));

                        if commit {
                            if let Ok(number) = page_input.trim().parse::<usize>()
                                && (1..=total_pages).contains(&number)
                            {
                                triggered_action = Some(ToolbarAction::SetPage(number - 1));
                            }
                            response.surrender_focus();
                        }

                        ui.label(
                            egui::RichText::new(format!("/ {total_pages}"))
                                .size(12.0)
                                .monospace()
                                .color(Theme::text_muted()),
                        );
                    });
                });

                let next_btn = egui::Button::new(icons::CARET_RIGHT)
                    .fill(Theme::bg_card())
                    .rounding(Rounding::same(4.0));
                if ui
                    .add_enabled(current_page + 1 < total_pages, next_btn)
                    .on_hover_text("Página siguiente (→ / AvPág)")
                    .clicked()
                {
                    triggered_action = Some(ToolbarAction::NextPage);
                }

                let last_btn = egui::Button::new(icons::CARET_DOUBLE_RIGHT)
                    .fill(Theme::bg_card())
                    .rounding(Rounding::same(4.0));
                if ui
                    .add_enabled(current_page + 1 < total_pages, last_btn)
                    .on_hover_text("Última página (End)")
                    .clicked()
                {
                    triggered_action = Some(ToolbarAction::LastPage);
                }
            });

            ui.add(egui::Separator::default().vertical());

            ui.scope(|ui| {
                ui.style_mut().spacing.item_spacing = egui::vec2(2.0, 0.0);

                let zoom_out = egui::Button::new(icons::MINUS)
                    .fill(Theme::bg_card())
                    .rounding(Rounding::same(4.0));
                if ui
                    .add(zoom_out)
                    .on_hover_text("Reducir zoom (Ctrl −)")
                    .clicked()
                {
                    triggered_action = Some(ToolbarAction::ZoomOut);
                }

                let zoom_percent = (zoom * 100.0).round() as i32;
                let reset_btn = egui::Button::new(
                    egui::RichText::new(format!("{zoom_percent} %"))
                        .size(12.0)
                        .monospace()
                        .color(Theme::text_primary()),
                )
                .fill(Theme::bg_card())
                .rounding(Rounding::same(4.0));
                if ui
                    .add(reset_btn)
                    .on_hover_text("Restablecer zoom al 100 % (Ctrl 0)")
                    .clicked()
                {
                    triggered_action = Some(ToolbarAction::ResetZoom);
                }

                let zoom_in = egui::Button::new(icons::PLUS)
                    .fill(Theme::bg_card())
                    .rounding(Rounding::same(4.0));
                if ui
                    .add(zoom_in)
                    .on_hover_text("Aumentar zoom (Ctrl +)")
                    .clicked()
                {
                    triggered_action = Some(ToolbarAction::ZoomIn);
                }

                // Solo icono: la barra lleva páginas, zoom, temas y el nombre
                // del archivo; con texto, «Sepia» quedaba tapado.
                let fit_btn =
                    egui::Button::new(egui::RichText::new(icons::ARROWS_HORIZONTAL).size(13.0))
                        .fill(Theme::bg_card())
                        .rounding(Rounding::same(4.0));
                if ui
                    .add(fit_btn)
                    .on_hover_text("Ajustar al ancho de la ventana")
                    .clicked()
                {
                    triggered_action = Some(ToolbarAction::FitWidth);
                }
            });

            ui.add(egui::Separator::default().vertical());

            ui.scope(|ui| {
                ui.style_mut().spacing.item_spacing = egui::vec2(3.0, 0.0);

                let themes = [
                    (ReaderTheme::DarkSoft, "Oscuro"),
                    (ReaderTheme::Light, "Claro"),
                    (ReaderTheme::DarkInverted, "Invertido"),
                    (ReaderTheme::Sepia, "Sepia"),
                ];

                for (theme_variant, label) in themes {
                    let is_active = current_theme == theme_variant;
                    let (fill, stroke, text_color) = if is_active {
                        (
                            Theme::accent_fill(),
                            Stroke::new(1.0_f32, Theme::accent()),
                            Color32::WHITE,
                        )
                    } else {
                        (
                            Theme::bg_card(),
                            Stroke::new(1.0_f32, Theme::border_subtle()),
                            Theme::text_secondary(),
                        )
                    };

                    let btn = egui::Button::new(
                        egui::RichText::new(label)
                            .size(12.0)
                            .strong()
                            .color(text_color),
                    )
                    .fill(fill)
                    .stroke(stroke)
                    .rounding(Rounding::same(6.0));

                    if ui.add(btn).clicked() && !is_active {
                        triggered_action = Some(ToolbarAction::ChangeTheme(theme_variant));
                    }
                }
            });

            if let Some(name) = doc_name {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let doc_frame = egui::Frame::none()
                        .fill(Theme::bg_card())
                        .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                        .rounding(Rounding::same(6.0))
                        .inner_margin(Margin::symmetric(10.0, 4.0));

                    doc_frame.show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(name)
                                .size(12.0)
                                .color(Theme::text_muted()),
                        );
                    });
                });
            }
        }
    });

    triggered_action
}
