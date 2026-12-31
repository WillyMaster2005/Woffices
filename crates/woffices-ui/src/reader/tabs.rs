//! Barra de pestañas estilizada del lector (estilo moderno sin bordes pesados).
//!
//! Las pestañas inactivas flotan limpias sin marco rígido, mostrando su botón
//! de cierre solo al pasar el cursor; la activa se eleva como cápsula suave con
//! acento inferior y todas admiten cierre con clic central.

use egui::{Align2, Color32, FontId, Rounding, Sense, Stroke};

use crate::i18n::tr;
use crate::icons;
use crate::theme::{RADIUS_CONTROL, RADIUS_SM, RADIUS_XS, Theme, paint_focus_ring};

/// Ancho máximo del título antes de recortarlo.
const TITLE_MAX_CHARS: usize = 26;
/// Margen interior horizontal de cada pestaña.
const TAB_PADDING: f32 = 10.0;
/// Área interactiva del botón de cerrar.
const CLOSE_SIZE: f32 = 18.0;
/// Máximo de recientes que se muestran en el menú del `+`.
const MAX_RECENT_MENU_ITEMS: usize = 5;

/// Acción pedida desde la barra de pestañas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabAction {
    /// Activa la pestaña de esa posición.
    Select(usize),
    /// Cierra la pestaña de esa posición.
    Close(usize),
    /// Cierra todas las pestañas excepto la de esa posición.
    CloseOthers(usize),
    /// Cierra todas las pestañas abiertas.
    CloseAll,
    /// Muestra en el Explorador el archivo de esa pestaña.
    Reveal(usize),
    /// Abre la pestaña en el panel derecho de la vista dividida.
    OpenInSplit(usize),
    /// Abre el diálogo para elegir un archivo.
    OpenFile,
    /// Abre un reciente por su índice en la lista entregada.
    OpenRecent(usize),
    /// Vuelve a la biblioteca.
    GoLibrary,
}

/// Lo que la barra necesita saber de cada pestaña.
pub struct TabView<'a> {
    /// Nombre corto que se dibuja.
    pub title: &'a str,
    /// Texto del tooltip: la ruta completa.
    pub path: &'a str,
}

/// Entrada de reciente para el menú del botón `+`.
pub struct RecentTabItem<'a> {
    /// Nombre corto del archivo.
    pub title: &'a str,
    /// Ruta completa, usada como tooltip.
    pub path: &'a str,
}

