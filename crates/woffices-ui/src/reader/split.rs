//! Componentes de interfaz para la vista dividida del lector (*Split View*).
//!
//! Ambos paneles comparten una mini-cabecera alineada de [`SPLIT_HEADER_HEIGHT`]
//! píxeles y un divisor continuo que fusiona la franja superior con el área de
//! lectura, evitando solapar el HUD flotante sobre el texto en pantalla dividida.

use egui::{Align, Color32, Layout, Margin, Rect, RichText, Rounding, Sense, Stroke, Vec2};

use crate::i18n::tr;
use crate::icons;
use crate::theme::{RADIUS_CONTROL, RADIUS_SM, Theme, ghost_button, paint_focus_ring};

/// Fracción mínima y máxima del ancho reservada al panel izquierdo.
pub const MIN_SPLIT_RATIO: f32 = 0.25;
pub const MAX_SPLIT_RATIO: f32 = 0.75;
/// Ancho táctil/interactivo del divisor entre ambos paneles.
pub const SPLIT_DIVIDER_HIT_WIDTH: f32 = 7.0;
/// Altura compartida de las mini-cabeceras izquierda y derecha en vista dividida.
pub const SPLIT_HEADER_HEIGHT: f32 = 36.0;

/// Opción disponible dentro del menú de origen del panel derecho.
#[derive(Clone, Copy, Debug)]
pub struct SplitSourceItem<'a> {
    /// Identificador único (ruta) entregado al anfitrión al seleccionarse.
    pub id: &'a str,
    /// Título corto visible en el menú.
    pub title: &'a str,
    /// Ruta mostrada como ayuda al pasar el cursor.
    pub path: &'a str,
    /// Indica si este elemento ya es el activo en el panel derecho.
    pub active: bool,
}

/// Estado de solo lectura de la mini-cabecera del panel izquierdo.
#[derive(Clone, Copy, Debug)]
pub struct SplitLeftHeaderState<'a> {
    pub title: &'a str,
    pub current_page: usize,
    pub total_pages: usize,
    pub zoom: f32,
    pub focused: bool,
}

/// Acción emitida por la mini-cabecera del panel izquierdo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitLeftAction {
    PrevPage,
    NextPage,
    ZoomIn,
    ZoomOut,
    ResetZoom,
    FitWidth,
}

/// Estado de solo lectura de la mini-cabecera del panel derecho.
#[derive(Clone, Copy, Debug)]
pub struct SplitHeaderState<'a> {
    pub title: &'a str,
    pub same_document: bool,
    pub current_page: usize,
    pub total_pages: usize,
    pub zoom: f32,
    pub sync_scroll: bool,
    pub focused: bool,
    pub loading: bool,
    pub error: Option<&'a str>,
}

/// Acción emitida por la mini-cabecera del panel derecho.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SplitAction {
    SelectSameDocument,
    SelectDocument(String),
    BrowseFile,
    PrevPage,
    NextPage,
    ZoomIn,
    ZoomOut,
    ResetZoom,
    FitWidth,
    ToggleSync,
    SwapPanes,
    Close,
}

/// Recorta `ratio` al rango usable `[MIN_SPLIT_RATIO, MAX_SPLIT_RATIO]`.
#[must_use]
pub fn clamp_split_ratio(ratio: f32) -> f32 {
    if ratio.is_finite() {
        ratio.clamp(MIN_SPLIT_RATIO, MAX_SPLIT_RATIO)
    } else {
        0.5
    }
}

