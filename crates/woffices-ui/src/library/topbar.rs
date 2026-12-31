//! Barra superior, selector de tema rápido y barra de estado inferior de la biblioteca.

use egui::{Align, Color32, Layout, Rect, RichText, Rounding, Stroke, Vec2};

use super::{
    CONTROL_HEIGHT, LibraryAction, LibraryCounts, LibraryView, MIN_SEARCH_WIDTH, format_bytes,
};
use crate::i18n::tr;
use crate::icons;
use crate::settings::UiThemePreference;
use crate::theme::Theme;

/// Botón primario de la barra superior con altura unificada (`CONTROL_HEIGHT`).
pub(super) fn topbar_primary_button(
    ui: &mut egui::Ui,
    label: &str,
    square_icon: bool,
    enabled: bool,
) -> egui::Response {
    ui.scope(|ui| {
        let visuals = ui.visuals_mut();
        visuals.widgets.inactive.weak_bg_fill = Theme::accent_fill();
        visuals.widgets.inactive.bg_fill = Theme::accent_fill();
        visuals.widgets.hovered.weak_bg_fill = Theme::accent_fill_hover();
        visuals.widgets.hovered.bg_fill = Theme::accent_fill_hover();
        visuals.widgets.active.weak_bg_fill = Theme::accent_fill_hover();
        visuals.widgets.active.bg_fill = Theme::accent_fill_hover();
        let button = egui::Button::new(Theme::semibold(label, 12.5).color(Color32::WHITE))
            .stroke(Stroke::NONE)
            .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
        let min_size = if square_icon {
            Vec2::splat(CONTROL_HEIGHT)
        } else {
            Vec2::new(0.0, CONTROL_HEIGHT)
        };
        let response = ui
            .add_enabled(enabled, button.min_size(min_size))
            .on_hover_cursor(if enabled {
                egui::CursorIcon::PointingHand
            } else {
                egui::CursorIcon::Default
            });
        if response.has_focus() {
            crate::theme::paint_focus_ring(
                ui.painter(),
                response.rect,
                Rounding::same(crate::theme::RADIUS_CONTROL),
            );
        }
        response
    })
    .inner
}

/// Botón fantasma de la barra superior con la misma altura que el buscador (`34 px`).
pub(super) fn topbar_ghost_button(
    ui: &mut egui::Ui,
    label: &str,
    square_icon: bool,
) -> egui::Response {
    let min_size = if square_icon {
        Vec2::splat(CONTROL_HEIGHT)
    } else {
        Vec2::new(0.0, CONTROL_HEIGHT)
    };
    let button = egui::Button::new(RichText::new(label).size(12.0).color(Theme::text_primary()))
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(crate::theme::RADIUS_CONTROL))
        .min_size(min_size);
    let response = ui
        .add(button)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.has_focus() {
        crate::theme::paint_focus_ring(
            ui.painter(),
            response.rect,
            Rounding::same(crate::theme::RADIUS_CONTROL),
        );
    }
    response
}

pub(super) fn topbar_theme_chip(theme: UiThemePreference) -> (&'static str, &'static str) {
    match theme {
        UiThemePreference::System => (icons::CIRCLE_HALF, tr("Sistema", "System")),
        UiThemePreference::Dark => (icons::MOON, tr("Obsidiana", "Obsidian")),
        UiThemePreference::WarmDark => (icons::MOON, tr("Noche cálida", "Warm night")),
        UiThemePreference::Light => (icons::SUN, tr("Papel claro", "Warm paper")),
    }
}

