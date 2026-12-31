//! Cabecera de la biblioteca: título, migas de pan, barra de lista de lectura, orden y vista.

use std::borrow::Cow;

use egui::{Align, Color32, Layout, Rect, RichText, Rounding, Stroke, Vec2};
use woffices_core::{DocumentScope, DocumentStatus, SortKey};

use super::topbar::count_label;
use super::{
    CONTROL_HEIGHT, FolderNode, LibraryAction, LibraryDocument, LibraryMode, LibraryView,
    ReadingListSummary, SORT_DROPDOWN_WIDTH, scope_label, sort_label, status_label,
};
use crate::i18n::tr;
use crate::icons;
use crate::theme::Theme;

pub(super) fn render_header(
    ui: &mut egui::Ui,
    view: &mut LibraryView,
    documents: &[LibraryDocument],
    folders: &[FolderNode],
    active_list: Option<&ReadingListSummary>,
    action: &mut Option<LibraryAction>,
) {
    let folder_trail = if view.search.trim().is_empty() && active_list.is_none() {
        view.folder
            .as_deref()
            .map(|active| folder_breadcrumbs(active, folders))
    } else {
        None
    };
    let (eyebrow, title): (Option<&str>, Cow<'_, str>) = if !view.search.trim().is_empty() {
        (None, Cow::Borrowed(tr("Resultados", "Results")))
    } else if let Some(list) = active_list {
        (
            Some(tr("Lista de lectura", "Reading list")),
            Cow::Borrowed(list.name.as_str()),
        )
    } else if let Some(trail) = &folder_trail {
        let leaf_title = trail.last().map(|(_, label)| label.as_str()).unwrap_or("");
        (Some(tr("Carpeta", "Folder")), Cow::Borrowed(leaf_title))
    } else if let Some(tag) = view.tag.as_deref() {
        (Some(tr("Etiqueta", "Tag")), Cow::Borrowed(tag))
    } else if view.only_scanned {
        (
            Some(tr("Estado", "Status")),
            Cow::Borrowed(tr("Sin texto", "No text")),
        )
    } else if let Some(status) = view.status {
        (
            Some(tr("Estado", "Status")),
            Cow::Borrowed(match status {
                DocumentStatus::Missing => tr("Archivos faltantes", "Missing files"),
                other => status_label(other),
            }),
        )
    } else {
        (
            None,
            Cow::Borrowed(match view.filter {
                DocumentScope::All => tr("Biblioteca", "Library"),
                other => scope_label(other),
            }),
        )
    };
    let pages: u64 = documents.iter().map(|doc| u64::from(doc.page_count)).sum();
    let subtitle: Cow<'_, str> = if let Some(list) = active_list {
        if list.total == 0 {
            Cow::Borrowed(tr(
                "Lista vacía · añade PDFs desde el panel de detalles",
                "Empty list · add PDFs from the details panel",
            ))
        } else if crate::i18n::is_english() {
            Cow::Owned(format!(
                "{} / {} read · {}% · {} pages left",
                list.read_count,
                list.total,
                list.progress_percent(),
                list.pages_remaining
            ))
        } else {
            Cow::Owned(format!(
                "{} / {} leídos · {} % · {} pág. restantes",
                list.read_count,
                list.total,
                list.progress_percent(),
                list.pages_remaining
            ))
        }
    } else {
        Cow::Owned(format!(
            "{} · {}",
            count_label(
                documents.len() as u64,
                tr("documento", "document"),
                tr("documentos", "documents"),
            ),
            count_label(pages, tr("página", "page"), tr("páginas", "pages"))
        ))
    };
    let stacked = ui.available_width() < if active_list.is_some() { 760.0 } else { 560.0 };
    let show_clear_missing = view.status == Some(DocumentStatus::Missing) && !documents.is_empty();
    let clear_missing_label = if show_clear_missing {
        Some(format!(
            "{} {} ({})",
            icons::TRASH,
            tr("Quitar faltantes", "Remove missing"),
            documents.len()
        ))
    } else {
        None
    };
    let show_run_ocr_all = view.only_scanned
        && view.ocr_available
        && view.search.trim().is_empty()
        && active_list.is_none()
        && !documents.is_empty();
    let run_ocr_all_label = if show_run_ocr_all {
        Some(format!(
            "{}  {} ({})",
            icons::FILE_TEXT,
            tr("Reconocer todos (OCR)", "Recognize all (OCR)"),
            documents.len()
        ))
    } else {
        None
    };

    if stacked {
        header_title_block(
            ui,
            eyebrow,
            &title,
            &subtitle,
            folder_trail.as_deref(),
            &mut view.folder,
        );
        if let Some(list) = active_list {
            render_reading_list_progress_bar(ui, list);
            ui.add_space(10.0);
            render_reading_list_actions(ui, list, documents.len(), action);
        }
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if active_list.is_some() {
                ui.label(
                    RichText::new(tr("Orden manual", "Manual order"))
                        .size(11.0)
                        .color(Theme::text_muted()),
                );
            } else {
                sort_dropdown(ui, &mut view.sort);
            }
            segmented_view_toggle(ui, &mut view.mode);
            if let Some(label) = &run_ocr_all_label
                && crate::theme::ghost_button(ui, label, false).clicked()
            {
                *action = Some(LibraryAction::RunOcrBatch(
                    documents.iter().map(|d| d.id.clone()).collect(),
                ));
            }
            if let Some(label) = &clear_missing_label
                && clear_missing_button(ui, label)
            {
                *action = Some(LibraryAction::ClearMissing);
            }
        });
    } else {
        // Anclar la altura evita que `Layout::right_to_left(Align::Center)` consuma
        // todo el alto restante del panel central y empuje la retícula/lista fuera.
        let header_h = if active_list.is_some() {
            88.0
        } else if eyebrow.is_some() || folder_trail.is_some() {
            76.0
        } else {
            56.0
        };
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), header_h),
            Layout::right_to_left(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                segmented_view_toggle(ui, &mut view.mode);
                if active_list.is_some() {
                    ui.label(
                        RichText::new(tr("Orden manual", "Manual order"))
                            .size(11.0)
                            .color(Theme::text_muted()),
                    );
                } else {
                    sort_dropdown(ui, &mut view.sort);
                }
                if let Some(label) = &run_ocr_all_label
                    && crate::theme::ghost_button(ui, label, false).clicked()
                {
                    *action = Some(LibraryAction::RunOcrBatch(
                        documents.iter().map(|d| d.id.clone()).collect(),
                    ));
                }
                if let Some(label) = &clear_missing_label
                    && clear_missing_button(ui, label)
                {
                    *action = Some(LibraryAction::ClearMissing);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    header_title_block(
                        ui,
                        eyebrow,
                        &title,
                        &subtitle,
                        folder_trail.as_deref(),
                        &mut view.folder,
                    );
                });
            },
        );
        if let Some(list) = active_list {
            render_reading_list_progress_bar(ui, list);
            ui.add_space(10.0);
            render_reading_list_actions(ui, list, documents.len(), action);
        }
    }
}

