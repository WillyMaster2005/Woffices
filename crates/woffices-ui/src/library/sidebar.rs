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
    let inner_margin = if rail {
        egui::Margin::symmetric(8.0, 12.0)
    } else {
        // Borde derecho estrecho + `scroll_gutter` en el contenido: la barra de
        // scroll se apoya en el divisor lateral y nunca pisa los contadores.
        egui::Margin {
            left: 10.0,
            right: 2.0,
            top: 10.0,
            bottom: 10.0,
        }
    };

    egui::SidePanel::left("library_sidebar")
        .resizable(false)
        .show_separator_line(false)
        .exact_width(panel_width)
        .frame(egui::Frame::none().fill(Theme::bg_canvas()))
        .show(ctx, |ui| {
            let full = ui.max_rect();
            egui::Frame::none()
                .inner_margin(inner_margin)
                .show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    ui.spacing_mut().item_spacing.y = 2.0;

                    if rail {
                        render_rail(ui, view, counts, narrow_window);
                        return;
                    }

                    crate::theme::scroll_gutter(ui, |ui| {
                        ui.horizontal(|ui| {
                            if view.show_brand {
                                if let Some(logo) = crate::logo::logo_texture(ui.ctx()) {
                                    ui.add(
                                        egui::Image::new(&logo)
                                            .fit_to_exact_size(Vec2::splat(30.0)),
                                    );
                                    ui.add_space(4.0);
                                }
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 1.0;
                                    ui.label(
                                        Theme::display_bold("Woffices", 18.0)
                                            .color(Theme::text_primary()),
                                    );
                                    ui.label(
                                        RichText::new(tr("Documentos", "Documents"))
                                            .size(10.0)
                                            .color(Theme::text_muted()),
                                    );
                                });
                            } else {
                                ui.add_space(6.0);
                                ui.label(sidebar_section_label(tr("Biblioteca", "Library")));
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let collapse_btn =
                                    crate::theme::ghost_button(ui, icons::SIDEBAR_SIMPLE, false);
                                if crate::theme::non_interactive_hover_text(
                                    collapse_btn,
                                    tr("Plegar a raíl de iconos", "Collapse to icon rail"),
                                )
                                .clicked()
                                {
                                    view.sidebar_collapsed = true;
                                }
                            });
                        });
                    });

                    ui.add_space(if view.show_brand { 14.0 } else { 8.0 });
                    let footer_reserve = if counts.indexing_total > counts.indexing_done {
                        44.0
                    } else {
                        0.0
                    };
                    let nav_height = (ui.available_height() - footer_reserve).max(60.0);
                    crate::scroll::smooth_scroll_show(
                        ui,
                        "library_sidebar_scroll",
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .max_height(nav_height),
                        |ui| {
                            crate::theme::scroll_gutter(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;

                                for scope in SCOPES {
                                    let selected = view.filter == scope
                                        && view.status.is_none()
                                        && !view.only_scanned
                                        && view.folder.is_none()
                                        && view.tag.is_none()
                                        && view.reading_list.is_none();
                                    if sidebar_row(
                                        ui,
                                        scope_icon(scope),
                                        scope_label(scope),
                                        counts.for_scope(scope),
                                        selected,
                                        Theme::text_secondary(),
                                        true,
                                    )
                                    .clicked()
                                    {
                                        apply_scope_filter(view, scope);
                                    }
                                }

                                crate::theme::hairline_divider_spaced(ui, 8.0);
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
                                    if sidebar_row(ui, icon, label, count, selected, color, true)
                                        .clicked()
                                    {
                                        apply_status_filter(view, status, selected);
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
                                    true,
                                )
                                .clicked()
                                {
                                    apply_scanned_filter(view);
                                }

                                if counts.duplicate_groups > 0 {
                                    let dup_resp = sidebar_row(
                                        ui,
                                        icons::COPY,
                                        tr("Duplicados", "Duplicates"),
                                        counts.duplicate_groups,
                                        false,
                                        Theme::warning(),
                                        true,
                                    );
                                    if crate::theme::non_interactive_hover_text(
                                        dup_resp,
                                        tr(
                                            "Comparar y resolver copias con idéntico hash BLAKE3",
                                            "Compare and resolve copies with identical BLAKE3 hash",
                                        ),
                                    )
                                    .clicked()
                                    {
                                        *action = Some(LibraryAction::OpenDuplicates);
                                    }
                                }

                                if !counts.folders.is_empty() {
                                    render_folders_section(ui, view, &counts.folders, action);
                                }

                                render_reading_lists_section(
                                    ui,
                                    view,
                                    &counts.reading_lists,
                                    action,
                                );

                                render_tags_section(ui, view, &counts.tags, action);

                                if !view.saved_searches.is_empty() {
                                    crate::theme::hairline_divider_spaced(ui, 8.0);
                                    ui.label(sidebar_section_label(tr("Guardadas", "Saved")));
                                    ui.add_space(4.0);
                                    let mut remove_saved = None;
                                    for query in view.saved_searches.iter().take(6) {
                                        let width = ui.available_width();
                                        let (rect, resp) = ui.allocate_exact_size(
                                            Vec2::new(width, 28.0),
                                            egui::Sense::click(),
                                        );
                                        let search_tip = if crate::i18n::is_english() {
                                            format!("Search “{query}”")
                                        } else {
                                            format!("Buscar «{query}»")
                                        };
                                        let resp = crate::theme::non_interactive_hover_text(
                                            resp.on_hover_cursor(egui::CursorIcon::PointingHand),
                                            &search_tip,
                                        );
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
                                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                                        let remove_resp = crate::theme::non_interactive_hover_text(
                                            remove_resp,
                                            tr("Quitar búsqueda guardada", "Remove saved search"),
                                        );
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
                                            let text_left = rect.left() + 26.0;
                                            let text_right = if hovered {
                                                remove_rect.left() - 4.0
                                            } else {
                                                rect.right() - 8.0
                                            };
                                            let galley = layout_ellipsized(
                                                painter,
                                                query,
                                                egui::FontId::proportional(11.5),
                                                text_color,
                                                (text_right - text_left).max(20.0),
                                            );
                                            painter.galley(
                                                egui::pos2(
                                                    text_left,
                                                    rect.center().y - galley.size().y * 0.5,
                                                ),
                                                galley,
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
                                            *action =
                                                Some(LibraryAction::DeepSearch(query.clone()));
                                        }
                                    }
                                    if let Some(query) = remove_saved {
                                        *action = Some(LibraryAction::RemoveSavedSearch(query));
                                    }
                                }
                            });
                        },
                    );

                    if counts.indexing_total > counts.indexing_done {
                        crate::theme::scroll_gutter(ui, |ui| {
                            ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                                let ratio = (counts.indexing_done as f32
                                    / counts.indexing_total as f32)
                                    .clamp(0.02, 1.0);
                                let bar_w = ui.available_width().max(40.0);
                                let (bar_rect, _) = ui.allocate_exact_size(
                                    Vec2::new(bar_w, 3.0),
                                    egui::Sense::hover(),
                                );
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
                            });
                        });
                    }
                });

            ui.painter().vline(
                full.right() - 0.5,
                full.y_range(),
                Stroke::new(1.0_f32, Theme::border_subtle()),
            );
        });
}