pub(super) fn render_topbar_theme_menu(
    ui: &mut egui::Ui,
    button_text: &str,
    active_label: &str,
    current: UiThemePreference,
    compact: bool,
) -> Option<UiThemePreference> {
    let popup_id = egui::Id::new("topbar_theme_menu");
    let is_open = ui.memory(|mem| mem.is_popup_open(popup_id));
    let tooltip = if crate::i18n::is_english() {
        format!("Interface theme: {active_label}")
    } else {
        format!("Tema de la interfaz: {active_label}")
    };
    let response = topbar_ghost_button(ui, button_text, compact).on_hover_text(tooltip);
    if response.clicked() {
        ui.memory_mut(|mem| mem.toggle_popup(popup_id));
    }
    if !is_open {
        return None;
    }

    const MENU_WIDTH: f32 = 244.0;
    let anchor = egui::pos2(response.rect.right(), response.rect.bottom() + 6.0);
    let mut chosen = None;
    let mut close_menu = false;
    let options = [
        (
            UiThemePreference::System,
            tr("Sistema", "System"),
            tr("Sigue a Windows", "Follows Windows"),
        ),
        (
            UiThemePreference::Dark,
            tr("Obsidiana", "Obsidian"),
            tr("Oscuro neutro", "Neutral dark"),
        ),
        (
            UiThemePreference::WarmDark,
            tr("Noche cálida", "Warm night"),
            tr("Espresso nocturno", "Night espresso"),
        ),
        (
            UiThemePreference::Light,
            tr("Papel claro", "Warm paper"),
            tr("Marfil diurno", "Daylight ivory"),
        ),
    ];

    let area_resp = egui::Area::new(popup_id.with("area"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::RIGHT_TOP)
        .fixed_pos(anchor)
        .constrain_to(ui.ctx().screen_rect())
        .show(ui.ctx(), |ui| {
            let frame = crate::theme::context_menu_frame().show(ui, |ui| {
                ui.set_min_width(MENU_WIDTH);
                ui.set_max_width(MENU_WIDTH);
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    ui.label(
                        Theme::semibold(tr("Apariencia", "Appearance"), 10.5)
                            .color(Theme::text_muted()),
                    );
                });
                ui.add_space(2.0);
                for (pref, label, subtitle) in options {
                    if theme_menu_row(ui, pref, label, subtitle, pref == current) {
                        chosen = Some(pref);
                        close_menu = true;
                    }
                }
            });
            crate::theme::paint_top_highlight(
                ui.painter(),
                frame.response.rect,
                crate::theme::RADIUS_CARD,
            );
        });

    let esc_pressed = ui.input(|input| input.key_pressed(egui::Key::Escape));
    let clicked_outside = ui.input(|input| input.pointer.any_pressed())
        && !response.contains_pointer()
        && !area_resp.response.contains_pointer();
    if close_menu || esc_pressed || clicked_outside {
        ui.memory_mut(|mem| mem.close_popup());
    }

    chosen
}

fn theme_menu_row(
    ui: &mut egui::Ui,
    pref: UiThemePreference,
    label: &str,
    subtitle: &str,
    active: bool,
) -> bool {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 40.0), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, active, label)
    });
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let rounding = Rounding::same(crate::theme::RADIUS_SM);
        if active {
            painter.rect_filled(rect, rounding, Theme::accent_subtle());
        } else if response.hovered() {
            painter.rect_filled(rect, rounding, Theme::bg_hover());
        }
        if response.has_focus() {
            crate::theme::paint_focus_ring(painter, rect, rounding);
        }

        let center = egui::pos2(rect.left() + 18.0, rect.center().y);
        let radius = 7.0_f32;
        match pref {
            UiThemePreference::System => {
                // Dos semicírculos (oscuro + claro) para comunicar seguimiento automático del SO.
                let mut left_pts = Vec::with_capacity(14);
                let mut right_pts = Vec::with_capacity(14);
                for i in 0..=12 {
                    let angle =
                        std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * (i as f32 / 12.0);
                    left_pts.push(egui::pos2(
                        center.x + radius * angle.cos(),
                        center.y + radius * angle.sin(),
                    ));
                }
                for i in 0..=12 {
                    let angle =
                        -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * (i as f32 / 12.0);
                    right_pts.push(egui::pos2(
                        center.x + radius * angle.cos(),
                        center.y + radius * angle.sin(),
                    ));
                }
                painter.add(egui::Shape::convex_polygon(
                    left_pts,
                    crate::theme::DARK_TOKENS.bg_canvas,
                    Stroke::NONE,
                ));
                painter.add(egui::Shape::convex_polygon(
                    right_pts,
                    crate::theme::LIGHT_TOKENS.bg_canvas,
                    Stroke::NONE,
                ));
                painter.circle_stroke(center, radius, Stroke::new(1.0_f32, Theme::border_strong()));
            }
            UiThemePreference::Dark => {
                painter.circle_filled(center, radius, crate::theme::DARK_TOKENS.bg_canvas);
                painter.circle_stroke(
                    center,
                    radius,
                    Stroke::new(1.0_f32, crate::theme::DARK_TOKENS.border_strong),
                );
            }
            UiThemePreference::WarmDark => {
                painter.circle_filled(center, radius, crate::theme::WARM_DARK_TOKENS.bg_canvas);
                painter.circle_stroke(
                    center,
                    radius,
                    Stroke::new(1.25_f32, crate::theme::WARM_DARK_TOKENS.accent),
                );
            }
            UiThemePreference::Light => {
                painter.circle_filled(center, radius, crate::theme::LIGHT_TOKENS.bg_canvas);
                painter.circle_stroke(
                    center,
                    radius,
                    Stroke::new(1.0_f32, crate::theme::LIGHT_TOKENS.border_strong),
                );
            }
        }

        let text_left = rect.left() + 34.0;
        painter.text(
            egui::pos2(text_left, rect.top() + 14.0),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(12.0),
            Theme::text_primary(),
        );
        painter.text(
            egui::pos2(text_left, rect.top() + 27.5),
            egui::Align2::LEFT_CENTER,
            subtitle,
            egui::FontId::proportional(10.0),
            Theme::text_muted(),
        );
        if active {
            painter.text(
                egui::pos2(rect.right() - 12.0, rect.center().y),
                egui::Align2::RIGHT_CENTER,
                icons::CHECK,
                egui::FontId::proportional(12.0),
                Theme::accent_text(),
            );
        }
    }
    response.clicked()
}

