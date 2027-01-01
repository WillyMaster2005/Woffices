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
/// Ancho compacto de cada pestaña fijada (solo inicial + icono de chincheta).
const PINNED_TAB_WIDTH: f32 = 34.0;
/// Área interactiva del botón de cerrar.
const CLOSE_SIZE: f32 = 18.0;
/// ID persistente del menú `+` de la barra de pestañas (permite preparar recientes bajo demanda).
pub const OPEN_TAB_POPUP_ID: &str = "reader_open_tab_popup";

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
    /// Cierra todas las pestañas no fijadas.
    CloseAll,
    /// Fija o desfija la pestaña indicada al inicio de la barra.
    TogglePin(usize),
    /// Abre el diálogo de sesiones listo para guardar las pestañas actuales.
    SaveStudySession,
    /// Abre el gestor de sesiones de estudio guardadas.
    OpenStudySessions,
    /// Reordena una pestaña moviéndola de `from` a `to`.
    Reorder { from: usize, to: usize },
    /// Reabre la última pestaña cerrada en esta sesión (`Ctrl+Shift+T`).
    ReopenClosedTab,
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
    /// Abre la vista de búsqueda en contenido.
    OpenSearch,
    /// Abre la paleta de comandos (`Ctrl K`).
    OpenPalette,
    /// Abre el selector para importar una carpeta a la biblioteca.
    ImportFolder,
    /// Lanza una reconciliación manual de carpetas importadas.
    ReconcileLibrary,
    /// Pausa o reanuda la ingesta en segundo plano.
    ToggleIngestPaused,
    /// Abre la pantalla de ajustes.
    OpenSettings,
    /// Abre el diálogo de atajos de teclado (`F1`).
    ShowShortcuts,
}

/// Lo que la barra necesita saber de cada pestaña.
pub struct TabView<'a> {
    /// Nombre corto que se dibuja.
    pub title: &'a str,
    /// Texto del tooltip: la ruta completa.
    pub path: &'a str,
    /// `true` si la pestaña está fijada al inicio en formato compacto.
    pub pinned: bool,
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
                    if let Some(next) = tab_button(
                        ui,
                        index,
                        tab,
                        TabButtonStyle {
                            active: index == active,
                            can_close_others: tabs.len() > 1,
                            can_split,
                            max_width: None,
                            dimmed: false,
                        },
                    )
                    .action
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
        if has_overflow {
            paint_overflow_fades(ui, output.inner_rect, output.state.offset.x, next_max);
        }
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

#[derive(Clone, Copy)]
struct TabButtonStyle {
    active: bool,
    can_close_others: bool,
    can_split: bool,
    max_width: Option<f32>,
    dimmed: bool,
}

struct TabButtonOutput {
    action: Option<TabAction>,
    rect: egui::Rect,
    drag_started: bool,
}

/// Calcula el índice destino de una pestaña arrastrada desde `from` hasta `pointer_x`.
fn tab_drop_index(rects: &[egui::Rect], from: usize, pointer_x: f32) -> (usize, usize) {
    let insert_pos = rects
        .iter()
        .position(|rect| pointer_x < rect.center().x)
        .unwrap_or(rects.len());
    let target = if insert_pos > from {
        insert_pos.saturating_sub(1)
    } else {
        insert_pos
    };
    (insert_pos, target.min(rects.len().saturating_sub(1)))
}