pub(super) fn apply_scope_filter(view: &mut LibraryView, scope: DocumentScope) {
    view.filter = scope;
    view.status = None;
    view.only_scanned = false;
    view.folder = None;
    view.tag = None;
    view.reading_list = None;
}

fn apply_status_filter(view: &mut LibraryView, status: DocumentStatus, already_selected: bool) {
    view.only_scanned = false;
    view.folder = None;
    view.tag = None;
    view.reading_list = None;
    view.status = if already_selected { None } else { Some(status) };
}

fn apply_scanned_filter(view: &mut LibraryView) {
    view.status = None;
    view.folder = None;
    view.tag = None;
    view.reading_list = None;
    view.only_scanned = !view.only_scanned;
}

fn apply_tag_filter(view: &mut LibraryView, tag: &str, already_selected: bool) {
    view.folder = None;
    view.status = None;
    view.only_scanned = false;
    view.reading_list = None;
    view.tag = if already_selected {
        None
    } else {
        Some(tag.to_owned())
    };
}

fn apply_reading_list_filter(view: &mut LibraryView, id: &str, already_selected: bool) {
    view.folder = None;
    view.tag = None;
    view.status = None;
    view.only_scanned = false;
    view.reading_list = if already_selected {
        None
    } else {
        Some(id.to_owned())
    };
}

