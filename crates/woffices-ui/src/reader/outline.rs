//! Panel lateral derecho de índice del lector: capítulos reales del PDF y vista de páginas.

use std::collections::{HashMap, HashSet};

use egui::{
    Align, Align2, Color32, FontId, Layout, Rect, RichText, Rounding, Sense, Stroke, TextureHandle,
    Vec2,
};
use woffices_core::OutlineItem;

use crate::i18n::tr;
use crate::icons;
use crate::reader::canvas::PageView;
use crate::theme::{
    RADIUS_CONTROL, RADIUS_PILL, RADIUS_SM, RADIUS_XS, Theme, ghost_button, paint_focus_ring,
};

const CHAPTER_ROW_HEIGHT: f32 = 30.0;
const THUMB_ROW_HEIGHT: f32 = 54.0;

/// Pestaña activa dentro del panel lateral de índice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OutlineTab {
    #[default]
    Chapters,
    Pages,
}

/// Estado efímero del panel de índice.
#[derive(Clone, Debug, Default)]
pub struct OutlineState {
    pub tab: OutlineTab,
    pub initialized_for_doc: bool,
    /// Rango de páginas visibles en la lista de miniaturas `[inicio, fin)`.
    pub visible_pages: (usize, usize),
    /// Muestra botones de rotar, mover, insertar y borrar en la pestaña `Páginas`.
    pub enable_page_actions: bool,
    /// Páginas (base 0) con cambios de edición sin guardar.
    pub edited_pages: HashSet<usize>,
}

/// Acción devuelta por el panel lateral de índice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlineAction {
    /// Navega a la página indicada (base 0).
    SelectPage(usize),
    /// Cierra el panel de índice.
    Close,
    /// Rota una página en múltiplos de 90°.
    RotatePage { page: usize, delta_degrees: i16 },
    /// Mueve una página a otra posición.
    MovePage { from: usize, to: usize },
    /// Inserta una página en blanco inmediatamente después de `page`.
    InsertBlankAfter(usize),
    /// Elimina la página indicada (si queda más de una).
    DeletePage(usize),
}

/// Dibuja el panel de índice simple (compatibilidad directa).
pub fn render_outline(ui: &mut egui::Ui, total_pages: usize, current_page: usize) -> Option<usize> {
    let mut state = OutlineState {
        tab: OutlineTab::Pages,
        initialized_for_doc: true,
        visible_pages: (0, 0),
        enable_page_actions: false,
        edited_pages: HashSet::new(),
    };
    let empty_views = HashMap::new();
    let empty_thumbnails = HashMap::new();
    match render_outline_panel(
        ui,
        &mut state,
        &[],
        total_pages,
        current_page,
        &empty_views,
        &empty_thumbnails,
    ) {
        Some(OutlineAction::SelectPage(page)) => Some(page),
        _ => None,
    }
}

/// Dibuja el panel derecho de índice con pestañas `Capítulos` y `Páginas`.
pub fn render_outline_panel(
    ui: &mut egui::Ui,
    state: &mut OutlineState,
    outline: &[OutlineItem],
    total_pages: usize,
    current_page: usize,
    page_views: &HashMap<usize, PageView>,
    page_thumbnails: &HashMap<usize, TextureHandle>,
) -> Option<OutlineAction> {
    let enable_page_actions = state.enable_page_actions;
    if !state.initialized_for_doc {
        state.tab = if outline.is_empty() {
            OutlineTab::Pages
        } else {
            OutlineTab::Chapters
        };
        state.initialized_for_doc = true;
    }

    let mut action = None;

    ui.vertical(|ui| {
        ui.add_space(4.0);

        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr("ÍNDICE", "OUTLINE"))
                    .size(10.0)
                    .strong()
                    .color(Theme::text_muted()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ghost_button(ui, icons::X, false)
                    .on_hover_text(tr("Cerrar índice (I)", "Close outline (I)"))
                    .clicked()
                {
                    action = Some(OutlineAction::Close);
                }
                ui.label(
                    RichText::new(if crate::i18n::is_english() {
                        format!("{total_pages} pp.")
                    } else {
                        format!("{total_pages} págs.")
                    })
                    .size(10.5)
                    .monospace()
                    .color(Theme::text_muted()),
                );
            });
        });

        ui.add_space(6.0);
        segmented_outline_tabs(ui, state, outline.len());
        crate::theme::hairline_divider_spaced(ui, 6.0);

        if total_pages == 0 {
            ui.add_space(12.0);
            ui.label(
                RichText::new(tr("Sin páginas", "No pages"))
                    .size(12.0)
                    .color(Theme::text_muted()),
            );
            return;
        }

        match state.tab {
            OutlineTab::Chapters => {
                if outline.is_empty() {
                    render_no_chapters(ui, state);
                } else {
                    action = render_chapters_list(ui, outline, current_page).or(action);
                }
            }
            OutlineTab::Pages => {
                action = render_pages_list(
                    ui,
                    PagesListCtx {
                        state,
                        total_pages,
                        current_page,
                        page_views,
                        page_thumbnails,
                        enable_page_actions,
                    },
                )
                .or(action);
            }
        }
    });

    action
}

