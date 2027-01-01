//! Vista en lista, menú contextual de documentos y utilidades compartidas de detalles.

use egui::{Align, Layout, Rect, RichText, Rounding, Stroke, Vec2};
use woffices_core::{DocumentStatus, OcrJobStatus, TextSource};

use super::grid::{ocr_job_compact_label, paint_cover_or_thumbnail, status_badge};
use super::{
    DETAILS_WIDTH, LibraryAction, LibraryDocument, LibraryView, TAG_INPUT_ID, format_bytes,
};
use crate::i18n::tr;
use crate::icons;
use crate::theme::Theme;

/// Métricas de la lista según la densidad elegida (sin cambiar tipografía).
pub(super) const fn list_metrics(compact: bool) -> (f32, f32, f32, f32) {
    if compact {
        (58.0, 4.0, 32.0, 42.0)
    } else {
        (67.0, 6.0, 40.0, 52.0)
    }
}

pub(super) fn render_list(
    ui: &mut egui::Ui,
    view: &mut LibraryView,
    documents: super::DocSlice<'_>,
    thumbnails: &rustc_hash::FxHashMap<String, egui::TextureId>,
    reading_list_id: Option<&str>,
    action: &mut Option<LibraryAction>,
) {
    let compact = Theme::is_compact_density();
    let (row_height, row_gap, thumb_w, thumb_h) = list_metrics(compact);
    ui.spacing_mut().item_spacing.y = row_gap;
    view.visible_doc_range = 0..0;
    let scroll_id = ui.make_persistent_id("library_list_scroll");
    if std::mem::take(&mut view.reset_scroll) {
        crate::scroll::reset_smooth_scroll(ui.ctx(), scroll_id);
    }
    crate::scroll::smooth_scroll_show_rows(
        ui,
        "library_list_scroll",
        egui::ScrollArea::vertical().auto_shrink([false, false]),
        row_height,
        documents.len(),
        |ui, range| {
            view.visible_doc_range = range.clone();
            let range_start = range.start;
            let selected_flags: Vec<bool> = if view.selection.len() > 8 {
                let set: std::collections::HashSet<&str> =
                    view.selection.iter().map(String::as_str).collect();
                documents
                    .slice_iter(range.clone())
                    .map(|doc| set.contains(doc.id.as_str()))
                    .collect()
            } else {
                documents
                    .slice_iter(range.clone())
                    .map(|doc| view.selection.iter().any(|id| id == &doc.id))
                    .collect()
            };
            ui.spacing_mut().item_spacing.y = row_gap;
            for idx in range {
                let Some(doc) = documents.get(idx) else {
                    continue;
                };
                let selected = selected_flags
                    .get(idx.saturating_sub(range_start))
                    .copied()
                    .unwrap_or(false);
                let order_pos = reading_list_id.map(|_| idx);
                let (response, list_action) = list_row(
                    ui,
                    doc,
                    selected,
                    order_pos,
                    documents.len(),
                    thumbnails.get(&doc.id).copied(),
                    ListRowMetrics {
                        compact,
                        row_height,
                        thumb_w,
                        thumb_h,
                        ocr_job: view.ocr_jobs.get(&doc.id),
                    },
                );
                if let (Some(list_id), Some(row_act)) = (reading_list_id, list_action) {
                    *action = Some(match row_act {
                        ListRowAction::MoveUp => LibraryAction::MoveInReadingList {
                            list_id: list_id.to_owned(),
                            doc_id: doc.id.clone(),
                            delta: -1,
                        },
                        ListRowAction::MoveDown => LibraryAction::MoveInReadingList {
                            list_id: list_id.to_owned(),
                            doc_id: doc.id.clone(),
                            delta: 1,
                        },
                        ListRowAction::Remove => LibraryAction::RemoveFromReadingList {
                            list_id: list_id.to_owned(),
                            ids: vec![doc.id.clone()],
                        },
                    });
                } else {
                    handle_document_response(&response, ui, view, doc, action);
                }
                response.context_menu(|ui| {
                    document_context_menu(
                        ui,
                        view,
                        doc,
                        reading_list_id,
                        order_pos,
                        documents.len(),
                        action,
                    );
                });
                crate::theme::non_interactive_hover_text(response, doc.path.as_str());
            }
        },
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ListRowAction {
    MoveUp,
    MoveDown,
    Remove,
}

/// Qué hacer con el clic sobre una tarjeta o fila.
pub(super) fn handle_document_response(
    response: &egui::Response,
    ui: &egui::Ui,
    view: &mut LibraryView,
    doc: &LibraryDocument,
    action: &mut Option<LibraryAction>,
) {
    if response.hovered() && view.hovered.as_deref() != Some(doc.id.as_str()) {
        view.hovered = Some(doc.id.clone());
    }

    let additive = ui.input(|input| input.modifiers.ctrl || input.modifiers.command);
    if response.clicked() {
        if additive {
            if let Some(index) = view.selection.iter().position(|id| id == &doc.id) {
                view.selection.remove(index);
            } else {
                view.selection.push(doc.id.clone());
            }
        } else {
            view.selection = vec![doc.id.clone()];
        }
    }
    if response.double_clicked() {
        *action = Some(LibraryAction::Open(doc.id.clone()));
    }
}

/// Menú contextual de una tarjeta o fila.
pub(super) fn document_context_menu(
    ui: &mut egui::Ui,
    view: &mut LibraryView,
    doc: &LibraryDocument,
    reading_list_id: Option<&str>,
    order_pos: Option<usize>,
    total_in_list: usize,
    action: &mut Option<LibraryAction>,
) {
    ui.set_min_width(228.0);
    ui.set_max_width(260.0);
    ui.add_space(2.0);
    ui.add(
        egui::Label::new(
            Theme::semibold(crate::display::clean_display_title(&doc.title), 11.0)
                .color(Theme::text_muted()),
        )
        .truncate(),
    );
    ui.add_space(2.0);
    crate::theme::hairline_divider_spaced(ui, 4.0);

    let mut close = false;
    if crate::theme::context_menu_item(
        ui,
        icons::FILE_PDF,
        tr("Abrir", "Open"),
        Some("Intro"),
        true,
    ) {
        *action = Some(LibraryAction::Open(doc.id.clone()));
        close = true;
    }
    if crate::theme::context_menu_item(
        ui,
        icons::EYE,
        tr("Vista rápida", "Quick Look"),
        Some(tr("Espacio", "Space")),
        true,
    ) {
        *action = Some(LibraryAction::QuickLook(doc.id.clone()));
        close = true;
    }
    if crate::theme::context_menu_item(
        ui,
        icons::INFO,
        tr("Ver detalles", "View details"),
        None,
        true,
    ) {
        view.selection = vec![doc.id.clone()];
        close = true;
    }
    crate::theme::hairline_divider_spaced(ui, 4.0);
    let fav_label = if doc.favorite {
        tr("Quitar de favoritos", "Remove from favorites")
    } else {
        tr("Añadir a favoritos", "Add to favorites")
    };
    if crate::theme::context_menu_item(ui, icons::STAR, fav_label, None, true) {
        *action = Some(LibraryAction::ToggleFavorite(doc.id.clone()));
        close = true;
    }
    let (read_icon, read_label) = if doc.read {
        (
            icons::BOOK_OPEN,
            tr("Marcar como no leído", "Mark as unread"),
        )
    } else {
        (icons::CHECK, tr("Marcar como leído", "Mark as read"))
    };
    if crate::theme::context_menu_item(ui, read_icon, read_label, None, true) {
        *action = Some(LibraryAction::ToggleRead(doc.id.clone()));
        close = true;
    }
    if crate::theme::context_menu_item(
        ui,
        icons::CLIPBOARD,
        tr("Copiar ruta", "Copy path"),
        None,
        true,
    ) {
        ui.ctx().copy_text(doc.path.clone());
        close = true;
    }
    if crate::theme::context_menu_item(
        ui,
        icons::FOLDER_OPEN,
        tr("Mostrar en el Explorador", "Show in Explorer"),
        None,
        true,
    ) {
        *action = Some(LibraryAction::Reveal(doc.id.clone()));
        close = true;
    }
    if doc.status == DocumentStatus::Ready
        && doc.page_count > 0
        && crate::theme::context_menu_item(
            ui,
            icons::PRINTER,
            tr("Imprimir…", "Print…"),
            None,
            true,
        )
    {
        *action = Some(LibraryAction::Print(doc.id.clone()));
        close = true;
    }
    if crate::theme::context_menu_item(
        ui,
        icons::ARROW_SQUARE_OUT,
        tr("Abrir con otra app…", "Open with another app…"),
        None,
        true,
    ) {
        *action = Some(LibraryAction::OpenExternal(doc.id.clone()));
        close = true;
    }
    if crate::theme::context_menu_item(
        ui,
        icons::PENCIL_SIMPLE,
        tr("Editar título y autor", "Edit title and author"),
        None,
        true,
    ) {
        view.selection = vec![doc.id.clone()];
        view.editing_doc_id = Some(doc.id.clone());
        view.edit_title.clone_from(&doc.title);
        view.edit_author = doc.author.clone().unwrap_or_default();
        close = true;
    }
    if matches!(doc.status, DocumentStatus::Failed | DocumentStatus::Stale)
        && crate::theme::context_menu_item(
            ui,
            icons::ARROWS_CLOCKWISE,
            tr("Reintentar análisis", "Retry analysis"),
            None,
            true,
        )
    {
        *action = Some(LibraryAction::Retry(doc.id.clone()));
        close = true;
    }
    if doc.status == DocumentStatus::Missing
        && crate::theme::context_menu_item(
            ui,
            icons::FOLDER_OPEN,
            tr("Reubicar archivo…", "Relocate file…"),
            None,
            true,
        )
    {
        *action = Some(LibraryAction::RelocateMissing(doc.id.clone()));
        close = true;
    }
    if doc.status == DocumentStatus::Missing
        && crate::theme::context_menu_item(
            ui,
            icons::TRASH,
            tr("Quitar de la biblioteca", "Remove from library"),
            None,
            true,
        )
    {
        *action = Some(LibraryAction::RemoveMissing(doc.id.clone()));
        close = true;
    }
    if let (Some(list_id), Some(pos)) = (reading_list_id, order_pos) {
        crate::theme::hairline_divider_spaced(ui, 4.0);
        if pos > 0
            && crate::theme::context_menu_item(
                ui,
                icons::ARROW_UP,
                tr("Subir en la lista", "Move up in list"),
                None,
                true,
            )
        {
            *action = Some(LibraryAction::MoveInReadingList {
                list_id: list_id.to_owned(),
                doc_id: doc.id.clone(),
                delta: -1,
            });
            close = true;
        }
        if pos + 1 < total_in_list
            && crate::theme::context_menu_item(
                ui,
                icons::ARROW_DOWN,
                tr("Bajar en la lista", "Move down in list"),
                None,
                true,
            )
        {
            *action = Some(LibraryAction::MoveInReadingList {
                list_id: list_id.to_owned(),
                doc_id: doc.id.clone(),
                delta: 1,
            });
            close = true;
        }
        if crate::theme::context_menu_item(
            ui,
            icons::X,
            tr("Quitar de la lista", "Remove from list"),
            None,
            true,
        ) {
            *action = Some(LibraryAction::RemoveFromReadingList {
                list_id: list_id.to_owned(),
                ids: vec![doc.id.clone()],
            });
            close = true;
        }
    }
    if close {
        ui.close_menu();
    }
}

/// Panel lateral derecho plano (Opción B) compartido por detalles simple y múltiple.
pub(super) fn show_details_panel(ctx: &egui::Context, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::SidePanel::right("library_details")
        .resizable(false)
        .show_separator_line(false)
        .exact_width(DETAILS_WIDTH)
        .frame(egui::Frame::none().fill(Theme::bg_canvas()))
        .show(ctx, |ui| {
            let full = ui.max_rect();
            egui::Frame::none()
                .inner_margin(egui::Margin {
                    left: 16.0,
                    right: 4.0,
                    top: 14.0,
                    bottom: 14.0,
                })
                .show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    add_contents(ui);
                });
            ui.painter().vline(
                full.left() + 0.5,
                full.y_range(),
                Stroke::new(1.0_f32, Theme::border_subtle()),
            );
        });
}