fn render_reading_lists_section(
    ui: &mut egui::Ui,
    view: &mut LibraryView,
    lists: &[ReadingListSummary],
    action: &mut Option<LibraryAction>,
) {
    crate::theme::hairline_divider_spaced(ui, 8.0);
    ui.horizontal(|ui| {
        ui.label(sidebar_section_label(tr("Listas", "Lists")));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if sidebar_icon_action(
                ui,
                icons::PLUS,
                tr("Nueva lista de lectura", "New reading list"),
            ) {
                view.creating_reading_list = true;
                view.new_reading_list_input.clear();
                view.new_reading_list_focus = true;
            }
        });
    });
    ui.add_space(4.0);

    if view.creating_reading_list {
        let resp = ui
            .scope(|ui| {
                let visuals = ui.visuals_mut();
                visuals.extreme_bg_color = Theme::bg_subtle();
                visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Theme::accent());
                visuals.widgets.inactive.rounding = Rounding::same(crate::theme::RADIUS_CONTROL);
                visuals.widgets.active.rounding = Rounding::same(crate::theme::RADIUS_CONTROL);
                ui.add(
                    egui::TextEdit::singleline(&mut view.new_reading_list_input)
                        .id(ui.id().with("new_reading_list_input"))
                        .hint_text(tr("Nombre de la lista…", "List name…"))
                        .margin(egui::Margin::symmetric(8.0, 5.0))
                        .desired_width(ui.available_width()),
                )
            })
            .inner;
        if view.new_reading_list_focus {
            resp.request_focus();
            view.new_reading_list_focus = false;
        }
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
        if esc {
            view.creating_reading_list = false;
            view.new_reading_list_input.clear();
        } else if enter || resp.lost_focus() {
            let name = view.new_reading_list_input.trim().to_owned();
            if enter && !name.is_empty() {
                *action = Some(LibraryAction::CreateReadingList(name));
            }
            view.creating_reading_list = false;
            view.new_reading_list_input.clear();
        }
    }

    if lists.is_empty() && !view.creating_reading_list {
        ui.label(
            RichText::new(tr("Sin listas aún", "No lists yet"))
                .size(10.5)
                .color(Theme::text_muted()),
        );
        return;
    }

    for list in lists {
        if view.renaming_reading_list.as_deref() == Some(list.id.as_str()) {
            let resp = ui
                .scope(|ui| {
                    let visuals = ui.visuals_mut();
                    visuals.extreme_bg_color = Theme::bg_subtle();
                    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Theme::accent());
                    visuals.widgets.inactive.rounding =
                        Rounding::same(crate::theme::RADIUS_CONTROL);
                    visuals.widgets.active.rounding = Rounding::same(crate::theme::RADIUS_CONTROL);
                    ui.add(
                        egui::TextEdit::singleline(&mut view.rename_reading_list_input)
                            .id(ui.id().with(("rename_reading_list_input", &list.id)))
                            .margin(egui::Margin::symmetric(8.0, 5.0))
                            .desired_width(ui.available_width()),
                    )
                })
                .inner;
            if view.rename_reading_list_focus {
                resp.request_focus();
                view.rename_reading_list_focus = false;
            }
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
            if esc {
                view.renaming_reading_list = None;
            } else if resp.lost_focus() || enter {
                let next = view.rename_reading_list_input.trim().to_owned();
                if enter && !next.is_empty() && next != list.name {
                    *action = Some(LibraryAction::RenameReadingList {
                        id: list.id.clone(),
                        name: next,
                    });
                }
                view.renaming_reading_list = None;
            }
            continue;
        }
        let selected = view.reading_list.as_deref() == Some(list.id.as_str());
        let badge: std::borrow::Cow<'static, str> = if list.total > 0 {
            std::borrow::Cow::Owned(format!("{}/{}", list.read_count, list.total))
        } else {
            std::borrow::Cow::Borrowed("0")
        };
        let tip: std::borrow::Cow<'static, str> = if list.total == 0 {
            std::borrow::Cow::Borrowed(tr("Lista vacía", "Empty list"))
        } else if crate::i18n::is_english() {
            std::borrow::Cow::Owned(format!(
                "{} / {} read · {}% · {} pages left",
                list.read_count,
                list.total,
                list.progress_percent(),
                list.pages_remaining
            ))
        } else {
            std::borrow::Cow::Owned(format!(
                "{} / {} leídos · {} % · {} pág. restantes",
                list.read_count,
                list.total,
                list.progress_percent(),
                list.pages_remaining
            ))
        };
        let resp = sidebar_row_badge(
            ui,
            icons::LIST_NUMBERS,
            &list.name,
            &badge,
            selected,
            Theme::text_secondary(),
            list.total == 0,
        );
        let resp = crate::theme::non_interactive_hover_text(resp, &tip);
        if resp.clicked() {
            apply_reading_list_filter(view, &list.id, selected);
        }
        resp.context_menu(|ui| {
            ui.set_min_width(224.0);
            ui.set_max_width(224.0);
            if list.total > 0
                && crate::theme::context_menu_item(
                    ui,
                    icons::PLAY,
                    tr("Continuar lista", "Continue list"),
                    None,
                    true,
                )
            {
                *action = Some(LibraryAction::ContinueReadingList(list.id.clone()));
                ui.close_menu();
            }
            if list.total > 0
                && crate::theme::context_menu_item(
                    ui,
                    icons::SQUARES_FOUR,
                    tr("Abrir en pestañas", "Open in tabs"),
                    None,
                    true,
                )
            {
                *action = Some(LibraryAction::OpenReadingListInTabs(list.id.clone()));
                ui.close_menu();
            }
            if crate::theme::context_menu_item(
                ui,
                icons::PENCIL_SIMPLE,
                tr("Renombrar lista", "Rename list"),
                None,
                true,
            ) {
                view.renaming_reading_list = Some(list.id.clone());
                view.rename_reading_list_input.clone_from(&list.name);
                view.rename_reading_list_focus = true;
                ui.close_menu();
            }
            crate::theme::hairline_divider_spaced(ui, 4.0);
            if crate::theme::context_menu_item(
                ui,
                icons::X,
                tr("Eliminar lista", "Delete list"),
                None,
                true,
            ) {
                *action = Some(LibraryAction::DeleteReadingList(list.id.clone()));
                ui.close_menu();
            }
        });
    }
}

