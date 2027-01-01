use super::*;

/// Panel lateral derecho de detalles del documento seleccionado (368 px).
///
/// Muestra lo que ya está en el catálogo y las acciones básicas. Copiar la ruta
/// lo hace la propia vista; abrir y cambiar el favorito se delegan al anfitrión.
pub(super) fn render_details(
    ctx: &egui::Context,
    view: &mut LibraryView,
    documents: &[LibraryDocument],
    available_tags: &[(String, usize)],
    reading_lists: &[ReadingListSummary],
    thumbnails: &rustc_hash::FxHashMap<String, egui::TextureId>,
    action: &mut Option<LibraryAction>,
) {
    // Un documento puede desaparecer de la lista por un filtro o por la
    // reconciliación: los identificadores que ya no se ven se descartan.
    if view.selection.len() > 4 && documents.len() > 8 {
        let visible_ids: std::collections::HashSet<&str> =
            documents.iter().map(|doc| doc.id.as_str()).collect();
        view.selection
            .retain(|id| visible_ids.contains(id.as_str()));
    } else {
        view.selection
            .retain(|id| documents.iter().any(|doc| &doc.id == id));
    }
    if view.selection.is_empty() {
        return;
    }
    if view.selection.len() > 1 {
        render_bulk_details(ctx, view, documents, available_tags, reading_lists, action);
        return;
    }
    let selected_id = view.selection[0].clone();
    let Some(selected) = documents.iter().find(|doc| doc.id == selected_id) else {
        return;
    };

    let mut close = false;
    show_details_panel(ctx, |ui| {
        crate::theme::scroll_gutter(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    Theme::semibold(tr("Detalles", "Details"), 12.0).color(Theme::text_primary()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if crate::theme::close_icon_button(
                        ui,
                        tr("Cerrar los detalles", "Close details"),
                    ) {
                        close = true;
                    }
                    let ql_tip = tr("Vista rápida (Espacio)", "Quick Look (Space)");
                    let ql_btn = crate::theme::ghost_button(ui, icons::EYE, false);
                    ql_btn.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, ql_tip)
                    });
                    if crate::theme::non_interactive_hover_text(ql_btn, ql_tip).clicked() {
                        *action = Some(LibraryAction::QuickLook(selected.id.clone()));
                    }
                });
            });
        });

        ui.add_space(6.0);

        // La ventana puede ser baja: el contenido se desplaza dentro de la tarjeta.
        crate::scroll::smooth_scroll_show(
            ui,
            "library_details_scroll",
            egui::ScrollArea::vertical().auto_shrink([false, false]),
            |ui| {
                crate::theme::scroll_gutter(ui, |ui| {
                    let content_width = ui.available_width().max(180.0);
                    ui.add_space(6.0);

                    // Cabecera editorial compacta: portada con sombra sutil + título,
                    // autor y estado en pastilla (color + icono + texto).
                    let cover_width = 88.0_f32;
                    let cover_slot = Vec2::new(cover_width, cover_width * COVER_RATIO);
                    let selected_thumb = thumbnails.get(&selected.id).copied();
                    let cover_size = selected_thumb
                        .and_then(|id| super::texture_size(ui.ctx(), id))
                        .map_or(cover_slot, |size| {
                            super::fit_cover_rect(
                                Rect::from_min_size(egui::Pos2::ZERO, cover_slot),
                                size,
                                false,
                            )
                            .size()
                        });
                    let cover_rounding = Rounding::same(crate::theme::RADIUS_SM);
                    let text_width = (content_width - cover_size.x - 14.0).max(120.0);
                    let cover_shadow = Theme::shadow_color(34, 130);

                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 14.0;
                        egui::Frame::none()
                            .fill(Theme::bg_card())
                            .rounding(cover_rounding)
                            .shadow(egui::Shadow {
                                offset: egui::vec2(0.0, 4.0),
                                blur: 12.0,
                                spread: 0.0,
                                color: cover_shadow,
                            })
                            .show(ui, |ui| {
                                let (cover, _) =
                                    ui.allocate_exact_size(cover_size, egui::Sense::hover());
                                paint_cover_or_thumbnail(
                                    ui.painter(),
                                    cover,
                                    cover_rounding,
                                    &selected.id,
                                    6.0,
                                    selected_thumb,
                                );
                            });

                        ui.allocate_ui_with_layout(
                            Vec2::new(text_width, cover_size.y),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_max_width(text_width);
                                ui.add(
                                    egui::Label::new(
                                        Theme::display_bold(
                                            crate::display::clean_display_title(&selected.title),
                                            17.5,
                                        )
                                        .color(Theme::text_primary()),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(4.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(
                                            crate::display::clean_display_author(
                                                selected.author.as_deref(),
                                            )
                                            .unwrap_or_else(|| tr("Sin autor", "Unknown author")),
                                        )
                                        .size(12.0)
                                        .color(Theme::text_secondary()),
                                    )
                                    .wrap(),
                                );
                                // Estado silencioso cuando está sano (`Ready`); solo
                                // muestra pastilla si hay alerta, «Sin texto» o «Leído».
                                if selected.status != DocumentStatus::Ready
                                    || selected.scanned
                                    || selected.read
                                    || selected.text_source == TextSource::Ocr
                                {
                                    ui.add_space(10.0);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                        if selected.status != DocumentStatus::Ready {
                                            let (status_color, status_icon, status_text) =
                                                status_badge(selected.status);
                                            crate::theme::semantic_pill(
                                                ui,
                                                status_icon,
                                                status_text,
                                                status_color,
                                            );
                                        }
                                        if selected.scanned {
                                            crate::theme::semantic_pill(
                                                ui,
                                                icons::WARNING,
                                                tr("Sin texto", "No text"),
                                                Theme::warning(),
                                            );
                                        } else if selected.text_source == TextSource::Ocr {
                                            crate::theme::semantic_pill(
                                                ui,
                                                icons::FILE_TEXT,
                                                "OCR",
                                                Theme::accent_text(),
                                            );
                                            let tooltip = ocr_badge_tooltip(selected);
                                            ui.label(
                                                RichText::new(icons::INFO)
                                                    .size(11.0)
                                                    .color(Theme::text_muted()),
                                            )
                                            .on_hover_text(tooltip);
                                        }
                                        if selected.read {
                                            crate::theme::semantic_pill(
                                                ui,
                                                icons::CHECK,
                                                tr("Leído", "Read"),
                                                Theme::success(),
                                            );
                                        }
                                    });
                                }
                            },
                        );
                    });

                    // Antes de abrir, el panel indica el progreso y en qué página se
                    // quedó la lectura. Se limita al total conocido; la página 1 no
                    // aporta contexto adicional.
                    let continue_page = selected
                        .reading_page
                        .map(|page| page.min(selected.page_count.max(1)))
                        .filter(|page| *page > 1);
                    if let Some(page) = continue_page {
                        ui.add_space(14.0);
                        let total = selected.page_count.max(1);
                        let ratio = (page as f32 / total as f32).clamp(0.0, 1.0);
                        let percent = (ratio * 100.0).round() as u32;
                        let progress_inner_w = (content_width - 24.0).max(120.0);
                        egui::Frame::none()
                            .fill(Theme::bg_subtle())
                            .rounding(Rounding::same(crate::theme::RADIUS_CONTROL))
                            .inner_margin(egui::Margin::symmetric(12.0, 10.0))
                            .show(ui, |ui| {
                                ui.set_min_width(progress_inner_w);
                                ui.set_max_width(progress_inner_w);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(tr(
                                            "Progreso de lectura",
                                            "Reading progress",
                                        ))
                                        .size(11.0)
                                        .color(Theme::text_secondary()),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(
                                            RichText::new(format!("{percent}%"))
                                                .size(11.0)
                                                .monospace()
                                                .color(Theme::text_muted()),
                                        );
                                    });
                                });
                                ui.add_space(7.0);
                                let (bar_rect, _) = ui.allocate_exact_size(
                                    Vec2::new(progress_inner_w, 4.0),
                                    egui::Sense::hover(),
                                );
                                let track_rounding = Rounding::same(crate::theme::RADIUS_PILL);
                                ui.painter().rect_filled(
                                    bar_rect,
                                    track_rounding,
                                    Theme::border_subtle(),
                                );
                                let fill_rect = Rect::from_min_size(
                                    bar_rect.min,
                                    Vec2::new(
                                        (bar_rect.width() * ratio).max(4.0),
                                        bar_rect.height(),
                                    ),
                                );
                                ui.painter().rect_filled(
                                    fill_rect,
                                    track_rounding,
                                    Theme::accent(),
                                );
                            });
                    }

                    ui.add_space(14.0);
                    let open_cta: std::borrow::Cow<'static, str> = if let Some(page) = continue_page
                    {
                        std::borrow::Cow::Owned(if crate::i18n::is_english() {
                            format!("Continue on page {page}")
                        } else {
                            format!("Continuar en pág. {page}")
                        })
                    } else {
                        std::borrow::Cow::Borrowed(tr("Abrir documento", "Open document"))
                    };
                    if crate::theme::panel_primary_button_icon(
                        ui,
                        content_width,
                        icons::FILE_PDF,
                        &open_cta,
                    ) {
                        *action = Some(LibraryAction::Open(selected.id.clone()));
                    }

                    ui.add_space(8.0);
                    let copy_id = egui::Id::new("details_path_copied_at").with(&selected.id);
                    let now = ctx.input(|input| input.time);
                    let copied_recently = ctx
                        .data(|data| data.get_temp::<f64>(copy_id))
                        .is_some_and(|at| now >= at && now - at < 1.6);
                    if copied_recently {
                        ctx.request_repaint_after(std::time::Duration::from_millis(120));
                    }
                    let (copy_icon, copy_label, copy_color) = if copied_recently {
                        (
                            icons::CHECK,
                            tr("Ruta copiada", "Path copied"),
                            Theme::success(),
                        )
                    } else {
                        (
                            icons::CLIPBOARD,
                            tr("Copiar ruta", "Copy path"),
                            Theme::text_secondary(),
                        )
                    };
                    if crate::theme::panel_action_row_icon(
                        ui,
                        content_width,
                        copy_icon,
                        copy_label,
                        copy_color,
                    ) {
                        ui.ctx().copy_text(selected.path.clone());
                        ctx.data_mut(|data| data.insert_temp(copy_id, now));
                    }
                    if crate::theme::panel_action_row_icon(
                        ui,
                        content_width,
                        icons::FOLDER_OPEN,
                        tr("Mostrar en el Explorador", "Show in Explorer"),
                        Theme::text_secondary(),
                    ) {
                        *action = Some(LibraryAction::Reveal(selected.id.clone()));
                    }
                    if crate::theme::panel_action_row_icon(
                        ui,
                        content_width,
                        icons::ARROW_SQUARE_OUT,
                        tr("Abrir con otra app…", "Open with another app…"),
                        Theme::text_secondary(),
                    ) {
                        *action = Some(LibraryAction::OpenExternal(selected.id.clone()));
                    }
                    if let Some(job) = view.ocr_jobs.get(&selected.id) {
                        ui.add_space(6.0);
                        render_ocr_job_box(ui, content_width, &selected.id, job, action);
                    } else if selected.status == DocumentStatus::Ready && selected.scanned {
                        if view.ocr_available {
                            if crate::theme::panel_action_row_icon(
                                ui,
                                content_width,
                                icons::FILE_TEXT,
                                tr("Reconocer texto (OCR)", "Recognize text (OCR)"),
                                Theme::accent_text(),
                            ) {
                                *action = Some(LibraryAction::RunOcr(selected.id.clone()));
                            }
                        } else {
                            ui.add_space(4.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(tr(
                                        "Sin motor OCR disponible. Configúralo en Ajustes → Índice.",
                                        "No OCR engine available. Configure it in Settings → Index.",
                                    ))
                                    .size(10.5)
                                    .color(Theme::text_muted()),
                                )
                                .wrap(),
                            );
                            if crate::theme::ghost_button(
                                ui,
                                format!(
                                    "{} {}",
                                    icons::GEAR,
                                    tr("Abrir Ajustes → Índice", "Open Settings → Index")
                                ),
                                false,
                            )
                            .clicked()
                            {
                                *action = Some(LibraryAction::OpenOcrSettings);
                            }
                        }
                    } else if selected.status == DocumentStatus::Ready
                        && selected.text_source == TextSource::Ocr
                    {
                        if crate::theme::panel_action_row_icon(
                            ui,
                            content_width,
                            icons::FLOPPY_DISK,
                            tr("Guardar copia con OCR…", "Save searchable OCR copy…"),
                            Theme::accent_text(),
                        ) {
                            *action =
                                Some(LibraryAction::ExportSearchableOcrPdf(selected.id.clone()));
                        }
                        if view.ocr_available
                            && crate::theme::panel_action_row_icon(
                                ui,
                                content_width,
                                icons::ARROWS_CLOCKWISE,
                                tr("Reprocesar con OCR…", "Re-run OCR…"),
                                Theme::text_secondary(),
                            )
                        {
                            *action = Some(LibraryAction::RunOcr(selected.id.clone()));
                        }
                    }
                    if selected.status == DocumentStatus::Ready
                        && (!selected.scanned || selected.text_source == TextSource::Ocr)
                    {
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(tr("Exportar texto", "Export text"))
                                    .size(11.0)
                                    .color(Theme::text_muted()),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                if crate::theme::ghost_button(
                                    ui,
                                    format!("{} JSON", icons::ARROW_SQUARE_OUT),
                                    false,
                                )
                                .on_hover_text(tr(
                                    "Exportar el texto completo del PDF a JSON",
                                    "Export full PDF text to JSON",
                                ))
                                .clicked()
                                {
                                    *action =
                                        Some(LibraryAction::ExportTextJson(selected.id.clone()));
                                }
                                if crate::theme::ghost_button(
                                    ui,
                                    format!("{} MD", icons::FILE_TEXT),
                                    false,
                                )
                                .on_hover_text(tr(
                                    "Exportar el texto completo del PDF a Markdown",
                                    "Export full PDF text to Markdown",
                                ))
                                .clicked()
                                {
                                    *action = Some(LibraryAction::ExportTextMarkdown(
                                        selected.id.clone(),
                                    ));
                                }
                            });
                        });
                    }
                    if matches!(
                        selected.status,
                        DocumentStatus::Failed | DocumentStatus::Stale
                    ) {
                        if let Some(reason) = selected.failure.as_deref()
                            && !reason.trim().is_empty()
                        {
                            ui.add_space(4.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(reason).size(10.5).color(Theme::danger()),
                                )
                                .wrap(),
                            );
                        }
                        if crate::theme::panel_action_row_icon(
                            ui,
                            content_width,
                            icons::ARROWS_CLOCKWISE,
                            tr("Reintentar análisis", "Retry analysis"),
                            Theme::accent_text(),
                        ) {
                            *action = Some(LibraryAction::Retry(selected.id.clone()));
                        }
                    }
                    if selected.status == DocumentStatus::Ready
                        && selected.page_count > 0
                        && crate::theme::panel_action_row_icon(
                            ui,
                            content_width,
                            icons::PRINTER,
                            tr("Imprimir…", "Print…"),
                            Theme::text_secondary(),
                        )
                    {
                        *action = Some(LibraryAction::Print(selected.id.clone()));
                    }
                    if selected.status == DocumentStatus::Missing
                        && crate::theme::panel_action_row_icon(
                            ui,
                            content_width,
                            icons::FOLDER_OPEN,
                            tr("Reubicar archivo…", "Relocate file…"),
                            Theme::accent(),
                        )
                    {
                        *action = Some(LibraryAction::RelocateMissing(selected.id.clone()));
                    }
                    if selected.status == DocumentStatus::Missing
                        && crate::theme::panel_action_row_icon(
                            ui,
                            content_width,
                            icons::TRASH,
                            tr("Quitar de la biblioteca", "Remove from library"),
                            Theme::danger(),
                        )
                    {
                        *action = Some(LibraryAction::RemoveMissing(selected.id.clone()));
                    }
                    let editing_this = view.editing_doc_id.as_deref() == Some(selected.id.as_str());
                    if !editing_this
                        && crate::theme::panel_action_row_icon(
                            ui,
                            content_width,
                            icons::PENCIL_SIMPLE,
                            tr("Editar título y autor", "Edit title and author"),
                            Theme::text_secondary(),
                        )
                    {
                        view.editing_doc_id = Some(selected.id.clone());
                        view.edit_title.clone_from(&selected.title);
                        view.edit_author = selected.author.clone().unwrap_or_default();
                    }
                    if editing_this {
                        ui.add_space(6.0);
                        egui::Frame::none()
                            .fill(Theme::bg_subtle())
                            .stroke(Stroke::new(1.0_f32, Theme::border_card()))
                            .rounding(Rounding::same(crate::theme::RADIUS_CONTROL))
                            .inner_margin(egui::Margin::same(10.0))
                            .show(ui, |ui| {
                                ui.set_width((content_width - 20.0).max(120.0));
                                ui.label(
                                    Theme::semibold(tr("TÍTULO", "TITLE"), 9.0)
                                        .color(Theme::text_muted()),
                                );
                                ui.add_space(2.0);
                                let title_resp = ui.add(
                                    egui::TextEdit::singleline(&mut view.edit_title)
                                        .desired_width(f32::INFINITY),
                                );
                                ui.add_space(6.0);
                                ui.label(
                                    Theme::semibold(tr("AUTOR", "AUTHOR"), 9.0)
                                        .color(Theme::text_muted()),
                                );
                                ui.add_space(2.0);
                                let author_resp = ui.add(
                                    egui::TextEdit::singleline(&mut view.edit_author)
                                        .hint_text(tr("Opcional", "Optional"))
                                        .desired_width(f32::INFINITY),
                                );
                                let trimmed_title = view.edit_title.trim().to_owned();
                                let can_save = !trimmed_title.is_empty();
                                let pressed_enter = (title_resp.lost_focus()
                                    || author_resp.lost_focus())
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                let pressed_esc = ui.input(|i| i.key_pressed(egui::Key::Escape));

                                ui.add_space(8.0);
                                let mut save_now = pressed_enter && can_save;
                                let mut cancel_now = pressed_esc;
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let save_btn = ui.add_enabled(
                                        can_save,
                                        egui::Button::new(
                                            Theme::semibold(tr("Guardar", "Save"), 11.5)
                                                .color(Color32::WHITE),
                                        )
                                        .fill(Theme::accent_fill())
                                        .stroke(Stroke::NONE)
                                        .rounding(Rounding::same(crate::theme::RADIUS_SM)),
                                    );
                                    if save_btn.clicked() {
                                        save_now = true;
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(tr("Cancelar", "Cancel"))
                                                    .size(11.5)
                                                    .color(Theme::text_secondary()),
                                            )
                                            .fill(Theme::bg_card())
                                            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                                            .rounding(Rounding::same(crate::theme::RADIUS_SM)),
                                        )
                                        .clicked()
                                    {
                                        cancel_now = true;
                                    }
                                });

                                if save_now {
                                    let trimmed_author = view.edit_author.trim();
                                    let author = (!trimmed_author.is_empty())
                                        .then(|| trimmed_author.to_owned());
                                    *action = Some(LibraryAction::UpdateMetadata {
                                        id: selected.id.clone(),
                                        title: trimmed_title,
                                        author,
                                    });
                                    view.editing_doc_id = None;
                                } else if cancel_now {
                                    view.editing_doc_id = None;
                                }
                            });
                    }
                    let (favorite_label, favorite_color) = if selected.favorite {
                        (
                            tr("Quitar de favoritos", "Remove from favorites"),
                            Theme::warning(),
                        )
                    } else {
                        (
                            tr("Añadir a favoritos", "Add to favorites"),
                            Theme::text_secondary(),
                        )
                    };
                    if crate::theme::panel_action_row_icon(
                        ui,
                        content_width,
                        icons::STAR,
                        favorite_label,
                        favorite_color,
                    ) {
                        *action = Some(LibraryAction::ToggleFavorite(selected.id.clone()));
                    }
                    let (read_icon, read_label, read_color) = if selected.read {
                        (
                            icons::BOOK_OPEN,
                            tr("Marcar como no leído", "Mark as unread"),
                            Theme::text_secondary(),
                        )
                    } else {
                        (
                            icons::CHECK,
                            tr("Marcar como leído", "Mark as read"),
                            Theme::success(),
                        )
                    };
                    if crate::theme::panel_action_row_icon(
                        ui,
                        content_width,
                        read_icon,
                        read_label,
                        read_color,
                    ) {
                        *action = Some(LibraryAction::ToggleRead(selected.id.clone()));
                    }

                    crate::theme::hairline_divider(ui);

                    ui.label(
                        Theme::semibold(tr("Información", "Details"), 11.0)
                            .color(Theme::text_muted()),
                    );
                    ui.add_space(8.0);
                    let col_gap = 14.0_f32;
                    let col_width = ((content_width - col_gap) * 0.5).max(80.0);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = col_gap;
                        crate::theme::metric_cell(
                            ui,
                            col_width,
                            tr("PÁGINAS", "PAGES"),
                            &selected.page_count.to_string(),
                            true,
                        );
                        crate::theme::metric_cell(
                            ui,
                            col_width,
                            tr("TAMAÑO", "SIZE"),
                            &format_bytes(selected.size_bytes),
                            true,
                        );
                    });
                    ui.add_space(10.0);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = col_gap;
                        crate::theme::metric_cell(
                            ui,
                            col_width,
                            tr("AÑADIDO", "ADDED"),
                            &date_only(&selected.added_at),
                            false,
                        );
                        crate::theme::metric_cell(
                            ui,
                            col_width,
                            tr("ÚLTIMO ACCESO", "LAST OPENED"),
                            &opened_on(selected),
                            false,
                        );
                    });

                    ui.add_space(12.0);
                    ui.label(Theme::semibold(tr("RUTA", "PATH"), 9.0).color(Theme::text_muted()));
                    ui.add_space(4.0);
                    let path_inner_w = (content_width - 20.0).max(120.0);
                    egui::Frame::none()
                        .fill(Theme::bg_subtle())
                        .rounding(Rounding::same(crate::theme::RADIUS_SM))
                        .inner_margin(egui::Margin::symmetric(10.0, 8.0))
                        .show(ui, |ui| {
                            ui.set_min_width(path_inner_w);
                            ui.set_max_width(path_inner_w);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&selected.path)
                                        .size(10.5)
                                        .monospace()
                                        .color(Theme::text_secondary()),
                                )
                                .wrap(),
                            )
                            .on_hover_text(tr(
                                "Ubicación local del archivo PDF",
                                "Local path to the PDF file",
                            ));
                        });

                    if !selected.content_hash.is_empty() {
                        ui.add_space(12.0);
                        ui.label(
                            Theme::semibold(tr("HASH BLAKE3", "BLAKE3 HASH"), 9.0)
                                .color(Theme::text_muted()),
                        );
                        ui.add_space(4.0);
                        let hash_copy_id =
                            egui::Id::new(("details_hash_copied_at", selected.id.as_str()));
                        let hash_copied = ctx
                            .data(|data| data.get_temp::<f64>(hash_copy_id))
                            .is_some_and(|at| now >= at && now - at < 1.6);
                        if hash_copied {
                            ctx.request_repaint_after(std::time::Duration::from_millis(120));
                        }
                        let short = short_hash(&selected.content_hash);
                        egui::Frame::none()
                            .fill(Theme::bg_subtle())
                            .rounding(Rounding::same(crate::theme::RADIUS_SM))
                            .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                            .show(ui, |ui| {
                                ui.set_min_width(path_inner_w);
                                ui.set_max_width(path_inner_w);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&short)
                                            .size(10.5)
                                            .monospace()
                                            .color(Theme::text_secondary()),
                                    )
                                    .on_hover_text(&selected.content_hash);
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let (label, color) = if hash_copied {
                                            (
                                                format!(
                                                    "{} {}",
                                                    icons::CHECK,
                                                    tr("Hash copiado", "Hash copied")
                                                ),
                                                Theme::success(),
                                            )
                                        } else {
                                            (
                                                format!(
                                                    "{} {}",
                                                    icons::CLIPBOARD,
                                                    tr("Copiar hash", "Copy hash")
                                                ),
                                                Theme::text_muted(),
                                            )
                                        };
                                        let btn = egui::Button::new(
                                            RichText::new(label).size(10.5).color(color),
                                        )
                                        .frame(false);
                                        if ui
                                            .add(btn)
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text(tr(
                                                "Copiar huella BLAKE3 completa",
                                                "Copy full BLAKE3 digest",
                                            ))
                                            .clicked()
                                        {
                                            ui.ctx().copy_text(selected.content_hash.clone());
                                            ctx.data_mut(|data| {
                                                data.insert_temp(hash_copy_id, now);
                                            });
                                        }
                                    });
                                });
                            });
                    }

                    crate::theme::hairline_divider(ui);

                    // Las etiquetas van al final para que las acciones principales
                    // sigan visibles sobre el pliegue en ventanas bajas.
                    tags_field(ui, selected, view, available_tags, content_width, action);
                    if !reading_lists.is_empty() {
                        reading_lists_chips(
                            ui,
                            reading_lists,
                            std::slice::from_ref(&selected.id),
                            12.0,
                            action,
                        );
                    }
                });
            },
        );
    });

    if close {
        view.selection.clear();
    }
}

