//! Barra de título personalizada para ventana sin marco (`with_decorations(false)`).
//!
//! Usa únicamente APIs seguras de `egui::ViewportCommand` (sin `unsafe`),
//! conserva el arrastre, el doble clic para maximizar/restaurar y el
//! redimensionado desde los 8 bordes y esquinas cuando la ventana no está
//! maximizada ni en pantalla completa.

use egui::{
    Align2, Color32, CursorIcon, FontId, Pos2, Rect, ResizeDirection, Rounding, Sense, Stroke,
    Vec2, ViewportCommand,
};

use crate::i18n::tr;
use crate::icons;
use crate::reader::tabs::{
    RecentTabItem, TabAction, TabView, render_tabstrip_inline, tabs_list_button,
};
use crate::theme::{Theme, paint_focus_ring};

/// Alto estándar de la barra de título cuando no hay pestañas visibles.
pub const TITLEBAR_HEIGHT: f32 = 30.0;
/// Alto de la barra de título fusionada con la tira de pestañas (estilo navegador).
pub const TITLEBAR_TABS_HEIGHT: f32 = 36.0;
/// Ancho de cada botón de control de ventana (`—`, `□/❐`, `×`).
const BUTTON_WIDTH: f32 = 42.0;
/// Ancho mínimo de arrastre garantizado entre el `+` y el selector de pestañas.
const MIN_DRAG_GAP: f32 = 36.0;
/// Ancho reservado para el botón contador `n ⌄` (caben 2 dígitos sin salto de línea).
const LIST_BTN_WIDTH: f32 = 56.0;
/// Ancho de la pestaña fija `Woffices` cuando cabe el texto.
const HOME_TAB_FULL_WIDTH: f32 = 104.0;
/// Ancho de la pestaña fija `Woffices` en ventanas estrechas (solo logo).
const HOME_TAB_COMPACT_WIDTH: f32 = 34.0;
/// Ancho de la banda sensible de redimensionado en bordes rectos.
const RESIZE_EDGE: f32 = 4.0;
/// Tamaño de las esquinas de redimensionado (salvo la esquina del botón `×`).
const RESIZE_CORNER: f32 = 12.0;
/// Margen mínimo que conserva el redimensionado sobre la esquina superior derecha.
const CLOSE_CORNER_RESIZE_EDGE: f32 = 2.0;
/// Rojo estándar de cierre de ventana con contraste AA para icono blanco (~4.7:1).
const CLOSE_HOVER_FILL: Color32 = Color32::from_rgb(0xE8, 0x11, 0x23);

/// Opciones de estado de la barra de título con pestañas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TitlebarTabOptions {
    /// Resalta la pestaña activa (en modo lector) en vez de la pestaña fija `Woffices`.
    pub active_emphasized: bool,
    /// Habilita la acción «Abrir en vista dividida» en el menú de cada pestaña.
    pub can_split: bool,
    /// Estado actual de pausa de la ingesta en segundo plano.
    pub ingest_paused: bool,
    /// `true` si hay pestañas cerradas recuperables en esta sesión (`Ctrl+Shift+T`).
    pub can_reopen_tab: bool,
}