/// Etiquetas del documento: pastillas activas, entrada redondeada y sugerencias.
pub(super) fn tags_field(
    ui: &mut egui::Ui,
    document: &LibraryDocument,
    view: &mut LibraryView,
    available_tags: &[(String, usize)],
    content_width: f32,
    action: &mut Option<LibraryAction>,
) {
    ui.horizontal(|ui| {
        ui.label(Theme::semibold(tr("Etiquetas", "Tags"), 11.0).color(Theme::text_muted()));
        if !document.tags.is_empty() {
            ui.label(
                RichText::new(document.tags.len().to_string())
                    .size(9.5)
                    .monospace()
                    .color(Theme::text_muted()),
            );
        }
    });
    ui.add_space(6.0);

    let mut remove = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        if document.tags.is_empty() {
            ui.label(
                RichText::new(tr("Sin etiquetas", "No tags"))
                    .size(11.0)
                    .color(Theme::text_muted()),
            );
        }
        let chip_border = crate::theme::lerp_color(Theme::bg_surface(), Theme::accent(), 0.35);
        for tag in &document.tags {
            let chip = egui::Button::new(
                RichText::new(format!("{tag}  ×"))
                    .size(11.0)
                    .color(Theme::accent_text()),
            )
            .fill(Theme::accent_subtle())
            .stroke(Stroke::new(1.0_f32, chip_border))
            .rounding(Rounding::same(crate::theme::RADIUS_PILL));
            if ui
                .add(chip)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(tr("Quitar la etiqueta", "Remove tag"))
                .clicked()
            {
                remove = Some(tag.clone());
            }
        }
    });
    if let Some(tag) = remove {
        let tags: Vec<String> = document
            .tags
            .iter()
            .filter(|candidate| **candidate != tag)
            .cloned()
            .collect();
        *action = Some(LibraryAction::SetTags(document.id.clone(), tags));
        return;
    }

    ui.add_space(8.0);
    let response = ui
        .scope(|ui| {
            let visuals = ui.visuals_mut();
            visuals.extreme_bg_color = Theme::bg_subtle();
            visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Theme::border_subtle());
            visuals.widgets.inactive.rounding = Rounding::same(crate::theme::RADIUS_CONTROL);
            visuals.widgets.hovered.rounding = Rounding::same(crate::theme::RADIUS_CONTROL);
            visuals.widgets.active.rounding = Rounding::same(crate::theme::RADIUS_CONTROL);
            ui.add(
                egui::TextEdit::singleline(&mut view.tag_input)
                    .id(egui::Id::new(TAG_INPUT_ID))
                    .hint_text(tr("Añadir etiqueta…", "Add tag…"))
                    .margin(egui::Margin::symmetric(10.0, 7.0))
                    .desired_width(content_width),
            )
        })
        .inner;
    if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
        let candidate = view.tag_input.trim().to_owned();
        if !candidate.is_empty()
            && !document
                .tags
                .iter()
                .any(|tag| tag.eq_ignore_ascii_case(&candidate))
        {
            let mut tags = document.tags.clone();
            tags.push(candidate);
            *action = Some(LibraryAction::SetTags(document.id.clone(), tags));
        }
        view.tag_input.clear();
    }

    let typed = view.tag_input.trim().to_lowercase();
    let suggestions: Vec<&str> = available_tags
        .iter()
        .map(|(tag, _)| tag.as_str())
        .filter(|tag| {
            !document.tags.iter().any(|t| t.eq_ignore_ascii_case(tag))
                && (typed.is_empty() || tag.to_lowercase().contains(&typed))
        })
        .take(8)
        .collect();
    if !suggestions.is_empty() {
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            for tag in suggestions {
                let chip = egui::Button::new(
                    RichText::new(format!("+ {tag}"))
                        .size(10.5)
                        .color(Theme::text_secondary()),
                )
                .fill(Theme::bg_subtle())
                .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                .rounding(Rounding::same(crate::theme::RADIUS_PILL));
                if ui
                    .add(chip)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    let mut tags = document.tags.clone();
                    tags.push(tag.to_owned());
                    *action = Some(LibraryAction::SetTags(document.id.clone(), tags));
                    view.tag_input.clear();
                }
            }
        });
    }
    ui.add_space(8.0);
}