fn render_tags_section(
    ui: &mut egui::Ui,
    view: &mut LibraryView,
    tags: &[(String, usize)],
    action: &mut Option<LibraryAction>,
) {
    crate::theme::hairline_divider_spaced(ui, 8.0);
    ui.horizontal(|ui| {
        ui.label(sidebar_section_label(tr("Etiquetas", "Tags")));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if sidebar_icon_action(ui, icons::PLUS, tr("Nueva etiqueta", "New tag")) {
                view.creating_tag = true;
                view.new_tag_input.clear();
                view.new_tag_focus = true;
            }
        });
    });
    ui.add_space(4.0);

    if view.creating_tag {
        let resp = ui
            .scope(|ui| {
                let visuals = ui.visuals_mut();
                visuals.extreme_bg_color = Theme::bg_subtle();
                visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Theme::accent());
                visuals.widgets.inactive.rounding = Rounding::same(crate::theme::RADIUS_CONTROL);
                visuals.widgets.active.rounding = Rounding::same(crate::theme::RADIUS_CONTROL);
                ui.add(
                    egui::TextEdit::singleline(&mut view.new_tag_input)
                        .id(ui.id().with("new_tag_input"))
                        .hint_text(tr("Nombre de etiqueta…", "Tag name…"))
                        .margin(egui::Margin::symmetric(8.0, 5.0))
                        .desired_width(ui.available_width()),
                )
            })
            .inner;
        if view.new_tag_focus {
            resp.request_focus();
            view.new_tag_focus = false;
        }
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
        if esc {
            view.creating_tag = false;
            view.new_tag_input.clear();
        } else if enter || resp.lost_focus() {
            let name = view.new_tag_input.trim().to_owned();
            if enter && !name.is_empty() {
                *action = Some(LibraryAction::CreateTag(name));
            }
            view.creating_tag = false;
            view.new_tag_input.clear();
        }
    }

    if tags.is_empty() && !view.creating_tag {
        ui.label(
            RichText::new(tr("Sin etiquetas aún", "No tags yet"))
                .size(10.5)
                .color(Theme::text_muted()),
        );
        return;
    }

    let limit = if view.show_all_tags {
        tags.len()
    } else {
        TAGS_VISIBLE.min(tags.len())
    };
    for (tag, count) in tags.iter().take(limit) {
        let is_renaming = view.renaming_tag.as_deref() == Some(tag.as_str());
        if is_renaming {
            let response = ui
                .scope(|ui| {
                    let visuals = ui.visuals_mut();
                    visuals.extreme_bg_color = Theme::bg_subtle();
                    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Theme::accent());
                    visuals.widgets.inactive.rounding =
                        Rounding::same(crate::theme::RADIUS_CONTROL);
                    visuals.widgets.active.rounding = Rounding::same(crate::theme::RADIUS_CONTROL);
                    ui.add(
                        egui::TextEdit::singleline(&mut view.rename_tag_input)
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
            false,
        );
        if resp.clicked() {
            apply_tag_filter(view, tag, selected);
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
    if tags.len() > TAGS_VISIBLE {
        let label: std::borrow::Cow<'static, str> = if view.show_all_tags {
            std::borrow::Cow::Borrowed(tr("Ver menos", "Show less"))
        } else if crate::i18n::is_english() {
            std::borrow::Cow::Owned(format!("Show {} more", tags.len() - TAGS_VISIBLE))
        } else {
            std::borrow::Cow::Owned(format!("Ver {} más", tags.len() - TAGS_VISIBLE))
        };
        let width = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 24.0), egui::Sense::click());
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

/// Dibuja la barra vertical de selección dentro de una fila redondeada.
fn paint_active_indicator(painter: &egui::Painter, rect: Rect, pad_y: f32) {
    painter.rect_filled(
        Rect::from_min_size(
            egui::pos2(rect.left() + 2.0, rect.top() + pad_y),
            Vec2::new(2.5, (rect.height() - pad_y * 2.0).max(6.0)),
        ),
        Rounding::same(crate::theme::RADIUS_PILL),
        Theme::accent(),
    );
}

/// Maqueta texto en una sola línea truncando por ancho real en píxeles.
fn layout_ellipsized(
    painter: &egui::Painter,
    text: &str,
    font_id: egui::FontId,
    color: Color32,
    max_width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font_id, color);
    job.wrap = egui::text::TextWrapping {
        max_width: max_width.max(8.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    painter.layout_job(job)
}

/// Etiqueta discreta en minúsculas para subsecciones de la barra lateral.
fn sidebar_section_label(text: &str) -> RichText {
    Theme::semibold(text, 11.0).color(Theme::text_muted())
}

/// Botón cuadrado discreto para acciones secundarias del sidebar (`+`).
fn sidebar_icon_action(ui: &mut egui::Ui, icon: &str, tooltip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), egui::Sense::click());
    let resp = crate::theme::non_interactive_hover_text(
        resp.on_hover_cursor(egui::CursorIcon::PointingHand),
        tooltip,
    );
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let rounding = Rounding::same(crate::theme::RADIUS_SM);
        if resp.hovered() {
            painter.rect_filled(rect, rounding, Theme::bg_hover());
        }
        if resp.has_focus() {
            crate::theme::paint_focus_ring(painter, rect, rounding);
        }
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            icon,
            egui::FontId::proportional(12.5),
            if resp.hovered() {
                Theme::text_primary()
            } else {
                Theme::text_muted()
            },
        );
    }
    resp.clicked()
}

