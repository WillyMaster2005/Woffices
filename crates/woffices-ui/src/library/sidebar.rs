use super::*;

pub(super) fn render_sidebar(
    ctx: &egui::Context,
    view: &mut LibraryView,
    counts: &LibraryCounts,
    action: &mut Option<LibraryAction>,
) {
    let narrow_window = ctx.screen_rect().width() < 920.0;
    let rail = narrow_window || view.sidebar_collapsed;
    let panel_width = if rail {
        SIDEBAR_RAIL_WIDTH
    } else {
        SIDEBAR_WIDTH
    };
    let margin_x = if rail { 8.0 } else { 14.0 };
    let card_frame = if rail {
        crate::theme::floating_panel_frame(egui::Margin::symmetric(margin_x, 16.0))
    } else {
        // Borde derecho estrecho + `scroll_gutter` en el contenido: la barra de
        // scroll se apoya en la pared de la tarjeta y nunca pisa los contadores.
        crate::theme::floating_panel_frame(egui::Margin {
            left: 14.0,
            right: 4.0,
            top: 16.0,
            bottom: 16.0,
        })
    };

    egui::SidePanel::left("library_sidebar")
        .resizable(false)
        .show_separator_line(false)
        .exact_width(panel_width)
        .frame(
            egui::Frame::none()
                .fill(Theme::bg_canvas())
                .inner_margin(egui::Margin {
                    left: 12.0,
                    right: 8.0,
                    top: 12.0,
                    bottom: 12.0,
                }),
        )
        .show(ctx, |ui| {
            let panel = card_frame.show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                ui.spacing_mut().item_spacing.y = 3.0;

                if rail {
                    ui.vertical_centered(|ui| {
                        if let Some(logo) = crate::logo::logo_texture(ui.ctx()) {
                            ui.add(egui::Image::new(&logo).fit_to_exact_size(Vec2::splat(30.0)));
                        }
                        if !narrow_window {
                            ui.add_space(6.0);
                            if crate::theme::ghost_button(ui, icons::SIDEBAR_SIMPLE, false)
                                .on_hover_text(tr("Expandir barra lateral", "Expand sidebar"))
                                .clicked()
                            {
                                view.sidebar_collapsed = false;
                            }
                        }
                    });
                    ui.add_space(16.0);
                    for scope in SCOPES {
                        let selected = view.filter == scope
                            && view.status.is_none()
                            && !view.only_scanned
                            && view.folder.is_none()
                            && view.tag.is_none();
                        let tip = format!("{} ({})", scope_label(scope), counts.for_scope(scope));
                        if sidebar_rail_item(
                            ui,
                            scope_icon(scope),
                            selected,
                            Theme::text_secondary(),
                        )
                        .on_hover_text(tip)
                        .clicked()
                        {
                            view.filter = scope;
                            view.status = None;
                            view.only_scanned = false;
                            view.folder = None;
                            view.tag = None;
                        }
                    }
                    crate::theme::hairline_divider_spaced(ui, 6.0);
                    for (status, icon, label, count) in [
                        (
                            DocumentStatus::Failed,
                            icons::X_CIRCLE,
                            tr("Fallidos", "Failed"),
                            counts.failed,
                        ),
                        (
                            DocumentStatus::Missing,
                            icons::WARNING,
                            tr("Faltantes", "Missing"),
                            counts.missing,
                        ),
                    ] {
                        let selected = view.status == Some(status);
                        let color = if count > 0 {
                            Theme::danger()
                        } else {
                            Theme::text_muted()
                        };
                        if sidebar_rail_item(ui, icon, selected, color)
                            .on_hover_text(format!("{label} ({count})"))
                            .clicked()
                        {
                            view.only_scanned = false;
                            view.folder = None;
                            view.status = if selected { None } else { Some(status) };
                        }
                    }
                    let scanned_color = if counts.scanned > 0 {
                        Theme::warning()
                    } else {
                        Theme::text_muted()
                    };
                    if sidebar_rail_item(ui, icons::FILE_TEXT, view.only_scanned, scanned_color)
                        .on_hover_text(format!(
                            "{} ({})",
                            tr("Sin texto", "No text"),
                            counts.scanned
                        ))
                        .clicked()
                    {
                        view.status = None;
                        view.folder = None;
                        view.only_scanned = !view.only_scanned;
                    }
                    return;
                }

                crate::theme::scroll_gutter(ui, |ui| {
                    ui.horizontal(|ui| {
                        if let Some(logo) = crate::logo::logo_texture(ui.ctx()) {
                            ui.add(egui::Image::new(&logo).fit_to_exact_size(Vec2::splat(34.0)));
                            ui.add_space(4.0);
                        }
                        ui.vertical(|ui| {
                            ui.label(
                                Theme::display("Woffices", 20.0)
                                    .strong()
                                    .color(Theme::text_primary()),
                            );
                            ui.label(
                                RichText::new(tr("Documentos", "Documents"))
                                    .size(10.0)
                                    .strong()
                                    .color(Theme::text_muted()),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if crate::theme::ghost_button(ui, icons::SIDEBAR_SIMPLE, false)
                                .on_hover_text(tr(
                                    "Plegar a raíl de iconos",
                                    "Collapse to icon rail",
                                ))
                                .clicked()
                            {
                                view.sidebar_collapsed = true;
                            }
                        });
                    });
                });

                ui.add_space(18.0);
                let footer_reserve = if counts.indexing_total > counts.indexing_done {
                    82.0
                } else {
                    54.0
                };
                let nav_height = (ui.available_height() - footer_reserve).max(60.0);
                egui::ScrollArea::vertical()
                    .id_salt("library_sidebar_scroll")
                    .auto_shrink([false, false])
                    .max_height(nav_height)
                    .show(ui, |ui| {
                        crate::theme::scroll_gutter(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            ui.label(
                                RichText::new(tr("BIBLIOTECA", "LIBRARY"))
                                    .size(9.5)
                                    .strong()
                                    .color(Theme::text_muted()),
                            );
                            ui.add_space(6.0);

                            for scope in SCOPES {
                                let selected = view.filter == scope
                                    && view.status.is_none()
                                    && !view.only_scanned
                                    && view.folder.is_none()
                                    && view.tag.is_none();
                                if sidebar_row(
                                    ui,
                                    scope_icon(scope),
                                    scope_label(scope),
                                    counts.for_scope(scope),
                                    selected,
                                    Theme::text_secondary(),
                                )
                                .clicked()
                                {
                                    view.filter = scope;
                                    view.status = None;
                                    view.only_scanned = false;
                                    view.folder = None;
                                    view.tag = None;
                                }
                            }

                            ui.add_space(22.0);
                            ui.label(
                                RichText::new(tr("ESTADO", "STATUS"))
                                    .size(9.5)
                                    .strong()
                                    .color(Theme::text_muted()),
                            );
                            ui.add_space(6.0);
                            for (status, icon, label, count) in [
                                (
                                    DocumentStatus::Failed,
                                    icons::X_CIRCLE,
                                    tr("Fallidos", "Failed"),
                                    counts.failed,
                                ),
                                (
                                    DocumentStatus::Missing,
                                    icons::WARNING,
                                    tr("Faltantes", "Missing"),
                                    counts.missing,
                                ),
                            ] {
                                let selected = view.status == Some(status);
                                let color = if count > 0 {
                                    Theme::danger()
                                } else {
                                    Theme::text_muted()
                                };
                                if sidebar_row(ui, icon, label, count, selected, color).clicked() {
                                    view.only_scanned = false;
                                    view.folder = None;
                                    view.status = if selected { None } else { Some(status) };
                                }
                            }
                            let scanned_color = if counts.scanned > 0 {
                                Theme::warning()
                            } else {
                                Theme::text_muted()
                            };
                            if sidebar_row(
                                ui,
                                icons::FILE_TEXT,
                                tr("Sin texto", "No text"),
                                counts.scanned,
                                view.only_scanned,
                                scanned_color,
                            )
                            .clicked()
                            {
                                view.status = None;
                                view.folder = None;
                                view.only_scanned = !view.only_scanned;
                            }

                            if !counts.folders.is_empty() {
                                render_folders_section(ui, view, &counts.folders, action);
                            }

                            if !counts.tags.is_empty() {
                                ui.add_space(22.0);
                                ui.label(
                                    RichText::new(tr("ETIQUETAS", "TAGS"))
                                        .size(9.5)
                                        .strong()
                                        .color(Theme::text_muted()),
                                );
                                ui.add_space(6.0);
                                let limit = if view.show_all_tags {
                                    counts.tags.len()
                                } else {
                                    TAGS_VISIBLE.min(counts.tags.len())
                                };
                                for (tag, count) in counts.tags.iter().take(limit) {
                                    let is_renaming =
                                        view.renaming_tag.as_deref() == Some(tag.as_str());
                                    if is_renaming {
                                        let response = ui
                                            .scope(|ui| {
                                                let visuals = ui.visuals_mut();
                                                visuals.extreme_bg_color = Theme::bg_subtle();
                                                visuals.widgets.inactive.bg_stroke =
                                                    Stroke::new(1.0_f32, Theme::accent());
                                                visuals.widgets.inactive.rounding =
                                                    Rounding::same(crate::theme::RADIUS_CONTROL);
                                                visuals.widgets.active.rounding =
                                                    Rounding::same(crate::theme::RADIUS_CONTROL);
                                                ui.add(
                                                    egui::TextEdit::singleline(
                                                        &mut view.rename_tag_input,
                                                    )
                                                    .id(ui.id().with(("rename_tag_input", tag)))
                                                    .margin(egui::Margin::symmetric(8.0, 5.0))
                                                    .desired_width(ui.available_width()),
                                                )
                                            })
                                            .inner;
                                        if view.rename_tag_focus {
                                            response.request_focus();
                                            view.rename_tag_focus = false;
                                        }
                                        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                                        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
                                        if escape {
                                            view.renaming_tag = None;
                                        } else if response.lost_focus() && enter {
                                            let next = view.rename_tag_input.trim().to_owned();
                                            if !next.is_empty() && next != *tag {
                                                *action = Some(LibraryAction::RenameTag {
                                                    old: tag.clone(),
                                                    new: next,
                                                });
                                            }
                                            view.renaming_tag = None;
                                        }
                                        continue;
                                    }

                                    let selected = view.tag.as_deref() == Some(tag.as_str());
                                    let resp = sidebar_row(
                                        ui,
                                        icons::TAG,
                                        tag,
                                        *count,
                                        selected,
                                        Theme::text_secondary(),
                                    );
                                    if resp.clicked() {
                                        view.folder = None;
                                        view.tag = if selected { None } else { Some(tag.clone()) };
                                    }
                                    resp.context_menu(|ui| {
                                        ui.set_min_width(224.0);
                                        ui.set_max_width(224.0);
                                        if crate::theme::context_menu_item(
                                            ui,
                                            icons::PENCIL_SIMPLE,
                                            tr("Renombrar etiqueta", "Rename tag"),
                                            None,
                                            true,
                                        ) {
                                            view.renaming_tag = Some(tag.clone());
                                            view.rename_tag_input.clone_from(tag);
                                            view.rename_tag_focus = true;
                                            ui.close_menu();
                                        }
                                        crate::theme::hairline_divider_spaced(ui, 4.0);
                                        if crate::theme::context_menu_item(
                                            ui,
                                            icons::X,
                                            tr("Eliminar etiqueta", "Delete tag"),
                                            None,
                                            true,
                                        ) {
                                            *action = Some(LibraryAction::DeleteTag(tag.clone()));
                                            ui.close_menu();
                                        }
                                    });
                                }
                                if counts.tags.len() > TAGS_VISIBLE {
                                    let label = if view.show_all_tags {
                                        tr("Ver menos", "Show less").to_owned()
                                    } else if crate::i18n::is_english() {
                                        format!("Show {} more", counts.tags.len() - TAGS_VISIBLE)
                                    } else {
                                        format!("Ver {} más", counts.tags.len() - TAGS_VISIBLE)
                                    };
                                    let width = ui.available_width();
                                    let (rect, resp) = ui.allocate_exact_size(
                                        Vec2::new(width, 24.0),
                                        egui::Sense::click(),
                                    );
                                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                    if ui.is_rect_visible(rect) {
                                        let painter = ui.painter();
                                        let rounding = Rounding::same(crate::theme::RADIUS_CONTROL);
                                        if resp.hovered() {
                                            painter.rect_filled(rect, rounding, Theme::bg_hover());
                                        }
                                        if resp.has_focus() {
                                            crate::theme::paint_focus_ring(painter, rect, rounding);
                                        }
                                        painter.text(
                                            egui::pos2(rect.left() + 10.0, rect.center().y),
                                            egui::Align2::LEFT_CENTER,
                                            label,
                                            egui::FontId::proportional(11.0),
                                            if resp.hovered() {
                                                Theme::text_primary()
                                            } else {
                                                Theme::text_muted()
                                            },
                                        );
                                    }
                                    if resp.clicked() {
                                        view.show_all_tags = !view.show_all_tags;
                                    }
                                }
                            }

                            if !rail && !view.saved_searches.is_empty() {
                                ui.add_space(16.0);
                                ui.label(
                                    RichText::new(tr("GUARDADAS", "SAVED"))
                                        .size(9.5)
                                        .strong()
                                        .color(Theme::text_muted()),
                                );
                                ui.add_space(6.0);
                                let mut remove_saved = None;
                                for query in view.saved_searches.iter().take(6) {
                                    let width = ui.available_width();
                                    let (rect, resp) = ui.allocate_exact_size(
                                        Vec2::new(width, 28.0),
                                        egui::Sense::click(),
                                    );
                                    let resp = resp
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text(if crate::i18n::is_english() {
                                            format!("Search “{query}”")
                                        } else {
                                            format!("Buscar «{query}»")
                                        });
                                    let remove_rect = Rect::from_center_size(
                                        egui::pos2(rect.right() - 14.0, rect.center().y),
                                        Vec2::splat(18.0),
                                    );
                                    let remove_resp = ui
                                        .interact(
                                            remove_rect,
                                            ui.id().with(("remove_saved_search", query)),
                                            egui::Sense::click(),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text(tr(
                                            "Quitar búsqueda guardada",
                                            "Remove saved search",
                                        ));
                                    if ui.is_rect_visible(rect) {
                                        let painter = ui.painter();
                                        let hovered = resp.hovered() || remove_resp.hovered();
                                        if hovered {
                                            painter.rect_filled(
                                                rect,
                                                Rounding::same(crate::theme::RADIUS_SM),
                                                Theme::bg_hover(),
                                            );
                                        }
                                        if resp.has_focus() {
                                            crate::theme::paint_focus_ring(
                                                painter,
                                                rect,
                                                Rounding::same(crate::theme::RADIUS_SM),
                                            );
                                        }
                                        let text_color = if hovered {
                                            Theme::text_primary()
                                        } else {
                                            Theme::text_secondary()
                                        };
                                        painter.text(
                                            egui::pos2(rect.left() + 8.0, rect.center().y),
                                            egui::Align2::LEFT_CENTER,
                                            icons::BOOKMARK_SIMPLE,
                                            egui::FontId::proportional(12.0),
                                            text_color,
                                        );
                                        let shown = ellipsize_two_lines(query, 20);
                                        painter.text(
                                            egui::pos2(rect.left() + 26.0, rect.center().y),
                                            egui::Align2::LEFT_CENTER,
                                            shown,
                                            egui::FontId::proportional(11.5),
                                            text_color,
                                        );
                                        if hovered {
                                            painter.text(
                                                remove_rect.center(),
                                                egui::Align2::CENTER_CENTER,
                                                icons::X,
                                                egui::FontId::proportional(10.0),
                                                if remove_resp.hovered() {
                                                    Theme::danger()
                                                } else {
                                                    Theme::text_muted()
                                                },
                                            );
                                        }
                                    }
                                    if remove_resp.clicked() {
                                        remove_saved = Some(query.clone());
                                    } else if resp.clicked() {
                                        *action = Some(LibraryAction::DeepSearch(query.clone()));
                                    }
                                }
                                if let Some(query) = remove_saved {
                                    *action = Some(LibraryAction::RemoveSavedSearch(query));
                                }
                            }
                        });
                    });

                crate::theme::scroll_gutter(ui, |ui| {
                    ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                        ui.label(
                            RichText::new(concat!(env!("CARGO_PKG_VERSION"), " · win-x64"))
                                .size(10.0)
                                .color(Theme::text_muted()),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(tr(
                                "Local-first · sin telemetría",
                                "Local-first · no telemetry",
                            ))
                            .size(10.0)
                            .color(Theme::text_muted()),
                        );
                        if counts.indexing_total > counts.indexing_done {
                            ui.add_space(10.0);
                            let ratio = (counts.indexing_done as f32
                                / counts.indexing_total as f32)
                                .clamp(0.02, 1.0);
                            let bar_w = ui.available_width().max(40.0);
                            let (bar_rect, _) =
                                ui.allocate_exact_size(Vec2::new(bar_w, 3.0), egui::Sense::hover());
                            if ui.is_rect_visible(bar_rect) {
                                let painter = ui.painter();
                                painter.rect_filled(
                                    bar_rect,
                                    Rounding::same(crate::theme::RADIUS_PILL),
                                    Theme::bg_subtle(),
                                );
                                let fill_rect = Rect::from_min_size(
                                    bar_rect.min,
                                    Vec2::new(bar_rect.width() * ratio, bar_rect.height()),
                                );
                                painter.rect_filled(
                                    fill_rect,
                                    Rounding::same(crate::theme::RADIUS_PILL),
                                    Theme::accent(),
                                );
                            }
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(if crate::i18n::is_english() {
                                    format!(
                                        "Indexing text: {} of {}",
                                        counts.indexing_done, counts.indexing_total
                                    )
                                } else {
                                    format!(
                                        "Indexando texto: {} de {}",
                                        counts.indexing_done, counts.indexing_total
                                    )
                                })
                                .size(10.5)
                                .color(Theme::text_secondary()),
                            );
                        }
                    });
                });
            });
            crate::theme::paint_top_highlight(
                ui.painter(),
                panel.response.rect,
                crate::theme::RADIUS_PANEL,
            );
        });
}