fn draw_header_bar(ui: &mut egui::Ui, focused: bool) -> (Rect, bool) {
    let (bar_rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), SPLIT_HEADER_HEIGHT),
        Sense::hover(),
    );
    if ui.is_rect_visible(bar_rect) {
        let p = ui.painter();
        p.rect_filled(bar_rect, Rounding::ZERO, Theme::bg_surface());
        p.hline(
            bar_rect.x_range(),
            bar_rect.bottom(),
            Stroke::new(1.0_f32, Theme::border_subtle()),
        );
        if focused {
            p.hline(
                (bar_rect.left() + 8.0)..=(bar_rect.right() - 8.0),
                bar_rect.top() + 1.0,
                Stroke::new(2.0_f32, Theme::accent()),
            );
        }
    }
    let inner = Rect::from_min_max(
        egui::pos2(bar_rect.left() + 10.0, bar_rect.top() + 4.0),
        egui::pos2(bar_rect.right() - 10.0, bar_rect.bottom() - 4.0),
    );
    (inner, inner.width() < 430.0)
}

fn draw_group_separator(ui: &mut egui::Ui) {
    let (_, sep) = ui.allocate_space(Vec2::new(8.0, 14.0));
    ui.painter().vline(
        sep.center().x,
        sep.y_range(),
        Stroke::new(1.0_f32, Theme::border_subtle()),
    );
}

fn nav_arrow_button(ui: &mut egui::Ui, icon: &str, enabled: bool) -> egui::Response {
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(icon).size(12.0).color(if enabled {
            Theme::text_primary()
        } else {
            Theme::text_muted().gamma_multiply(0.45)
        }))
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(RADIUS_SM))
        .min_size(Vec2::new(22.0, 22.0)),
    )
}

fn render_pager_and_zoom(
    ui: &mut egui::Ui,
    current_page: usize,
    total_pages: usize,
    zoom: f32,
    compact: bool,
    zoom_in_tip: &str,
    zoom_out_tip: &str,
) -> Option<SplitLeftAction> {
    let mut act = None;
    if total_pages == 0 {
        return None;
    }

    if !compact {
        if ghost_button(ui, icons::PLUS, false)
            .on_hover_text(zoom_in_tip)
            .clicked()
        {
            act = Some(SplitLeftAction::ZoomIn);
        }
        let pct = format!("{:.0}%", (zoom * 100.0).round());
        if ghost_button(ui, pct, false)
            .on_hover_text(tr("Restablecer zoom al 100 %", "Reset zoom to 100%"))
            .clicked()
        {
            act = Some(SplitLeftAction::ResetZoom);
        }
        if ghost_button(ui, icons::MINUS, false)
            .on_hover_text(zoom_out_tip)
            .clicked()
        {
            act = Some(SplitLeftAction::ZoomOut);
        }
        if ghost_button(ui, icons::ARROWS_HORIZONTAL, false)
            .on_hover_text(tr("Ajustar al ancho del panel", "Fit to pane width"))
            .clicked()
        {
            act = Some(SplitLeftAction::FitWidth);
        }
        draw_group_separator(ui);
    }

    let next_ok = current_page + 1 < total_pages;
    if nav_arrow_button(ui, icons::CARET_RIGHT, next_ok).clicked() {
        act = Some(SplitLeftAction::NextPage);
    }
    ui.label(
        RichText::new(format!("{}/{}", current_page + 1, total_pages))
            .size(10.5)
            .monospace()
            .color(Theme::text_secondary()),
    );
    let prev_ok = current_page > 0;
    if nav_arrow_button(ui, icons::CARET_LEFT, prev_ok).clicked() {
        act = Some(SplitLeftAction::PrevPage);
    }

    act
}

/// Dibuja la mini-cabecera simétrica del panel izquierdo cuando la vista dividida está activa.
pub fn render_split_left_header(
    ui: &mut egui::Ui,
    state: SplitLeftHeaderState<'_>,
) -> Option<SplitLeftAction> {
    let (inner, compact) = draw_header_bar(ui, state.focused);
    let mut row_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::right_to_left(Align::Center)),
    );
    row_ui.spacing_mut().item_spacing.x = 2.0;

    let action = render_pager_and_zoom(
        &mut row_ui,
        state.current_page,
        state.total_pages,
        state.zoom,
        compact,
        tr("Acercar panel izquierdo", "Zoom in left pane"),
        tr("Alejar panel izquierdo", "Zoom out left pane"),
    );

    let title_w = (row_ui.available_width() - 8.0).max(0.0);
    if title_w > 60.0 {
        row_ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.set_max_width(title_w);
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(
                RichText::new(icons::FILE_PDF)
                    .size(12.5)
                    .color(if state.focused {
                        Theme::accent_text()
                    } else {
                        Theme::text_muted()
                    }),
            );
            ui.add(
                egui::Label::new(
                    RichText::new(state.title)
                        .size(11.5)
                        .color(if state.focused {
                            Theme::text_primary()
                        } else {
                            Theme::text_secondary()
                        }),
                )
                .truncate(),
            );
        });
    }

    action
}