/// Dibuja la guía vertical de inserción y la píldora flotante durante el arrastre de pestañas.
fn paint_tab_drag_overlay(
    ui: &egui::Ui,
    tabs: &[TabView<'_>],
    rects: &[egui::Rect],
    from: usize,
    insert_pos: usize,
    target: usize,
    pointer: egui::Pos2,
) {
    if target != from
        && let Some(line_x) = rects
            .get(insert_pos)
            .map(|r| r.left() - 1.5)
            .or_else(|| rects.last().map(|r| r.right() + 1.5))
        && let Some(first) = rects.first()
    {
        ui.painter().rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(line_x - 1.0, first.top() + 3.0),
                egui::pos2(line_x + 1.0, first.bottom() - 3.0),
            ),
            Rounding::same(RADIUS_XS),
            Theme::accent(),
        );
    }

    if let Some(tab) = tabs.get(from) {
        let label = shorten(crate::display::clean_display_title(tab.title), 22);
        let layer = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::new("tab_drag_ghost"),
        ));
        let font = FontId::proportional(11.5);
        let galley = layer.layout_no_wrap(label, font, Theme::text_primary());
        let pill_rect = egui::Rect::from_min_size(
            egui::pos2(pointer.x + 10.0, pointer.y + 12.0),
            galley.size() + egui::vec2(18.0, 10.0),
        );
        layer.rect_filled(pill_rect, Rounding::same(RADIUS_CONTROL), Theme::bg_card());
        layer.rect_stroke(
            pill_rect,
            Rounding::same(RADIUS_CONTROL),
            Stroke::new(1.0_f32, Theme::accent()),
        );
        layer.galley(
            pill_rect.center() - galley.size() * 0.5,
            galley,
            Theme::text_primary(),
        );
    }
}