/// Dibuja la barra y devuelve la acción, si la hay.
#[must_use]
pub fn render_tabs(
    ui: &mut egui::Ui,
    tabs: &[TabView<'_>],
    active: usize,
    recents: &[RecentTabItem<'_>],
    can_split: bool,
) -> Option<TabAction> {
    let mut action = None;
    let state_id = ui.make_persistent_id("reader_tabs_overflow");
    let (prev_offset, prev_content_w, prev_view_w) = ui
        .data(|d| d.get_temp::<(f32, f32, f32)>(state_id))
        .unwrap_or((0.0, 0.0, 0.0));
    let max_scroll = (prev_content_w - prev_view_w).max(0.0);
    let has_overflow = max_scroll > 1.0;
    let chevrons_w = if has_overflow { 52.0 } else { 0.0 };
    let list_btn_w = if tabs.is_empty() { 0.0 } else { 52.0 };
    let scroll_width = (ui.available_width() - 38.0 - list_btn_w - chevrons_w).max(100.0);
    let mut scroll_delta_x = 0.0_f32;

    ui.horizontal(|ui| {
        ui.style_mut().spacing.item_spacing = egui::vec2(3.0, 0.0);

        if has_overflow {
            let can_left = prev_offset > 1.0;
            if tab_chevron_button(ui, icons::CARET_LEFT, can_left)
                .on_hover_text(tr("Pestañas anteriores", "Previous tabs"))
                .clicked()
            {
                scroll_delta_x -= (prev_view_w * 0.65).max(140.0);
            }
        }

        let scroll_area = egui::ScrollArea::horizontal()
            .id_salt("reader_tabs_scroll")
            .max_width(scroll_width)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
        let pending_offset_id = state_id.with("pending_offset");
        let pending_offset = ui.data_mut(|d| d.get_temp::<f32>(pending_offset_id));
        let scroll_area = if let Some(offset) = pending_offset {
            ui.data_mut(|d| d.remove::<f32>(pending_offset_id));
            scroll_area.horizontal_scroll_offset(offset)
        } else {
            scroll_area
        };

        let output = scroll_area.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.style_mut().spacing.item_spacing = egui::vec2(3.0, 0.0);
                for (index, tab) in tabs.iter().enumerate() {
                    if index > 0 && index != active && index != active + 1 {
                        let (_, sep) = ui.allocate_space(egui::vec2(3.0, 14.0));
                        ui.painter().vline(
                            sep.center().x,
                            sep.y_range(),
                            Stroke::new(1.0_f32, Theme::border_subtle().gamma_multiply(0.55)),
                        );
                    }
                    if let Some(next) =
                        tab_button(ui, index, tab, index == active, tabs.len() > 1, can_split)
                    {
                        action = Some(next);
                    }
                }
            });
        });

        let hovered_strip = ui.rect_contains_pointer(output.inner_rect);
        if hovered_strip && has_overflow {
            let wheel_y = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel_y.abs() > 0.1 {
                scroll_delta_x -= wheel_y;
            }
        }
        let next_max = (output.content_size.x - output.inner_rect.width()).max(0.0);
        if scroll_delta_x.abs() > 0.1 {
            let target = (output.state.offset.x + scroll_delta_x).clamp(0.0, next_max);
            ui.data_mut(|d| d.insert_temp(pending_offset_id, target));
            ui.ctx().request_repaint();
        }
        ui.data_mut(|d| {
            d.insert_temp(
                state_id,
                (
                    output.state.offset.x,
                    output.content_size.x,
                    output.inner_rect.width(),
                ),
            );
        });

        if has_overflow {
            let can_right = output.state.offset.x + 1.0 < next_max;
            if tab_chevron_button(ui, icons::CARET_RIGHT, can_right)
                .on_hover_text(tr("Siguientes pestañas", "Next tabs"))
                .clicked()
            {
                let target = (output.state.offset.x
                    + (output.inner_rect.width() * 0.65).max(140.0))
                .clamp(0.0, next_max);
                ui.data_mut(|d| d.insert_temp(pending_offset_id, target));
                ui.ctx().request_repaint();
            }
        }

        if !tabs.is_empty() {
            ui.add_space(4.0);
            if let Some(next) = tabs_list_button(ui, tabs, active) {
                action = Some(next);
            }
        }

        ui.add_space(4.0);
        if let Some(next) = open_button(ui, recents) {
            action = Some(next);
        }
    });

    action
}