fn render_reading_list_progress_bar(ui: &mut egui::Ui, list: &ReadingListSummary) {
    if list.total == 0 {
        return;
    }
    let ratio = list.progress_ratio();
    let bar_w = ui.available_width().clamp(120.0, 420.0);
    let (track, _) = ui.allocate_exact_size(Vec2::new(bar_w, 4.0), egui::Sense::hover());
    if ui.is_rect_visible(track) {
        let painter = ui.painter();
        let rounding = Rounding::same(crate::theme::RADIUS_PILL);
        painter.rect_filled(track, rounding, Theme::bg_subtle());
        if ratio > 0.0 {
            let fill_color = if list.read_count >= list.total {
                Theme::success()
            } else {
                Theme::accent_fill()
            };
            painter.rect_filled(
                Rect::from_min_size(track.min, Vec2::new((track.width() * ratio).max(4.0), 4.0)),
                rounding,
                fill_color,
            );
        }
    }
}

fn render_reading_list_actions(
    ui: &mut egui::Ui,
    list: &ReadingListSummary,
    visible_docs: usize,
    action: &mut Option<LibraryAction>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
        let has_docs = visible_docs > 0;
        let continue_label = format!(
            "{}  {}",
            icons::PLAY,
            tr("Continuar lista", "Continue list")
        );
        let continue_resp = ui
            .scope(|ui| {
                let visuals = ui.visuals_mut();
                visuals.widgets.inactive.weak_bg_fill = Theme::accent_fill();
                visuals.widgets.inactive.bg_fill = Theme::accent_fill();
                visuals.widgets.hovered.weak_bg_fill = Theme::accent_fill_hover();
                visuals.widgets.hovered.bg_fill = Theme::accent_fill_hover();
                visuals.widgets.active.weak_bg_fill = Theme::accent_fill_hover();
                visuals.widgets.active.bg_fill = Theme::accent_fill_hover();
                ui.add_enabled(
                    has_docs,
                    egui::Button::new(Theme::semibold(continue_label, 12.0).color(Color32::WHITE))
                        .stroke(Stroke::NONE)
                        .rounding(Rounding::same(crate::theme::RADIUS_CONTROL))
                        .min_size(Vec2::new(0.0, 30.0)),
                )
            })
            .inner
            .on_hover_text(tr(
                "Abre el primer documento no leído en su última página",
                "Opens the first unread document at its last page",
            ));
        if continue_resp.clicked() {
            *action = Some(LibraryAction::ContinueReadingList(list.id.clone()));
        }

        let tabs_label = format!(
            "{}  {}",
            icons::SQUARES_FOUR,
            tr("Abrir en pestañas", "Open in tabs")
        );
        if ui
            .add_enabled(
                has_docs,
                egui::Button::new(
                    RichText::new(tabs_label)
                        .size(12.0)
                        .color(Theme::text_primary()),
                )
                .fill(Theme::bg_card())
                .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                .rounding(Rounding::same(crate::theme::RADIUS_CONTROL))
                .min_size(Vec2::new(0.0, 30.0)),
            )
            .on_hover_text(tr(
                "Abre los documentos de la lista en pestañas en este orden",
                "Opens documents from this list in tabs in this order",
            ))
            .clicked()
        {
            *action = Some(LibraryAction::OpenReadingListInTabs(list.id.clone()));
        }

        let merge_label = format!("{}  {}", icons::FILE_PLUS, tr("Unir en PDF", "Merge PDF"));
        if ui
            .add_enabled(
                visible_docs >= 2,
                egui::Button::new(
                    RichText::new(merge_label)
                        .size(12.0)
                        .color(Theme::text_primary()),
                )
                .fill(Theme::bg_card())
                .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                .rounding(Rounding::same(crate::theme::RADIUS_CONTROL))
                .min_size(Vec2::new(0.0, 30.0)),
            )
            .on_hover_text(tr(
                "Combina los PDFs de la lista en un único archivo siguiendo este orden",
                "Merges the PDFs in this list into one file in this order",
            ))
            .clicked()
        {
            *action = Some(LibraryAction::MergeReadingListPdf(list.id.clone()));
        }
    });
}