fn sidebar_rail_item(
    ui: &mut egui::Ui,
    icon: &str,
    selected: bool,
    icon_color: Color32,
) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 34.0), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if selected || response.hovered() {
            let fill = if selected {
                Theme::accent_subtle()
            } else {
                Theme::bg_hover()
            };
            painter.rect_filled(rect, Rounding::same(crate::theme::RADIUS_CONTROL), fill);
        }
        if selected {
            painter.rect_filled(
                Rect::from_min_size(
                    egui::pos2(rect.left(), rect.top() + 8.0),
                    Vec2::new(3.0, rect.height() - 16.0),
                ),
                Rounding::same(crate::theme::RADIUS_XS),
                Theme::accent(),
            );
        }
        let color = if selected {
            Theme::accent_text()
        } else {
            icon_color
        };
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            icon,
            egui::FontId::proportional(15.0),
            color,
        );
        if response.has_focus() {
            crate::theme::paint_focus_ring(
                painter,
                rect,
                Rounding::same(crate::theme::RADIUS_CONTROL),
            );
        }
    }
    response
}

/// Recorta un texto por caracteres respetando UTF-8.
fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Árbol colapsable de carpetas importadas estilo explorador (`[library].roots`).
fn render_folders_section(
    ui: &mut egui::Ui,
    view: &mut LibraryView,
    folders: &[FolderNode],
    action: &mut Option<LibraryAction>,
) {
    const INDENT_STEP: f32 = 14.0;
    ui.add_space(22.0);
    ui.label(
        RichText::new(tr("CARPETAS", "FOLDERS"))
            .size(9.5)
            .strong()
            .color(Theme::text_muted()),
    );
    ui.add_space(6.0);

    let active_key = view
        .folder
        .as_deref()
        .map(woffices_core::normalize_folder_key);
    let mut hidden_below_depth: Option<usize> = None;

    for node in folders {
        if let Some(limit) = hidden_below_depth {
            if node.depth <= limit {
                hidden_below_depth = None;
            } else {
                continue;
            }
        }
        let key = woffices_core::normalize_folder_key(&node.path);
        let is_expanded = node.has_children && view.expanded_folders.contains(&key);
        let selected = active_key.as_deref() == Some(key.as_str());

        let width = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 28.0), egui::Sense::click());
        let resp = resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(&node.path);

        let x0 = rect.left() + 8.0;
        let indent = node.depth as f32 * INDENT_STEP;
        let base_x = x0 + indent;
        let chevron_rect = Rect::from_min_size(
            egui::pos2(base_x - 2.0, rect.top()),
            Vec2::new(18.0, rect.height()),
        );
        let chevron_resp = if node.has_children {
            Some(
                ui.interact(
                    chevron_rect,
                    ui.id().with(("folder_chevron", key.as_str())),
                    egui::Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand),
            )
        } else {
            None
        };

        if ui.is_rect_visible(rect) {
            let hovered =
                resp.hovered() || chevron_resp.as_ref().is_some_and(egui::Response::hovered);
            let painter = ui.painter();
            if selected || hovered {
                let fill = if selected {
                    Theme::accent_subtle()
                } else {
                    Theme::bg_hover()
                };
                painter.rect_filled(rect, Rounding::same(crate::theme::RADIUS_CONTROL), fill);
            }
            if selected {
                painter.rect_filled(
                    Rect::from_min_size(
                        egui::pos2(rect.left(), rect.top() + 6.0),
                        Vec2::new(3.0, rect.height() - 12.0),
                    ),
                    Rounding::same(crate::theme::RADIUS_XS),
                    Theme::accent(),
                );
            }
            if resp.has_focus() {
                crate::theme::paint_focus_ring(
                    painter,
                    rect,
                    Rounding::same(crate::theme::RADIUS_CONTROL),
                );
            }

            // Guías verticales discretas estilo VS Code Explorer.
            let guide_stroke = Stroke::new(1.0_f32, Theme::border_subtle());
            for col in 0..node.depth {
                let gx = x0 + 6.0 + col as f32 * INDENT_STEP;
                painter.line_segment(
                    [egui::pos2(gx, rect.top()), egui::pos2(gx, rect.bottom())],
                    guide_stroke,
                );
            }

            if let Some(ch_resp) = &chevron_resp {
                let glyph = if is_expanded {
                    icons::CARET_DOWN
                } else {
                    icons::CARET_RIGHT
                };
                let color = if ch_resp.hovered() {
                    Theme::text_primary()
                } else {
                    Theme::text_muted()
                };
                painter.text(
                    egui::pos2(base_x + 6.0, rect.center().y),
                    egui::Align2::CENTER_CENTER,
                    glyph,
                    egui::FontId::proportional(10.5),
                    color,
                );
            }

            let icon = if selected || is_expanded {
                icons::FOLDER_OPEN
            } else {
                icons::FOLDER
            };
            let text_color = if selected {
                Theme::text_primary()
            } else {
                Theme::text_secondary()
            };
            painter.text(
                egui::pos2(base_x + 17.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                icon,
                egui::FontId::proportional(13.0),
                if selected {
                    Theme::accent_text()
                } else {
                    text_color
                },
            );

            let count_galley = painter.layout_no_wrap(
                node.count.to_string(),
                egui::FontId::monospace(10.5),
                if selected {
                    Theme::accent_text()
                } else {
                    Theme::text_muted()
                },
            );
            let pill_w = (count_galley.size().x + 10.0).max(20.0);
            let pill_rect = Rect::from_center_size(
                egui::pos2(rect.right() - 6.0 - pill_w * 0.5, rect.center().y),
                Vec2::new(pill_w, 17.0),
            );
            painter.rect_filled(
                pill_rect,
                Rounding::same(crate::theme::RADIUS_PILL),
                if selected {
                    Theme::bg_card()
                } else {
                    Theme::bg_subtle()
                },
            );
            painter.galley(
                pill_rect.center() - count_galley.size() * 0.5,
                count_galley,
                Color32::WHITE,
            );

            let text_left = base_x + 35.0;
            let text_max_w = (pill_rect.left() - 6.0 - text_left).max(24.0);
            let max_chars = ((text_max_w / 6.6).floor() as usize).max(6);
            let shown = truncate_chars(&node.label, max_chars);
            painter.text(
                egui::pos2(text_left, rect.center().y),
                egui::Align2::LEFT_CENTER,
                shown,
                egui::FontId::proportional(12.0),
                text_color,
            );
        }

        let mut toggled_expand = false;
        if chevron_resp.is_some_and(|ch| ch.clicked())
            || (resp.double_clicked() && node.has_children)
        {
            toggled_expand = true;
        } else if resp.clicked() {
            if selected {
                view.folder = None;
            } else {
                view.folder = Some(node.path.clone());
                view.tag = None;
                view.status = None;
                view.only_scanned = false;
                view.filter = DocumentScope::All;
            }
        }

        resp.context_menu(|ui| {
            ui.set_min_width(224.0);
            ui.set_max_width(224.0);
            if crate::theme::context_menu_item(
                ui,
                icons::ARROW_SQUARE_OUT,
                tr("Abrir en el Explorador", "Open in Explorer"),
                None,
                true,
            ) {
                *action = Some(LibraryAction::RevealFolder(node.path.clone()));
                ui.close_menu();
            }
            if node.has_children {
                let (icon, label) = if is_expanded {
                    (icons::CARET_RIGHT, tr("Contraer", "Collapse"))
                } else {
                    (icons::CARET_DOWN, tr("Expandir", "Expand"))
                };
                if crate::theme::context_menu_item(ui, icon, label, None, true) {
                    toggled_expand = true;
                    ui.close_menu();
                }
            }
            if selected {
                crate::theme::hairline_divider_spaced(ui, 4.0);
                if crate::theme::context_menu_item(
                    ui,
                    icons::X,
                    tr("Quitar filtro", "Clear filter"),
                    None,
                    true,
                ) {
                    view.folder = None;
                    ui.close_menu();
                }
            }
        });

        if toggled_expand {
            if is_expanded {
                view.expanded_folders.remove(&key);
            } else {
                view.expanded_folders.insert(key);
            }
        }

        if node.has_children && !is_expanded {
            hidden_below_depth = Some(node.depth);
        }
    }
}