/// Resumen cuando hay más de un documento seleccionado.
///
/// Reutiliza el mismo panel lateral plano y ancho que los detalles individuales para
/// que la retícula no salte al cambiar el tamaño de la selección.
pub(super) fn render_bulk_details(
    ctx: &egui::Context,
    view: &mut LibraryView,
    documents: &[LibraryDocument],
    available_tags: &[(String, usize)],
    reading_lists: &[ReadingListSummary],
    action: &mut Option<LibraryAction>,
) {
    let selected: Vec<&LibraryDocument> = if view.selection.len() > 8 {
        let selected_ids: std::collections::HashSet<&str> =
            view.selection.iter().map(String::as_str).collect();
        documents
            .iter()
            .filter(|doc| selected_ids.contains(doc.id.as_str()))
            .collect()
    } else {
        documents
            .iter()
            .filter(|doc| view.selection.iter().any(|id| id == &doc.id))
            .collect()
    };
    let Some(first) = selected.first() else {
        return;
    };
    let ids: Vec<String> = selected.iter().map(|doc| doc.id.clone()).collect();
    let all_favorite = selected.iter().all(|doc| doc.favorite);
    let all_read = selected.iter().all(|doc| doc.read);
    let mut present_tags: std::collections::BTreeMap<String, String> =
        std::collections::BTreeMap::new();
    for doc in &selected {
        for tag in &doc.tags {
            present_tags
                .entry(tag.to_lowercase())
                .or_insert_with(|| tag.clone());
        }
    }
    let pages: u64 = selected.iter().map(|doc| u64::from(doc.page_count)).sum();
    let size: u64 = selected.iter().map(|doc| doc.size_bytes).sum();
    let mut close = false;

    show_details_panel(ctx, |ui| {
        let mut content_width = 180.0_f32;
        crate::theme::scroll_gutter(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    Theme::semibold(
                        if crate::i18n::is_english() {
                            format!("{} documents", selected.len())
                        } else {
                            format!("{} documentos", selected.len())
                        },
                        12.0,
                    )
                    .color(Theme::text_primary()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if crate::theme::close_icon_button(
                        ui,
                        tr("Quitar la selección", "Clear selection"),
                    ) {
                        close = true;
                    }
                });
            });

            ui.add_space(14.0);
            content_width = ui.available_width().max(180.0);
            ui.label(
                Theme::display_bold(
                    if crate::i18n::is_english() {
                        format!(
                            "{} selected",
                            count_label(selected.len() as u64, "document", "documents")
                        )
                    } else {
                        format!(
                            "{} seleccionados",
                            count_label(selected.len() as u64, "documento", "documentos")
                        )
                    },
                    18.5,
                )
                .color(Theme::text_primary()),
            );
            ui.add_space(12.0);
            let col_gap = 14.0_f32;
            let col_width = ((content_width - col_gap) * 0.5).max(80.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = col_gap;
                crate::theme::metric_cell(
                    ui,
                    col_width,
                    tr("PÁGINAS TOTALES", "TOTAL PAGES"),
                    &pages.to_string(),
                    true,
                );
                crate::theme::metric_cell(
                    ui,
                    col_width,
                    tr("TAMAÑO TOTAL", "TOTAL SIZE"),
                    &format_bytes(size),
                    true,
                );
            });

            crate::theme::hairline_divider(ui);

            ui.label(
                Theme::semibold(tr("Acciones en lote", "Bulk actions"), 11.0)
                    .color(Theme::text_muted()),
            );
            ui.add_space(6.0);
            let (read_icon, read_label, read_color, next_read) = if all_read {
                (
                    icons::BOOK_OPEN,
                    tr("Marcar todos como no leídos", "Mark all as unread"),
                    Theme::text_secondary(),
                    false,
                )
            } else {
                (
                    icons::CHECK,
                    tr("Marcar todos como leídos", "Mark all as read"),
                    Theme::success(),
                    true,
                )
            };
            if crate::theme::panel_action_row_icon(
                ui,
                content_width,
                read_icon,
                read_label,
                read_color,
            ) {
                *action = Some(LibraryAction::BulkSetRead {
                    ids: ids.clone(),
                    read: next_read,
                });
            }
            let (fav_label, fav_color, next_fav) = if all_favorite {
                (
                    tr("Quitar todos de favoritos", "Remove all from favorites"),
                    Theme::warning(),
                    false,
                )
            } else {
                (
                    tr("Añadir todos a favoritos", "Add all to favorites"),
                    Theme::text_secondary(),
                    true,
                )
            };
            if crate::theme::panel_action_row_icon(
                ui,
                content_width,
                icons::STAR,
                fav_label,
                fav_color,
            ) {
                *action = Some(LibraryAction::BulkSetFavorite {
                    ids: ids.clone(),
                    favorite: next_fav,
                });
            }
            let scanned_ids: Vec<String> = selected
                .iter()
                .filter(|doc| doc.status == DocumentStatus::Ready && doc.scanned)
                .map(|doc| doc.id.clone())
                .collect();
            if view.ocr_available && !scanned_ids.is_empty() {
                let ocr_label = if crate::i18n::is_english() {
                    format!("Recognize text (OCR) ({})", scanned_ids.len())
                } else {
                    format!("Reconocer texto (OCR) ({})", scanned_ids.len())
                };
                if crate::theme::panel_action_row_icon(
                    ui,
                    content_width,
                    icons::FILE_TEXT,
                    &ocr_label,
                    Theme::accent_text(),
                ) {
                    *action = Some(LibraryAction::RunOcrBatch(scanned_ids));
                }
            }

            crate::theme::hairline_divider(ui);

            ui.label(Theme::semibold(tr("Etiquetas", "Tags"), 11.0).color(Theme::text_muted()));
            ui.add_space(6.0);
            let mut remove_tag = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                if present_tags.is_empty() {
                    ui.label(
                        RichText::new(tr("Sin etiquetas", "No tags"))
                            .size(11.0)
                            .color(Theme::text_muted()),
                    );
                }
                let chip_border =
                    crate::theme::lerp_color(Theme::bg_surface(), Theme::accent(), 0.35);
                for tag in present_tags.values() {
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
                        .on_hover_text(tr("Quitar de los seleccionados", "Remove from selected"))
                        .clicked()
                    {
                        remove_tag = Some(tag.clone());
                    }
                }
            });
            if let Some(tag) = remove_tag {
                *action = Some(LibraryAction::BulkRemoveTag {
                    ids: ids.clone(),
                    tag,
                });
            }

            ui.add_space(8.0);
            let response = ui
                .scope(|ui| {
                    let visuals = ui.visuals_mut();
                    visuals.extreme_bg_color = Theme::bg_subtle();
                    visuals.widgets.inactive.bg_stroke =
                        Stroke::new(1.0_f32, Theme::border_subtle());
                    visuals.widgets.inactive.rounding =
                        Rounding::same(crate::theme::RADIUS_CONTROL);
                    visuals.widgets.hovered.rounding = Rounding::same(crate::theme::RADIUS_CONTROL);
                    visuals.widgets.active.rounding = Rounding::same(crate::theme::RADIUS_CONTROL);
                    ui.add(
                        egui::TextEdit::singleline(&mut view.bulk_tag_input)
                            .id(egui::Id::new(BULK_TAG_INPUT_ID))
                            .hint_text(tr("Añadir etiqueta a todos…", "Add tag to all…"))
                            .margin(egui::Margin::symmetric(10.0, 7.0))
                            .desired_width(content_width),
                    )
                })
                .inner;
            if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                let candidate = view.bulk_tag_input.trim().to_owned();
                if !candidate.is_empty() {
                    *action = Some(LibraryAction::BulkAddTag {
                        ids: ids.clone(),
                        tag: candidate,
                    });
                }
                view.bulk_tag_input.clear();
            }

            let typed = view.bulk_tag_input.trim().to_lowercase();
            let suggestions: Vec<&str> = available_tags
                .iter()
                .map(|(tag, _)| tag.as_str())
                .filter(|tag| {
                    let missing_on_some = selected
                        .iter()
                        .any(|doc| !doc.tags.iter().any(|t| t.eq_ignore_ascii_case(tag)));
                    missing_on_some && (typed.is_empty() || tag.to_lowercase().contains(&typed))
                })
                .take(6)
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
                            *action = Some(LibraryAction::BulkAddTag {
                                ids: ids.clone(),
                                tag: tag.to_owned(),
                            });
                            view.bulk_tag_input.clear();
                        }
                    }
                });
            }

            if !reading_lists.is_empty() {
                reading_lists_chips(ui, reading_lists, &ids, 10.0, action);
            }

            crate::theme::hairline_divider(ui);
        });

        crate::scroll::smooth_scroll_show(
            ui,
            "library_bulk_details_scroll",
            egui::ScrollArea::vertical()
                .max_height(180.0)
                .auto_shrink([false, true]),
            |ui| {
                crate::theme::scroll_gutter(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    for doc in &selected {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(icons::FILE_PDF)
                                    .size(12.0)
                                    .color(Theme::text_muted()),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(crate::display::clean_display_title(&doc.title))
                                        .size(11.5)
                                        .color(Theme::text_primary()),
                                )
                                .truncate(),
                            );
                        });
                    }
                });
            },
        );

        crate::theme::scroll_gutter(ui, |ui| {
            ui.add_space(16.0);
            if crate::theme::panel_primary_button_icon(
                ui,
                content_width,
                icons::FILE_PDF,
                tr("Abrir el primero", "Open first"),
            ) {
                *action = Some(LibraryAction::Open(first.id.clone()));
                close = true;
            }
            ui.add_space(6.0);
            if crate::theme::panel_action_row_icon(
                ui,
                content_width,
                icons::X,
                tr("Quitar selección", "Clear selection"),
                Theme::text_secondary(),
            ) {
                close = true;
            }
        });
    });

    if close {
        view.selection.clear();
    }
}