fn render_rail(
    ui: &mut egui::Ui,
    view: &mut LibraryView,
    counts: &LibraryCounts,
    narrow_window: bool,
) {
    if view.show_brand {
        ui.vertical_centered(|ui| {
            if let Some(logo) = crate::logo::logo_texture(ui.ctx()) {
                ui.add(egui::Image::new(&logo).fit_to_exact_size(Vec2::splat(30.0)));
            }
        });
        if !narrow_window {
            ui.add_space(6.0);
        }
    }
    if !narrow_window {
        let expand_resp = sidebar_rail_item(
            ui,
            icons::SIDEBAR_SIMPLE,
            false,
            Theme::text_secondary(),
            None,
        );
        if crate::theme::non_interactive_hover_text(
            expand_resp,
            tr("Expandir barra lateral", "Expand sidebar"),
        )
        .clicked()
        {
            view.sidebar_collapsed = false;
        }
    }
    ui.add_space(12.0);
    for scope in SCOPES {
        let selected = view.filter == scope
            && view.status.is_none()
            && !view.only_scanned
            && view.folder.is_none()
            && view.tag.is_none();
        let tip = format!("{} ({})", scope_label(scope), counts.for_scope(scope));
        let scope_resp = sidebar_rail_item(
            ui,
            scope_icon(scope),
            selected,
            Theme::text_secondary(),
            None,
        );
        if crate::theme::non_interactive_hover_text(scope_resp, &tip).clicked() {
            apply_scope_filter(view, scope);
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
        let badge = (count > 0).then_some((count, Theme::danger()));
        let status_tip = format!("{label} ({count})");
        let status_resp = sidebar_rail_item(ui, icon, selected, color, badge);
        if crate::theme::non_interactive_hover_text(status_resp, &status_tip).clicked() {
            apply_status_filter(view, status, selected);
        }
    }
    let scanned_color = if counts.scanned > 0 {
        Theme::warning()
    } else {
        Theme::text_muted()
    };
    let scanned_badge = (counts.scanned > 0).then_some((counts.scanned, Theme::warning()));
    let scanned_tip = format!("{} ({})", tr("Sin texto", "No text"), counts.scanned);
    let scanned_resp = sidebar_rail_item(
        ui,
        icons::FILE_TEXT,
        view.only_scanned,
        scanned_color,
        scanned_badge,
    );
    if crate::theme::non_interactive_hover_text(scanned_resp, &scanned_tip).clicked() {
        apply_scanned_filter(view);
    }

    if counts.duplicate_groups > 0 {
        let dup_tip = format!(
            "{} ({})",
            tr("Duplicados", "Duplicates"),
            counts.duplicate_groups
        );
        let dup_resp = sidebar_rail_item(
            ui,
            icons::COPY,
            false,
            Theme::warning(),
            Some((counts.duplicate_groups, Theme::warning())),
        );
        if crate::theme::non_interactive_hover_text(dup_resp, &dup_tip).clicked() && !narrow_window
        {
            view.sidebar_collapsed = false;
        }
    }

    let has_folder = !counts.folders.is_empty() || view.folder.is_some();
    let has_tag = !counts.tags.is_empty() || view.tag.is_some();
    if has_folder || has_tag {
        crate::theme::hairline_divider_spaced(ui, 6.0);
        if has_folder {
            let active = view.folder.is_some();
            let tip: std::borrow::Cow<'_, str> = match view.folder.as_deref() {
                Some(path) if narrow_window => {
                    std::borrow::Cow::Owned(format!("{}: {path}", tr("Carpeta", "Folder")))
                }
                Some(path) => std::borrow::Cow::Owned(format!(
                    "{}: {path} — {}",
                    tr("Carpeta activa", "Active folder"),
                    tr("clic para expandir", "click to expand")
                )),
                None if narrow_window => std::borrow::Cow::Borrowed(tr("Carpetas", "Folders")),
                None => std::borrow::Cow::Borrowed(tr(
                    "Carpetas (clic para expandir)",
                    "Folders (click to expand)",
                )),
            };
            let folder_resp =
                sidebar_rail_item(ui, icons::FOLDER, active, Theme::text_secondary(), None);
            if crate::theme::non_interactive_hover_text(folder_resp, tip.as_ref()).clicked()
                && !narrow_window
            {
                view.sidebar_collapsed = false;
            }
        }
        if has_tag {
            let active = view.tag.is_some();
            let tip: std::borrow::Cow<'_, str> = match view.tag.as_deref() {
                Some(tag) if narrow_window => {
                    std::borrow::Cow::Owned(format!("{}: {tag}", tr("Etiqueta", "Tag")))
                }
                Some(tag) => std::borrow::Cow::Owned(format!(
                    "{}: {tag} — {}",
                    tr("Etiqueta activa", "Active tag"),
                    tr("clic para expandir", "click to expand")
                )),
                None if narrow_window => std::borrow::Cow::Borrowed(tr("Etiquetas", "Tags")),
                None => std::borrow::Cow::Borrowed(tr(
                    "Etiquetas (clic para expandir)",
                    "Tags (click to expand)",
                )),
            };
            let tag_resp = sidebar_rail_item(ui, icons::TAG, active, Theme::text_secondary(), None);
            if crate::theme::non_interactive_hover_text(tag_resp, tip.as_ref()).clicked()
                && !narrow_window
            {
                view.sidebar_collapsed = false;
            }
        }
    }

    if counts.indexing_total > counts.indexing_done {
        ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
            let ratio =
                (counts.indexing_done as f32 / counts.indexing_total as f32).clamp(0.05, 1.0);
            let bar_w = (ui.available_width() - 4.0).max(20.0);
            let (bar_rect, bar_resp) =
                ui.allocate_exact_size(Vec2::new(bar_w, 3.0), egui::Sense::hover());
            let tip = if crate::i18n::is_english() {
                format!(
                    "Indexing text: {} of {}",
                    counts.indexing_done, counts.indexing_total
                )
            } else {
                format!(
                    "Indexando texto: {} de {}",
                    counts.indexing_done, counts.indexing_total
                )
            };
            crate::theme::non_interactive_hover_text(bar_resp, &tip);
            if ui.is_rect_visible(bar_rect) {
                let painter = ui.painter();
                painter.rect_filled(
                    bar_rect,
                    Rounding::same(crate::theme::RADIUS_PILL),
                    Theme::bg_subtle(),
                );
                painter.rect_filled(
                    Rect::from_min_size(
                        bar_rect.min,
                        Vec2::new(bar_rect.width() * ratio, bar_rect.height()),
                    ),
                    Rounding::same(crate::theme::RADIUS_PILL),
                    Theme::accent(),
                );
            }
        });
    }
}