/// Indica si los botones de la barra superior caben con su texto y dejan al
/// buscador al menos [`MIN_SEARCH_WIDTH`] puntos.
pub(super) fn topbar_buttons_fit(ui: &egui::Ui, labels: &[String]) -> bool {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let padding = 2.0 * ui.spacing().button_padding.x;
    let spacing = ui.spacing().item_spacing.x;
    let buttons: f32 = labels
        .iter()
        .map(|label| {
            let galley =
                ui.fonts(|fonts| fonts.layout_no_wrap(label.clone(), font.clone(), Color32::WHITE));
            galley.size().x + padding
        })
        .sum();
    let needed = buttons + spacing * labels.len() as f32 + MIN_SEARCH_WIDTH;
    ui.available_width() >= needed
}

/// «1 documento», «2 documentos»: el recuento no deforma el sustantivo.
pub(super) fn count_label(count: u64, one: &str, many: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else {
        format!("{count} {many}")
    }
}

pub(super) fn render_status_bar(
    ctx: &egui::Context,
    view: &LibraryView,
    counts: &LibraryCounts,
    visible: usize,
    importing: bool,
    action: &mut Option<LibraryAction>,
) {
    egui::TopBottomPanel::bottom("library_status")
        .show_separator_line(true)
        .frame(
            egui::Frame::none()
                .fill(Theme::bg_canvas())
                .inner_margin(egui::Margin::symmetric(24.0, 8.0)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{} · {} · {}",
                        count_label(
                            counts.all as u64,
                            tr("documento", "document"),
                            tr("documentos", "documents"),
                        ),
                        count_label(counts.pages, tr("página", "page"), tr("páginas", "pages")),
                        format_bytes(counts.size)
                    ))
                    .size(11.0)
                    .color(Theme::text_secondary()),
                );

                if visible != counts.all {
                    ui.label(
                        RichText::new(if crate::i18n::is_english() {
                            format!("Showing {visible} of {}", counts.all)
                        } else {
                            format!("Mostrando {visible} de {}", counts.all)
                        })
                        .size(11.0)
                        .color(Theme::text_secondary()),
                    );
                }

                if counts.broken() > 0 {
                    ui.label(
                        RichText::new(if crate::i18n::is_english() {
                            format!("{} need attention", counts.broken())
                        } else {
                            format!("{} necesitan atención", counts.broken())
                        })
                        .size(11.0)
                        .color(Theme::danger()),
                    );
                }

                if view.ingest_paused {
                    let bg = crate::theme::lerp_color(Theme::bg_surface(), Theme::warning(), 0.14);
                    let border =
                        crate::theme::lerp_color(Theme::bg_surface(), Theme::warning(), 0.35);
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!(
                                    "{}  {}",
                                    icons::PAUSE,
                                    tr("Ingesta en pausa · Reanudar", "Ingestion paused · Resume")
                                ))
                                .size(10.5)
                                .color(Theme::warning()),
                            )
                            .fill(bg)
                            .stroke(Stroke::new(1.0_f32, border))
                            .rounding(Rounding::same(crate::theme::RADIUS_PILL)),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(tr(
                            "Reanudar vigilancia, reconciliaciones y extracción de texto",
                            "Resume watching, reconciliation, and text extraction",
                        ))
                        .clicked()
                    {
                        *action = Some(LibraryAction::ToggleIngestPaused);
                    }
                } else if importing
                    && ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!(
                                    "{}  {}",
                                    icons::PAUSE,
                                    tr("Pausar ingesta", "Pause ingestion")
                                ))
                                .size(10.5)
                                .color(Theme::text_secondary()),
                            )
                            .fill(Theme::bg_subtle())
                            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                            .rounding(Rounding::same(crate::theme::RADIUS_PILL)),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(tr(
                            "Pausar la ingesta automática en segundo plano",
                            "Pause automatic background ingestion",
                        ))
                        .clicked()
                {
                    *action = Some(LibraryAction::ToggleIngestPaused);
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if status_shortcut_hint(
                        ui,
                        tr("Atajos", "Shortcuts"),
                        "F1",
                        tr("Ver atajos de teclado (F1)", "View keyboard shortcuts (F1)"),
                    ) {
                        *action = Some(LibraryAction::ShowShortcuts);
                    }
                    ui.label(RichText::new("·").size(10.5).color(Theme::text_muted()));
                    if status_shortcut_hint(
                        ui,
                        tr("Comandos", "Commands"),
                        "Ctrl K",
                        tr(
                            "Abrir la paleta de comandos (Ctrl+K)",
                            "Open command palette (Ctrl+K)",
                        ),
                    ) {
                        *action = Some(LibraryAction::OpenPalette);
                    }
                });
            });
        });
}