/// Dibuja la mini-cabecera compacta encima del panel derecho de la vista dividida.
pub fn render_split_header(
    ui: &mut egui::Ui,
    state: SplitHeaderState<'_>,
    tabs: &[SplitSourceItem<'_>],
    recents: &[SplitSourceItem<'_>],
) -> Option<SplitAction> {
    let (inner, compact) = draw_header_bar(ui, state.focused);
    let mut row_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center)),
    );
    row_ui.spacing_mut().item_spacing.x = 3.0;
    let mut action = None;

    if let Some(pick) = split_source_popover(&mut row_ui, state, tabs, recents, compact) {
        action = Some(pick);
    }

    row_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;

        let close_tip = tr(
            "Cerrar vista dividida (Ctrl \\)",
            "Close split view (Ctrl \\)",
        );
        if ghost_button(ui, icons::X, false)
            .on_hover_text(close_tip)
            .clicked()
        {
            action = Some(SplitAction::Close);
        }

        let swap_tip = tr(
            "Intercambiar paneles (izquierda ↔ derecha)",
            "Swap panes (left ↔ right)",
        );
        if ghost_button(ui, icons::ARROWS_LEFT_RIGHT, false)
            .on_hover_text(swap_tip)
            .clicked()
        {
            action = Some(SplitAction::SwapPanes);
        }

        let sync_tip = if state.sync_scroll {
            tr(
                "Desactivar sincronización de scroll (conserva desfase)",
                "Disable synchronized scroll (preserves offset)",
            )
        } else {
            tr(
                "Sincronizar scroll conservando el desfase actual",
                "Synchronize scroll preserving current offset",
            )
        };
        let sync_label = if compact {
            icons::LINK_SIMPLE.to_owned()
        } else {
            format!("{} {}", icons::LINK_SIMPLE, tr("Sync", "Sync"))
        };
        if ghost_button(ui, sync_label, state.sync_scroll)
            .on_hover_text(sync_tip)
            .clicked()
        {
            action = Some(SplitAction::ToggleSync);
        }

        if state.total_pages > 0 {
            draw_group_separator(ui);
            if let Some(sub) = render_pager_and_zoom(
                ui,
                state.current_page,
                state.total_pages,
                state.zoom,
                compact,
                tr("Acercar panel derecho", "Zoom in right pane"),
                tr("Alejar panel derecho", "Zoom out right pane"),
            ) {
                action = Some(match sub {
                    SplitLeftAction::PrevPage => SplitAction::PrevPage,
                    SplitLeftAction::NextPage => SplitAction::NextPage,
                    SplitLeftAction::ZoomIn => SplitAction::ZoomIn,
                    SplitLeftAction::ZoomOut => SplitAction::ZoomOut,
                    SplitLeftAction::ResetZoom => SplitAction::ResetZoom,
                    SplitLeftAction::FitWidth => SplitAction::FitWidth,
                });
            }
        } else if state.loading {
            ui.label(
                RichText::new(tr("Abriendo…", "Opening…"))
                    .size(10.5)
                    .color(Theme::text_muted()),
            );
        } else if state.error.is_some() {
            ui.label(
                RichText::new(tr("Error", "Error"))
                    .size(10.5)
                    .color(Theme::danger()),
            );
        }
    });

    action
}