/// Dibuja la barra de título estilo navegador con las pestañas integradas en la misma fila
/// que los controles de ventana (`—`, `□/❐`, `×`).
///
/// Cuando `tabs` está vacío conserva la pestaña fija `Woffices` (y su menú
/// contextual con sesiones de estudio y reapertura) junto al botón `+`.
#[must_use]
pub fn render_titlebar_with_tabs(
    ctx: &egui::Context,
    _title: &str,
    tabs: &[TabView<'_>],
    active: usize,
    recents: &[RecentTabItem<'_>],
    options: TitlebarTabOptions,
) -> Option<TabAction> {
    let (is_maximized, is_focused) = ctx.input(|input| {
        let vp = input.viewport();
        (vp.maximized.unwrap_or(false), vp.focused.unwrap_or(true))
    });
    let controls_width = BUTTON_WIDTH * 3.0;
    let mut action = None;

    egui::TopBottomPanel::top("woffices_custom_titlebar")
        .exact_height(TITLEBAR_TABS_HEIGHT)
        .show_separator_line(false)
        .frame(egui::Frame::none().fill(Theme::bg_canvas()))
        .show(ctx, |ui| {
            let full = ui.max_rect();
            let controls_rect = Rect::from_min_max(
                egui::pos2((full.right() - controls_width).max(full.left()), full.top()),
                full.max,
            );
            let has_tabs = !tabs.is_empty();
            let list_rect = Rect::from_center_size(
                egui::pos2(
                    controls_rect.left() - 6.0 - LIST_BTN_WIDTH * 0.5,
                    full.center().y,
                ),
                Vec2::new(LIST_BTN_WIDTH, 28.0),
            );
            let drag_right_edge = if has_tabs {
                list_rect.left()
            } else {
                controls_rect.left() - 6.0
            };
            let home_compact = full.width() < 740.0;
            let home_w = if home_compact {
                HOME_TAB_COMPACT_WIDTH
            } else {
                HOME_TAB_FULL_WIDTH
            };
            let home_rect = Rect::from_center_size(
                egui::pos2(full.left() + 6.0 + home_w * 0.5, full.center().y),
                Vec2::new(home_w, 28.0),
            );
            if let Some(home_action) =
                pinned_home_tab(ui, home_rect, home_compact, is_focused, options, has_tabs)
            {
                action = Some(home_action);
            }
            if has_tabs && options.active_emphasized && active != 0 {
                ui.painter().vline(
                    home_rect.right() + 2.5,
                    (full.center().y - 7.0)..=(full.center().y + 7.0),
                    Stroke::new(1.0_f32, Theme::border_subtle().gamma_multiply(0.55)),
                );
            }

            // Tira horizontal de pestañas + `+` abrazando la pestaña fija sin hueco muerto.
            let tabs_left = home_rect.right() + 5.0;
            let tabs_right = (drag_right_edge - MIN_DRAG_GAP).max(tabs_left + 40.0);
            let tabs_rect = Rect::from_min_max(
                egui::pos2(tabs_left, full.center().y - 14.0),
                egui::pos2(tabs_right, full.center().y + 14.0),
            );
            let mut tabs_end_x = tabs_left;
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(tabs_rect), |ui| {
                let (tab_action, end_x) = render_tabstrip_inline(
                    ui,
                    tabs,
                    active,
                    options.active_emphasized,
                    recents,
                    options.can_split,
                );
                if tab_action.is_some() {
                    action = tab_action;
                }
                tabs_end_x = end_x.clamp(tabs_left, drag_right_edge);
            });

            // Todo el hueco libre entre `+` y `n ⌄` (o los controles) sirve para arrastrar.
            let drag_rect = Rect::from_min_max(
                egui::pos2(tabs_end_x, full.top()),
                egui::pos2(drag_right_edge.max(tabs_end_x), full.bottom()),
            );
            if drag_rect.width() > 2.0 {
                let drag_resp = ui.interact(
                    drag_rect,
                    ui.id().with("titlebar_tabs_drag"),
                    Sense::click_and_drag(),
                );
                if drag_resp.double_clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
                } else if drag_resp.drag_started_by(egui::PointerButton::Primary) {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }
            }

            // Botón contador `n ⌄` alineado justo antes de los controles cuando hay pestañas.
            if has_tabs {
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(list_rect), |ui| {
                    if let Some(next) = tabs_list_button(ui, tabs, active) {
                        action = Some(next);
                    }
                });
            }

            paint_window_controls(
                ui,
                controls_rect,
                TITLEBAR_TABS_HEIGHT,
                is_maximized,
                is_focused,
            );

            ui.painter().hline(
                full.x_range(),
                full.bottom() - 0.5,
                Stroke::new(1.0_f32, Theme::border_subtle().gamma_multiply(0.5)),
            );
        });

    action
}