fn reading_lists_chips(
    ui: &mut egui::Ui,
    lists: &[ReadingListSummary],
    ids: &[String],
    top_space: f32,
    action: &mut Option<LibraryAction>,
) {
    ui.add_space(top_space);
    ui.label(
        Theme::semibold(tr("LISTAS DE LECTURA", "READING LISTS"), 9.5).color(Theme::text_muted()),
    );
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        for list in lists {
            let all_in = if ids.len() > 8 && list.document_ids.len() > 8 {
                let known: std::collections::HashSet<&str> =
                    list.document_ids.iter().map(String::as_str).collect();
                ids.iter().all(|doc_id| known.contains(doc_id.as_str()))
            } else {
                ids.iter()
                    .all(|doc_id| list.document_ids.iter().any(|known| known == doc_id))
            };
            let label = if all_in {
                format!("{} {}  ×", icons::CHECK, list.name)
            } else {
                format!("+ {}", list.name)
            };
            let chip = egui::Button::new(RichText::new(label).size(10.5).color(if all_in {
                Theme::accent_text()
            } else {
                Theme::text_secondary()
            }))
            .fill(if all_in {
                Theme::accent_subtle()
            } else {
                Theme::bg_subtle()
            })
            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
            .rounding(Rounding::same(crate::theme::RADIUS_PILL));
            if ui
                .add(chip)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                *action = Some(if all_in {
                    LibraryAction::RemoveFromReadingList {
                        list_id: list.id.clone(),
                        ids: ids.to_vec(),
                    }
                } else {
                    LibraryAction::AddToReadingList {
                        list_id: list.id.clone(),
                        ids: ids.to_vec(),
                    }
                });
            }
        }
    });
}