fn split_source_popover(
    ui: &mut egui::Ui,
    state: SplitHeaderState<'_>,
    tabs: &[SplitSourceItem<'_>],
    recents: &[SplitSourceItem<'_>],
    compact: bool,
) -> Option<SplitAction> {
    let mut chosen = None;
    let popup_id = ui.make_persistent_id("split_source_popup");
    let is_open = ui.memory(|m| m.is_popup_open(popup_id));
    let max_label_w: f32 = if compact { 116.0 } else { 196.0 };
    let display = if state.same_document {
        tr("Mismo PDF", "Same PDF").to_owned()
    } else {
        shorten_label(state.title, if compact { 14 } else { 22 })
    };
    let label_text = format!("{}  {display}  {}", icons::FILE_PDF, icons::CARET_DOWN);
    let btn = egui::Button::new(
        RichText::new(label_text)
            .size(11.5)
            .color(if state.focused {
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
    .stroke(if is_open {
        Stroke::new(1.0_f32, Theme::accent())
    } else {
        Stroke::NONE
    })
    .rounding(Rounding::same(RADIUS_CONTROL));
    let resp = ui
        .add_sized(
            Vec2::new(max_label_w.min(ui.available_width().max(72.0)), 26.0),
            btn,
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tr(
            "Cambiar documento en el panel derecho",
            "Change document in right pane",
        ));
    if resp.clicked() {
        ui.memory_mut(|m| m.toggle_popup(popup_id));
    }

    if is_open {
        let mut close_menu = false;
        let max_list_h =
            (ui.ctx().screen_rect().height() - resp.rect.bottom() - 108.0).clamp(120.0, 240.0);
        crate::theme::styled_popup_below_widget(
            ui,
            popup_id,
            &resp,
            egui::PopupCloseBehavior::CloseOnClickOutside,
            |ui| {
                ui.set_min_width(256.0);
                ui.set_max_width(296.0);
                ui.spacing_mut().item_spacing.y = 2.0;

                if crate::theme::context_menu_item(
                    ui,
                    icons::COPY,
                    tr("Mismo PDF (otra vista)", "Same PDF (second view)"),
                    state.same_document.then_some("●"),
                    true,
                ) {
                    chosen = Some(SplitAction::SelectSameDocument);
                    close_menu = true;
                }
                if crate::theme::context_menu_item(
                    ui,
                    icons::FOLDER_OPEN,
                    tr("Elegir archivo PDF…", "Choose PDF file…"),
                    None,
                    true,
                ) {
                    chosen = Some(SplitAction::BrowseFile);
                    close_menu = true;
                }

                if !tabs.is_empty() || !recents.is_empty() {
                    crate::theme::hairline_divider_spaced(ui, 4.0);
                    crate::scroll::smooth_scroll_show(
                        ui,
                        "split_source_scroll",
                        egui::ScrollArea::vertical()
                            .max_height(max_list_h)
                            .auto_shrink([false, true]),
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            if !tabs.is_empty() {
                                ui.horizontal(|ui| {
                                    ui.add_space(8.0);
                                    ui.label(
                                        Theme::semibold(tr("Pestañas abiertas", "Open tabs"), 10.5)
                                            .color(Theme::text_muted()),
                                    );
                                });
                                for item in tabs {
                                    let mark = item.active.then_some("●");
                                    if crate::theme::context_menu_item_tipped(
                                        ui,
                                        icons::FILE_PDF,
                                        &shorten_label(
                                            crate::display::clean_display_title(item.title),
                                            28,
                                        ),
                                        mark,
                                        true,
                                        Some(item.path),
                                    ) {
                                        chosen =
                                            Some(SplitAction::SelectDocument(item.id.to_owned()));
                                        close_menu = true;
                                    }
                                }
                            }

                            if !recents.is_empty() {
                                if !tabs.is_empty() {
                                    crate::theme::hairline_divider_spaced(ui, 4.0);
                                }
                                ui.horizontal(|ui| {
                                    ui.add_space(8.0);
                                    ui.label(
                                        Theme::semibold(tr("Recientes", "Recent"), 10.5)
                                            .color(Theme::text_muted()),
                                    );
                                });
                                for item in recents.iter().take(6) {
                                    let mark = item.active.then_some("●");
                                    if crate::theme::context_menu_item_tipped(
                                        ui,
                                        icons::CLOCK,
                                        &shorten_label(
                                            crate::display::clean_display_title(item.title),
                                            28,
                                        ),
                                        mark,
                                        true,
                                        Some(item.path),
                                    ) {
                                        chosen =
                                            Some(SplitAction::SelectDocument(item.id.to_owned()));
                                        close_menu = true;
                                    }
                                }
                            }
                        },
                    );
                }
            },
        );
        if close_menu {
            ui.memory_mut(|m| m.close_popup());
        }
    }

    chosen
}

/// Dibuja el divisor arrastrable entre el panel izquierdo y el derecho.
///
/// Devuelve `(arrastrando, nuevo_ratio)`. Doble clic restablece `0.50`.
pub fn render_split_divider(
    ui: &mut egui::Ui,
    rect: Rect,
    total_rect: Rect,
    split_ratio: f32,
) -> (bool, f32) {
    let response = ui
        .interact(
            rect,
            ui.id().with("split_view_divider"),
            Sense::click_and_drag(),
        )
        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
    let mut next_ratio = clamp_split_ratio(split_ratio);
    let dragging = response.dragged();
    if response.double_clicked() {
        next_ratio = 0.5;
    } else if dragging && total_rect.width() > 1.0 {
        let delta_x = response.drag_delta().x;
        next_ratio = clamp_split_ratio(next_ratio + delta_x / total_rect.width());
    }

    let highlighted = dragging || response.hovered() || response.has_focus();
    let painter = ui.painter();
    let header_band = Rect::from_min_max(
        rect.min,
        egui::pos2(
            rect.right(),
            (rect.top() + SPLIT_HEADER_HEIGHT).min(rect.bottom()),
        ),
    );
    let body_band = Rect::from_min_max(egui::pos2(rect.left(), header_band.bottom()), rect.max);
    painter.rect_filled(header_band, Rounding::ZERO, Theme::bg_surface());
    painter.rect_filled(body_band, Rounding::ZERO, Theme::bg_reader());
    painter.hline(
        header_band.x_range(),
        header_band.bottom(),
        Stroke::new(1.0_f32, Theme::border_subtle()),
    );
    let line_color = if highlighted {
        Theme::accent()
    } else {
        Theme::border_subtle()
    };
    let stroke_w = if highlighted { 2.0_f32 } else { 1.0_f32 };
    painter.vline(
        rect.center().x,
        rect.y_range(),
        Stroke::new(stroke_w, line_color),
    );
    if response.has_focus() {
        paint_focus_ring(painter, rect.shrink(1.0), Rounding::ZERO);
    }

    (dragging, next_ratio)
}

/// Muestra un estado vacío/carga/error sobrio dentro del panel derecho.
pub fn render_split_status(ui: &mut egui::Ui, loading: bool, error: Option<&str>) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.36).max(36.0));
        if loading {
            ui.add(egui::Spinner::new().size(20.0).color(Theme::accent_text()));
            ui.add_space(10.0);
            ui.label(
                RichText::new(tr("Abriendo documento…", "Opening document…"))
                    .size(12.0)
                    .color(Theme::text_secondary()),
            );
        } else if let Some(msg) = error {
            ui.label(
                RichText::new(icons::WARNING)
                    .size(22.0)
                    .color(Theme::danger()),
            );
            ui.add_space(8.0);
            egui::Frame::none()
                .inner_margin(Margin::symmetric(20.0, 0.0))
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(msg).size(11.5).color(Theme::text_secondary()),
                        )
                        .wrap(),
                    );
                });
        }
    });
}