fn pinned_home_tab(
    ui: &mut egui::Ui,
    rect: Rect,
    compact: bool,
    window_focused: bool,
    options: TitlebarTabOptions,
    has_tabs: bool,
) -> Option<TabAction> {
    let active = !options.active_emphasized;
    let tooltip = tr(
        "Ir a la biblioteca (clic derecho: menú rápido)",
        "Go to library (right-click: quick menu)",
    );
    let response = ui
        .interact(rect, ui.id().with("titlebar_home_tab"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tooltip);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, active, tooltip)
    });

    let hovered = response.hovered();
    let painter = ui.painter();
    let fill = if active {
        Theme::bg_card()
    } else if hovered {
        Theme::bg_hover().gamma_multiply(0.75)
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if active {
        Stroke::new(1.0_f32, Theme::border_subtle())
    } else {
        Stroke::NONE
    };
    painter.rect(
        rect,
        Rounding::same(crate::theme::RADIUS_CONTROL),
        fill,
        stroke,
    );
    if active {
        crate::theme::paint_top_highlight(painter, rect, crate::theme::RADIUS_CONTROL);
        let line = Rect::from_min_max(
            egui::pos2(rect.left() + 10.0, rect.bottom() - 2.0),
            egui::pos2(rect.right() - 10.0, rect.bottom()),
        );
        painter.rect_filled(
            line,
            Rounding::same(crate::theme::RADIUS_XS),
            Theme::accent(),
        );
    }
    if response.has_focus() {
        paint_focus_ring(painter, rect, Rounding::same(crate::theme::RADIUS_CONTROL));
    }

    let icon_rect = if compact {
        Rect::from_center_size(rect.center(), Vec2::splat(16.0))
    } else {
        Rect::from_center_size(
            egui::pos2(rect.left() + 19.0, rect.center().y),
            Vec2::splat(16.0),
        )
    };
    paint_brand_icon_at(ui, icon_rect, window_focused || active);

    if !compact {
        let text_color = if active || hovered {
            Theme::text_primary()
        } else {
            Theme::text_secondary()
        };
        painter.text(
            egui::pos2(icon_rect.right() + 7.0, rect.center().y),
            Align2::LEFT_CENTER,
            "Woffices",
            FontId::proportional(12.0),
            text_color,
        );
    }

    let mut action = response.clicked().then_some(TabAction::GoLibrary);
    response.context_menu(|ui| {
        ui.set_min_width(248.0);
        ui.set_max_width(272.0);
        if crate::theme::context_menu_item(
            ui,
            icons::HOUSE,
            tr("Biblioteca", "Library"),
            None,
            true,
        ) {
            action = Some(TabAction::GoLibrary);
            ui.close_menu();
        }
        if crate::theme::context_menu_item(
            ui,
            icons::MAGNIFYING_GLASS,
            tr("Buscar en contenido", "Search content"),
            Some("Ctrl F"),
            true,
        ) {
            action = Some(TabAction::OpenSearch);
            ui.close_menu();
        }
        if crate::theme::context_menu_item(
            ui,
            icons::COMPASS,
            tr("Paleta de comandos", "Command palette"),
            Some("Ctrl K"),
            true,
        ) {
            action = Some(TabAction::OpenPalette);
            ui.close_menu();
        }
        crate::theme::hairline_divider_spaced(ui, 4.0);
        if crate::theme::context_menu_item(
            ui,
            icons::FOLDER_PLUS,
            tr("Importar carpeta…", "Import folder…"),
            None,
            true,
        ) {
            action = Some(TabAction::ImportFolder);
            ui.close_menu();
        }
        if crate::theme::context_menu_item(
            ui,
            icons::ARROWS_CLOCKWISE,
            tr("Reconciliar biblioteca", "Reconcile library"),
            None,
            true,
        ) {
            action = Some(TabAction::ReconcileLibrary);
            ui.close_menu();
        }
        let (ingest_icon, ingest_label) = if options.ingest_paused {
            (icons::PLAY, tr("Reanudar ingesta", "Resume ingest"))
        } else {
            (icons::PAUSE, tr("Pausar ingesta", "Pause ingest"))
        };
        if crate::theme::context_menu_item(ui, ingest_icon, ingest_label, None, true) {
            action = Some(TabAction::ToggleIngestPaused);
            ui.close_menu();
        }
        crate::theme::hairline_divider_spaced(ui, 4.0);
        if crate::theme::context_menu_item(ui, icons::GEAR, tr("Ajustes", "Settings"), None, true) {
            action = Some(TabAction::OpenSettings);
            ui.close_menu();
        }
        if crate::theme::context_menu_item(
            ui,
            icons::KEYBOARD,
            tr("Atajos de teclado", "Keyboard shortcuts"),
            Some("F1"),
            true,
        ) {
            action = Some(TabAction::ShowShortcuts);
            ui.close_menu();
        }
        crate::theme::hairline_divider_spaced(ui, 4.0);
        if crate::theme::context_menu_item(
            ui,
            icons::STACK,
            tr("Sesiones de estudio…", "Study sessions…"),
            None,
            true,
        ) {
            action = Some(TabAction::OpenStudySessions);
            ui.close_menu();
        }
        crate::theme::hairline_divider_spaced(ui, 4.0);
        if crate::theme::context_menu_item(
            ui,
            icons::ARROW_COUNTER_CLOCKWISE,
            tr("Reabrir pestaña cerrada", "Reopen closed tab"),
            Some("Ctrl Shift T"),
            options.can_reopen_tab,
        ) {
            action = Some(TabAction::ReopenClosedTab);
            ui.close_menu();
        }
        if crate::theme::context_menu_item(
            ui,
            icons::X,
            tr("Cerrar todas las pestañas", "Close all tabs"),
            None,
            has_tabs,
        ) {
            action = Some(TabAction::CloseAll);
            ui.close_menu();
        }
    });
    action
}