fn tab_chevron_button(ui: &mut egui::Ui, icon: &str, enabled: bool) -> egui::Response {
    let button = egui::Button::new(egui::RichText::new(icon).size(10.5).color(if enabled {
        Theme::text_secondary()
    } else {
        Theme::text_muted().gamma_multiply(0.35)
    }))
    .fill(Color32::TRANSPARENT)
    .stroke(Stroke::NONE)
    .rounding(Rounding::same(RADIUS_SM))
    .min_size(egui::vec2(24.0, 26.0));
    let response = ui.add_enabled(enabled, button);
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Una pestaña estilizada: cierre visible en activa/hover y soporte de clic central.
fn tab_button(
    ui: &mut egui::Ui,
    index: usize,
    tab: &TabView<'_>,
    active: bool,
    can_close_others: bool,
    can_split: bool,
) -> Option<TabAction> {
    let mut action = None;
    let font = FontId::proportional(12.0);
    let title = shorten(
        crate::display::clean_display_title(tab.title),
        TITLE_MAX_CHARS,
    );
    let text_width = ui
        .painter()
        .layout_no_wrap(title.clone(), font.clone(), Theme::text_primary())
        .size()
        .x;
    let width = (text_width + TAB_PADDING * 2.0 + CLOSE_SIZE + 8.0).max(102.0);

    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 28.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let close_rect = egui::Rect::from_center_size(
        egui::pos2(
            rect.right() - TAB_PADDING * 0.7 - CLOSE_SIZE / 2.0,
            rect.center().y,
        ),
        egui::vec2(CLOSE_SIZE, CLOSE_SIZE),
    );
    let close = ui
        .interact(
            close_rect,
            ui.id().with(("reader_tab_close", index)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);

    let hovered = response.hovered() || close.hovered();
    let hover_t = crate::theme::animate_bool_smooth(
        ui.ctx(),
        ui.id().with(("reader_tab_hover", index)),
        hovered,
        Theme::anim_time(0.14),
    );

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let fill = if active {
            Theme::bg_card()
        } else {
            crate::theme::lerp_color(Color32::TRANSPARENT, Theme::bg_hover(), hover_t * 0.75)
        };
        let stroke = if active {
            Stroke::new(1.0_f32, Theme::border_subtle())
        } else {
            Stroke::NONE
        };
        painter.rect(rect, Rounding::same(RADIUS_CONTROL), fill, stroke);
        if active {
            crate::theme::paint_top_highlight(painter, rect, RADIUS_CONTROL);
        }
        if response.has_focus() {
            paint_focus_ring(painter, rect, Rounding::same(RADIUS_CONTROL));
        }

        let text_color = if active {
            Theme::text_primary()
        } else if hovered {
            Theme::text_secondary()
        } else {
            Theme::text_muted()
        };
        let show_close = active || hover_t > 0.05;
        let text_right = if show_close {
            close_rect.left() - 4.0
        } else {
            rect.right() - TAB_PADDING
        };
        let clip = egui::Rect::from_min_max(
            egui::pos2(rect.left() + TAB_PADDING, rect.top()),
            egui::pos2(text_right, rect.bottom()),
        );
        painter.with_clip_rect(clip).text(
            egui::pos2(rect.left() + TAB_PADDING, rect.center().y),
            Align2::LEFT_CENTER,
            title,
            font,
            text_color,
        );

        if show_close {
            if close.hovered() {
                painter.rect_filled(close_rect, Rounding::same(RADIUS_SM), Theme::bg_hover());
            }
            painter.text(
                close_rect.center(),
                Align2::CENTER_CENTER,
                icons::X,
                FontId::proportional(11.0),
                if close.hovered() {
                    Theme::text_primary()
                } else {
                    Theme::text_muted()
                },
            );
        }

        if active {
            let line = egui::Rect::from_min_max(
                egui::pos2(rect.left() + 10.0, rect.bottom() - 2.0),
                egui::pos2(rect.right() - 10.0, rect.bottom()),
            );
            painter.rect_filled(line, Rounding::same(RADIUS_XS), Theme::accent());
        }
    }

    if close.clicked() || response.middle_clicked() {
        action = Some(TabAction::Close(index));
    } else if response.clicked() {
        action = Some(TabAction::Select(index));
    }

    response.context_menu(|ui| {
        const TAB_MENU_WIDTH: f32 = 236.0;
        ui.set_min_width(TAB_MENU_WIDTH);
        ui.set_max_width(TAB_MENU_WIDTH);
        ui.spacing_mut().item_spacing.y = 2.0;
        if crate::theme::context_menu_item(
            ui,
            icons::X,
            tr("Cerrar", "Close"),
            Some("Ctrl W"),
            true,
        ) {
            action = Some(TabAction::Close(index));
            ui.close_menu();
        }
        if crate::theme::context_menu_item(
            ui,
            icons::X_CIRCLE,
            tr("Cerrar otras", "Close others"),
            None,
            can_close_others,
        ) {
            action = Some(TabAction::CloseOthers(index));
            ui.close_menu();
        }
        crate::theme::hairline_divider_spaced(ui, 4.0);
        if crate::theme::context_menu_item_tipped(
            ui,
            icons::COLUMNS,
            tr("Abrir en panel derecho", "Open in right pane"),
            None,
            can_split,
            (!can_split).then(|| {
                tr(
                    "Sal de Editar para usar Vista dividida",
                    "Exit Edit mode to use Split view",
                )
            }),
        ) {
            action = Some(TabAction::OpenInSplit(index));
            ui.close_menu();
        }
        if crate::theme::context_menu_item(
            ui,
            icons::FOLDER_OPEN,
            tr("Mostrar en el Explorador", "Show in Explorer"),
            None,
            true,
        ) {
            action = Some(TabAction::Reveal(index));
            ui.close_menu();
        }
    });

    crate::theme::non_interactive_hover_text(response, tab.path);
    if close.hovered() {
        close.on_hover_text(tr(
            "Cerrar pestaña (Ctrl W / clic central)",
            "Close tab (Ctrl W / middle-click)",
        ));
    }

    action
}

/// Botón con contador que abre un popover vertical con todas las pestañas abiertas.
fn tabs_list_button(ui: &mut egui::Ui, tabs: &[TabView<'_>], active: usize) -> Option<TabAction> {
    let mut action = None;
    let popup_id = ui.make_persistent_id("reader_tabs_list_popup");
    let filter_id = popup_id.with("filter");
    let filter_input_id = popup_id.with("filter_input");
    let was_open = ui.memory(|mem| mem.is_popup_open(popup_id));

    let count_label = tabs.len().to_string();
    let fg = if was_open {
        Theme::text_primary()
    } else {
        Theme::text_secondary()
    };
    let button = egui::Button::new(
        egui::RichText::new(format!("{count_label} {}", icons::CARET_DOWN))
            .size(11.0)
            .color(fg),
    )
    .fill(if was_open {
        Theme::bg_hover()
    } else {
        Color32::TRANSPARENT
    })
    .stroke(Stroke::new(
        1.0_f32,
        if was_open {
            Theme::border_subtle()
        } else {
            Color32::TRANSPARENT
        },
    ))
    .rounding(Rounding::same(RADIUS_CONTROL))
    .min_size(egui::vec2(44.0, 28.0));

    let tooltip = if crate::i18n::is_english() {
        format!("Open tabs ({})", tabs.len())
    } else {
        format!("Pestañas abiertas ({})", tabs.len())
    };
    let response = ui
        .add(button)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip);
    if response.has_focus() {
        paint_focus_ring(ui.painter(), response.rect, Rounding::same(RADIUS_CONTROL));
    }
    if response.clicked() {
        ui.memory_mut(|mem| mem.toggle_popup(popup_id));
    }

    let is_open = ui.memory(|mem| mem.is_popup_open(popup_id));
    let just_opened = is_open && !was_open;
    if just_opened {
        ui.data_mut(|d| d.insert_temp(filter_id, String::new()));
    }

    if is_open {
        const MENU_WIDTH: f32 = 316.0;
        const LIST_MAX_HEIGHT: f32 = 320.0;
        let anchor = egui::pos2(response.rect.right(), response.rect.bottom() + 6.0);
        let mut close_menu = false;
        let mut filter = ui
            .data(|d| d.get_temp::<String>(filter_id))
            .unwrap_or_default();

        let area_resp = egui::Area::new(popup_id.with("area"))
            .order(egui::Order::Foreground)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(anchor)
            .constrain_to(ui.ctx().screen_rect())
            .show(ui.ctx(), |ui| {
                let frame = crate::theme::context_menu_frame().show(ui, |ui| {
                    ui.set_min_width(MENU_WIDTH);
                    ui.set_max_width(MENU_WIDTH);
                    ui.spacing_mut().item_spacing.y = 4.0;

                    ui.horizontal(|ui| {
                        ui.add_space(6.0);
                        ui.label(
                            Theme::semibold(tr("PESTAÑAS ABIERTAS", "OPEN TABS"), 9.5)
                                .color(Theme::text_muted()),
                        );
                        ui.label(
                            egui::RichText::new(format!("({})", tabs.len()))
                                .size(9.5)
                                .monospace()
                                .color(Theme::text_muted()),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_space(2.0);
                            let close_all_btn = egui::Button::new(
                                egui::RichText::new(format!(
                                    "{} {}",
                                    icons::X_CIRCLE,
                                    tr("Cerrar todas", "Close all")
                                ))
                                .size(11.0)
                                .color(Theme::text_secondary()),
                            )
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE)
                            .rounding(Rounding::same(RADIUS_SM));
                            let resp = ui
                                .add(close_all_btn)
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if resp.has_focus() {
                                paint_focus_ring(
                                    ui.painter(),
                                    resp.rect,
                                    Rounding::same(RADIUS_SM),
                                );
                            }
                            if resp.clicked() {
                                action = Some(TabAction::CloseAll);
                                close_menu = true;
                            }
                        });
                    });

                    egui::Frame::none()
                        .fill(Theme::bg_subtle())
                        .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                        .rounding(Rounding::same(RADIUS_CONTROL))
                        .inner_margin(egui::Margin::symmetric(8.0, 5.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.label(
                                    egui::RichText::new(icons::MAGNIFYING_GLASS)
                                        .size(12.0)
                                        .color(Theme::text_muted()),
                                );
                                let edit_resp = ui.add(
                                    egui::TextEdit::singleline(&mut filter)
                                        .id(filter_input_id)
                                        .frame(false)
                                        .desired_width(f32::INFINITY)
                                        .hint_text(tr("Filtrar pestañas…", "Filter tabs…"))
                                        .font(FontId::proportional(12.0))
                                        .text_color(Theme::text_primary()),
                                );
                                if just_opened {
                                    edit_resp.request_focus();
                                }
                            });
                        });

                    crate::theme::hairline_divider_spaced(ui, 2.0);

                    let needle = filter.trim().to_lowercase();
                    let matches: Vec<(usize, &TabView<'_>)> = tabs
                        .iter()
                        .enumerate()
                        .filter(|(_, tab)| {
                            if needle.is_empty() {
                                return true;
                            }
                            let clean = crate::display::clean_display_title(tab.title);
                            crate::overlays::contains_ci(clean, &needle)
                                || crate::overlays::contains_ci(tab.path, &needle)
                        })
                        .collect();

                    if matches.is_empty() {
                        ui.add_space(10.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                egui::RichText::new(tr(
                                    "Sin pestañas coincidentes",
                                    "No matching tabs",
                                ))
                                .size(11.5)
                                .color(Theme::text_muted()),
                            );
                        });
                        ui.add_space(10.0);
                    } else {
                        egui::ScrollArea::vertical()
                            .id_salt("reader_tabs_list_scroll")
                            .max_height(LIST_MAX_HEIGHT)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                for (index, tab) in matches {
                                    let row_action = tabs_list_row(ui, index, tab, index == active);
                                    if let Some(next) = row_action {
                                        if matches!(next, TabAction::Select(_)) {
                                            close_menu = true;
                                        }
                                        action = Some(next);
                                    }
                                }
                            });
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
            ui.data_mut(|d| d.remove::<String>(filter_id));
            ui.memory_mut(|mem| mem.close_popup());
        } else {
            ui.data_mut(|d| d.insert_temp(filter_id, filter));
        }
    }

    action
}

