//! Panel lateral derecho de índice del lector: capítulos reales del PDF y vista de páginas.

use std::collections::HashSet;

use rustc_hash::FxHashMap;

use egui::{
    Align, Align2, Color32, FontId, Layout, Rect, RichText, Rounding, Sense, Stroke, TextureHandle,
    Vec2,
};
use woffices_core::{AnnotationKind, OutlineItem, PageAnnotation, UserBookmark};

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
    Annotations,
    Bookmarks,
}

/// Filtro de clase dentro de la pestaña de anotaciones guardadas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AnnotationFilter {
    #[default]
    All,
    Notes,
    Markups,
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
    /// `true` mientras PDFium recopila las anotaciones guardadas del documento.
    pub annotations_loading: bool,
    /// Filtro activo en la pestaña `Notas`.
    pub annotation_filter: AnnotationFilter,
    /// Identificador del marcador actualmente en edición de etiqueta.
    pub editing_bookmark_id: Option<String>,
    /// Borrador de texto para el renombrado inline del marcador.
    pub editing_bookmark_draft: String,
    /// Solicita enfocar el campo de renombrado en el siguiente frame.
    pub focus_bookmark_input: bool,
}

/// Acción devuelta por el panel lateral de índice.
#[derive(Clone, Debug, PartialEq)]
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
    /// Navega a la anotación indicada y, si es nota adhesiva, la abre para leer/editar.
    OpenAnnotation { page: usize, annot_index: usize },
    /// Solicita eliminar la anotación guardada del PDF (copia nueva o `.bak`).
    DeleteAnnotation { page: usize, annot_index: usize },
    /// Salta a un marcador personal conservando su desplazamiento vertical.
    JumpBookmark { page: usize, scroll_y: f32 },
    /// Copia un enlace profundo `woffices-docs://` a la página de una nota o marcador.
    CopyPageLink { page: usize },
    /// Crea un marcador personal en la página y desplazamiento actuales.
    AddBookmark,
    /// Actualiza la etiqueta de un marcador personal existente.
    RenameBookmark { id: String, label: String },
    /// Elimina un marcador personal.
    DeleteBookmark { id: String },
    /// Exporta anotaciones y marcadores a Markdown.
    ExportAnnotationsMarkdown,
    /// Exporta anotaciones y marcadores a JSON estructurado.
    ExportAnnotationsJson,
}

/// Dibuja el panel de índice simple (compatibilidad directa).
pub fn render_outline(ui: &mut egui::Ui, total_pages: usize, current_page: usize) -> Option<usize> {
    let mut state = OutlineState {
        tab: OutlineTab::Pages,
        initialized_for_doc: true,
        visible_pages: (0, 0),
        enable_page_actions: false,
        edited_pages: HashSet::new(),
        annotations_loading: false,
        annotation_filter: AnnotationFilter::All,
        editing_bookmark_id: None,
        editing_bookmark_draft: String::new(),
        focus_bookmark_input: false,
    };
    let empty_views = FxHashMap::default();
    let empty_thumbnails = FxHashMap::default();
    match render_outline_panel(
        ui,
        &mut state,
        &[],
        &[],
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

/// Dibuja el panel derecho de índice con pestañas `Capítulos`, `Páginas`, `Notas` y `Marcadores`.
#[expect(
    clippy::too_many_arguments,
    reason = "la vista del panel lateral recibe los datos prestados del lector sin clonarlos"
)]
pub fn render_outline_panel(
    ui: &mut egui::Ui,
    state: &mut OutlineState,
    outline: &[OutlineItem],
    annotations: &[PageAnnotation],
    bookmarks: &[UserBookmark],
    total_pages: usize,
    current_page: usize,
    page_views: &FxHashMap<usize, PageView>,
    page_thumbnails: &FxHashMap<usize, TextureHandle>,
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

        crate::theme::scroll_gutter(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    Theme::semibold(tr("Índice", "Outline"), 12.0).color(Theme::text_primary()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let close_label = tr("Cerrar índice (I)", "Close outline (I)");
                    let close_resp = ghost_button(ui, icons::X, false).on_hover_text(close_label);
                    close_resp.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, close_label)
                    });
                    if close_resp.clicked() {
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
            segmented_outline_tabs(ui, state, outline.len(), annotations.len(), bookmarks.len());
            crate::theme::hairline_divider_spaced(ui, 6.0);
        });

        if total_pages == 0 {
            ui.add_space(12.0);
            ui.label(
                RichText::new(tr("Sin páginas", "No pages"))
                    .size(12.0)
                    .color(Theme::text_muted()),
            );
            return;
        }

        let tab_action = match state.tab {
            OutlineTab::Chapters => {
                if outline.is_empty() {
                    render_no_chapters(ui, state);
                    None
                } else {
                    render_chapters_list(ui, outline, current_page)
                }
            }
            OutlineTab::Pages => render_pages_list(
                ui,
                PagesListCtx {
                    state,
                    total_pages,
                    current_page,
                    page_views,
                    page_thumbnails,
                    enable_page_actions,
                },
            ),
            OutlineTab::Annotations => {
                render_annotations_list(ui, state, annotations, !bookmarks.is_empty())
            }
            OutlineTab::Bookmarks => render_bookmarks_list(ui, state, bookmarks, current_page),
        };
        if tab_action.is_some() {
            action = tab_action;
        }
    });

    action
}