fn clear_missing_button(ui: &mut egui::Ui, label: &str) -> bool {
    let danger = Theme::danger();
    ui.add(
        egui::Button::new(RichText::new(label).size(12.0).color(danger))
            .fill(danger.gamma_multiply(0.10))
            .stroke(Stroke::new(1.0_f32, danger.gamma_multiply(0.45)))
            .rounding(Rounding::same(crate::theme::RADIUS_CONTROL)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .on_hover_text(tr(
        "Quita del catálogo las referencias faltantes; no borra archivos del disco",
        "Removes missing references from the catalog; does not delete files from disk",
    ))
    .clicked()
}

/// Construye la cadena de migas de pan desde la raíz hasta `active_path`.
fn folder_breadcrumbs(active_path: &str, folders: &[FolderNode]) -> Vec<(String, String)> {
    let mut trail = Vec::new();
    let mut current = Some(active_path.to_owned());
    let mut guard = 0_usize;
    while let Some(target) = current.take() {
        if guard > 32 {
            break;
        }
        guard += 1;
        let key = woffices_core::normalize_folder_key(&target);
        if let Some(node) = folders
            .iter()
            .find(|n| woffices_core::normalize_folder_key(&n.path) == key)
        {
            trail.push((node.path.clone(), node.label.clone()));
            current = node.parent_path.clone();
        } else {
            let fallback = target
                .rsplit(['\\', '/'])
                .find(|s| !s.is_empty())
                .unwrap_or(&target)
                .to_owned();
            trail.push((target, fallback));
        }
    }
    trail.reverse();
    trail
}

fn header_title_block(
    ui: &mut egui::Ui,
    eyebrow: Option<&str>,
    title: &str,
    subtitle: &str,
    folder_trail: Option<&[(String, String)]>,
    active_folder: &mut Option<String>,
) {
    ui.vertical(|ui| {
        if let Some(trail) = folder_trail {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let root_btn = ui
                    .add(
                        egui::Label::new(
                            RichText::new(tr("Biblioteca", "Library"))
                                .size(10.5)
                                .color(Theme::text_muted()),
                        )
                        .sense(egui::Sense::click()),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if root_btn.clicked() {
                    *active_folder = None;
                }
                for (idx, (path, label)) in trail.iter().enumerate() {
                    ui.label(RichText::new("›").size(10.5).color(Theme::text_muted()));
                    let is_last = idx + 1 == trail.len();
                    let text = RichText::new(label).size(10.5).color(if is_last {
                        Theme::text_secondary()
                    } else {
                        Theme::text_muted()
                    });
                    if is_last {
                        ui.label(text);
                    } else {
                        let crumb = ui
                            .add(egui::Label::new(text).sense(egui::Sense::click()))
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if crumb.clicked() {
                            *active_folder = Some(path.clone());
                        }
                    }
                }
            });
        } else if let Some(eyebrow) = eyebrow {
            ui.label(Theme::semibold(eyebrow, 10.5).color(Theme::text_muted()));
        }
        ui.label(Theme::display_bold(title, 26.0).color(Theme::text_primary()));
        ui.label(
            RichText::new(subtitle)
                .size(11.5)
                .color(Theme::text_secondary()),
        );
    });
}

/// Desplegable de orden con la misma altura (`34 px`), radio y superficie que
/// el selector segmentado de vista.
fn sort_dropdown(ui: &mut egui::Ui, sort: &mut SortKey) {
    let popup_id = ui.make_persistent_id("library_sort_popup");
    let is_open = ui.memory(|mem| mem.is_popup_open(popup_id));
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(SORT_DROPDOWN_WIDTH, CONTROL_HEIGHT),
        egui::Sense::click(),
    );
    let response = crate::theme::non_interactive_hover_text(
        response.on_hover_cursor(egui::CursorIcon::PointingHand),
        tr("Orden de la lista", "Sort order"),
    );
    let hover_t = crate::theme::animate_bool_smooth(
        ui.ctx(),
        response.id.with("hover"),
        response.hovered() || is_open,
        Theme::anim_time(0.12),
    );
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let rounding = Rounding::same(crate::theme::RADIUS_CONTROL);
        let fill = crate::theme::lerp_color(Theme::bg_subtle(), Theme::bg_hover(), hover_t);
        let border = if is_open || response.hovered() {
            Theme::border_card()
        } else {
            Theme::border_subtle().gamma_multiply(0.55)
        };
        painter.rect(rect, rounding, fill, Stroke::new(1.0_f32, border));
        if response.has_focus() {
            crate::theme::paint_focus_ring(painter, rect, rounding);
        }
        painter.text(
            egui::pos2(rect.left() + 12.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            sort_label(*sort),
            egui::FontId::proportional(12.0),
            Theme::text_primary(),
        );
        painter.text(
            egui::pos2(rect.right() - 12.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            icons::CARET_DOWN,
            egui::FontId::proportional(11.5),
            Theme::text_muted(),
        );
    }
    if response.clicked() {
        ui.memory_mut(|mem| mem.toggle_popup(popup_id));
    }

    crate::theme::styled_popup_below_widget(
        ui,
        popup_id,
        &response,
        egui::PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
            ui.set_min_width(SORT_DROPDOWN_WIDTH + 12.0);
            ui.set_max_width(SORT_DROPDOWN_WIDTH + 12.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            for option in [
                SortKey::RecentActivity,
                SortKey::Title,
                SortKey::PageCount,
                SortKey::Size,
                SortKey::AddedAt,
            ] {
                let selected = *sort == option;
                let width = ui.available_width();
                let (row_rect, row_resp) =
                    ui.allocate_exact_size(Vec2::new(width, 28.0), egui::Sense::click());
                let row_resp = row_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                if ui.is_rect_visible(row_rect) {
                    let painter = ui.painter();
                    let row_rounding = Rounding::same(crate::theme::RADIUS_SM);
                    if selected {
                        painter.rect_filled(row_rect, row_rounding, Theme::accent_subtle());
                    } else if row_resp.hovered() {
                        painter.rect_filled(row_rect, row_rounding, Theme::bg_hover());
                    }
                    if selected {
                        painter.text(
                            egui::pos2(row_rect.left() + 8.0, row_rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            icons::CHECK,
                            egui::FontId::proportional(11.5),
                            Theme::accent_text(),
                        );
                    }
                    painter.text(
                        egui::pos2(row_rect.left() + 26.0, row_rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        sort_label(option),
                        egui::FontId::proportional(12.0),
                        if selected {
                            Theme::text_primary()
                        } else {
                            Theme::text_secondary()
                        },
                    );
                }
                if row_resp.clicked() {
                    *sort = option;
                    ui.memory_mut(|mem| mem.close_popup());
                }
            }
        },
    );
}

/// Selector segmentado en cápsula (`34 px` exactos) para alternar entre Cuadrícula y Lista.
///
/// Mide sus dos segmentos y los posiciona de izquierda a derecha sobre un único
/// rectángulo fijo para que nunca se estire ni se invierta dentro de `right_to_left`.
fn segmented_view_toggle(ui: &mut egui::Ui, mode: &mut LibraryMode) {
    let items = [
        (
            LibraryMode::Grid,
            icons::SQUARES_FOUR,
            tr("Cuadrícula", "Grid"),
        ),
        (LibraryMode::List, icons::LIST, tr("Lista", "List")),
    ];
    let icon_font = egui::FontId::proportional(12.5);
    let label_font = egui::FontId::proportional(12.0);
    let pad = 3.0_f32;
    let gap = 2.0_f32;
    let seg_pad_x = 10.0_f32;
    let icon_gap = 5.0_f32;
    let inner_h = CONTROL_HEIGHT - pad * 2.0;

    let metrics = items.map(|(_, icon, label)| {
        let icon_w = ui
            .fonts(|f| f.layout_no_wrap(icon.to_owned(), icon_font.clone(), Color32::WHITE))
            .size()
            .x;
        let label_w = ui
            .fonts(|f| f.layout_no_wrap(label.to_owned(), label_font.clone(), Color32::WHITE))
            .size()
            .x;
        let seg_w = seg_pad_x + icon_w + icon_gap + label_w + seg_pad_x;
        (icon_w, seg_w)
    });

    let total_w = pad * 2.0 + metrics.iter().map(|(_, w)| *w).sum::<f32>() + gap;
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(total_w, CONTROL_HEIGHT), egui::Sense::hover());

    if ui.is_rect_visible(rect) {
        ui.painter().rect(
            rect,
            Rounding::same(crate::theme::RADIUS_CONTROL),
            Theme::bg_subtle(),
            Stroke::new(1.0_f32, Theme::border_subtle().gamma_multiply(0.55)),
        );
    }

    let mut x = rect.left() + pad;
    for ((target, icon, label), (icon_w, seg_w)) in items.into_iter().zip(metrics) {
        let seg_rect =
            Rect::from_min_size(egui::pos2(x, rect.top() + pad), Vec2::new(seg_w, inner_h));
        x += seg_w + gap;

        let click = ui
            .interact(
                seg_rect,
                ui.id().with(("view_mode_seg", label)),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);

        if ui.is_rect_visible(seg_rect) {
            let active = *mode == target;
            let painter = ui.painter();
            let rounding = Rounding::same(crate::theme::RADIUS_SM);
            if active {
                painter.rect(
                    seg_rect,
                    rounding,
                    Theme::bg_card(),
                    Stroke::new(1.0_f32, Theme::border_subtle()),
                );
            } else if click.hovered() {
                painter.rect_filled(seg_rect, rounding, Theme::bg_hover());
            }
            if click.has_focus() {
                crate::theme::paint_focus_ring(painter, seg_rect, rounding);
            }
            let color = if active {
                Theme::text_primary()
            } else if click.hovered() {
                Theme::text_secondary()
            } else {
                Theme::text_muted()
            };
            painter.text(
                egui::pos2(seg_rect.left() + seg_pad_x, seg_rect.center().y),
                egui::Align2::LEFT_CENTER,
                icon,
                icon_font.clone(),
                color,
            );
            painter.text(
                egui::pos2(
                    seg_rect.left() + seg_pad_x + icon_w + icon_gap,
                    seg_rect.center().y,
                ),
                egui::Align2::LEFT_CENTER,
                label,
                label_font.clone(),
                color,
            );
        }

        if click.clicked() {
            *mode = target;
        }
    }
}