fn segmented_outline_tabs(ui: &mut egui::Ui, state: &mut OutlineState, chapter_count: usize) {
    let width = ui.available_width();
    let half = ((width - 6.0) * 0.5).max(60.0);
    egui::Frame::none()
        .fill(Theme::bg_subtle())
        .rounding(Rounding::same(RADIUS_CONTROL))
        .inner_margin(egui::Margin::same(3.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let chapters_label = if chapter_count > 0 {
                    format!("{} ({chapter_count})", tr("Capítulos", "Chapters"))
                } else {
                    tr("Capítulos", "Chapters").to_owned()
                };
                if tab_pill(ui, &chapters_label, state.tab == OutlineTab::Chapters, half) {
                    state.tab = OutlineTab::Chapters;
                }
                if tab_pill(
                    ui,
                    tr("Páginas", "Pages"),
                    state.tab == OutlineTab::Pages,
                    half,
                ) {
                    state.tab = OutlineTab::Pages;
                }
            });
        });
}

fn tab_pill(ui: &mut egui::Ui, label: &str, active: bool, width: f32) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if active {
            painter.rect(
                rect,
                Rounding::same(RADIUS_SM),
                Theme::bg_card(),
                Stroke::new(1.0_f32, Theme::border_subtle()),
            );
        } else if response.hovered() {
            painter.rect_filled(rect, Rounding::same(RADIUS_SM), Theme::bg_hover());
        }
        if response.has_focus() {
            paint_focus_ring(painter, rect, Rounding::same(RADIUS_SM));
        }
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(11.0),
            if active {
                Theme::text_primary()
            } else {
                Theme::text_secondary()
            },
        );
    }
    response.clicked()
}

fn render_no_chapters(ui: &mut egui::Ui, state: &mut OutlineState) {
    ui.add_space(16.0);
    ui.vertical_centered(|ui| {
        ui.label(
            RichText::new(crate::i18n::tr(
                "Este PDF no incluye capítulos",
                "This PDF has no outline",
            ))
            .size(12.0)
            .color(Theme::text_secondary()),
        );
        ui.add_space(6.0);
        if ghost_button(ui, crate::i18n::tr("Ver páginas", "View pages"), false).clicked() {
            state.tab = OutlineTab::Pages;
        }
    });
}