/// Una pestaña estilizada: cierre visible en activa/hover, arrastre y clic central.
fn tab_button(
    ui: &mut egui::Ui,
    index: usize,
    tab: &TabView<'_>,
    style: TabButtonStyle,
) -> TabButtonOutput {
    let active = style.active;
    let can_close_others = style.can_close_others;
    let can_split = style.can_split;
    let max_width = style.max_width;
    let mut action = None;
    let clean_title = crate::display::clean_display_title(tab.title);
    let font = FontId::proportional(12.0);
    let title = shorten(clean_title, TITLE_MAX_CHARS);
    let text_width = if tab.pinned {
        0.0
    } else {
        ui.painter()
            .layout_no_wrap(title.clone(), font.clone(), Theme::text_primary())
            .size()
            .x
    };
    let width = if tab.pinned {
        PINNED_TAB_WIDTH
    } else {
        let close_reserve = if active { CLOSE_SIZE + 4.0 } else { 0.0 };
        let natural_width =
            (text_width + TAB_PADDING * 2.0 + close_reserve).max(if active { 92.0 } else { 76.0 });
        match max_width {
            Some(cap) => natural_width.min(cap).max(68.0),
            None => natural_width.max(102.0),
        }
    };

    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 28.0), Sense::click_and_drag());
    let response = response.on_hover_cursor(if style.dimmed {
        egui::CursorIcon::Grabbing
    } else {
        egui::CursorIcon::PointingHand
    });
    let close_rect = egui::Rect::from_center_size(
        egui::pos2(
            rect.right() - TAB_PADDING * 0.7 - CLOSE_SIZE / 2.0,
            rect.center().y,
        ),
        egui::vec2(CLOSE_SIZE, CLOSE_SIZE),
    );
    let close = if tab.pinned {
        None
    } else {
        Some(
            ui.interact(
                close_rect,
                ui.id().with(("reader_tab_close", index)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand),
        )
    };

    let hovered = response.hovered() || close.as_ref().is_some_and(egui::Response::hovered);
    let hover_t = crate::theme::animate_bool_smooth(
        ui.ctx(),
        ui.id().with(("reader_tab_hover", index)),
        hovered,
        Theme::anim_time(0.14),
    );

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let alpha = if style.dimmed { 0.45 } else { 1.0 };
        let fill = if active {
            Theme::bg_card().gamma_multiply(alpha)
        } else {
            crate::theme::lerp_color(Color32::TRANSPARENT, Theme::bg_hover(), hover_t * 0.75)
                .gamma_multiply(alpha)
        };
        let stroke = if active {
            Stroke::new(1.0_f32, Theme::border_subtle().gamma_multiply(alpha))
        } else {
            Stroke::NONE
        };
        painter.rect(rect, Rounding::same(RADIUS_CONTROL), fill, stroke);
        if active && !style.dimmed {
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
        }
        .gamma_multiply(alpha);

        if tab.pinned {
            let initial = pinned_tab_initial(clean_title);
            painter.text(
                rect.center() + egui::vec2(-1.0, 0.5),
                Align2::CENTER_CENTER,
                initial,
                Theme::semibold_font(12.0),
                text_color,
            );
            painter.text(
                egui::pos2(rect.right() - 6.0, rect.top() + 6.5),
                Align2::CENTER_CENTER,
                icons::PUSH_PIN,
                FontId::proportional(7.5),
                if active {
                    Theme::accent_text()
                } else {
                    Theme::text_muted()
                }
                .gamma_multiply(alpha),
            );
        } else {
            let show_close = (active || hover_t > 0.05) && !style.dimmed;
            let text_right = if show_close {
                close_rect.left() - 4.0
            } else {
                rect.right() - TAB_PADDING
            };
            let clip = egui::Rect::from_min_max(
                egui::pos2(rect.left() + TAB_PADDING, rect.top()),
                egui::pos2(text_right.max(rect.left() + TAB_PADDING), rect.bottom()),
            );
            let avail_text_w = clip.width();
            let display_title = if text_width > avail_text_w && avail_text_w > 12.0 {
                fit_text_with_ellipsis(ui, &title, &font, avail_text_w)
            } else {
                title
            };
            painter.with_clip_rect(clip).text(
                egui::pos2(rect.left() + TAB_PADDING, rect.center().y),
                Align2::LEFT_CENTER,
                display_title,
                font,
                text_color,
            );

            if show_close && let Some(close_resp) = close.as_ref() {
                if close_resp.hovered() {
                    painter.rect_filled(close_rect, Rounding::same(RADIUS_SM), Theme::bg_hover());
                }
                painter.text(
                    close_rect.center(),
                    Align2::CENTER_CENTER,
                    icons::X,
                    FontId::proportional(11.0),
                    if close_resp.hovered() {
                        Theme::text_primary()
                    } else {
                        Theme::text_muted()
                    },
                );
            }
        }

        if active {
            let inset = if tab.pinned { 6.0 } else { 10.0 };
            let line = egui::Rect::from_min_max(
                egui::pos2(rect.left() + inset, rect.bottom() - 2.0),
                egui::pos2(rect.right() - inset, rect.bottom()),
            );
            painter.rect_filled(
                line,
                Rounding::same(RADIUS_XS),
                Theme::accent().gamma_multiply(alpha),
            );
        }
    }

    let drag_started = response.drag_started_by(egui::PointerButton::Primary);
    if !style.dimmed {
        if close.as_ref().is_some_and(egui::Response::clicked)
            || (!tab.pinned && response.middle_clicked())
        {
            action = Some(TabAction::Close(index));
        } else if response.clicked() {
            action = Some(TabAction::Select(index));
        }
    }

    response.context_menu(|ui| {
        const TAB_MENU_WIDTH: f32 = 236.0;
        ui.set_min_width(TAB_MENU_WIDTH);
        ui.set_max_width(TAB_MENU_WIDTH);
        ui.spacing_mut().item_spacing.y = 2.0;
        let (pin_icon, pin_label) = if tab.pinned {
            (icons::PUSH_PIN_SLASH, tr("Desfijar pestaña", "Unpin tab"))
        } else {
            (icons::PUSH_PIN, tr("Fijar pestaña", "Pin tab"))
        };
        if crate::theme::context_menu_item(ui, pin_icon, pin_label, None, true) {
            action = Some(TabAction::TogglePin(index));
            ui.close_menu();
        }
        crate::theme::hairline_divider_spaced(ui, 4.0);
        if crate::theme::context_menu_item(
            ui,
            icons::X,
            tr("Cerrar", "Close"),
            if tab.pinned { None } else { Some("Ctrl W") },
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

    if tab.pinned {
        let tip = if crate::i18n::is_english() {
            format!("{clean_title} · Pinned\n{}", tab.path)
        } else {
            format!("{clean_title} · Fijada\n{}", tab.path)
        };
        crate::theme::non_interactive_hover_text(response, &tip);
    } else {
        crate::theme::non_interactive_hover_text(response, tab.path);
    }
    if let Some(close_resp) = close
        && close_resp.hovered()
    {
        close_resp.on_hover_text(tr(
            "Cerrar pestaña (Ctrl W / clic central)",
            "Close tab (Ctrl W / middle-click)",
        ));
    }

    TabButtonOutput {
        action,
        rect,
        drag_started,
    }
}

fn pinned_tab_initial(clean_title: &str) -> String {
    clean_title
        .chars()
        .find(|ch| ch.is_alphanumeric())
        .map_or_else(
            || icons::FILE_PDF.to_owned(),
            |ch| ch.to_uppercase().collect(),
        )
}

/// Dibuja la barra compacta de pestañas inline (estilo navegador): las pestañas
/// se encogen suavemente antes de activar flechas, y cuando realmente desbordan
/// (`‹ ›`) se agrupan junto a `+` sin abrir huecos junto a la pestaña fija.
pub(crate) fn render_tabstrip_inline(
    ui: &mut egui::Ui,
    tabs: &[TabView<'_>],
    active: usize,
    active_emphasized: bool,
    recents: &[RecentTabItem<'_>],
    can_split: bool,
) -> (Option<TabAction>, f32) {
    const MIN_TAB_WIDTH: f32 = 88.0;
    const MAX_TAB_WIDTH: f32 = 196.0;
    const SEP_SPACING: f32 = 6.0;

    let mut action = None;
    let state_id = ui.make_persistent_id("reader_tabs_inline_overflow");
    let (prev_offset, prev_content_w, prev_view_w) = ui
        .data(|d| d.get_temp::<(f32, f32, f32)>(state_id))
        .unwrap_or((0.0, 0.0, 0.0));
    let open_btn_w = 32.0;
    let pinned_count = tabs.iter().take_while(|t| t.pinned).count();
    let regular_count = tabs.len().saturating_sub(pinned_count);
    let pinned_w = pinned_count as f32 * (PINNED_TAB_WIDTH + 3.0)
        + if pinned_count > 0 && regular_count > 0 {
            8.0
        } else {
            0.0
        };
    let sep_total_w = regular_count.saturating_sub(1) as f32 * SEP_SPACING;
    let available_no_chevrons = (ui.available_width() - open_btn_w - 6.0).max(80.0);
    let min_needed_w = pinned_w + regular_count as f32 * MIN_TAB_WIDTH + sep_total_w;
    let has_overflow = min_needed_w > available_no_chevrons + 1.0;
    let chevrons_w = if has_overflow { 52.0 } else { 0.0 };
    let max_scroll_w = (ui.available_width() - open_btn_w - chevrons_w - 6.0).max(80.0);
    let per_tab_cap = if has_overflow {
        164.0
    } else if regular_count == 0 {
        MAX_TAB_WIDTH
    } else {
        ((available_no_chevrons - pinned_w - sep_total_w) / regular_count as f32)
            .clamp(MIN_TAB_WIDTH, MAX_TAB_WIDTH)
    };
    let mut scroll_delta_x = 0.0_f32;
    let mut end_x = ui.cursor().left();

    let drag_id = ui.make_persistent_id("reader_tabs_drag_state");
    let mut dragged_index = ui.data(|d| d.get_temp::<usize>(drag_id));
    if dragged_index.is_some_and(|i| i >= tabs.len() || tabs.len() < 2) {
        dragged_index = None;
        ui.data_mut(|d| d.remove::<usize>(drag_id));
    }
    let mut tab_rects = Vec::with_capacity(tabs.len());

    ui.horizontal(|ui| {
        ui.style_mut().spacing.item_spacing = egui::vec2(3.0, 0.0);
        if tabs.is_empty() {
            if let Some(next) = open_button(ui, recents) {
                action = Some(next);
            }
            end_x = ui.min_rect().right();
            return;
        }

        let mut scroll_area = egui::ScrollArea::horizontal()
            .id_salt("reader_tabs_inline_scroll")
            .max_width(max_scroll_w)
            .auto_shrink([true, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
        let pending_offset_id = state_id.with("pending_offset");
        let pending_offset = ui.data_mut(|d| d.get_temp::<f32>(pending_offset_id));
        if !has_overflow && prev_offset > 0.5 {
            ui.data_mut(|d| d.remove::<f32>(pending_offset_id));
            scroll_area = scroll_area.horizontal_scroll_offset(0.0);
        } else if let Some(offset) = pending_offset {
            ui.data_mut(|d| d.remove::<f32>(pending_offset_id));
            scroll_area = scroll_area.horizontal_scroll_offset(offset);
        }

        let output = scroll_area.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.style_mut().spacing.item_spacing = egui::vec2(3.0, 0.0);
                for (index, tab) in tabs.iter().enumerate() {
                    let is_active = active_emphasized && index == active;
                    let prev_active = active_emphasized && index == active + 1;
                    let is_pin_boundary = pinned_count > 0 && index == pinned_count;
                    if is_pin_boundary {
                        let (_, sep) = ui.allocate_space(egui::vec2(7.0, 16.0));
                        ui.painter().vline(
                            sep.center().x,
                            sep.y_range(),
                            Stroke::new(1.0_f32, Theme::border_strong().gamma_multiply(0.75)),
                        );
                    } else if index > 0 && !tab.pinned && !is_active && !prev_active {
                        let (_, sep) = ui.allocate_space(egui::vec2(3.0, 14.0));
                        ui.painter().vline(
                            sep.center().x,
                            sep.y_range(),
                            Stroke::new(1.0_f32, Theme::border_subtle().gamma_multiply(0.55)),
                        );
                    }
                    let btn = tab_button(
                        ui,
                        index,
                        tab,
                        TabButtonStyle {
                            active: is_active,
                            can_close_others: tabs.len() > 1,
                            can_split,
                            max_width: Some(per_tab_cap),
                            dimmed: dragged_index == Some(index),
                        },
                    );
                    tab_rects.push(btn.rect);
                    if btn.drag_started && tabs.len() > 1 {
                        dragged_index = Some(index);
                        ui.data_mut(|d| d.insert_temp(drag_id, index));
                    }
                    if btn.action.is_some() {
                        action = btn.action;
                    }
                }
            });
        });

        if let Some(from) = dragged_index {
            let (primary_down, pointer_pos) =
                ui.input(|i| (i.pointer.primary_down(), i.pointer.interact_pos()));
            let pointer = pointer_pos.unwrap_or_else(|| output.inner_rect.center());
            let (insert_pos, target) = tab_drop_index(&tab_rects, from, pointer.x);
            let same_group = tabs
                .get(from)
                .zip(tabs.get(target))
                .is_some_and(|(a, b)| a.pinned == b.pinned);
            if primary_down {
                if same_group {
                    paint_tab_drag_overlay(ui, tabs, &tab_rects, from, insert_pos, target, pointer);
                }
            } else {
                ui.data_mut(|d| d.remove::<usize>(drag_id));
                if same_group && target != from && from < tabs.len() && target < tabs.len() {
                    action = Some(TabAction::Reorder { from, to: target });
                }
            }
        }

        let hovered_strip = ui.rect_contains_pointer(output.inner_rect);
        if hovered_strip && has_overflow {
            let wheel_y = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel_y.abs() > 0.1 {
                scroll_delta_x -= wheel_y;
            }
        }
        let next_max = (output.content_size.x - output.inner_rect.width()).max(0.0);
        if has_overflow {
            paint_overflow_fades(ui, output.inner_rect, output.state.offset.x, next_max);
        }
        if scroll_delta_x.abs() > 0.1 {
            let target = (output.state.offset.x + scroll_delta_x).clamp(0.0, next_max);
            ui.data_mut(|d| d.insert_temp(pending_offset_id, target));
            ui.ctx().request_repaint();
        }
        let _ = (prev_content_w, prev_view_w);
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
            let can_left = output.state.offset.x > 1.0;
            if tab_chevron_button(ui, icons::CARET_LEFT, can_left)
                .on_hover_text(tr("Pestañas anteriores", "Previous tabs"))
                .clicked()
            {
                let target = (output.state.offset.x
                    - (output.inner_rect.width() * 0.65).max(140.0))
                .clamp(0.0, next_max);
                ui.data_mut(|d| d.insert_temp(pending_offset_id, target));
                ui.ctx().request_repaint();
            }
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

        ui.add_space(2.0);
        if let Some(next) = open_button(ui, recents) {
            action = Some(next);
        }
        end_x = ui.min_rect().right();
    });

    (action, end_x)
}

/// Botón con contador que abre un popover vertical con todas las pestañas abiertas.
pub(crate) fn tabs_list_button(
    ui: &mut egui::Ui,
    tabs: &[TabView<'_>],
    active: usize,
) -> Option<TabAction> {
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
    .wrap_mode(egui::TextWrapMode::Extend)
    .min_size(egui::vec2(52.0, 28.0));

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
        let max_list_h = (ui.ctx().screen_rect().height() - 140.0).clamp(120.0, 360.0);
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
                            Theme::semibold(tr("Pestañas abiertas", "Open tabs"), 10.5)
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
                            let has_pinned = tabs.iter().any(|t| t.pinned);
                            let close_label = if has_pinned {
                                tr("Cerrar no fijadas", "Close unpinned")
                            } else {
                                tr("Cerrar todas", "Close all")
                            };
                            let close_all_btn = egui::Button::new(
                                egui::RichText::new(format!("{} {close_label}", icons::X_CIRCLE))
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
                        let desired_h = ((matches.len() as f32) * 32.0).clamp(32.0, max_list_h);
                        egui::ScrollArea::vertical()
                            .id_salt("reader_tabs_list_scroll")
                            .max_height(max_list_h)
                            .min_scrolled_height(desired_h)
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

                    crate::theme::hairline_divider_spaced(ui, 2.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let half_w = ((ui.available_width() - 4.0) * 0.5).max(80.0);
                        let save_btn = ui.add_sized(
                            [half_w, 28.0],
                            egui::Button::new(
                                egui::RichText::new(format!(
                                    "{}  {}",
                                    icons::STACK_PLUS,
                                    tr("Guardar sesión…", "Save session…")
                                ))
                                .size(11.0)
                                .color(Theme::text_secondary()),
                            )
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE)
                            .rounding(Rounding::same(RADIUS_SM)),
                        );
                        if save_btn
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            action = Some(TabAction::SaveStudySession);
                            close_menu = true;
                        }
                        let manage_btn = ui.add_sized(
                            [half_w, 28.0],
                            egui::Button::new(
                                egui::RichText::new(format!(
                                    "{}  {}",
                                    icons::STACK,
                                    tr("Sesiones…", "Sessions…")
                                ))
                                .size(11.0)
                                .color(Theme::text_secondary()),
                            )
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE)
                            .rounding(Rounding::same(RADIUS_SM)),
                        );
                        if manage_btn
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            action = Some(TabAction::OpenStudySessions);
                            close_menu = true;
                        }
                    });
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
        } else if tab.pinned {
            icons::PUSH_PIN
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

    if close.clicked() || (!tab.pinned && response.middle_clicked()) {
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
    let popup_id = egui::Id::new(OPEN_TAB_POPUP_ID);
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
                                Theme::semibold(tr("Recientes", "Recent"), 10.5)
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

/// Pinta máscaras lineales horizontales usando alfa premultiplicado real (`Color32::TRANSPARENT`)
/// a lo largo de todo el alto visible de la tira de pestañas.
fn paint_overflow_fades(ui: &egui::Ui, inner_rect: egui::Rect, offset_x: f32, max_offset_x: f32) {
    const CAP_OUT: f32 = 4.0;
    const CAP_IN: f32 = 2.0;
    let fade_w = 26.0_f32.min(inner_rect.width() * 0.25);
    if fade_w <= 1.0 {
        return;
    }
    let bg = Theme::bg_canvas();
    let clip = ui.clip_rect();
    let top = inner_rect.top().min(ui.max_rect().top()).max(clip.top());
    let bottom = inner_rect
        .bottom()
        .max(ui.max_rect().bottom())
        .min(clip.bottom());
    let left = (inner_rect.left() - CAP_OUT).max(clip.left());
    let right = (inner_rect.right() + CAP_OUT).min(clip.right());
    let band = egui::Rect::from_min_max(egui::pos2(left, top), egui::pos2(right, bottom));
    let painter = ui.painter().with_clip_rect(band);
    if offset_x > 1.0 {
        let cap_end = (inner_rect.left() + CAP_IN).min(band.right());
        let fade_end = (cap_end + fade_w).min(band.right());
        paint_horizontal_fade_mesh(
            &painter,
            band.top(),
            band.bottom(),
            &[
                (band.left(), bg),
                (cap_end, bg),
                (fade_end, Color32::TRANSPARENT),
            ],
        );
    }
    if offset_x + 1.0 < max_offset_x {
        let cap_start = (inner_rect.right() - CAP_IN).max(band.left());
        let fade_start = (cap_start - fade_w).max(band.left());
        paint_horizontal_fade_mesh(
            &painter,
            band.top(),
            band.bottom(),
            &[
                (fade_start, Color32::TRANSPARENT),
                (cap_start, bg),
                (band.right(), bg),
            ],
        );
    }
}

/// Pinta una franja de desvanecimiento con vértices compartidos para evitar costuras por AA.
fn paint_horizontal_fade_mesh(
    painter: &egui::Painter,
    top: f32,
    bottom: f32,
    stops: &[(f32, Color32); 3],
) {
    let mut mesh = egui::Mesh::default();
    for &(x, color) in stops {
        mesh.colored_vertex(egui::pos2(x, top), color);
        mesh.colored_vertex(egui::pos2(x, bottom), color);
    }
    for i in 0..2_u32 {
        let a = i * 2;
        mesh.add_triangle(a, a + 2, a + 3);
        mesh.add_triangle(a, a + 3, a + 1);
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn fit_text_with_ellipsis(ui: &egui::Ui, text: &str, font: &FontId, max_width: f32) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut len = chars.len();
    while len > 1 {
        len -= 1;
        let candidate: String = chars[..len].iter().collect::<String>() + "…";
        let w = ui
            .painter()
            .layout_no_wrap(candidate.clone(), font.clone(), Theme::text_primary())
            .size()
            .x;
        if w <= max_width {
            return candidate;
        }
    }
    "…".to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_tabs() -> [TabView<'static>; 2] {
        [
            TabView {
                title: "Manual.pdf",
                path: r"C:\docs\Manual.pdf",
                pinned: false,
            },
            TabView {
                title: "Quijote",
                path: r"C:\docs\Quijote.pdf",
                pinned: false,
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
        assert!(find_text_center(&open_out, "Pestañas abiertas").is_some());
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
        assert!(find_text_center(&open_out, "Open tabs").is_some());
        assert!(find_text_center(&open_out, "Close all").is_some());
        crate::i18n::set_locale(crate::i18n::Locale::Es);
    }

    #[test]
    fn tabs_list_popover_shows_six_rows_without_collapsing_to_two() {
        crate::i18n::set_locale(crate::i18n::Locale::Es);
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let tabs = [
            TabView {
                title: "Doc Uno",
                path: r"C:\d\1.pdf",
                pinned: false,
            },
            TabView {
                title: "Doc Dos",
                path: r"C:\d\2.pdf",
                pinned: false,
            },
            TabView {
                title: "Doc Tres",
                path: r"C:\d\3.pdf",
                pinned: false,
            },
            TabView {
                title: "Doc Cuatro",
                path: r"C:\d\4.pdf",
                pinned: false,
            },
            TabView {
                title: "Doc Cinco",
                path: r"C:\d\5.pdf",
                pinned: false,
            },
            TabView {
                title: "Doc Seis",
                path: r"C:\d\6.pdf",
                pinned: false,
            },
        ];
        let (_, out0) = run_frame(&ctx, vec![], &tabs, 0);
        let btn_pos = find_text_center(&out0, "6 ").expect("contador 6 visible");
        let _ = run_frame(&ctx, click_at(btn_pos), &tabs, 0);
        let (_, open_out) = run_frame(&ctx, vec![], &tabs, 0);
        let max_y = open_out
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::epaint::Shape::Text(t)
                    if t.pos.y > 40.0 && t.galley.text().contains("Doc Seis") =>
                {
                    Some(t.pos.y)
                }
                _ => None,
            })
            .next()
            .expect("la sexta pestaña debe ser visible sin hacer scroll");
        assert!(
            max_y > 180.0,
            "el popover se encogió demasiado (max_y={max_y})"
        );
    }

    #[test]
    fn tab_drop_index_computes_target_slot_without_off_by_one() {
        let r = |x: f32| egui::Rect::from_min_size(egui::pos2(x, 0.0), egui::vec2(100.0, 28.0));
        let rects = [r(0.0), r(106.0), r(212.0), r(318.0)];
        // Antes del primer centro: se inserta al principio.
        assert_eq!(tab_drop_index(&rects, 2, 10.0), (0, 0));
        // Entre tab 0 y tab 1 (centro 50..156): mover desde 0 queda en 0.
        assert_eq!(tab_drop_index(&rects, 0, 120.0), (1, 0));
        // Arrastrar tab 0 más allá del centro de tab 2 (262) -> destino 2.
        assert_eq!(tab_drop_index(&rects, 0, 290.0), (3, 2));
        // Arrastrar tab 0 al final derecho -> destino 3.
        assert_eq!(tab_drop_index(&rects, 0, 500.0), (4, 3));
        // Arrastrar tab 3 entre tab 0 y tab 1 -> destino 1.
        assert_eq!(tab_drop_index(&rects, 3, 120.0), (1, 1));
    }

    #[test]
    fn inline_tabstrip_drag_emits_reorder_action() {
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let tabs = [
            TabView {
                title: "Uno",
                path: r"C:\d\1.pdf",
                pinned: false,
            },
            TabView {
                title: "Dos",
                path: r"C:\d\2.pdf",
                pinned: false,
            },
            TabView {
                title: "Tres",
                path: r"C:\d\3.pdf",
                pinned: false,
            },
        ];
        let step = |events: Vec<egui::Event>| {
            let mut action = None;
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900.0, 200.0),
                    )),
                    events,
                    ..egui::RawInput::default()
                },
                |ctx| {
                    egui::TopBottomPanel::top("drag_test")
                        .exact_height(36.0)
                        .show(ctx, |ui| {
                            let (next, _) = render_tabstrip_inline(ui, &tabs, 0, true, &[], false);
                            action = next;
                        });
                },
            );
            (action, out)
        };
        let (_, out0) = step(vec![]);
        let uno = find_text_center(&out0, "Uno").expect("tab Uno visible");
        let tres = find_text_center(&out0, "Tres").expect("tab Tres visible");
        let drop_pos = egui::pos2(tres.x + 70.0, uno.y);

        let _ = step(vec![
            egui::Event::PointerMoved(uno),
            egui::Event::PointerButton {
                pos: uno,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        let _ = step(vec![egui::Event::PointerMoved(drop_pos)]);
        let (action, _) = step(vec![egui::Event::PointerButton {
            pos: drop_pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert_eq!(action, Some(TabAction::Reorder { from: 0, to: 2 }));
    }

    #[test]
    fn pinned_tab_renders_compact_initial_and_popover_protects_pinned_tabs() {
        crate::i18n::set_locale(crate::i18n::Locale::Es);
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let tabs = [
            TabView {
                title: "Manual de Rust",
                path: r"C:\d\manual.pdf",
                pinned: true,
            },
            TabView {
                title: "Apuntes",
                path: r"C:\d\apuntes.pdf",
                pinned: false,
            },
        ];
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 480.0));
        let mut shapes = Vec::new();
        for _ in 0..2 {
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    egui::TopBottomPanel::top("pin_test")
                        .exact_height(36.0)
                        .show(ctx, |ui| {
                            let _ = render_tabstrip_inline(ui, &tabs, 0, true, &[], false);
                            let _ = tabs_list_button(ui, &tabs, 0);
                        });
                },
            );
            shapes = out.shapes;
        }
        let texts: Vec<String> = shapes
            .into_iter()
            .filter_map(|c| match c.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
                _ => None,
            })
            .collect();
        assert!(texts.iter().any(|t| t == "M"), "texts: {texts:?}");
        assert!(
            texts.iter().any(|t| t.contains("Apuntes")),
            "texts: {texts:?}"
        );
        assert!(!texts.iter().any(|t| t.contains("Manual de Rust")));
        assert_eq!(super::pinned_tab_initial("  —manual.pdf"), "M");
    }
}