fn sidebar_rail_item(
    ui: &mut egui::Ui,
    icon: &str,
    selected: bool,
    icon_color: Color32,
    badge: Option<(usize, Color32)>,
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
            paint_active_indicator(painter, rect, 8.0);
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
        if let Some((count, badge_color)) = badge {
            let label: std::borrow::Cow<'static, str> = if count > 99 {
                std::borrow::Cow::Borrowed("99+")
            } else {
                std::borrow::Cow::Owned(count.to_string())
            };
            let galley =
                painter.layout_no_wrap(label.into_owned(), Theme::semibold_font(9.0), badge_color);
            let pill_w = (galley.size().x + 6.0).max(14.0);
            let pill_rect = Rect::from_center_size(
                egui::pos2(rect.right() - 6.0, rect.top() + 7.0),
                Vec2::new(pill_w, 13.0),
            );
            painter.rect_filled(
                pill_rect,
                Rounding::same(crate::theme::RADIUS_PILL),
                Theme::bg_card(),
            );
            painter.rect_stroke(
                pill_rect,
                Rounding::same(crate::theme::RADIUS_PILL),
                Stroke::new(1.0_f32, badge_color.gamma_multiply(0.75)),
            );
            painter.galley(
                pill_rect.center() - galley.size() * 0.5,
                galley,
                badge_color,
            );
        }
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