fn format_tab_badge(base: &str, count: usize) -> String {
    if count == 0 {
        base.to_owned()
    } else if count < 100 {
        format!("{base} {count}")
    } else {
        format!("{base} 99+")
    }
}

fn segmented_outline_tabs(
    ui: &mut egui::Ui,
    state: &mut OutlineState,
    chapter_count: usize,
    annot_count: usize,
    bookmark_count: usize,
) {
    let width = ui.available_width();
    let quarter = ((width - 12.0) / 4.0).max(40.0);
    egui::Frame::none()
        .fill(Theme::bg_subtle())
        .rounding(Rounding::same(RADIUS_CONTROL))
        .inner_margin(egui::Margin::same(3.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let chapters_label = format_tab_badge(tr("Índ.", "Idx."), chapter_count);
                if tab_pill(
                    ui,
                    &chapters_label,
                    tr("Capítulos del PDF", "PDF outline"),
                    state.tab == OutlineTab::Chapters,
                    quarter,
                ) {
                    state.tab = OutlineTab::Chapters;
                }
                if tab_pill(
                    ui,
                    tr("Págs.", "Pages"),
                    tr("Miniaturas de páginas", "Page thumbnails"),
                    state.tab == OutlineTab::Pages,
                    quarter,
                ) {
                    state.tab = OutlineTab::Pages;
                }
                let notes_label = format_tab_badge(tr("Notas", "Notes"), annot_count);
                if tab_pill(
                    ui,
                    &notes_label,
                    tr("Notas y resaltados", "Notes and highlights"),
                    state.tab == OutlineTab::Annotations,
                    quarter,
                ) {
                    state.tab = OutlineTab::Annotations;
                }
                let bmks_label = format_tab_badge(tr("Marc.", "Bmks"), bookmark_count);
                if tab_pill(
                    ui,
                    &bmks_label,
                    tr("Marcadores personales", "Personal bookmarks"),
                    state.tab == OutlineTab::Bookmarks,
                    quarter,
                ) {
                    state.tab = OutlineTab::Bookmarks;
                }
            });
        });
}