fn render_chapters_list(
    ui: &mut egui::Ui,
    outline: &[OutlineItem],
    current_page: usize,
) -> Option<OutlineAction> {
    let mut action = None;
    let active_idx = outline
        .iter()
        .enumerate()
        .rev()
        .find(|(_, item)| item.page.is_some_and(|p| p <= current_page))
        .map(|(idx, _)| idx);

    ui.spacing_mut().item_spacing = Vec2::new(0.0, 2.0);
    egui::ScrollArea::vertical()
        .id_salt("outline_chapters_scroll")
        .auto_shrink([false, false])
        .show_rows(ui, CHAPTER_ROW_HEIGHT, outline.len(), |ui, row_range| {
            ui.spacing_mut().item_spacing = Vec2::new(0.0, 2.0);
            for idx in row_range {
                let item = &outline[idx];
                let is_current = active_idx == Some(idx);
                let width = ui.available_width();
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::new(width, CHAPTER_ROW_HEIGHT), Sense::click());
                let response = if item.page.is_some() {
                    response.on_hover_cursor(egui::CursorIcon::PointingHand)
                } else {
                    response
                };

                if ui.is_rect_visible(rect) {
                    let painter = ui.painter();
                    let hovered = response.hovered() && item.page.is_some();
                    if is_current || hovered {
                        painter.rect_filled(
                            rect,
                            Rounding::same(RADIUS_CONTROL),
                            if is_current {
                                Theme::accent_subtle()
                            } else {
                                Theme::bg_hover()
                            },
                        );
                    }
                    if is_current {
                        painter.rect_filled(
                            Rect::from_min_size(
                                egui::pos2(rect.left(), rect.top() + 6.0),
                                Vec2::new(3.0, rect.height() - 12.0),
                            ),
                            Rounding::same(RADIUS_PILL),
                            Theme::accent(),
                        );
                    }
                    if response.has_focus() {
                        paint_focus_ring(painter, rect, Rounding::same(RADIUS_CONTROL));
                    }

                    let indent = (item.depth.min(4) as f32) * 11.0;
                    let page_str = item.page.map(|p| format!("{}", p + 1)).unwrap_or_default();
                    let right_reserve = if page_str.is_empty() { 8.0 } else { 36.0 };
                    let text_max_w = (rect.width() - 12.0 - indent - right_reserve).max(40.0);
                    let title_color = if is_current || hovered {
                        Theme::text_primary()
                    } else if item.depth == 0 {
                        Theme::text_secondary()
                    } else {
                        Theme::text_muted()
                    };
                    let font = FontId::proportional(if item.depth == 0 { 12.0 } else { 11.5 });
                    let galley = painter.layout(item.title.clone(), font, title_color, text_max_w);
                    let text_y = rect.center().y - galley.size().y.min(rect.height() - 6.0) * 0.5;
                    painter.galley(
                        egui::pos2(rect.left() + 10.0 + indent, text_y),
                        galley,
                        title_color,
                    );

                    if !page_str.is_empty() {
                        painter.text(
                            egui::pos2(rect.right() - 8.0, rect.center().y),
                            Align2::RIGHT_CENTER,
                            page_str,
                            FontId::monospace(10.5),
                            if is_current {
                                Theme::accent_text()
                            } else {
                                Theme::text_muted()
                            },
                        );
                    }
                }

                if response.clicked()
                    && let Some(page) = item.page
                {
                    action = Some(OutlineAction::SelectPage(page));
                }
            }
        });

    action
}

struct PagesListCtx<'a> {
    state: &'a mut OutlineState,
    total_pages: usize,
    current_page: usize,
    page_views: &'a HashMap<usize, PageView>,
    page_thumbnails: &'a HashMap<usize, TextureHandle>,
    enable_page_actions: bool,
}