/// Árbol colapsable de carpetas importadas estilo explorador (`[library].roots`).
fn render_folders_section(
    ui: &mut egui::Ui,
    view: &mut LibraryView,
    folders: &[FolderNode],
    action: &mut Option<LibraryAction>,
) {
    const INDENT_STEP: f32 = 14.0;
    crate::theme::hairline_divider_spaced(ui, 8.0);
    ui.label(sidebar_section_label(tr("Carpetas", "Folders")));
    ui.add_space(4.0);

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
        let resp = crate::theme::non_interactive_hover_text(
            resp.on_hover_cursor(egui::CursorIcon::PointingHand),
            &node.path,
        );

        let x0 = rect.left() + 4.0;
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
                paint_active_indicator(painter, rect, 7.0);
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
                egui::pos2(base_x + 15.0, rect.center().y),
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
                if selected {
                    Theme::accent_text()
                } else {
                    Theme::text_muted()
                },
            );

            let text_left = base_x + 32.0;
            let text_max_w = (pill_rect.left() - 6.0 - text_left).max(20.0);
            let text_size = if node.depth == 0 { 12.5 } else { 12.0 };
            let font_id = if selected {
                Theme::semibold_font(text_size)
            } else {
                egui::FontId::proportional(text_size)
            };
            let galley = layout_ellipsized(painter, &node.label, font_id, text_color, text_max_w);
            painter.galley(
                egui::pos2(text_left, rect.center().y - galley.size().y * 0.5),
                galley,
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
                view.reading_list = None;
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
    dim_zero: bool,
) -> egui::Response {
    let badge = count.to_string();
    sidebar_row_badge(
        ui,
        icon,
        label,
        &badge,
        selected,
        text_color,
        dim_zero && count == 0,
    )
}