fn tab_pill(ui: &mut egui::Ui, label: &str, tooltip: &str, active: bool, width: f32) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::click());
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, active, tooltip)
    });
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if active {
            painter.rect(
                rect,
                Rounding::same(RADIUS_SM),
                Theme::bg_card(),
                Stroke::new(1.0_f32, Theme::border_subtle()),
            );
            crate::theme::paint_top_highlight(painter, rect, RADIUS_SM);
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
            FontId::proportional(10.5),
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
        ui.add_space(10.0);
        if crate::theme::panel_secondary_button(
            ui,
            132.0,
            crate::i18n::tr("Ver páginas", "View pages"),
        ) {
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
    crate::scroll::smooth_scroll_show_rows(
        ui,
        "outline_chapters_scroll",
        egui::ScrollArea::vertical().auto_shrink([false, false]),
        CHAPTER_ROW_HEIGHT,
        outline.len(),
        |ui, row_range| {
            crate::theme::scroll_gutter(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(0.0, 2.0);
                for idx in row_range {
                    let item = &outline[idx];
                    let is_current = active_idx == Some(idx);
                    let width = ui.available_width();
                    let (rect, response) = ui
                        .allocate_exact_size(Vec2::new(width, CHAPTER_ROW_HEIGHT), Sense::click());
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
                        let galley =
                            painter.layout(item.title.clone(), font, title_color, text_max_w);
                        let text_y =
                            rect.center().y - galley.size().y.min(rect.height() - 6.0) * 0.5;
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
        },
    );

    action
}

struct PagesListCtx<'a> {
    state: &'a mut OutlineState,
    total_pages: usize,
    current_page: usize,
    page_views: &'a FxHashMap<usize, PageView>,
    page_thumbnails: &'a FxHashMap<usize, TextureHandle>,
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
    let drag_id = egui::Id::new("outline_dragging_page");
    let mut dragging_page = if enable_page_actions && total_pages > 1 {
        ui.data(|d| d.get_temp::<usize>(drag_id))
            .filter(|&p| p < total_pages)
    } else {
        None
    };
    let pointer_pos = ui.ctx().pointer_latest_pos();
    let pointer_released = ui.input(|i| i.pointer.any_released());
    let cancel_drag = ui.input(|i| i.key_pressed(egui::Key::Escape));
    let mut drop_target: Option<usize> = None;
    let mut drag_started_on: Option<usize> = None;

    ui.spacing_mut().item_spacing = Vec2::new(0.0, 4.0);
    crate::scroll::smooth_scroll_show_rows(
        ui,
        "outline_pages_scroll",
        egui::ScrollArea::vertical().auto_shrink([false, false]),
        THUMB_ROW_HEIGHT,
        total_pages,
        |ui, row_range| {
            state.visible_pages = (row_range.start, row_range.end);
            crate::theme::scroll_gutter(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(0.0, 4.0);

                for page in row_range {
                    let is_current = page == current_page;
                    let is_edited = state.edited_pages.contains(&page);
                    let is_drag_source = dragging_page == Some(page);
                    let width = ui.available_width();
                    let sense = if enable_page_actions && total_pages > 1 {
                        Sense::click_and_drag()
                    } else {
                        Sense::click()
                    };
                    let (rect, response) =
                        ui.allocate_exact_size(Vec2::new(width, THUMB_ROW_HEIGHT), sense);
                    if response.drag_started() {
                        drag_started_on = Some(page);
                    }
                    let is_drop_hover = dragging_page.is_some_and(|from| from != page)
                        && pointer_pos.is_some_and(|pos| rect.contains(pos));
                    if is_drop_hover {
                        drop_target = Some(page);
                    }
                    let response = response.on_hover_cursor(if dragging_page.is_some() {
                        egui::CursorIcon::Grabbing
                    } else {
                        egui::CursorIcon::PointingHand
                    });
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
                        if is_drag_source {
                            painter.rect_filled(
                                rect,
                                Rounding::same(RADIUS_CONTROL),
                                Theme::accent().gamma_multiply(0.14),
                            );
                            painter.rect_stroke(
                                rect,
                                Rounding::same(RADIUS_CONTROL),
                                Stroke::new(1.0_f32, Theme::accent().gamma_multiply(0.65)),
                            );
                        } else if is_current || (hovered && dragging_page.is_none()) {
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
                        if is_drop_hover && let Some(from) = dragging_page {
                            let line_y = if page < from {
                                rect.top()
                            } else {
                                rect.bottom()
                            };
                            painter.hline(
                                rect.x_range().shrink(6.0),
                                line_y,
                                Stroke::new(2.0_f32, Theme::accent()),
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
                        let thumbnail_id = page_thumbnails
                            .get(&page)
                            .map(TextureHandle::id)
                            .or_else(|| {
                                page_views
                                    .get(&page)
                                    .and_then(|view| view.bands.first())
                                    .map(|band| band.texture.id())
                            });
                        if let Some(texture_id) = thumbnail_id {
                            let draw_rect = crate::library::texture_size(painter.ctx(), texture_id)
                                .map_or(thumb_rect, |size| {
                                    crate::library::fit_cover_rect(thumb_rect, size, false)
                                });
                            painter.rect_filled(
                                draw_rect.translate(Vec2::new(0.0, 1.5)),
                                Rounding::same(RADIUS_XS),
                                Theme::shadow_color(28, 100),
                            );
                            painter.add(egui::epaint::RectShape {
                                rect: draw_rect,
                                rounding: Rounding::same(RADIUS_XS),
                                fill: Color32::WHITE,
                                stroke: Stroke::NONE,
                                blur_width: 0.0,
                                fill_texture_id: texture_id,
                                uv: Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            });
                            painter.rect_stroke(
                                draw_rect,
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
                        let show_actions = enable_page_actions
                            && dragging_page.is_none()
                            && (hovered || is_current);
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
                        let label_galley = painter.layout_no_wrap(
                            page_label,
                            FontId::proportional(12.0),
                            title_color,
                        );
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
                        && dragging_page.is_none()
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
                        for (idx, (enabled, icon, tooltip, act)) in buttons.into_iter().enumerate()
                        {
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
                                if enabled && btn_resp.has_focus() {
                                    paint_focus_ring(
                                        ui.painter(),
                                        btn_rect,
                                        Rounding::same(RADIUS_XS),
                                    );
                                }
                            }
                            btn_resp.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::WidgetType::Button,
                                    enabled,
                                    tooltip,
                                )
                            });
                            if enabled && btn_resp.on_hover_text(tooltip).clicked() {
                                action = Some(act);
                                icon_clicked = true;
                            }
                        }
                    }

                    if !icon_clicked && dragging_page.is_none() && response.clicked() {
                        action = Some(OutlineAction::SelectPage(page));
                    }
                }
            });
        },
    );

    if let Some(started) = drag_started_on {
        dragging_page = Some(started);
        ui.data_mut(|d| d.insert_temp(drag_id, started));
    }
    if cancel_drag {
        ui.data_mut(|d| d.remove::<usize>(drag_id));
    } else if let Some(from) = dragging_page {
        if pointer_released {
            ui.data_mut(|d| d.remove::<usize>(drag_id));
            if let Some(to) = drop_target
                && to != from
            {
                action = Some(OutlineAction::MovePage { from, to });
            }
        } else if let Some(pos) = pointer_pos {
            let text = if crate::i18n::is_english() {
                format!("Move page {}", from + 1)
            } else {
                format!("Mover página {}", from + 1)
            };
            let painter = ui
                .ctx()
                .layer_painter(egui::LayerId::new(egui::Order::Tooltip, drag_id));
            let galley =
                painter.layout_no_wrap(text, FontId::proportional(11.5), Theme::text_primary());
            let pill = Rect::from_min_size(
                pos + Vec2::new(12.0, -12.0),
                galley.size() + Vec2::new(16.0, 8.0),
            );
            painter.rect(
                pill,
                Rounding::same(RADIUS_PILL),
                Theme::bg_surface(),
                Stroke::new(1.0_f32, Theme::accent()),
            );
            painter.galley(
                pill.min + Vec2::new(8.0, 4.0),
                galley,
                Theme::text_primary(),
            );
        }
    }

    action
}

fn annotation_kind_meta(kind: AnnotationKind) -> (&'static str, &'static str) {
    match kind {
        AnnotationKind::Note => (icons::NOTE, tr("Nota", "Note")),
        AnnotationKind::Highlight => (icons::HIGHLIGHTER, tr("Resaltado", "Highlight")),
        AnnotationKind::Underline => (icons::PENCIL_SIMPLE, tr("Subrayado", "Underline")),
        AnnotationKind::StrikeOut => (icons::MINUS, tr("Tachado", "Strikeout")),
    }
}

fn annotation_swatch_color(annot: &PageAnnotation) -> Color32 {
    annot.color.map_or_else(
        || match annot.kind {
            AnnotationKind::Note => Color32::from_rgb(245, 208, 66),
            AnnotationKind::Highlight => Color32::from_rgb(250, 224, 92),
            AnnotationKind::Underline | AnnotationKind::StrikeOut => Theme::accent(),
        },
        |c| {
            Color32::from_rgb(
                (c.r.clamp(0.0, 1.0) * 255.0).round() as u8,
                (c.g.clamp(0.0, 1.0) * 255.0).round() as u8,
                (c.b.clamp(0.0, 1.0) * 255.0).round() as u8,
            )
        },
    )
}

fn render_annotations_list(
    ui: &mut egui::Ui,
    state: &mut OutlineState,
    annotations: &[PageAnnotation],
    has_bookmarks: bool,
) -> Option<OutlineAction> {
    let notes_count = annotations
        .iter()
        .filter(|a| a.kind == AnnotationKind::Note)
        .count();
    let markups_count = annotations.len().saturating_sub(notes_count);
    let mut action = None;

    crate::theme::scroll_gutter(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
            for (filter, label) in [
                (
                    AnnotationFilter::All,
                    format!("{} ({})", tr("Todas", "All"), annotations.len()),
                ),
                (
                    AnnotationFilter::Notes,
                    format!("{} ({notes_count})", tr("Notas", "Notes")),
                ),
                (
                    AnnotationFilter::Markups,
                    format!("{} ({markups_count})", tr("Marcas", "Marks")),
                ),
            ] {
                let active = state.annotation_filter == filter;
                if ghost_button(ui, &label, active).clicked() {
                    state.annotation_filter = filter;
                }
            }
        });
        let can_export = !annotations.is_empty() || has_bookmarks;
        ui.add_space(4.0);
        ui.add_enabled_ui(can_export, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 0.0);
                if ghost_button(ui, format!("{} MD", icons::FILE_TEXT), false)
                    .on_hover_text(tr(
                        "Exportar notas, marcas y marcadores a Markdown",
                        "Export notes, markups and bookmarks to Markdown",
                    ))
                    .clicked()
                {
                    action = Some(OutlineAction::ExportAnnotationsMarkdown);
                }
                if ghost_button(ui, format!("{} JSON", icons::ARROW_SQUARE_OUT), false)
                    .on_hover_text(tr(
                        "Exportar notas, marcas y marcadores a JSON",
                        "Export notes, markups and bookmarks to JSON",
                    ))
                    .clicked()
                {
                    action = Some(OutlineAction::ExportAnnotationsJson);
                }
            });
        });
    });
    ui.add_space(6.0);

    if state.annotations_loading {
        ui.add_space(16.0);
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new(tr("Cargando anotaciones…", "Loading annotations…"))
                    .size(11.5)
                    .color(Theme::text_muted()),
            );
        });
        return action;
    }

    let filtered: Vec<&PageAnnotation> = annotations
        .iter()
        .filter(|a| match state.annotation_filter {
            AnnotationFilter::All => true,
            AnnotationFilter::Notes => a.kind == AnnotationKind::Note,
            AnnotationFilter::Markups => a.kind != AnnotationKind::Note,
        })
        .collect();

    if filtered.is_empty() {
        ui.add_space(16.0);
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new(if annotations.is_empty() {
                    tr(
                        "Este PDF no tiene notas ni resaltados guardados",
                        "This PDF has no saved notes or highlights",
                    )
                } else {
                    tr(
                        "Sin anotaciones para este filtro",
                        "No annotations for this filter",
                    )
                })
                .size(11.5)
                .color(Theme::text_secondary()),
            );
        });
        return action;
    }
    crate::scroll::smooth_scroll_show(
        ui,
        "outline_annotations_scroll",
        egui::ScrollArea::vertical().auto_shrink([false, false]),
        |ui| {
            crate::theme::scroll_gutter(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(0.0, 6.0);
                for annot in filtered {
                    let (icon, kind_label) = annotation_kind_meta(annot.kind);
                    let swatch = annotation_swatch_color(annot);
                    let page_label = if crate::i18n::is_english() {
                        format!("Page {}", annot.page + 1)
                    } else {
                        format!("Pág. {}", annot.page + 1)
                    };
                    let row_a11y_label = format!("{kind_label} · {page_label}");
                    let frame = egui::Frame::none()
                        .fill(Theme::bg_subtle())
                        .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                        .rounding(Rounding::same(RADIUS_CONTROL))
                        .inner_margin(egui::Margin::symmetric(9.0, 7.0));
                    let card_resp = frame.show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let (dot_rect, _) =
                                ui.allocate_exact_size(Vec2::new(8.0, 8.0), Sense::hover());
                            ui.painter().circle(
                                dot_rect.center(),
                                4.0,
                                swatch,
                                Stroke::new(0.75_f32, Theme::border_subtle()),
                            );
                            ui.label(
                                Theme::semibold(format!("{icon} {kind_label}"), 11.0)
                                    .color(Theme::text_primary()),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                let delete_label = tr("Eliminar anotación…", "Delete annotation…");
                                let delete_resp = ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(icons::TRASH)
                                                .size(11.5)
                                                .color(Theme::danger()),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(delete_label);
                                delete_resp.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::WidgetType::Button,
                                        true,
                                        delete_label,
                                    )
                                });
                                if delete_resp.clicked() {
                                    action = Some(OutlineAction::DeleteAnnotation {
                                        page: annot.page,
                                        annot_index: annot.annot_index,
                                    });
                                }
                                let open_label = if annot.kind == AnnotationKind::Note {
                                    tr("Ir y editar nota", "Jump and edit note")
                                } else {
                                    tr("Ir a la página", "Jump to page")
                                };
                                let open_resp = ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(icons::NOTE_PENCIL)
                                                .size(11.5)
                                                .color(Theme::text_secondary()),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(open_label);
                                open_resp.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::WidgetType::Button,
                                        true,
                                        open_label,
                                    )
                                });
                                if open_resp.clicked() {
                                    action = Some(OutlineAction::OpenAnnotation {
                                        page: annot.page,
                                        annot_index: annot.annot_index,
                                    });
                                }
                                let link_label =
                                    tr("Copiar enlace a esta nota", "Copy link to this note");
                                let link_resp = ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(icons::LINK_SIMPLE)
                                                .size(11.5)
                                                .color(Theme::text_secondary()),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(link_label);
                                link_resp.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::WidgetType::Button,
                                        true,
                                        link_label,
                                    )
                                });
                                if link_resp.clicked() {
                                    action = Some(OutlineAction::CopyPageLink { page: annot.page });
                                }
                                ui.label(
                                    RichText::new(page_label)
                                        .size(10.0)
                                        .monospace()
                                        .color(Theme::text_muted()),
                                );
                            });
                        });
                        ui.add_space(3.0);
                        let preview = if annot.contents.is_empty() {
                            tr("Sin comentario", "No comment").to_owned()
                        } else {
                            annot.contents.replace(['\r', '\n'], " ")
                        };
                        let text_color = if annot.contents.is_empty() {
                            Theme::text_muted()
                        } else {
                            Theme::text_secondary()
                        };
                        ui.add(
                            egui::Label::new(RichText::new(preview).size(11.0).color(text_color))
                                .wrap()
                                .truncate(),
                        );
                    });
                    let row_interact = ui
                        .interact(
                            card_resp.response.rect,
                            egui::Id::new(("outline_annot_row", annot.page, annot.annot_index)),
                            Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if row_interact.has_focus() {
                        paint_focus_ring(
                            ui.painter(),
                            card_resp.response.rect,
                            Rounding::same(RADIUS_CONTROL),
                        );
                    }
                    row_interact.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Button,
                            true,
                            row_a11y_label.clone(),
                        )
                    });
                    if action.is_none() && row_interact.clicked() {
                        action = Some(OutlineAction::OpenAnnotation {
                            page: annot.page,
                            annot_index: annot.annot_index,
                        });
                    }
                }
            });
        },
    );

    action
}