fn status_shortcut_hint(ui: &mut egui::Ui, label: &str, keys: &str, tooltip: &str) -> bool {
    let label_font = egui::FontId::proportional(10.5);
    let keys_font = egui::FontId::monospace(9.0);
    let gap = 5.0_f32;
    let pad_x = 6.0_f32;
    let label_w = ui
        .fonts(|f| f.layout_no_wrap(label.to_owned(), label_font.clone(), Color32::WHITE))
        .size()
        .x;
    let keys_w = ui
        .fonts(|f| f.layout_no_wrap(keys.to_owned(), keys_font.clone(), Color32::WHITE))
        .size()
        .x;
    let pill_w = keys_w + 8.0;
    let total_w = pad_x + label_w + gap + pill_w + pad_x;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(total_w, 20.0), egui::Sense::click());
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip);

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let rounding = Rounding::same(crate::theme::RADIUS_SM);
        if response.hovered() {
            painter.rect_filled(rect, rounding, Theme::bg_hover());
        }
        if response.has_focus() {
            crate::theme::paint_focus_ring(painter, rect, rounding);
        }
        let text_color = if response.hovered() {
            Theme::text_primary()
        } else {
            Theme::text_muted()
        };
        painter.text(
            egui::pos2(rect.left() + pad_x, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            label_font,
            text_color,
        );
        let pill_rect = Rect::from_center_size(
            egui::pos2(rect.right() - pad_x - pill_w * 0.5, rect.center().y),
            Vec2::new(pill_w, 16.0),
        );
        painter.rect(
            pill_rect,
            Rounding::same(crate::theme::RADIUS_XS),
            Theme::bg_card(),
            Stroke::new(1.0_f32, Theme::border_subtle()),
        );
        painter.text(
            pill_rect.center(),
            egui::Align2::CENTER_CENTER,
            keys,
            keys_font,
            text_color,
        );
    }

    response.clicked()
}