fn sidebar_row_badge(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    badge: &str,
    selected: bool,
    text_color: Color32,
    quiet_zero: bool,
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
            paint_active_indicator(painter, rect, 7.5);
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

        let hide_zero = quiet_zero && !selected;
        let text_left = rect.left() + 30.0;
        let text_max_w = if hide_zero {
            (rect.right() - 8.0 - text_left).max(20.0)
        } else {
            let count_color = if selected {
                Theme::accent_text()
            } else {
                Theme::text_muted()
            };
            let count_galley = painter.layout_no_wrap(
                badge.to_owned(),
                egui::FontId::monospace(10.5),
                count_color,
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
                count_color,
            );
            (pill_rect.left() - 6.0 - text_left).max(20.0)
        };
        let font_id = if selected {
            Theme::semibold_font(12.5)
        } else {
            egui::FontId::proportional(12.5)
        };
        let label_galley = layout_ellipsized(painter, label, font_id, text, text_max_w);
        painter.galley(
            egui::pos2(text_left, rect.center().y - label_galley.size().y * 0.5),
            label_galley,
            text,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidebar_filter_helpers_clear_conflicting_filters() {
        let mut view = LibraryView {
            tag: Some("Contrato".to_owned()),
            folder: Some(r"C:\docs".to_owned()),
            only_scanned: true,
            ..LibraryView::default()
        };
        apply_status_filter(&mut view, DocumentStatus::Failed, false);
        assert_eq!(view.status, Some(DocumentStatus::Failed));
        assert!(view.tag.is_none());
        assert!(view.folder.is_none());
        assert!(!view.only_scanned);

        view.tag = Some("Factura".to_owned());
        view.folder = Some(r"C:\docs".to_owned());
        apply_scanned_filter(&mut view);
        assert!(view.only_scanned);
        assert!(view.status.is_none());
        assert!(view.folder.is_none());
        assert!(view.tag.is_none());

        view.folder = Some(r"C:\docs".to_owned());
        view.status = Some(DocumentStatus::Missing);
        view.only_scanned = true;
        apply_tag_filter(&mut view, "Manual", false);
        assert_eq!(view.tag.as_deref(), Some("Manual"));
        assert!(view.folder.is_none());
        assert!(view.status.is_none());
        assert!(!view.only_scanned);

        apply_scope_filter(&mut view, DocumentScope::Favorites);
        assert_eq!(view.filter, DocumentScope::Favorites);
        assert!(view.tag.is_none());
        assert!(view.folder.is_none());
        assert!(view.status.is_none());
        assert!(!view.only_scanned);
    }

    #[test]
    fn collapsed_rail_shows_status_badge_and_indexing_bar() {
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let mut view = LibraryView {
            sidebar_collapsed: true,
            folder: Some(r"C:\docs".to_owned()),
            ..LibraryView::default()
        };
        let counts = LibraryCounts {
            all: 10,
            scanned: 3,
            indexing_done: 4,
            indexing_total: 10,
            tags: vec![("Manual".to_owned(), 2)],
            ..LibraryCounts::default()
        };
        let mut action = None;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                Vec2::new(1200.0, 800.0),
            )),
            ..egui::RawInput::default()
        };
        let output = ctx.run(input, |ctx| {
            render_sidebar(ctx, &mut view, &counts, &mut action);
        });
        let texts: Vec<&str> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.job.text.as_str()),
                _ => None,
            })
            .collect();
        assert!(
            texts.contains(&"3"),
            "faltó el badge numérico «3» en el raíl: {texts:?}"
        );
    }

    #[test]
    fn tags_section_renders_when_empty_and_emits_create_tag_on_enter() {
        crate::i18n::set_locale(crate::i18n::Locale::Es);
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let mut view = LibraryView::default();
        let counts = LibraryCounts::default();
        let mut action = None;
        let input = |events: Vec<egui::Event>| egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                Vec2::new(1200.0, 800.0),
            )),
            events,
            ..egui::RawInput::default()
        };

        let out = ctx.run(input(vec![]), |ctx| {
            render_sidebar(ctx, &mut view, &counts, &mut action);
        });
        let texts: Vec<&str> = out
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                _ => None,
            })
            .collect();
        assert!(texts.contains(&"Etiquetas"));
        assert!(texts.contains(&"Sin etiquetas aún"));

        view.creating_tag = true;
        view.new_tag_focus = true;
        let _ = ctx.run(input(vec![]), |ctx| {
            render_sidebar(ctx, &mut view, &counts, &mut action);
        });
        let _ = ctx.run(
            input(vec![
                egui::Event::Text("Estudio".to_owned()),
                egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ]),
            |ctx| {
                render_sidebar(ctx, &mut view, &counts, &mut action);
            },
        );
        assert_eq!(action, Some(LibraryAction::CreateTag("Estudio".to_owned())));
        assert!(!view.creating_tag);
    }
}