fn render_bookmarks_list(
    ui: &mut egui::Ui,
    state: &mut OutlineState,
    bookmarks: &[UserBookmark],
    current_page: usize,
) -> Option<OutlineAction> {
    let mut action = None;
    crate::theme::scroll_gutter(ui, |ui| {
        let add_label = format!("{}  {}", icons::PLUS, tr("Añadir marcador", "Add bookmark"));
        let add_resp = ghost_button(ui, add_label, false).on_hover_text(tr(
            "Guarda un marcador en la página actual (Ctrl B)",
            "Save a bookmark on the current page (Ctrl B)",
        ));
        if add_resp.clicked() {
            action = Some(OutlineAction::AddBookmark);
        }
    });
    ui.add_space(6.0);

    if bookmarks.is_empty() {
        ui.add_space(16.0);
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new(tr(
                    "Sin marcadores personales.\nPulsa Ctrl B para marcar esta página.",
                    "No personal bookmarks yet.\nPress Ctrl B to bookmark this page.",
                ))
                .size(11.5)
                .color(Theme::text_secondary()),
            );
        });
        return action;
    }

    let mut clear_edit = false;
    crate::scroll::smooth_scroll_show(
        ui,
        "outline_bookmarks_scroll",
        egui::ScrollArea::vertical().auto_shrink([false, false]),
        |ui| {
            crate::theme::scroll_gutter(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(0.0, 6.0);
                for bm in bookmarks {
                    let is_current = bm.page as usize == current_page;
                    let is_editing = state.editing_bookmark_id.as_deref() == Some(bm.id.as_str());
                    let page_label = if crate::i18n::is_english() {
                        format!("Page {}", bm.page + 1)
                    } else {
                        format!("Pág. {}", bm.page + 1)
                    };
                    let frame = egui::Frame::none()
                        .fill(if is_current {
                            Theme::accent_subtle()
                        } else {
                            Theme::bg_subtle()
                        })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if is_current {
                                Theme::accent().gamma_multiply(0.55)
                            } else {
                                Theme::border_subtle()
                            },
                        ))
                        .rounding(Rounding::same(RADIUS_CONTROL))
                        .inner_margin(egui::Margin::symmetric(9.0, 7.0));
                    let card_resp = frame.show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(icons::BOOKMARK_SIMPLE).size(12.5).color(
                                if is_current {
                                    Theme::accent_text()
                                } else {
                                    Theme::text_secondary()
                                },
                            ));
                            ui.label(RichText::new(&page_label).size(10.0).monospace().color(
                                if is_current {
                                    Theme::accent_text()
                                } else {
                                    Theme::text_muted()
                                },
                            ));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                let delete_label = tr("Eliminar marcador", "Delete bookmark");
                                let delete_resp = ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(icons::TRASH)
                                                .size(11.5)
                                                .color(Theme::danger()),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(delete_label);
                                delete_resp.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::WidgetType::Button,
                                        true,
                                        delete_label,
                                    )
                                });
                                if delete_resp.clicked() {
                                    if is_editing {
                                        clear_edit = true;
                                    }
                                    action =
                                        Some(OutlineAction::DeleteBookmark { id: bm.id.clone() });
                                }

                                let edit_label = tr("Renombrar marcador", "Rename bookmark");
                                let edit_resp = ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(icons::PENCIL_SIMPLE)
                                                .size(11.5)
                                                .color(Theme::text_secondary()),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(edit_label);
                                edit_resp.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::WidgetType::Button,
                                        true,
                                        edit_label,
                                    )
                                });
                                if edit_resp.clicked() {
                                    state.editing_bookmark_id = Some(bm.id.clone());
                                    state.editing_bookmark_draft.clone_from(&bm.label);
                                    state.focus_bookmark_input = true;
                                }

                                let link_label = tr(
                                    "Copiar enlace a este marcador",
                                    "Copy link to this bookmark",
                                );
                                let link_resp = ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(icons::LINK_SIMPLE)
                                                .size(11.5)
                                                .color(Theme::text_secondary()),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(link_label);
                                link_resp.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::WidgetType::Button,
                                        true,
                                        link_label,
                                    )
                                });
                                if link_resp.clicked() {
                                    action = Some(OutlineAction::CopyPageLink {
                                        page: bm.page as usize,
                                    });
                                }
                            });
                        });
                        ui.add_space(3.0);
                        if is_editing {
                            let input_id = egui::Id::new(("bookmark_rename_input", &bm.id));
                            let edit = ui.add(
                                egui::TextEdit::singleline(&mut state.editing_bookmark_draft)
                                    .id(input_id)
                                    .desired_width(ui.available_width())
                                    .char_limit(80)
                                    .hint_text(tr("Etiqueta del marcador", "Bookmark label")),
                            );
                            if state.focus_bookmark_input {
                                edit.request_focus();
                                state.focus_bookmark_input = false;
                            }
                            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                            let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
                            if esc {
                                clear_edit = true;
                            } else if enter || edit.lost_focus() {
                                action = Some(OutlineAction::RenameBookmark {
                                    id: bm.id.clone(),
                                    label: state.editing_bookmark_draft.clone(),
                                });
                                clear_edit = true;
                            }
                        } else {
                            ui.add(
                                egui::Label::new(
                                    Theme::semibold(&bm.label, 11.5).color(Theme::text_primary()),
                                )
                                .wrap()
                                .truncate(),
                            );
                        }
                    });
                    if !is_editing {
                        let row_a11y = format!("{} · {page_label}", bm.label);
                        let row_interact = ui
                            .interact(
                                card_resp.response.rect,
                                egui::Id::new(("outline_bookmark_row", &bm.id)),
                                Sense::click(),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if row_interact.has_focus() {
                            paint_focus_ring(
                                ui.painter(),
                                card_resp.response.rect,
                                Rounding::same(RADIUS_CONTROL),
                            );
                        }
                        row_interact.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Button,
                                true,
                                row_a11y.clone(),
                            )
                        });
                        if action.is_none() && row_interact.clicked() {
                            action = Some(OutlineAction::JumpBookmark {
                                page: bm.page as usize,
                                scroll_y: bm.scroll_y,
                            });
                        }
                    }
                }
            });
        },
    );

    if clear_edit {
        state.editing_bookmark_id = None;
        state.editing_bookmark_draft.clear();
        state.focus_bookmark_input = false;
    }

    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use woffices_core::{PdfColor, PdfRect};

    #[test]
    fn outline_panel_renders_annotations_tab_and_filters_items() {
        let ctx = egui::Context::default();
        let mut state = OutlineState {
            tab: OutlineTab::Annotations,
            initialized_for_doc: true,
            annotation_filter: AnnotationFilter::Notes,
            ..OutlineState::default()
        };
        let annotations = vec![
            PageAnnotation {
                page: 0,
                annot_index: 0,
                kind: AnnotationKind::Note,
                bounds: PdfRect::new(10.0, 10.0, 20.0, 20.0),
                contents: "Revisar párrafo".to_owned(),
                color: Some(PdfColor::rgba(1.0, 0.9, 0.3, 1.0)),
            },
            PageAnnotation {
                page: 1,
                annot_index: 0,
                kind: AnnotationKind::Highlight,
                bounds: PdfRect::new(20.0, 30.0, 80.0, 12.0),
                contents: String::new(),
                color: None,
            },
        ];
        let views = FxHashMap::default();
        let thumbs = FxHashMap::default();
        let mut raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(284.0, 600.0),
            )),
            ..Default::default()
        };
        let _ = ctx.run(raw.take(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let act = render_outline_panel(
                    ui,
                    &mut state,
                    &[],
                    &annotations,
                    &[],
                    3,
                    0,
                    &views,
                    &thumbs,
                );
                assert_eq!(act, None);
            });
        });
    }

    #[test]
    fn outline_pages_drag_and_drop_emits_move_page() {
        let ctx = egui::Context::default();
        let mut state = OutlineState {
            tab: OutlineTab::Pages,
            initialized_for_doc: true,
            enable_page_actions: true,
            ..OutlineState::default()
        };
        let views = FxHashMap::default();
        let thumbs = FxHashMap::default();
        let screen = Some(Rect::from_min_size(
            egui::Pos2::ZERO,
            Vec2::new(284.0, 600.0),
        ));
        let mut run_frame = |events: Vec<egui::Event>| -> Option<OutlineAction> {
            let raw = egui::RawInput {
                screen_rect: screen,
                events,
                ..Default::default()
            };
            let mut got = None;
            let _ = ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    got =
                        render_outline_panel(ui, &mut state, &[], &[], &[], 4, 0, &views, &thumbs);
                });
            });
            got
        };

        // Primer frame para calcular posiciones de fila.
        let _ = run_frame(Vec::new());
        // Arrastre desde la fila 0 (debajo de cabecera y pestañas, aprox. y=115) hasta la fila 2 (aprox. y=230).
        let start = egui::pos2(80.0, 115.0);
        let mid = egui::pos2(80.0, 150.0);
        let dest = egui::pos2(80.0, 230.0);
        let _ = run_frame(vec![
            egui::Event::PointerMoved(start),
            egui::Event::PointerButton {
                pos: start,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        let _ = run_frame(vec![egui::Event::PointerMoved(mid)]);
        let _ = run_frame(vec![egui::Event::PointerMoved(dest)]);
        let act = run_frame(vec![egui::Event::PointerButton {
            pos: dest,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert!(
            matches!(act, Some(OutlineAction::MovePage { from: 0, to }) if to > 0),
            "se esperaba MovePage desde página 0, se obtuvo {act:?}"
        );
    }

    #[test]
    fn outline_panel_renders_bookmarks_tab_within_panel_width() {
        let ctx = egui::Context::default();
        let mut state = OutlineState {
            tab: OutlineTab::Bookmarks,
            initialized_for_doc: true,
            ..OutlineState::default()
        };
        let bookmarks = vec![UserBookmark {
            id: "bm-1".to_owned(),
            document_id: "doc-1".to_owned(),
            page: 2,
            scroll_y: 120.0,
            label: "Definiciones clave".to_owned(),
            created_at: "2026-12-29T12:00:00Z".to_owned(),
        }];
        let views = FxHashMap::default();
        let thumbs = FxHashMap::default();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(252.0, 600.0),
            )),
            ..Default::default()
        };
        let output = ctx.run(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let act = render_outline_panel(
                    ui,
                    &mut state,
                    &[],
                    &[],
                    &bookmarks,
                    5,
                    2,
                    &views,
                    &thumbs,
                );
                assert_eq!(act, None);
            });
        });
        for clipped in output.shapes {
            if let egui::Shape::Text(text) = clipped.shape {
                assert!(
                    text.visual_bounding_rect().max.x <= 253.0,
                    "texto «{}» se sale del panel derecho: {} > 253.0",
                    text.galley.job.text,
                    text.visual_bounding_rect().max.x
                );
            }
        }
    }
}