/// Fecha del último acceso (`AAAA-MM-DD`) o un guion.
pub(super) fn opened_on(document: &LibraryDocument) -> String {
    document
        .last_opened_at
        .as_deref()
        .map(date_only)
        .unwrap_or_else(|| "—".to_owned())
}

/// Parte de fecha (`AAAA-MM-DD`) de un sello RFC 3339; un guion si está vacío.
pub(super) fn date_only(stamp: &str) -> String {
    let date: String = stamp.chars().take(10).collect();
    if date.is_empty() {
        "—".to_owned()
    } else {
        date
    }
}

#[derive(Clone, Copy)]
struct ListRowMetrics<'a> {
    compact: bool,
    row_height: f32,
    thumb_w: f32,
    thumb_h: f32,
    ocr_job: Option<&'a OcrJobStatus>,
}

fn list_row(
    ui: &mut egui::Ui,
    doc: &LibraryDocument,
    selected: bool,
    order_pos: Option<usize>,
    total_in_list: usize,
    thumbnail: Option<egui::TextureId>,
    metrics: ListRowMetrics<'_>,
) -> (egui::Response, Option<ListRowAction>) {
    let ListRowMetrics {
        compact,
        row_height,
        thumb_w,
        thumb_h,
        ocr_job,
    } = metrics;
    let width = ui.available_width();
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, row_height), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hovered = response.hovered();
    let hover_t = crate::theme::animate_bool_smooth(
        ui.ctx(),
        response.id.with("hover"),
        hovered,
        crate::theme::Theme::anim_time(0.14),
    );
    let select_t = crate::theme::animate_bool_smooth(
        ui.ctx(),
        response.id.with("selected"),
        selected,
        crate::theme::Theme::anim_time(0.16),
    );
    if !ui.is_rect_visible(rect) {
        return (response, None);
    }

    let order_gutter = if order_pos.is_some() { 30.0 } else { 0.0 };
    let pad_y = (row_height - thumb_h) * 0.5;
    let thumb = Rect::from_min_size(
        egui::pos2(rect.left() + 10.0 + order_gutter, rect.top() + pad_y),
        Vec2::new(thumb_w, thumb_h),
    );
    {
        let painter = ui.painter();
        let base = crate::theme::lerp_color(Theme::bg_card(), Theme::bg_hover(), hover_t * 0.55);
        let fill = crate::theme::lerp_color(base, Theme::accent_subtle(), select_t);
        painter.rect_filled(rect, Rounding::same(crate::theme::RADIUS_CARD), fill);
        let border_base =
            crate::theme::lerp_color(Theme::border_subtle(), Theme::border_card(), hover_t);
        let stroke = crate::theme::lerp_color(border_base, Theme::accent(), select_t);
        painter.rect_stroke(
            rect,
            Rounding::same(crate::theme::RADIUS_CARD),
            Stroke::new(if selected { 1.5_f32 } else { 1.0_f32 }, stroke),
        );
        if select_t > 0.05 {
            painter.rect_filled(
                Rect::from_min_size(
                    egui::pos2(rect.left() + 2.5, rect.top() + 12.0),
                    Vec2::new(3.0, (rect.height() - 24.0).max(12.0)),
                ),
                Rounding::same(crate::theme::RADIUS_PILL),
                Theme::accent().gamma_multiply(select_t),
            );
        }
        if response.has_focus() {
            crate::theme::paint_focus_ring(
                painter,
                rect,
                Rounding::same(crate::theme::RADIUS_CARD),
            );
        }
        if let Some(pos) = order_pos {
            let num_text = format!("{}", pos + 1);
            painter.text(
                egui::pos2(rect.left() + 22.0, rect.center().y),
                egui::Align2::CENTER_CENTER,
                num_text,
                egui::FontId::monospace(11.0),
                Theme::text_muted(),
            );
        }
        paint_cover_or_thumbnail(
            painter,
            thumb,
            Rounding::same(crate::theme::RADIUS_XS),
            &doc.id,
            4.0,
            thumbnail,
        );
    }

    let right_gutter = if order_pos.is_some() { 96.0 } else { 16.0 };
    let text_left = thumb.right() + if compact { 12.0 } else { 14.0 };
    let text_top = if compact { 6.0 } else { 9.0 };
    let text_bottom = if compact { 5.0 } else { 7.0 };
    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_max(
                egui::pos2(text_left, rect.top() + text_top),
                egui::pos2(rect.right() - right_gutter, rect.bottom() - text_bottom),
            ))
            .layout(Layout::top_down(Align::Min)),
    );
    text_ui.spacing_mut().item_spacing.y = if compact { 1.0 } else { 2.0 };
    text_ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if doc.favorite {
            ui.label(
                RichText::new(icons::STAR)
                    .size(11.0)
                    .color(Theme::warning()),
            );
        }
        ui.add(
            egui::Label::new(
                Theme::semibold(crate::display::clean_display_title(&doc.title), 12.5)
                    .color(Theme::text_primary()),
            )
            .truncate(),
        );
    });
    text_ui.add(
        egui::Label::new(
            RichText::new(&doc.path)
                .size(10.0)
                .monospace()
                .color(Theme::text_muted()),
        )
        .truncate(),
    );
    text_ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if doc.status != DocumentStatus::Ready {
            let (color, icon, label) = status_badge(doc.status);
            ui.label(RichText::new(icon).size(10.5).color(color));
            ui.label(RichText::new(label).size(10.5).color(color));
        } else if let Some(job) = ocr_job {
            let (icon, label, color) = ocr_job_compact_label(job);
            ui.label(
                RichText::new(format!("{icon} {label}"))
                    .size(10.5)
                    .color(color),
            );
        } else if doc.scanned {
            ui.label(
                RichText::new(format!(
                    "{} {}",
                    icons::FILE_TEXT,
                    tr("Sin texto", "No text")
                ))
                .size(10.5)
                .color(Theme::warning()),
            );
        } else if doc.text_source == TextSource::Ocr {
            ui.label(
                RichText::new(format!("{} OCR", icons::FILE_TEXT))
                    .size(10.5)
                    .color(Theme::accent_text()),
            );
        } else if doc.read {
            ui.label(
                RichText::new(format!("{} {}", icons::CHECK, tr("Leído", "Read")))
                    .size(10.5)
                    .color(Theme::success()),
            );
        }
        ui.label(
            RichText::new(if crate::i18n::is_english() {
                format!("{} pp. · {}", doc.page_count, format_bytes(doc.size_bytes))
            } else {
                format!("{} pág. · {}", doc.page_count, format_bytes(doc.size_bytes))
            })
            .size(10.5)
            .monospace()
            .color(Theme::text_secondary()),
        );
        for tag in doc.tags.iter().take(3) {
            egui::Frame::none()
                .fill(Theme::bg_subtle())
                .rounding(Rounding::same(crate::theme::RADIUS_PILL))
                .inner_margin(egui::Margin::symmetric(6.0, 1.0))
                .show(ui, |ui| {
                    ui.label(RichText::new(tag).size(9.5).color(Theme::text_secondary()));
                });
        }
    });

    let mut row_action = None;
    if let Some(pos) = order_pos {
        let btn_size = 24.0_f32;
        let gap = 4.0_f32;
        let y = rect.center().y - btn_size * 0.5;
        let x_remove = rect.right() - 12.0 - btn_size;
        let x_down = x_remove - gap - btn_size;
        let x_up = x_down - gap - btn_size;
        let specs = [
            (
                x_up,
                "up",
                icons::ARROW_UP,
                pos > 0,
                ListRowAction::MoveUp,
                tr("Subir en la lista", "Move up in list"),
            ),
            (
                x_down,
                "down",
                icons::ARROW_DOWN,
                pos + 1 < total_in_list,
                ListRowAction::MoveDown,
                tr("Bajar en la lista", "Move down in list"),
            ),
            (
                x_remove,
                "remove",
                icons::X,
                true,
                ListRowAction::Remove,
                tr("Quitar de la lista", "Remove from list"),
            ),
        ];
        for (x, tag, icon, enabled, kind, tip) in specs {
            let b_rect = Rect::from_min_size(egui::pos2(x, y), Vec2::splat(btn_size));
            let b_resp = ui
                .interact(
                    b_rect,
                    response.id.with(("list_btn", tag)),
                    egui::Sense::click(),
                )
                .on_hover_text(tip);
            let painter = ui.painter();
            if enabled && b_resp.hovered() {
                painter.rect_filled(
                    b_rect,
                    Rounding::same(crate::theme::RADIUS_SM),
                    Theme::bg_hover(),
                );
            }
            let color = if !enabled {
                Theme::text_muted().gamma_multiply(0.35)
            } else if b_resp.hovered() {
                Theme::text_primary()
            } else {
                Theme::text_secondary()
            };
            painter.text(
                b_rect.center(),
                egui::Align2::CENTER_CENTER,
                icon,
                egui::FontId::proportional(12.5),
                color,
            );
            if enabled && b_resp.clicked() {
                row_action = Some(kind);
            }
        }
    }

    (response, row_action)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hovered_guard_avoids_reallocating_same_id() {
        let mut view = LibraryView::default();
        let doc_a = "doc-alpha";
        let doc_b = "doc-beta";
        if view.hovered.as_deref() != Some(doc_a) {
            view.hovered = Some(doc_a.to_owned());
        }
        let ptr_first = view.hovered.as_deref().expect("hovered set").as_ptr();
        // Mismo documento en el siguiente frame: no debe reasignar ni clonar.
        if view.hovered.as_deref() != Some(doc_a) {
            view.hovered = Some(doc_a.to_owned());
        }
        let ptr_second = view.hovered.as_deref().expect("hovered kept").as_ptr();
        assert_eq!(ptr_first, ptr_second);
        // Cambio de documento: sí actualiza el ID.
        if view.hovered.as_deref() != Some(doc_b) {
            view.hovered = Some(doc_b.to_owned());
        }
        assert_eq!(view.hovered.as_deref(), Some(doc_b));
    }
}