fn tabs_list_row(
    ui: &mut egui::Ui,
    index: usize,
    tab: &TabView<'_>,
    active: bool,
) -> Option<TabAction> {
    let mut action = None;
    let width = ui.available_width().max(120.0);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 30.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let close_rect = egui::Rect::from_center_size(
        egui::pos2(rect.right() - 14.0, rect.center().y),
        egui::vec2(20.0, 20.0),
    );
    let close = ui
        .interact(
            close_rect,
            ui.id().with(("reader_tabs_list_close", index)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);

    let hovered = response.hovered() || close.hovered();
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if active || hovered {
            painter.rect_filled(
                rect,
                Rounding::same(RADIUS_SM),
                if active {
                    Theme::bg_hover()
                } else {
                    Theme::bg_hover().gamma_multiply(0.65)
                },
            );
        }
        if active {
            let bar = egui::Rect::from_min_max(
                egui::pos2(rect.left() + 2.0, rect.top() + 6.0),
                egui::pos2(rect.left() + 4.5, rect.bottom() - 6.0),
            );
            painter.rect_filled(bar, Rounding::same(RADIUS_XS), Theme::accent());
        }
        if response.has_focus() {
            paint_focus_ring(painter, rect, Rounding::same(RADIUS_SM));
        }

        let icon = if active {
            icons::BOOK_OPEN
        } else {
            icons::FILE_PDF
        };
        painter.text(
            egui::pos2(rect.left() + 16.0, rect.center().y),
            Align2::CENTER_CENTER,
            icon,
            FontId::proportional(12.5),
            if active {
                Theme::accent_text()
            } else {
                Theme::text_muted()
            },
        );

        let title = shorten(crate::display::clean_display_title(tab.title), 36);
        let text_clip = egui::Rect::from_min_max(
            egui::pos2(rect.left() + 28.0, rect.top()),
            egui::pos2(close_rect.left() - 4.0, rect.bottom()),
        );
        painter.with_clip_rect(text_clip).text(
            egui::pos2(rect.left() + 28.0, rect.center().y),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(12.0),
            if active || hovered {
                Theme::text_primary()
            } else {
                Theme::text_secondary()
            },
        );

        if close.hovered() {
            painter.rect_filled(close_rect, Rounding::same(RADIUS_SM), Theme::bg_card());
        }
        painter.text(
            close_rect.center(),
            Align2::CENTER_CENTER,
            icons::X,
            FontId::proportional(10.5),
            if close.hovered() {
                Theme::text_primary()
            } else {
                Theme::text_muted()
            },
        );
    }

    if close.clicked() || response.middle_clicked() {
        action = Some(TabAction::Close(index));
    } else if response.clicked() {
        action = Some(TabAction::Select(index));
    }

    crate::theme::non_interactive_hover_text(response, tab.path);
    if close.hovered() {
        close.on_hover_text(tr("Cerrar pestaña", "Close tab"));
    }

    action
}