fn render_pages_list(ui: &mut egui::Ui, ctx: PagesListCtx<'_>) -> Option<OutlineAction> {
    let PagesListCtx {
        state,
        total_pages,
        current_page,
        page_views,
        page_thumbnails,
        enable_page_actions,
    } = ctx;
    let mut action = None;
    ui.spacing_mut().item_spacing = Vec2::new(0.0, 4.0);
    egui::ScrollArea::vertical()
        .id_salt("outline_pages_scroll")
        .auto_shrink([false, false])
        .show_rows(ui, THUMB_ROW_HEIGHT, total_pages, |ui, row_range| {
            state.visible_pages = (row_range.start, row_range.end);
            ui.spacing_mut().item_spacing = Vec2::new(0.0, 4.0);

            for page in row_range {
                let is_current = page == current_page;
                let is_edited = state.edited_pages.contains(&page);
                let width = ui.available_width();
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::new(width, THUMB_ROW_HEIGHT), Sense::click());
                let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                let response = if is_edited {
                    response.on_hover_text(tr(
                        "Página con cambios sin guardar",
                        "Page has unsaved changes",
                    ))
                } else {
                    response
                };

                if ui.is_rect_visible(rect) {
                    let painter = ui.painter();
                    let hovered = response.hovered();
                    if is_current || hovered {
                        painter.rect_filled(
                            rect,
                            Rounding::same(RADIUS_CONTROL),
                            if is_current {
                                Theme::accent_subtle()
                            } else {
                                Theme::bg_hover()
                            },
                        );
                    }
                    if is_current {
                        painter.rect_filled(
                            Rect::from_min_size(
                                egui::pos2(rect.left(), rect.top() + 8.0),
                                Vec2::new(3.0, rect.height() - 16.0),
                            ),
                            Rounding::same(RADIUS_PILL),
                            Theme::accent(),
                        );
                    }
                    if response.has_focus() {
                        paint_focus_ring(painter, rect, Rounding::same(RADIUS_CONTROL));
                    }

                    // Miniatura en caché si existe, o hoja esquemática limpia.
                    let thumb_rect = Rect::from_min_size(
                        egui::pos2(rect.left() + 10.0, rect.top() + 5.0),
                        Vec2::new(32.0, THUMB_ROW_HEIGHT - 10.0),
                    );
                    let thumbnail_id =
                        page_thumbnails
                            .get(&page)
                            .map(TextureHandle::id)
                            .or_else(|| {
                                page_views
                                    .get(&page)
                                    .and_then(|view| view.bands.first())
                                    .map(|band| band.texture.id())
                            });
                    if let Some(texture_id) = thumbnail_id {
                        painter.add(egui::epaint::RectShape {
                            rect: thumb_rect,
                            rounding: Rounding::same(RADIUS_XS),
                            fill: Color32::WHITE,
                            stroke: Stroke::NONE,
                            blur_width: 0.0,
                            fill_texture_id: texture_id,
                            uv: Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        });
                        painter.rect_stroke(
                            thumb_rect,
                            Rounding::same(RADIUS_XS),
                            Stroke::new(
                                1.0_f32,
                                if is_current {
                                    Theme::accent()
                                } else {
                                    Theme::border_subtle()
                                },
                            ),
                        );
                    } else {
                        painter.rect(
                            thumb_rect,
                            Rounding::same(RADIUS_XS),
                            Theme::bg_card(),
                            Stroke::new(
                                1.0_f32,
                                if is_current {
                                    Theme::accent()
                                } else {
                                    Theme::border_subtle()
                                },
                            ),
                        );
                        painter.text(
                            thumb_rect.center(),
                            Align2::CENTER_CENTER,
                            format!("{}", page + 1),
                            FontId::monospace(9.5),
                            Theme::text_muted(),
                        );
                    }

                    let title_color = if is_current || hovered {
                        Theme::text_primary()
                    } else {
                        Theme::text_secondary()
                    };
                    let show_actions = enable_page_actions && (hovered || is_current);
                    let top_y = if show_actions {
                        rect.top() + 16.0
                    } else {
                        rect.center().y
                    };
                    let page_label = if crate::i18n::is_english() {
                        format!("Page {}", page + 1)
                    } else {
                        format!("Página {}", page + 1)
                    };
                    let label_galley =
                        painter.layout_no_wrap(page_label, FontId::proportional(12.0), title_color);
                    let label_x = thumb_rect.right() + 10.0;
                    let label_right = label_x + label_galley.size().x;
                    painter.galley(
                        egui::pos2(label_x, top_y - label_galley.size().y * 0.5),
                        label_galley,
                        title_color,
                    );

                    let badge_str = format!("{:02}", page + 1);
                    let badge_color = if is_current {
                        Theme::accent_text()
                    } else {
                        Theme::text_muted()
                    };
                    let badge_galley =
                        painter.layout_no_wrap(badge_str, FontId::monospace(10.5), badge_color);
                    let badge_w = badge_galley.size().x;
                    let badge_right = rect.right() - 10.0;
                    painter.galley(
                        egui::pos2(badge_right - badge_w, top_y - badge_galley.size().y * 0.5),
                        badge_galley,
                        badge_color,
                    );

                    if is_edited {
                        let dot_center = egui::pos2(badge_right - badge_w - 9.0, top_y);
                        painter.circle(
                            dot_center,
                            3.2,
                            Theme::accent(),
                            Stroke::new(1.0_f32, Theme::bg_card()),
                        );
                        let mod_galley = painter.layout_no_wrap(
                            tr("mod.", "mod.").to_owned(),
                            FontId::proportional(9.5),
                            Theme::accent_text(),
                        );
                        let mod_left = dot_center.x - 6.0 - mod_galley.size().x;
                        if mod_left > label_right + 8.0 {
                            painter.galley(
                                egui::pos2(mod_left, top_y - mod_galley.size().y * 0.5),
                                mod_galley,
                                Theme::accent_text(),
                            );
                        }
                    }
                }

                let mut icon_clicked = false;
                if enable_page_actions
                    && (response.hovered() || is_current || ui.rect_contains_pointer(rect))
                {
                    let row_right = rect.right() - 6.0;
                    let btn_y = rect.bottom() - 22.0;
                    let buttons: [(bool, &str, &str, OutlineAction); 5] = [
                        (
                            total_pages > 1,
                            icons::TRASH,
                            tr("Eliminar página", "Delete page"),
                            OutlineAction::DeletePage(page),
                        ),
                        (
                            true,
                            icons::FILE_PLUS,
                            tr(
                                "Insertar página en blanco después",
                                "Insert blank page after",
                            ),
                            OutlineAction::InsertBlankAfter(page),
                        ),
                        (
                            page + 1 < total_pages,
                            icons::ARROW_DOWN,
                            tr("Mover página abajo", "Move page down"),
                            OutlineAction::MovePage {
                                from: page,
                                to: page.saturating_add(1),
                            },
                        ),
                        (
                            page > 0,
                            icons::ARROW_UP,
                            tr("Mover página arriba", "Move page up"),
                            OutlineAction::MovePage {
                                from: page,
                                to: page.saturating_sub(1),
                            },
                        ),
                        (
                            true,
                            icons::ARROW_CLOCKWISE,
                            tr("Rotar página 90°", "Rotate page 90°"),
                            OutlineAction::RotatePage {
                                page,
                                delta_degrees: 90,
                            },
                        ),
                    ];
                    for (idx, (enabled, icon, tooltip, act)) in buttons.into_iter().enumerate() {
                        let bx = row_right - (idx as f32 + 1.0) * 22.0;
                        let btn_rect =
                            Rect::from_min_size(egui::pos2(bx, btn_y), Vec2::new(20.0, 18.0));
                        let btn_resp = ui.interact(
                            btn_rect,
                            egui::Id::new(("outline_page_action", page, idx)),
                            if enabled {
                                Sense::click()
                            } else {
                                Sense::hover()
                            },
                        );
                        let color = if !enabled {
                            Theme::text_muted().gamma_multiply(0.4)
                        } else if btn_resp.hovered() {
                            if matches!(act, OutlineAction::DeletePage(_)) {
                                Theme::danger()
                            } else {
                                Theme::text_primary()
                            }
                        } else {
                            Theme::text_secondary()
                        };
                        if ui.is_rect_visible(btn_rect) {
                            if enabled && btn_resp.hovered() {
                                ui.painter().rect_filled(
                                    btn_rect,
                                    Rounding::same(RADIUS_XS),
                                    Theme::bg_hover(),
                                );
                            }
                            ui.painter().text(
                                btn_rect.center(),
                                Align2::CENTER_CENTER,
                                icon,
                                FontId::proportional(12.0),
                                color,
                            );
                        }
                        if enabled && btn_resp.on_hover_text(tooltip).clicked() {
                            action = Some(act);
                            icon_clicked = true;
                        }
                    }
                }

                if !icon_clicked && response.clicked() {
                    action = Some(OutlineAction::SelectPage(page));
                }
            }
        });

    action
}