fn shorten_label(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_split_ratio_bounds_and_handles_non_finite() {
        assert!((clamp_split_ratio(0.05) - MIN_SPLIT_RATIO).abs() < 1e-6);
        assert!((clamp_split_ratio(0.95) - MAX_SPLIT_RATIO).abs() < 1e-6);
        assert!((clamp_split_ratio(0.42) - 0.42).abs() < 1e-6);
        assert!((clamp_split_ratio(f32::NAN) - 0.5).abs() < 1e-6);
        assert!((clamp_split_ratio(f32::INFINITY) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn split_headers_render_in_es_and_en_at_narrow_width() {
        let ctx = egui::Context::default();
        for locale in [crate::i18n::Locale::Es, crate::i18n::Locale::En] {
            crate::i18n::set_locale(locale);
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(380.0, 200.0),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let left_out = render_split_left_header(
                            ui,
                            SplitLeftHeaderState {
                                title: "Don Quijote de la Mancha.pdf",
                                current_page: 5,
                                total_pages: 100,
                                zoom: 1.0,
                                focused: false,
                            },
                        );
                        assert!(left_out.is_none());
                        let out = render_split_header(
                            ui,
                            SplitHeaderState {
                                title: "Documento de prueba muy largo.pdf",
                                same_document: false,
                                current_page: 2,
                                total_pages: 10,
                                zoom: 1.0,
                                sync_scroll: true,
                                focused: true,
                                loading: false,
                                error: None,
                            },
                            &[],
                            &[],
                        );
                        assert!(out.is_none());
                    });
                },
            );
        }
        crate::i18n::set_locale(crate::i18n::Locale::Es);
    }

    #[test]
    fn split_source_popup_items_respond_to_click_with_many_tabs() {
        let ctx = egui::Context::default();
        let tab_names: Vec<String> = (0..18).map(|i| format!("Documento {i}.pdf")).collect();
        let tabs: Vec<SplitSourceItem<'_>> = tab_names
            .iter()
            .map(|name| SplitSourceItem {
                id: name.as_str(),
                title: name.as_str(),
                path: name.as_str(),
                active: false,
            })
            .collect();
        let state = SplitHeaderState {
            title: "1.pdf",
            same_document: false,
            current_page: 0,
            total_pages: 4,
            zoom: 1.0,
            sync_scroll: false,
            focused: true,
            loading: false,
            error: None,
        };
        let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 500.0));
        let draw = |raw: egui::RawInput| -> Option<SplitAction> {
            let mut got = None;
            let _ = ctx.run(raw, |ctx| {
                egui::TopBottomPanel::top("top").show(ctx, |ui| {
                    let _ = ui.allocate_exact_size(egui::vec2(400.0, 60.0), Sense::click());
                });
                egui::CentralPanel::default().show(ctx, |ui| {
                    got = render_split_header(ui, state, &tabs, &[]);
                });
            });
            got
        };

        // Frame 1: layout inicial.
        let _ = draw(egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        });
        // Frame 2-3: abrir popover pulsando el botón de origen (aprox x=60, y=80).
        let open_pos = egui::pos2(60.0, 82.0);
        let _ = draw(egui::RawInput {
            screen_rect: Some(screen),
            events: vec![
                egui::Event::PointerMoved(open_pos),
                egui::Event::PointerButton {
                    pos: open_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        });
        let _ = draw(egui::RawInput {
            screen_rect: Some(screen),
            events: vec![egui::Event::PointerButton {
                pos: open_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        });
        // Frame 4-5: estabilizar el layout de `popup_below_widget` antes del clic.
        for _ in 0..2 {
            let _ = draw(egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            });
        }
        assert!(ctx.memory(|m| m.any_popup_open()));
        let item_pos = egui::pos2(80.0, 128.0);
        let _ = draw(egui::RawInput {
            screen_rect: Some(screen),
            events: vec![
                egui::Event::PointerMoved(item_pos),
                egui::Event::PointerButton {
                    pos: item_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        });
        let action = draw(egui::RawInput {
            screen_rect: Some(screen),
            events: vec![egui::Event::PointerButton {
                pos: item_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        });
        assert_eq!(action, Some(SplitAction::SelectSameDocument));
        assert!(!ctx.memory(|m| m.any_popup_open()));
    }
}