fn paint_brand_icon_at(ui: &egui::Ui, icon_rect: Rect, focused: bool) {
    let painter = ui.painter();
    if let Some(texture) = crate::logo::logo_texture(ui.ctx()) {
        painter.image(
            texture.id(),
            icon_rect,
            Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)),
            if focused {
                Color32::WHITE
            } else {
                Color32::WHITE.gamma_multiply(0.65)
            },
        );
    } else {
        painter.rect_filled(icon_rect, Rounding::same(3.0), Theme::danger());
        painter.text(
            icon_rect.center(),
            Align2::CENTER_CENTER,
            "W",
            FontId::proportional(9.5),
            Color32::WHITE,
        );
    }
}

fn paint_window_controls(
    ui: &mut egui::Ui,
    controls_rect: Rect,
    height: f32,
    is_maximized: bool,
    is_focused: bool,
) {
    let ctx = ui.ctx().clone();
    let min_rect = Rect::from_min_size(controls_rect.min, Vec2::new(BUTTON_WIDTH, height));
    let max_rect = Rect::from_min_size(
        egui::pos2(min_rect.right(), controls_rect.top()),
        Vec2::new(BUTTON_WIDTH, height),
    );
    let close_rect = Rect::from_min_size(
        egui::pos2(max_rect.right(), controls_rect.top()),
        Vec2::new(BUTTON_WIDTH, height),
    );

    if window_control_button(
        ui,
        min_rect,
        "win_min",
        icons::MINUS,
        tr("Minimizar", "Minimize"),
        is_focused,
        false,
    )
    .clicked()
    {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
    }

    let (max_icon, max_tip) = if is_maximized {
        (icons::COPY, tr("Restaurar", "Restore"))
    } else {
        (icons::SQUARE, tr("Maximizar", "Maximize"))
    };
    if window_control_button(
        ui, max_rect, "win_max", max_icon, max_tip, is_focused, false,
    )
    .clicked()
    {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
    }

    if window_control_button(
        ui,
        close_rect,
        "win_close",
        icons::X,
        tr("Cerrar", "Close"),
        is_focused,
        true,
    )
    .clicked()
    {
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
}

/// Dibuja la barra de título superior personalizada y despacha los comandos de ventana.
///
/// Debe llamarse antes de los paneles de cada pantalla para que el contenido
/// quede alineado debajo de la franja de [`TITLEBAR_HEIGHT`] puntos.
pub fn render_titlebar(ctx: &egui::Context, title: &str) {
    let (is_maximized, is_focused) = ctx.input(|input| {
        let vp = input.viewport();
        (vp.maximized.unwrap_or(false), vp.focused.unwrap_or(true))
    });
    let controls_width = BUTTON_WIDTH * 3.0;

    egui::TopBottomPanel::top("woffices_custom_titlebar")
        .exact_height(TITLEBAR_HEIGHT)
        .show_separator_line(false)
        .frame(egui::Frame::none().fill(Theme::bg_canvas()))
        .show(ctx, |ui| {
            let full = ui.max_rect();
            let controls_rect = Rect::from_min_max(
                egui::pos2((full.right() - controls_width).max(full.left()), full.top()),
                full.max,
            );
            let drag_rect =
                Rect::from_min_max(full.min, egui::pos2(controls_rect.left(), full.bottom()));

            let drag_resp = ui.interact(
                drag_rect,
                ui.id().with("titlebar_drag"),
                Sense::click_and_drag(),
            );
            if drag_resp.double_clicked() {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
            } else if drag_resp.drag_started_by(egui::PointerButton::Primary) {
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            }

            paint_titlebar_identity(ui, drag_rect, title, is_focused);
            paint_window_controls(ui, controls_rect, TITLEBAR_HEIGHT, is_maximized, is_focused);

            ui.painter().hline(
                full.x_range(),
                full.bottom() - 0.5,
                Stroke::new(1.0_f32, Theme::border_subtle().gamma_multiply(0.5)),
            );
        });
}

fn paint_titlebar_identity(ui: &egui::Ui, rect: Rect, title: &str, focused: bool) {
    let painter = ui.painter().with_clip_rect(rect);
    let icon_size = 15.0;
    let icon_rect = Rect::from_center_size(
        egui::pos2(rect.left() + 12.0 + icon_size * 0.5, rect.center().y),
        Vec2::splat(icon_size),
    );
    if let Some(texture) = crate::logo::logo_texture(ui.ctx()) {
        painter.image(
            texture.id(),
            icon_rect,
            Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)),
            if focused {
                Color32::WHITE
            } else {
                Color32::WHITE.gamma_multiply(0.65)
            },
        );
    } else {
        painter.rect_filled(icon_rect, Rounding::same(3.0), Theme::danger());
        painter.text(
            icon_rect.center(),
            Align2::CENTER_CENTER,
            "W",
            FontId::proportional(9.5),
            Color32::WHITE,
        );
    }

    let text_x = icon_rect.right() + 8.0;
    let text_clip = Rect::from_min_max(
        egui::pos2(text_x, rect.top()),
        egui::pos2((rect.right() - 8.0).max(text_x), rect.bottom()),
    );
    let text_color = if focused {
        Theme::text_secondary()
    } else {
        Theme::text_muted()
    };
    painter.with_clip_rect(text_clip).text(
        egui::pos2(text_x, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(11.5),
        text_color,
    );
}

