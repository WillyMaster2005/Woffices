//! Barra de pestañas estilizada del lector (estilo moderno sin bordes pesados).
//!
//! Las pestañas inactivas flotan limpias sin marco rígido, mostrando su botón
//! de cierre solo al pasar el cursor; la activa se eleva como cápsula suave con
//! acento inferior y todas admiten cierre con clic central.

use egui::{Align2, Color32, FontId, Rounding, Sense, Stroke};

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
) -> Option<TabAction> {
    let mut action = None;
    let scroll_width = (ui.available_width() - 38.0).max(120.0);

    ui.horizontal(|ui| {
        ui.style_mut().spacing.item_spacing = egui::vec2(3.0, 0.0);

        egui::ScrollArea::horizontal()
            .id_salt("reader_tabs_scroll")
            .max_width(scroll_width)
            .show(ui, |ui| {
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
                        if let Some(next) = tab_button(ui, index, tab, index == active) {
                            action = Some(next);
                        }
                    }
                });
            });

        ui.add_space(4.0);
        if let Some(next) = open_button(ui, recents) {
            action = Some(next);
        }
    });

    action
}

/// Una pestaña estilizada: cierre visible en activa/hover y soporte de clic central.
fn tab_button(
    ui: &mut egui::Ui,
    index: usize,
    tab: &TabView<'_>,
    active: bool,
) -> Option<TabAction> {
    let mut action = None;
    let font = FontId::proportional(12.0);
    let title = shorten(tab.title, TITLE_MAX_CHARS);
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
    let hover_t = ui.ctx().animate_bool_with_time(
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

    response.on_hover_text(tab.path);
    if close.hovered() {
        close.on_hover_text("Cerrar pestaña (Ctrl W / clic central)");
    }

    action
}

/// Botón `+` con menú de apertura rápida y recientes reales.
fn open_button(ui: &mut egui::Ui, recents: &[RecentTabItem<'_>]) -> Option<TabAction> {
    let mut action = None;

    let response = egui::menu::menu_custom_button(
        ui,
        egui::Button::new(
            egui::RichText::new(icons::PLUS)
                .size(13.0)
                .color(Theme::text_secondary()),
        )
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(RADIUS_CONTROL))
        .min_size(egui::vec2(28.0, 28.0)),
        |ui| {
            ui.set_min_width(228.0);
            if ui
                .button(format!("{}  Abrir archivo…", icons::FOLDER_OPEN))
                .clicked()
            {
                action = Some(TabAction::OpenFile);
                ui.close_menu();
            }
            if ui
                .button(format!("{}  Elegir de la biblioteca", icons::BOOK_OPEN))
                .clicked()
            {
                action = Some(TabAction::GoLibrary);
                ui.close_menu();
            }

            if !recents.is_empty() {
                ui.separator();
                ui.label(
                    egui::RichText::new("RECIENTES")
                        .size(9.5)
                        .strong()
                        .color(Theme::text_muted()),
                );
                for (index, item) in recents.iter().take(MAX_RECENT_MENU_ITEMS).enumerate() {
                    let label = shorten(item.title, 34);
                    let row = ui.button(label).on_hover_text(item.path);
                    if row.clicked() {
                        action = Some(TabAction::OpenRecent(index));
                        ui.close_menu();
                    }
                }
            }
        },
    )
    .response;
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Abrir otra pestaña");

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