fn render_ocr_job_box(
    ui: &mut egui::Ui,
    content_width: f32,
    doc_id: &str,
    job: &OcrJobStatus,
    action: &mut Option<LibraryAction>,
) {
    let inner_w = (content_width - 24.0).max(120.0);
    egui::Frame::none()
        .fill(Theme::bg_subtle())
        .rounding(Rounding::same(crate::theme::RADIUS_CONTROL))
        .inner_margin(egui::Margin::symmetric(12.0, 9.0))
        .show(ui, |ui| {
            ui.set_min_width(inner_w);
            ui.set_max_width(inner_w);
            match job {
                OcrJobStatus::Queued => {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{}  {}",
                                icons::CLOCK,
                                tr("En cola de OCR…", "Queued for OCR…")
                            ))
                            .size(11.0)
                            .color(Theme::text_secondary()),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if crate::theme::ghost_button(ui, icons::X, false)
                                .on_hover_text(tr("Cancelar OCR", "Cancel OCR"))
                                .clicked()
                            {
                                *action = Some(LibraryAction::CancelOcr(doc_id.to_owned()));
                            }
                        });
                    });
                }
                OcrJobStatus::Running { done, total } | OcrJobStatus::Paused { done, total } => {
                    let is_paused = matches!(job, OcrJobStatus::Paused { .. });
                    let ratio = if *total == 0 {
                        0.0
                    } else {
                        (*done as f32 / *total as f32).clamp(0.0, 1.0)
                    };
                    let label = if is_paused {
                        format!(
                            "{}  OCR {done} / {total} ({})",
                            icons::PAUSE,
                            tr("pausado", "paused")
                        )
                    } else {
                        format!("{}  OCR {done} / {total}", icons::FILE_TEXT)
                    };
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(label).size(11.0).color(Theme::accent_text()));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if crate::theme::ghost_button(ui, icons::X, false)
                                .on_hover_text(tr("Cancelar OCR", "Cancel OCR"))
                                .clicked()
                            {
                                *action = Some(LibraryAction::CancelOcr(doc_id.to_owned()));
                            }
                            if is_paused {
                                if crate::theme::ghost_button(ui, icons::PLAY, false)
                                    .on_hover_text(tr("Reanudar OCR", "Resume OCR"))
                                    .clicked()
                                {
                                    *action = Some(LibraryAction::ResumeOcr(doc_id.to_owned()));
                                }
                            } else if crate::theme::ghost_button(ui, icons::PAUSE, false)
                                .on_hover_text(tr("Pausar OCR", "Pause OCR"))
                                .clicked()
                            {
                                *action = Some(LibraryAction::PauseOcr(doc_id.to_owned()));
                            }
                        });
                    });
                    ui.add_space(6.0);
                    let (bar, _) =
                        ui.allocate_exact_size(Vec2::new(inner_w, 4.0), egui::Sense::hover());
                    let rounding = Rounding::same(crate::theme::RADIUS_PILL);
                    ui.painter()
                        .rect_filled(bar, rounding, Theme::border_subtle());
                    let fill = Rect::from_min_size(
                        bar.min,
                        Vec2::new((bar.width() * ratio).max(4.0), bar.height()),
                    );
                    ui.painter().rect_filled(
                        fill,
                        rounding,
                        if is_paused {
                            Theme::warning()
                        } else {
                            Theme::accent()
                        },
                    );
                }
                OcrJobStatus::Failed { reason } => {
                    ui.add(
                        egui::Label::new(
                            RichText::new(if crate::i18n::is_english() {
                                format!("OCR failed: {reason}")
                            } else {
                                format!("OCR falló: {reason}")
                            })
                            .size(10.5)
                            .color(Theme::danger()),
                        )
                        .wrap(),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if crate::theme::ghost_button(
                            ui,
                            format!("{} {}", icons::ARROWS_CLOCKWISE, tr("Reintentar", "Retry")),
                            false,
                        )
                        .clicked()
                        {
                            *action = Some(LibraryAction::RunOcr(doc_id.to_owned()));
                        }
                        if crate::theme::ghost_button(ui, tr("Descartar", "Dismiss"), false)
                            .clicked()
                        {
                            *action = Some(LibraryAction::CancelOcr(doc_id.to_owned()));
                        }
                    });
                }
            }
        });
}

fn ocr_badge_tooltip(doc: &LibraryDocument) -> String {
    let engine = match doc.ocr_engine.as_deref() {
        Some("windows") => "Windows OCR",
        Some("tesseract") => "Tesseract",
        Some(other) if !other.trim().is_empty() => other,
        _ => "OCR",
    };
    let lang = doc
        .ocr_lang
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("auto");
    if crate::i18n::is_english() {
        format!("{engine} · {lang} · {} chars", doc.text_chars)
    } else {
        format!("{engine} · {lang} · {} caracteres", doc.text_chars)
    }
}