fn window_control_button(
    ui: &mut egui::Ui,
    rect: Rect,
    id_salt: &str,
    icon: &str,
    tooltip: &str,
    window_focused: bool,
    is_close: bool,
) -> egui::Response {
    let response = ui
        .interact(rect, ui.id().with(id_salt), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tooltip);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tooltip));

    let hovered = response.hovered();
    let active = response.is_pointer_button_down_on();
    let painter = ui.painter();

    if hovered || active {
        let fill = if is_close {
            if active {
                CLOSE_HOVER_FILL.gamma_multiply(0.85)
            } else {
                CLOSE_HOVER_FILL
            }
        } else if active {
            Theme::bg_active()
        } else {
            Theme::bg_hover()
        };
        painter.rect_filled(rect, Rounding::ZERO, fill);
    }
    if response.has_focus() {
        paint_focus_ring(painter, rect.shrink(2.0), Rounding::same(2.0));
    }

    let glyph_color = if is_close && (hovered || active) {
        Color32::WHITE
    } else if hovered || active {
        Theme::text_primary()
    } else if window_focused {
        Theme::text_secondary()
    } else {
        Theme::text_muted()
    };

    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(if is_close { 12.0 } else { 11.0 }),
        glyph_color,
    );
    response
}

/// Detecta el borde o esquina bajo el cursor para redimensionar una ventana sin marco.
#[must_use]
pub fn resize_direction_at(screen: Rect, pos: Pos2) -> Option<ResizeDirection> {
    if !screen.contains(pos) {
        return None;
    }
    let in_close_zone =
        pos.x >= screen.right() - BUTTON_WIDTH && pos.y <= screen.top() + TITLEBAR_TABS_HEIGHT;
    let top_edge = if in_close_zone {
        CLOSE_CORNER_RESIZE_EDGE
    } else {
        RESIZE_EDGE
    };
    let right_edge = if in_close_zone {
        CLOSE_CORNER_RESIZE_EDGE
    } else {
        RESIZE_EDGE
    };

    let near_left = pos.x <= screen.left() + RESIZE_EDGE;
    let near_right = pos.x >= screen.right() - right_edge;
    let near_top = pos.y <= screen.top() + top_edge;
    let near_bottom = pos.y >= screen.bottom() - RESIZE_EDGE;

    let corner_left = pos.x <= screen.left() + RESIZE_CORNER;
    let corner_right = pos.x >= screen.right() - RESIZE_CORNER && !in_close_zone;
    let corner_top = pos.y <= screen.top() + RESIZE_CORNER && !in_close_zone;
    let corner_bottom = pos.y >= screen.bottom() - RESIZE_CORNER;

    if (near_top && corner_left) || (near_left && corner_top) {
        Some(ResizeDirection::NorthWest)
    } else if near_top && near_right {
        Some(ResizeDirection::NorthEast)
    } else if (near_bottom && corner_left) || (near_left && corner_bottom) {
        Some(ResizeDirection::SouthWest)
    } else if (near_bottom && corner_right) || (near_right && corner_bottom) {
        Some(ResizeDirection::SouthEast)
    } else if near_left {
        Some(ResizeDirection::West)
    } else if near_right {
        Some(ResizeDirection::East)
    } else if near_top {
        Some(ResizeDirection::North)
    } else if near_bottom {
        Some(ResizeDirection::South)
    } else {
        None
    }
}