/// Botón `+` con menú flotante alineado al borde derecho y recientes reales.
fn open_button(ui: &mut egui::Ui, recents: &[RecentTabItem<'_>]) -> Option<TabAction> {
    let mut action = None;
    let popup_id = ui.make_persistent_id("reader_open_tab_popup");
    let is_open = ui.memory(|mem| mem.is_popup_open(popup_id));

    let button = egui::Button::new(
        egui::RichText::new(icons::PLUS)
            .size(13.0)
            .color(if is_open {
                Theme::text_primary()
            } else {
                Theme::text_secondary()
            }),
    )
    .fill(if is_open {
        Theme::bg_hover()
    } else {
        Color32::TRANSPARENT
    })
    .stroke(Stroke::NONE)
    .rounding(Rounding::same(RADIUS_CONTROL))
    .min_size(egui::vec2(28.0, 28.0));

    let response = ui
        .add(button)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(crate::i18n::tr("Abrir otra pestaña", "Open another tab"));
    if response.has_focus() {
        paint_focus_ring(ui.painter(), response.rect, Rounding::same(RADIUS_CONTROL));
    }
    if response.clicked() {
        ui.memory_mut(|mem| mem.toggle_popup(popup_id));
    }

    if is_open {
        const MENU_WIDTH: f32 = 276.0;
        let anchor = egui::pos2(response.rect.right(), response.rect.bottom() + 6.0);
        let mut close_menu = false;
        let area_resp = egui::Area::new(popup_id.with("area"))
            .order(egui::Order::Foreground)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(anchor)
            .constrain_to(ui.ctx().screen_rect())
            .show(ui.ctx(), |ui| {
                let frame = crate::theme::context_menu_frame().show(ui, |ui| {
                    ui.set_min_width(MENU_WIDTH);
                    ui.set_max_width(MENU_WIDTH);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    if crate::theme::context_menu_item(
                        ui,
                        icons::FOLDER_OPEN,
                        tr("Abrir archivo…", "Open file…"),
                        Some("Ctrl O"),
                        true,
                    ) {
                        action = Some(TabAction::OpenFile);
                        close_menu = true;
                    }
                    if crate::theme::context_menu_item(
                        ui,
                        icons::BOOK_OPEN,
                        tr("Elegir de la biblioteca", "Choose from library"),
                        None,
                        true,
                    ) {
                        action = Some(TabAction::GoLibrary);
                        close_menu = true;
                    }

                    if !recents.is_empty() {
                        crate::theme::hairline_divider_spaced(ui, 4.0);
                        ui.horizontal(|ui| {
                            ui.add_space(10.0);
                            ui.label(
                                Theme::semibold(tr("RECIENTES", "RECENT"), 9.5)
                                    .color(Theme::text_muted()),
                            );
                        });
                        ui.add_space(2.0);
                        for (index, item) in recents.iter().take(MAX_RECENT_MENU_ITEMS).enumerate()
                        {
                            let label = shorten(item.title, 28);
                            if crate::theme::context_menu_item_tipped(
                                ui,
                                icons::FILE_PDF,
                                &label,
                                None,
                                true,
                                Some(item.path),
                            ) {
                                action = Some(TabAction::OpenRecent(index));
                                close_menu = true;
                            }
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
    }

    action
}

fn shorten(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let keep = max_chars.saturating_sub(1);
    let prefix: String = text.chars().take(keep).collect();
    format!("{prefix}…")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_tabs() -> [TabView<'static>; 2] {
        [
            TabView {
                title: "Manual.pdf",
                path: r"C:\docs\Manual.pdf",
            },
            TabView {
                title: "Quijote",
                path: r"C:\docs\Quijote.pdf",
            },
        ]
    }

    fn run_frame(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        tabs: &[TabView<'_>],
        active: usize,
    ) -> (Option<TabAction>, egui::FullOutput) {
        let mut action = None;
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(900.0, 600.0),
                )),
                events,
                ..egui::RawInput::default()
            },
            |ctx| {
                egui::TopBottomPanel::top("test_tabs").show(ctx, |ui| {
                    action = render_tabs(ui, tabs, active, &[], true);
                });
            },
        );
        (action, out)
    }

    fn find_text_center(out: &egui::FullOutput, needle: &str) -> Option<egui::Pos2> {
        out.shapes.iter().find_map(|clipped| {
            if let egui::epaint::Shape::Text(text) = &clipped.shape
                && text.galley.text().contains(needle)
            {
                return Some(text.pos + text.galley.size() * 0.5);
            }
            None
        })
    }

    fn click_at(pos: egui::Pos2) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    }

    #[test]
    fn tabs_list_popover_opens_filters_and_emits_close_all() {
        crate::i18n::set_locale(crate::i18n::Locale::Es);
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let tabs = sample_tabs();

        let (_, out0) = run_frame(&ctx, vec![], &tabs, 0);
        let btn_pos = find_text_center(&out0, "2 ").expect("contador 2 visible");

        let _ = run_frame(&ctx, click_at(btn_pos), &tabs, 0);
        let (_, open_out) = run_frame(&ctx, vec![], &tabs, 0);
        assert!(find_text_center(&open_out, "PESTAÑAS ABIERTAS").is_some());
        assert!(find_text_center(&open_out, "Quijote").is_some());

        // Escribir filtro oculta la pestaña que no coincide dentro del popover.
        let _ = run_frame(&ctx, vec![egui::Event::Text("quij".to_owned())], &tabs, 0);
        let (_, filtered_out) = run_frame(&ctx, vec![], &tabs, 0);
        assert!(find_text_center(&filtered_out, "Quijote").is_some());
        let popup_texts: Vec<(f32, &str)> = filtered_out
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::epaint::Shape::Text(text) if text.pos.y > 40.0 => {
                    Some((text.pos.y, text.galley.text()))
                }
                _ => None,
            })
            .collect();
        assert!(
            !popup_texts.iter().any(|(_, t)| t.contains("Manual")),
            "el filtro debe ocultar Manual dentro del popover; texts={popup_texts:?}"
        );

        let close_all_pos =
            find_text_center(&filtered_out, "Cerrar todas").expect("botón cerrar todas visible");
        let (action, _) = run_frame(&ctx, click_at(close_all_pos), &tabs, 0);
        assert_eq!(action, Some(TabAction::CloseAll));
    }

    #[test]
    fn tabs_list_popover_renders_in_english() {
        crate::i18n::set_locale(crate::i18n::Locale::En);
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let tabs = sample_tabs();

        let (_, out0) = run_frame(&ctx, vec![], &tabs, 1);
        let btn_pos = find_text_center(&out0, "2 ").expect("count 2 visible");
        let _ = run_frame(&ctx, click_at(btn_pos), &tabs, 1);
        let (_, open_out) = run_frame(&ctx, vec![], &tabs, 1);
        assert!(find_text_center(&open_out, "OPEN TABS").is_some());
        assert!(find_text_center(&open_out, "Close all").is_some());
        crate::i18n::set_locale(crate::i18n::Locale::Es);
    }
}