/// Elemento de la barra lateral: etiqueta a la izquierda, píldora de recuento a la derecha.
fn sidebar_row(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    count: usize,
    selected: bool,
    text_color: Color32,
) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 30.0), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let painter = ui.painter();
        if selected || hovered {
            let fill = if selected {
                Theme::accent_subtle()
            } else {
                Theme::bg_hover()
            };
            painter.rect_filled(rect, Rounding::same(crate::theme::RADIUS_CONTROL), fill);
        }
        if selected {
            painter.rect_filled(
                Rect::from_min_size(
                    egui::pos2(rect.left(), rect.top() + 7.0),
                    Vec2::new(3.0, rect.height() - 14.0),
                ),
                Rounding::same(crate::theme::RADIUS_XS),
                Theme::accent(),
            );
        }
        let text = if selected {
            Theme::text_primary()
        } else {
            text_color
        };
        painter.text(
            egui::pos2(rect.left() + 10.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            icon,
            egui::FontId::proportional(13.5),
            if selected { Theme::accent_text() } else { text },
        );
        painter.text(
            egui::pos2(rect.left() + 30.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(12.5),
            text,
        );

        let count_str = count.to_string();
        let count_galley = painter.layout_no_wrap(
            count_str,
            egui::FontId::monospace(10.5),
            if selected {
                Theme::accent_text()
            } else {
                Theme::text_muted()
            },
        );
        let pill_w = (count_galley.size().x + 10.0).max(20.0);
        let pill_rect = Rect::from_center_size(
            egui::pos2(rect.right() - 6.0 - pill_w * 0.5, rect.center().y),
            Vec2::new(pill_w, 17.0),
        );
        painter.rect_filled(
            pill_rect,
            Rounding::same(crate::theme::RADIUS_PILL),
            if selected {
                Theme::bg_card()
            } else {
                Theme::bg_subtle()
            },
        );
        painter.galley(
            pill_rect.center() - count_galley.size() * 0.5,
            count_galley,
            Color32::WHITE,
        );
        if response.has_focus() {
            crate::theme::paint_focus_ring(
                painter,
                rect,
                Rounding::same(crate::theme::RADIUS_CONTROL),
            );
        }
    }
    response
}