fn cursor_for_resize(dir: ResizeDirection) -> CursorIcon {
    match dir {
        ResizeDirection::East | ResizeDirection::West => CursorIcon::ResizeHorizontal,
        ResizeDirection::North | ResizeDirection::South => CursorIcon::ResizeVertical,
        ResizeDirection::NorthWest | ResizeDirection::SouthEast => CursorIcon::ResizeNwSe,
        ResizeDirection::NorthEast | ResizeDirection::SouthWest => CursorIcon::ResizeNeSw,
    }
}

/// Pinta el borde fino de 1 px y gestiona el redimensionado desde los 8 bordes
/// cuando la ventana no está maximizada ni en pantalla completa.
///
/// No crea áreas interactivas superpuestas para no interferir con barras de
/// desplazamiento, popovers ni CPU en reposo.
pub fn render_resize_edges(ctx: &egui::Context) {
    let (is_maximized, is_fullscreen, hover_pos, primary_pressed, any_down) = ctx.input(|input| {
        let vp = input.viewport();
        (
            vp.maximized.unwrap_or(false),
            vp.fullscreen.unwrap_or(false),
            input.pointer.hover_pos(),
            input.pointer.primary_pressed(),
            input.pointer.any_down(),
        )
    });
    if is_maximized || is_fullscreen {
        return;
    }

    let screen = ctx.screen_rect();
    ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("woffices_frameless_border"),
    ))
    .rect_stroke(
        screen.shrink(0.5),
        Rounding::ZERO,
        Stroke::new(1.0_f32, Theme::border_subtle()),
    );

    if let Some(pos) = hover_pos
        && let Some(dir) = resize_direction_at(screen, pos)
    {
        ctx.set_cursor_icon(cursor_for_resize(dir));
        if primary_pressed {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
        }
    } else if !any_down {
        // Sin acción: deja intacto el cursor del widget activo.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_direction_detects_edges_and_protects_close_button() {
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
        assert_eq!(
            resize_direction_at(screen, egui::pos2(1.0, 350.0)),
            Some(ResizeDirection::West)
        );
        assert_eq!(
            resize_direction_at(screen, egui::pos2(999.0, 350.0)),
            Some(ResizeDirection::East)
        );
        assert_eq!(
            resize_direction_at(screen, egui::pos2(500.0, 1.0)),
            Some(ResizeDirection::North)
        );
        assert_eq!(
            resize_direction_at(screen, egui::pos2(500.0, 699.0)),
            Some(ResizeDirection::South)
        );
        assert_eq!(
            resize_direction_at(screen, egui::pos2(2.0, 8.0)),
            Some(ResizeDirection::NorthWest)
        );
        assert_eq!(
            resize_direction_at(screen, egui::pos2(994.0, 698.0)),
            Some(ResizeDirection::SouthEast)
        );
        // Dentro del botón cerrar no debe robar clics salvo el borde de 2 px.
        assert_eq!(resize_direction_at(screen, egui::pos2(985.0, 10.0)), None);
        assert_eq!(
            resize_direction_at(screen, egui::pos2(999.0, 1.0)),
            Some(ResizeDirection::NorthEast)
        );
        assert_eq!(resize_direction_at(screen, egui::pos2(500.0, 350.0)), None);
    }

    #[test]
    fn titlebar_renders_cleanly_in_es_and_en() {
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        for locale in [crate::i18n::Locale::Es, crate::i18n::Locale::En] {
            crate::i18n::set_locale(locale);
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 480.0))),
                    ..egui::RawInput::default()
                },
                |ctx| {
                    render_titlebar(ctx, "Woffices Docs — Manual de auditoría");
                },
            );
            assert!(
                out.shapes.iter().any(|c| matches!(
                    &c.shape,
                    egui::epaint::Shape::Text(t) if t.galley.text().contains("Woffices Docs")
                )),
                "el título debe aparecer en la barra personalizada ({locale:?})"
            );
        }
        crate::i18n::set_locale(crate::i18n::Locale::Es);
    }

    #[test]
    fn titlebar_with_tabs_places_tabs_and_list_counter_in_single_row() {
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let tabs = [
            TabView {
                title: "Omslag.indd",
                path: r"C:\docs\Omslag.indd.pdf",
                pinned: false,
            },
            TabView {
                title: "Auditoría",
                path: r"C:\docs\Auditoria.pdf",
                pinned: false,
            },
        ];
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 600.0))),
                ..egui::RawInput::default()
            },
            |ctx| {
                let _ = render_titlebar_with_tabs(
                    ctx,
                    "Woffices Docs",
                    &tabs,
                    1,
                    &[],
                    TitlebarTabOptions {
                        active_emphasized: true,
                        can_split: true,
                        ingest_paused: false,
                        can_reopen_tab: false,
                    },
                );
            },
        );
        let find_y = |needle: &str| -> Option<f32> {
            out.shapes.iter().find_map(|c| match &c.shape {
                egui::epaint::Shape::Text(t) if t.galley.text().contains(needle) => Some(t.pos.y),
                _ => None,
            })
        };
        let tab1_y = find_y("Omslag").expect("primera pestaña visible");
        let tab2_y = find_y("Auditoría").expect("segunda pestaña visible");
        let count_y = find_y("2 ").expect("contador 2 visible");
        assert!(
            tab1_y < TITLEBAR_TABS_HEIGHT
                && tab2_y < TITLEBAR_TABS_HEIGHT
                && count_y < TITLEBAR_TABS_HEIGHT,
            "todo debe vivir en una sola franja superior (tab1={tab1_y}, tab2={tab2_y}, count={count_y})"
        );
    }

    #[test]
    fn five_tabs_fit_without_overflow_chevrons_or_home_gap() {
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let tabs = [
            TabView {
                title: "Omslag.indd",
                path: r"C:\d\1.pdf",
                pinned: false,
            },
            TabView {
                title: "Auditoría. Un enfoque integral",
                path: r"C:\d\2.pdf",
                pinned: false,
            },
            TabView {
                title: "Dialnet-AuditoriaEnLasEmpresas",
                path: r"C:\d\3.pdf",
                pinned: false,
            },
            TabView {
                title: "La nave de los locos",
                path: r"C:\d\4.pdf",
                pinned: false,
            },
            TabView {
                title: "KeyLab mkII FL Studio User Guide",
                path: r"C:\d\5.pdf",
                pinned: false,
            },
        ];
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 720.0))),
                ..egui::RawInput::default()
            },
            |ctx| {
                let _ = render_titlebar_with_tabs(
                    ctx,
                    "Woffices Docs",
                    &tabs,
                    0,
                    &[],
                    TitlebarTabOptions::default(),
                );
            },
        );
        let has_caret_lr = out.shapes.iter().any(|c| match &c.shape {
            egui::epaint::Shape::Text(t) => {
                t.galley.text() == icons::CARET_LEFT || t.galley.text() == icons::CARET_RIGHT
            }
            _ => false,
        });
        assert!(
            !has_caret_lr,
            "5 pestañas en 1280 px deben caber sin flechas ‹ ›"
        );
        let first_tab_x = out
            .shapes
            .iter()
            .find_map(|c| match &c.shape {
                egui::epaint::Shape::Text(t) if t.galley.text().contains("Omslag") => Some(t.pos.x),
                _ => None,
            })
            .expect("primera pestaña visible");
        assert!(
            first_tab_x < 130.0,
            "la primera pestaña debe abrazar la pestaña fija sin hueco muerto (x={first_tab_x})"
        );
    }

    #[test]
    fn titlebar_with_twelve_tabs_keeps_counter_single_line_and_exact_height() {
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let tabs: Vec<TabView<'_>> = (0..12)
            .map(|_| TabView {
                title: "Documento de prueba largo",
                path: r"C:\docs\doc.pdf",
                pinned: false,
            })
            .collect();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 720.0))),
                ..egui::RawInput::default()
            },
            |ctx| {
                let _ = render_titlebar_with_tabs(
                    ctx,
                    "Woffices Docs",
                    &tabs,
                    0,
                    &[],
                    TitlebarTabOptions {
                        active_emphasized: true,
                        can_split: true,
                        ingest_paused: false,
                        can_reopen_tab: false,
                    },
                );
            },
        );
        let counter_galley = out
            .shapes
            .iter()
            .find_map(|c| match &c.shape {
                egui::epaint::Shape::Text(t) if t.galley.text().starts_with("12 ") => {
                    Some((t.pos.y, &t.galley))
                }
                _ => None,
            })
            .expect("contador 12 visible");
        assert_eq!(
            counter_galley.1.rows.len(),
            1,
            "el contador 12 ⌄ no debe partirse en dos líneas"
        );
        assert!(
            counter_galley.0 + counter_galley.1.size().y <= TITLEBAR_TABS_HEIGHT,
            "el contador debe caber dentro de la franja de {TITLEBAR_TABS_HEIGHT} px"
        );
    }

    #[test]
    fn home_tab_context_menu_renders_in_es_and_en_and_emits_action() {
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let tabs = [TabView {
            title: "Manual",
            path: r"C:\docs\Manual.pdf",
            pinned: false,
        }];
        let home_center = egui::pos2(58.0, TITLEBAR_TABS_HEIGHT * 0.5);
        let input = |events: Vec<egui::Event>| egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 600.0))),
            events,
            ..egui::RawInput::default()
        };

        for (locale, paused, expected_ingest, expected_settings) in [
            (crate::i18n::Locale::Es, false, "Pausar ingesta", "Ajustes"),
            (crate::i18n::Locale::En, true, "Resume ingest", "Settings"),
        ] {
            crate::i18n::set_locale(locale);
            let options = TitlebarTabOptions {
                active_emphasized: true,
                can_split: true,
                ingest_paused: paused,
                can_reopen_tab: true,
            };
            // Primer frame para registrar el rect interactivo de la pestaña fija.
            let _ = ctx.run(input(vec![]), |ctx| {
                let _ = render_titlebar_with_tabs(ctx, "Woffices Docs", &tabs, 0, &[], options);
            });
            let right_click = vec![
                egui::Event::PointerMoved(home_center),
                egui::Event::PointerButton {
                    pos: home_center,
                    button: egui::PointerButton::Secondary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: home_center,
                    button: egui::PointerButton::Secondary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ];
            let _ = ctx.run(input(right_click), |ctx| {
                let _ = render_titlebar_with_tabs(ctx, "Woffices Docs", &tabs, 0, &[], options);
            });
            let out = ctx.run(input(vec![]), |ctx| {
                let _ = render_titlebar_with_tabs(ctx, "Woffices Docs", &tabs, 0, &[], options);
            });
            let has_text = |needle: &str| {
                out.shapes.iter().any(|c| match &c.shape {
                    egui::epaint::Shape::Text(t) => t.galley.text().contains(needle),
                    _ => false,
                })
            };
            assert!(
                has_text(expected_ingest),
                "faltó «{expected_ingest}» en menú contextual ({locale:?})"
            );
            let settings_center = out
                .shapes
                .iter()
                .find_map(|c| match &c.shape {
                    egui::epaint::Shape::Text(t) if t.galley.text() == expected_settings => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .expect("opción de ajustes visible en menú contextual");

            let click = vec![
                egui::Event::PointerMoved(settings_center),
                egui::Event::PointerButton {
                    pos: settings_center,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: settings_center,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ];
            let mut emitted = None;
            let _ = ctx.run(input(click), |ctx| {
                emitted = render_titlebar_with_tabs(ctx, "Woffices Docs", &tabs, 0, &[], options);
            });
            assert_eq!(emitted, Some(TabAction::OpenSettings));
        }
        crate::i18n::set_locale(crate::i18n::Locale::Es);
    }

    #[test]
    fn empty_tabs_keep_home_tab_and_hide_counter() {
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1024.0, 640.0));
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..egui::RawInput::default()
            },
            |ctx| {
                let _ = render_titlebar_with_tabs(
                    ctx,
                    "Woffices Docs",
                    &[],
                    0,
                    &[],
                    TitlebarTabOptions::default(),
                );
            },
        );
        let texts: Vec<String> = out
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::epaint::Shape::Text(t) => Some(t.galley.job.text.clone()),
                _ => None,
            })
            .collect();
        assert!(texts.iter().any(|t| t == "Woffices"), "texts: {texts:?}");
        assert!(
            !texts.iter().any(|t| t.starts_with("0 ")),
            "texts: {texts:?}"
        );
        assert!(texts.iter().any(|t| t == crate::icons::PLUS));
    }
}
