use super::*;

impl WofficesApp {
    pub(super) fn save_edit_copy(&mut self) {
        if self.saving_edit_copy {
            self.show_toast("Ya hay un guardado en curso…");
            return;
        }
        if !self.edit_draft.is_dirty() {
            self.show_toast("No hay cambios de edición para guardar.");
            return;
        }
        let Some(source) = self.current_path.clone() else {
            self.show_toast("No hay documento abierto para guardar.");
            return;
        };
        let default_name = source
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("documento");
        let default_name = format!("{default_name} (editado).pdf");
        let Some(target) = rfd::FileDialog::new()
            .set_title("Guardar copia editada")
            .set_file_name(default_name)
            .add_filter("PDF", &["pdf"])
            .save_file()
        else {
            return;
        };

        let ops = self.edit_draft.operations().to_vec();
        match spawn_save_copy(source, target, ops, self.edit_save_sender.clone()) {
            Ok(()) => {
                self.saving_edit_copy = true;
                self.show_toast("Guardando copia editada…");
            }
            Err(err) => {
                self.show_toast(format!("No se pudo iniciar el guardado: {err}"));
            }
        }
    }

    pub(super) fn drain_edit_save_events(&mut self) {
        while let Ok(event) = self.edit_save_receiver.try_recv() {
            self.saving_edit_copy = false;
            match event {
                EditSaveEvent::Saved {
                    source,
                    report,
                    backup,
                    reload,
                } => {
                    let was_current = self.current_path.as_ref() == Some(&source);
                    if was_current && !reload {
                        self.edit_draft.clear();
                        self.selected_edit_id = None;
                        self.overlay_drag = None;
                        self.active_text_box = None;
                        self.edit_image_textures.clear();
                        self.reset_edit_preview_state();
                    }
                    if reload {
                        self.edit_draft.clear();
                        self.selected_edit_id = None;
                        self.overlay_drag = None;
                        self.active_text_box = None;
                        self.edit_image_textures.clear();
                        self.edit_drafts.remove(&source);
                        if was_current {
                            let restore = Some((
                                self.current_page.min(self.total_pages.saturating_sub(1)),
                                self.zoom,
                                self.scroll_offset.y,
                            ));
                            self.load_active(&source, restore);
                        }
                    } else {
                        self.edit_drafts.remove(&source);
                    }
                    let redaction_note = if report.redactions_applied > 0 {
                        if woffices_ui::is_english() {
                            format!(" ({} removal(s))", report.redactions_applied)
                        } else {
                            format!(" ({} eliminación/es)", report.redactions_applied)
                        }
                    } else {
                        String::new()
                    };
                    if let Some(bak) = backup {
                        self.show_toast(if woffices_ui::is_english() {
                            format!(
                                "Saved ({} change(s){}). Backup: {}",
                                report.operations_applied,
                                redaction_note,
                                bak.display()
                            )
                        } else {
                            format!(
                                "Original actualizado ({} cambio/s{}). Respaldo: {}",
                                report.operations_applied,
                                redaction_note,
                                bak.display()
                            )
                        });
                    } else {
                        self.show_toast(if woffices_ui::is_english() {
                            format!(
                                "Copy saved ({} change(s){}): {}",
                                report.operations_applied,
                                redaction_note,
                                report.output.display()
                            )
                        } else {
                            format!(
                                "Copia guardada ({} cambio/s{}): {}",
                                report.operations_applied,
                                redaction_note,
                                report.output.display()
                            )
                        });
                    }
                }
                EditSaveEvent::UnsupportedRedaction {
                    source,
                    target,
                    page,
                    detail,
                } => {
                    if self.current_path.as_ref() == Some(&source) {
                        self.pending_redaction_fallback = Some(RedactionFallback {
                            source,
                            target,
                            page,
                            detail,
                            is_text_edit: false,
                        });
                    } else {
                        self.show_toast(format!(
                            "No se pudo eliminar definitivamente (página {}): {detail}",
                            page + 1
                        ));
                    }
                }
                EditSaveEvent::UnsupportedTextEdit {
                    source,
                    target,
                    page,
                    detail,
                } => {
                    if self.current_path.as_ref() == Some(&source) {
                        self.pending_redaction_fallback = Some(RedactionFallback {
                            source,
                            target,
                            page,
                            detail,
                            is_text_edit: true,
                        });
                    } else {
                        self.show_toast(format!(
                            "No se pudo editar el texto nativo (página {}): {detail}",
                            page + 1
                        ));
                    }
                }
                EditSaveEvent::Failed {
                    source,
                    message,
                    reopen,
                } => {
                    if reopen
                        && let Some(path) = source
                        && self.current_path.as_ref() == Some(&path)
                    {
                        let restore = Some((self.current_page, self.zoom, self.scroll_offset.y));
                        self.load_active(&path, restore);
                    }
                    self.show_toast(if woffices_ui::is_english() {
                        format!("Could not save PDF: {message}")
                    } else {
                        format!("No se pudo guardar el PDF: {message}")
                    });
                }
            }
        }
    }

    pub(super) fn render_edit_mode_bar(&mut self, ctx: &egui::Context) {
        if !self.edit_mode || self.total_pages == 0 || self.fullscreen {
            return;
        }

        // Si está activa «Añadir texto» o «Nota», un clic en la hoja crea el elemento.
        if matches!(self.edit_tool, EditorTool::AddText | EditorTool::StickyNote)
            && self.edit_text.is_none()
            && self.sticky_note_draft.is_none()
            && self.context_menu.is_none()
            && let Some(pos) = ctx.input(|input| {
                input
                    .pointer
                    .primary_clicked()
                    .then(|| input.pointer.interact_pos())
                    .flatten()
            })
            && self.canvas_rect.contains(pos)
            && let Some((page, local_x, local_y)) = self.point_in_page(pos)
        {
            if self.edit_tool == EditorTool::AddText {
                self.open_add_text(pos);
            } else {
                self.sticky_note_draft = Some(StickyNoteDraft {
                    editing_id: None,
                    page,
                    rect: PdfRect::new(local_x, local_y, 22.0, 22.0),
                    contents: String::new(),
                    color: PdfColor::rgba(1.0, 0.88, 0.32, 1.0),
                });
            }
            self.edit_tool = EditorTool::Select;
        }

        let inline_range = self
            .active_text_box
            .as_ref()
            .filter(|a| Some(a.id) == self.selected_edit_id)
            .and_then(|a| a.selected_chars);
        let active_style = self
            .selected_edit_id
            .and_then(|id| self.edit_draft.find(id))
            .and_then(|(_, op)| match op {
                EditOperation::TextBox(tb) => {
                    let (family, bold, italic, color) = if let Some((s, e)) = inline_range {
                        let def = woffices_core::TextSpanStyle::new(
                            tb.family, tb.bold, tb.italic, tb.color,
                        );
                        let st = woffices_core::style_at_char_range(&tb.spans, &tb.text, def, s, e);
                        (st.family, st.bold, st.italic, st.color)
                    } else {
                        (tb.family, tb.bold, tb.italic, tb.color)
                    };
                    Some((
                        family,
                        tb.font_size,
                        bold,
                        italic,
                        color,
                        tb.align,
                        tb.line_height,
                        tb.first_line_indent,
                    ))
                }
                _ => None,
            })
            .unwrap_or((
                self.text_box_defaults.family,
                self.text_box_defaults.font_size,
                self.text_box_defaults.bold,
                self.text_box_defaults.italic,
                self.text_box_defaults.color,
                self.text_box_defaults.align,
                self.text_box_defaults.line_height,
                self.text_box_defaults.first_line_indent,
            ));

        let mut close_mode = false;
        let mut do_undo = false;
        let mut do_redo = false;
        let mut do_save = false;
        let mut do_overwrite_prompt = false;
        let mut do_highlight = false;
        let mut do_insert_image = false;
        let mut do_convert_visual: Option<PreviewIssueKind> = None;
        let mut delete_selected = None;
        let mut next_family = None;
        let mut next_size = None;
        let mut toggle_bold = false;
        let mut toggle_italic = false;
        let mut next_color = None;
        let mut next_align = None;
        let mut next_line_height = None;
        let mut next_indent = None;
        let mut jump_to_change: Option<(u64, Option<usize>)> = None;
        let mut remove_change_id: Option<u64> = None;
        let count = self.edit_draft.operations().len();
        let popup_was_open = ctx.memory(egui::Memory::any_popup_open);

        egui::TopBottomPanel::top("reader_edit_ribbon")
            .frame(
                egui::Frame::none()
                    .fill(Theme::bg_surface())
                    .inner_margin(egui::Margin::symmetric(10.0, 5.0)),
            )
            .show(ctx, |ui| {
                woffices_ui::bottom_rule(ui, egui::vec2(10.0, 5.0));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);

                    let select_active = self.edit_tool == EditorTool::Select;
                    if woffices_ui::ghost_button(
                        ui,
                        format!(
                            "{} {}",
                            woffices_ui::icons::PENCIL_SIMPLE,
                            woffices_ui::tr("Editar", "Edit")
                        ),
                        select_active,
                    )
                    .on_hover_text(woffices_ui::tr(
                        "Haz clic en cualquier párrafo punteado para editarlo en el sitio",
                        "Click any dashed paragraph to edit it in place",
                    ))
                    .clicked()
                    {
                        self.edit_tool = EditorTool::Select;
                    }
                    let wip_resp = egui::Frame::none()
                        .fill(Theme::warning().gamma_multiply(0.14))
                        .stroke(egui::Stroke::new(
                            1.0_f32,
                            Theme::warning().gamma_multiply(0.65),
                        ))
                        .rounding(egui::Rounding::same(woffices_ui::theme::RADIUS_PILL))
                        .inner_margin(egui::Margin::symmetric(7.0, 2.0))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} WIP",
                                    woffices_ui::icons::WARNING
                                ))
                                .size(10.5)
                                .strong()
                                .color(Theme::warning()),
                            );
                        })
                        .response;
                    wip_resp.on_hover_text(woffices_ui::tr(
                        "Edición en desarrollo (WIP): puede variar o fallar en algunos PDFs. Revisa el resultado antes de sobrescribir el original; por defecto se guarda una copia segura.",
                        "Editing is work in progress (WIP): results may vary or fail on some PDFs. Review the output before overwriting the original; saving a safe copy is the default.",
                    ));
                    let add_active = self.edit_tool == EditorTool::AddText;
                    if woffices_ui::ghost_button(
                        ui,
                        format!(
                            "{} {}",
                            woffices_ui::icons::PLUS,
                            woffices_ui::tr("Texto", "Text")
                        ),
                        add_active,
                    )
                    .on_hover_text(woffices_ui::tr(
                        "Haz clic en una página para crear un cuadro de texto",
                        "Click on a page to create a text box",
                    ))
                    .clicked()
                    {
                        self.edit_tool = if add_active {
                            EditorTool::Select
                        } else {
                            EditorTool::AddText
                        };
                    }
                    if woffices_ui::ghost_button(
                        ui,
                        format!(
                            "{} {}",
                            woffices_ui::icons::IMAGE,
                            woffices_ui::tr("Imagen", "Image")
                        ),
                        false,
                    )
                    .on_hover_text(woffices_ui::tr(
                        "Insertar imagen o firma PNG sobre la página actual",
                        "Insert PNG image or signature on current page",
                    ))
                    .clicked()
                    {
                        do_insert_image = true;
                    }
                    let highlight_active = self.edit_tool == EditorTool::Highlight;
                    if woffices_ui::ghost_button(
                        ui,
                        woffices_ui::icons::HIGHLIGHTER,
                        highlight_active,
                    )
                    .on_hover_text(woffices_ui::tr(
                        "Resaltar texto (/Annot /Highlight). Con selección aplica al instante; sin selección activa el modo resaltador.",
                        "Highlight text (/Annot /Highlight). Applies to current selection; otherwise toggles highlight mode.",
                    ))
                    .clicked()
                    {
                        do_highlight = true;
                    }
                    self.render_highlight_color_picker(ui);
                    let note_active = self.edit_tool == EditorTool::StickyNote;
                    if woffices_ui::ghost_button(ui, woffices_ui::icons::NOTE_PENCIL, note_active)
                        .on_hover_text(woffices_ui::tr(
                            "Haz clic en una página para añadir una nota adhesiva",
                            "Click on a page to place a sticky note",
                        ))
                        .clicked()
                    {
                        self.edit_tool = if note_active {
                            EditorTool::Select
                        } else {
                            EditorTool::StickyNote
                        };
                    }
                    ui.separator();

                    // Controles tipográficos (se aplican en vivo al cuadro seleccionado).
                    self.render_font_family_picker(ui, active_style.0, &mut next_family);
                    if woffices_ui::ghost_button(ui, woffices_ui::icons::MINUS, false).clicked() {
                        next_size = Some((active_style.1 - 1.0).max(6.0));
                    }
                    ui.label(
                        egui::RichText::new(format!("{:.0}", active_style.1))
                            .size(11.5)
                            .monospace()
                            .color(Theme::text_primary()),
                    );
                    if woffices_ui::ghost_button(ui, woffices_ui::icons::PLUS, false).clicked() {
                        next_size = Some((active_style.1 + 1.0).min(72.0));
                    }
                    if woffices_ui::ghost_button(ui, "B", active_style.2)
                        .on_hover_text(woffices_ui::tr("Negrita", "Bold"))
                        .clicked()
                    {
                        toggle_bold = true;
                    }
                    if woffices_ui::ghost_button(ui, "I", active_style.3)
                        .on_hover_text(woffices_ui::tr("Cursiva", "Italic"))
                        .clicked()
                    {
                        toggle_italic = true;
                    }
                    let mut rgb = [
                        active_style.4.r.clamp(0.0, 1.0),
                        active_style.4.g.clamp(0.0, 1.0),
                        active_style.4.b.clamp(0.0, 1.0),
                    ];
                    if ui
                        .color_edit_button_rgb(&mut rgb)
                        .on_hover_text(woffices_ui::tr("Color del texto", "Text color"))
                        .changed()
                    {
                        next_color = Some(PdfColor::rgba(rgb[0], rgb[1], rgb[2], 1.0));
                    }
                    ui.separator();

                    for (align, lbl) in [
                        (PdfTextAlign::Left, woffices_ui::tr("Izq.", "L")),
                        (PdfTextAlign::Center, woffices_ui::tr("Cen.", "C")),
                        (PdfTextAlign::Right, woffices_ui::tr("Der.", "R")),
                    ] {
                        if woffices_ui::ghost_button(ui, lbl, active_style.5 == align)
                            .on_hover_text(woffices_ui::tr(
                                "Alineación del párrafo",
                                "Paragraph alignment",
                            ))
                            .clicked()
                        {
                            next_align = Some(align);
                        }
                    }
                    ui.label(
                        egui::RichText::new(woffices_ui::tr("Int.", "LH"))
                            .size(11.0)
                            .color(Theme::text_muted()),
                    );
                    if woffices_ui::ghost_button(ui, woffices_ui::icons::MINUS, false).clicked() {
                        next_line_height = Some((active_style.6 - 0.1).max(1.05));
                    }
                    ui.label(
                        egui::RichText::new(format!("{:.2}", active_style.6))
                            .size(11.0)
                            .monospace()
                            .color(Theme::text_secondary()),
                    );
                    if woffices_ui::ghost_button(ui, woffices_ui::icons::PLUS, false).clicked() {
                        next_line_height = Some((active_style.6 + 0.1).min(2.2));
                    }
                    ui.label(
                        egui::RichText::new(woffices_ui::tr("Sang.", "Ind."))
                            .size(11.0)
                            .color(Theme::text_muted()),
                    );
                    if woffices_ui::ghost_button(ui, woffices_ui::icons::MINUS, false).clicked() {
                        next_indent = Some((active_style.7 - 4.0).max(0.0));
                    }
                    ui.label(
                        egui::RichText::new(format!("{:.0}", active_style.7))
                            .size(11.0)
                            .monospace()
                            .color(Theme::text_secondary()),
                    );
                    if woffices_ui::ghost_button(ui, woffices_ui::icons::PLUS, false).clicked() {
                        next_indent = Some((active_style.7 + 4.0).min(48.0));
                    }
                    ui.separator();

                    ui.checkbox(
                        &mut self.show_content_borders,
                        egui::RichText::new(woffices_ui::tr("Bordes", "Borders"))
                            .size(11.5)
                            .color(Theme::text_secondary()),
                    )
                    .on_hover_text(woffices_ui::tr(
                        "Mostrar borde punteado del contenido",
                        "Show dashed content borders",
                    ));
                    if let Some(sel_id) = self.selected_edit_id
                        && woffices_ui::ghost_button(ui, woffices_ui::tr("Quitar", "Delete"), false)
                            .on_hover_text(woffices_ui::tr(
                                "Eliminar el cambio seleccionado (Supr)",
                                "Delete selected change (Del)",
                            ))
                            .clicked()
                    {
                        delete_selected = Some(sel_id);
                    }
                    if self.edit_draft.can_undo()
                        && woffices_ui::ghost_button(
                            ui,
                            woffices_ui::icons::CARET_DOUBLE_LEFT,
                            false,
                        )
                        .on_hover_text(woffices_ui::tr("Deshacer (Ctrl Z)", "Undo (Ctrl Z)"))
                        .clicked()
                    {
                        do_undo = true;
                    }
                    if self.edit_draft.can_redo()
                        && woffices_ui::ghost_button(
                            ui,
                            woffices_ui::icons::CARET_DOUBLE_RIGHT,
                            false,
                        )
                        .on_hover_text(woffices_ui::tr("Rehacer (Ctrl Y)", "Redo (Ctrl Y)"))
                        .clicked()
                    {
                        do_redo = true;
                    }

                    if count > 0 {
                        let (jump, remove) = self.render_changes_popover(ui, count);
                        if jump.is_some() {
                            jump_to_change = jump;
                        }
                        if remove.is_some() {
                            remove_change_id = remove;
                        }
                        match &self.preview_status {
                            PreviewStatus::Editing => {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} {}",
                                        woffices_ui::icons::PENCIL_SIMPLE,
                                        woffices_ui::tr("Editando…", "Editing…")
                                    ))
                                    .size(11.0)
                                    .color(Theme::text_secondary()),
                                );
                            }
                            PreviewStatus::Updating => {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} {}",
                                        woffices_ui::icons::ARROWS_CLOCKWISE,
                                        woffices_ui::tr("Actualizando…", "Updating…")
                                    ))
                                    .size(11.0)
                                    .color(Theme::text_secondary()),
                                );
                            }
                            PreviewStatus::Synced => {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} {}",
                                        woffices_ui::icons::CHECK,
                                        woffices_ui::tr("Sincronizado", "Synced")
                                    ))
                                    .size(11.0)
                                    .color(Theme::success()),
                                );
                            }
                            PreviewStatus::Warning { page, detail, kind } => {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} {}",
                                        woffices_ui::icons::WARNING,
                                        woffices_ui::tr("Modo visual", "Visual mode")
                                    ))
                                    .size(11.0)
                                    .color(Theme::warning()),
                                )
                                .on_hover_text(format!(
                                    "{} {}: {detail}",
                                    woffices_ui::tr("Página", "Page"),
                                    page + 1
                                ));
                                if matches!(
                                    kind,
                                    PreviewIssueKind::UnsupportedTextEdit
                                        | PreviewIssueKind::UnsupportedRedaction
                                ) && woffices_ui::ghost_button(
                                    ui,
                                    woffices_ui::tr("Usar visual", "Use visual"),
                                    false,
                                )
                                .clicked()
                                {
                                    do_convert_visual = Some(*kind);
                                }
                            }
                            PreviewStatus::Idle => {}
                        }
                    }
                    if count > 0
                        && !self.saving_edit_copy
                        && ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(woffices_ui::tr("Guardar…", "Save…"))
                                        .size(11.5)
                                        .strong()
                                        .color(egui::Color32::WHITE),
                                )
                                .fill(Theme::accent_fill())
                                .rounding(egui::Rounding::same(woffices_ui::theme::RADIUS_PILL)),
                            )
                            .on_hover_text(woffices_ui::tr(
                                "Guardar copia editada del PDF",
                                "Save edited PDF copy",
                            ))
                            .clicked()
                    {
                        do_save = true;
                    }
                    if count > 0
                        && !self.saving_edit_copy
                        && woffices_ui::ghost_button(ui, woffices_ui::icons::FLOPPY_DISK, false)
                            .on_hover_text(woffices_ui::tr(
                                "Sobrescribir el archivo original (crea respaldo .bak)",
                                "Overwrite original file (creates .bak backup)",
                            ))
                            .clicked()
                    {
                        do_overwrite_prompt = true;
                    }
                    if woffices_ui::ghost_button(
                        ui,
                        format!(
                            "{} {}",
                            woffices_ui::icons::X,
                            woffices_ui::tr("Salir", "Exit")
                        ),
                        false,
                    )
                    .on_hover_text(woffices_ui::tr("Salir del modo edición", "Exit edit mode"))
                    .clicked()
                    {
                        close_mode = true;
                    }
                });
            });

        // Si un popup de la cinta estaba abierto al empezar el fotograma (p. ej. al hacer
        // clic en una fuente) o sigue abierto, bloqueamos los clics al lienzo detrás de él.
        let popup_still_open = ctx.memory(egui::Memory::any_popup_open);
        self.editor_popup_blocking_canvas = popup_was_open || popup_still_open;

        // No contamina `text_box_defaults` cuando el usuario solo ajusta un bloque existente.
        let editing_existing_textbox = self
            .selected_edit_id
            .and_then(|id| self.edit_draft.find(id))
            .is_some_and(|(_, op)| matches!(op, EditOperation::TextBox(_)));
        let has_inline_sel = self
            .active_text_box
            .as_ref()
            .filter(|a| Some(a.id) == self.selected_edit_id)
            .and_then(|a| a.selected_chars)
            .is_some_and(|(s, e)| s < e);
        if let Some(fam) = next_family {
            if !editing_existing_textbox && !has_inline_sel {
                self.text_box_defaults.family = fam;
            }
            if has_inline_sel {
                self.apply_inline_or_block_style(|st| st.family = fam);
            } else {
                self.apply_style_to_active_textbox(|tb| {
                    tb.family = fam;
                    tb.spans.clear();
                    tb.font_hint = None;
                    tb.preserve_original_font = false;
                });
                if let Some(active) = &mut self.active_text_box {
                    active.focus_requested = true;
                }
            }
        }
        if let Some(sz) = next_size {
            if !editing_existing_textbox {
                self.text_box_defaults.font_size = sz;
            }
            self.apply_style_to_active_textbox(|tb| tb.font_size = sz);
        }
        if toggle_bold {
            let v = !active_style.2;
            if !editing_existing_textbox && !has_inline_sel {
                self.text_box_defaults.bold = v;
            }
            if has_inline_sel {
                self.apply_inline_or_block_style(|st| st.bold = v);
            } else {
                self.apply_style_to_active_textbox(|tb| {
                    tb.bold = v;
                    tb.spans.clear();
                    tb.font_hint = None;
                    tb.preserve_original_font = false;
                });
                if let Some(active) = &mut self.active_text_box {
                    active.focus_requested = true;
                }
            }
        }
        if toggle_italic {
            let v = !active_style.3;
            if !editing_existing_textbox && !has_inline_sel {
                self.text_box_defaults.italic = v;
            }
            if has_inline_sel {
                self.apply_inline_or_block_style(|st| st.italic = v);
            } else {
                self.apply_style_to_active_textbox(|tb| {
                    tb.italic = v;
                    tb.spans.clear();
                    tb.font_hint = None;
                    tb.preserve_original_font = false;
                });
                if let Some(active) = &mut self.active_text_box {
                    active.focus_requested = true;
                }
            }
        }
        if let Some(c) = next_color {
            if !editing_existing_textbox && !has_inline_sel {
                self.text_box_defaults.color = c;
            }
            if has_inline_sel {
                self.apply_inline_or_block_style(|st| st.color = c);
            } else {
                self.apply_style_to_active_textbox(|tb| {
                    tb.color = c;
                    tb.spans.clear();
                });
                if let Some(active) = &mut self.active_text_box {
                    active.focus_requested = true;
                }
            }
        }
        if let Some(a) = next_align {
            if !editing_existing_textbox {
                self.text_box_defaults.align = a;
            }
            self.apply_style_to_active_textbox(|tb| tb.align = a);
        }
        if let Some(lh) = next_line_height {
            if !editing_existing_textbox {
                self.text_box_defaults.line_height = lh;
            }
            self.apply_style_to_active_textbox(|tb| tb.line_height = lh);
        }
        if let Some(ind) = next_indent {
            if !editing_existing_textbox {
                self.text_box_defaults.first_line_indent = ind;
            }
            self.apply_style_to_active_textbox(|tb| tb.first_line_indent = ind);
        }

        if do_insert_image {
            self.insert_image_dialog();
        }
        if do_highlight {
            if !self.selection_rects().is_empty() {
                self.highlight_selection();
            } else if self.edit_tool == EditorTool::Highlight {
                self.edit_tool = EditorTool::Select;
                self.selection = None;
            } else {
                self.commit_active_text_box();
                self.selected_edit_id = None;
                self.overlay_drag = None;
                self.edit_tool = EditorTool::Highlight;
                self.show_toast(woffices_ui::tr(
                    "Modo resaltador: arrastra o haz doble clic sobre el texto.",
                    "Highlight mode: drag or double-click text to highlight.",
                ));
            }
        }
        if let Some(sel_id) = delete_selected {
            self.active_text_box = None;
            if self.edit_draft.remove(sel_id) {
                self.selected_edit_id = None;
                self.show_toast(woffices_ui::tr("Cambio eliminado.", "Change removed."));
            }
        }
        if let Some(rm_id) = remove_change_id {
            if self.active_text_box.as_ref().is_some_and(|a| a.id == rm_id) {
                self.active_text_box = None;
            }
            if self.edit_draft.remove(rm_id) {
                if self.selected_edit_id == Some(rm_id) {
                    self.selected_edit_id = None;
                }
                self.overlay_drag = None;
                self.show_toast(woffices_ui::tr("Cambio eliminado.", "Change removed."));
            }
        }
        if let Some((jump_id, jump_page)) = jump_to_change {
            self.commit_active_text_box();
            if let Some(page) = jump_page {
                self.goto_page(page);
            }
            self.selected_edit_id = Some(jump_id);
        }
        if do_undo {
            self.commit_active_text_box();
            self.undo_edit();
        }
        if do_redo {
            self.commit_active_text_box();
            self.redo_edit();
        }
        if let Some(kind) = do_convert_visual {
            let converted = match kind {
                PreviewIssueKind::UnsupportedTextEdit => self
                    .edit_draft
                    .replace_native_text_with_overlays(PdfColor::white()),
                PreviewIssueKind::UnsupportedRedaction => self
                    .edit_draft
                    .replace_redactions_with_covers(PdfColor::white()),
                PreviewIssueKind::Failed => 0,
            };
            if converted > 0 {
                self.selected_edit_id = None;
                self.active_text_box = None;
                self.show_toast(woffices_ui::tr(
                    "Convertido a modo visual (tapado + texto).",
                    "Converted to visual mode (cover + text).",
                ));
            }
        }
        if do_save {
            self.commit_active_text_box();
            self.save_edit_copy();
        }
        if do_overwrite_prompt {
            self.commit_active_text_box();
            self.pending_overwrite_confirm = true;
        }
        if close_mode {
            self.commit_active_text_box();
            self.edit_mode = false;
            self.edit_tool = EditorTool::Select;
            self.selected_edit_id = None;
            self.overlay_drag = None;
            self.hovered_block = None;
        }
    }

    /// Limpia la textura en vivo y la caché del worker de vista previa.
    pub(super) fn reset_edit_preview_state(&mut self) {
        self.preview_revision = self.preview_revision.wrapping_add(1);
        self.preview_last_draft_rev = self.edit_draft.revision();
        self.preview_last_theme = self.page_theme;
        self.preview_last_zoom = self.zoom;
        self.preview_last_ppp = self.pixels_per_point;
        self.preview_debounce_at = None;
        self.preview_page_ready.clear();
        self.preview_page_textures.clear();
        self.preview_status = PreviewStatus::Idle;
        if let Some(worker) = self.preview_worker.as_ref() {
            worker.clear_cache();
        }
    }

    /// Reenvía a PDFium los bytes generados por `woffices-pdf-preview` o muestra avisos.
    pub(super) fn drain_preview_events(&mut self) {
        while let Ok(event) = self.preview_receiver.try_recv() {
            match event {
                PreviewEvent::Ready {
                    generation,
                    revision,
                    page,
                    pdf_bytes,
                } => {
                    if generation != self.open_generation || revision != self.preview_revision {
                        continue;
                    }
                    // `woffices-pdf` descarta peticiones cuya generación no coincide con
                    // `current_generation` (`self.generation`), que avanza también al hacer
                    // zoom, cambiar tema o alternar dos páginas.
                    let _ = self.requests.send(RenderRequest::RenderPreviewPage {
                        pdf_bytes,
                        page,
                        zoom: self.zoom,
                        pixels_per_point: self.pixels_per_point,
                        theme: self.page_theme,
                        quality: RenderQuality::Sharp,
                        generation: self.generation,
                        revision,
                    });
                }
                PreviewEvent::UnsupportedRedaction {
                    generation,
                    revision,
                    page,
                    detail,
                } => {
                    if generation != self.open_generation || revision != self.preview_revision {
                        continue;
                    }
                    self.preview_page_ready.remove(&page);
                    self.preview_status = PreviewStatus::Warning {
                        page,
                        detail,
                        kind: PreviewIssueKind::UnsupportedRedaction,
                    };
                }
                PreviewEvent::UnsupportedTextEdit {
                    generation,
                    revision,
                    page,
                    detail,
                } => {
                    if generation != self.open_generation || revision != self.preview_revision {
                        continue;
                    }
                    self.preview_page_ready.remove(&page);
                    self.preview_status = PreviewStatus::Warning {
                        page,
                        detail,
                        kind: PreviewIssueKind::UnsupportedTextEdit,
                    };
                }
                PreviewEvent::Failed {
                    generation,
                    revision,
                    page,
                    detail,
                } => {
                    if generation != self.open_generation || revision != self.preview_revision {
                        continue;
                    }
                    self.preview_page_ready.remove(&page);
                    self.preview_status = PreviewStatus::Warning {
                        page,
                        detail,
                        kind: PreviewIssueKind::Failed,
                    };
                }
            }
        }
    }

    /// Programa la regeneración real con PDFium tras 180 ms sin cambios (debounce)
    /// y mantiene el repintado despierto mientras el worker responde.
    pub(super) fn pump_preview_sync(&mut self, ctx: &egui::Context) {
        const DEBOUNCE: Duration = Duration::from_millis(180);
        const POLL_INTERVAL: Duration = Duration::from_millis(50);

        let draft_rev = self.edit_draft.revision();
        let draft_changed = draft_rev != self.preview_last_draft_rev;
        let zoom_changed = (self.zoom - self.preview_last_zoom).abs() > 0.01;
        let ppp_changed = (self.pixels_per_point - self.preview_last_ppp).abs() > 0.01;
        let theme_changed = self.page_theme != self.preview_last_theme;
        if draft_changed || zoom_changed || ppp_changed || theme_changed {
            self.preview_last_draft_rev = draft_rev;
            self.preview_last_zoom = self.zoom;
            self.preview_last_ppp = self.pixels_per_point;
            self.preview_last_theme = self.page_theme;
            if draft_changed {
                self.preview_page_ready.clear();
            }
            self.preview_revision = self.preview_revision.wrapping_add(1);
            if self.edit_draft.is_dirty() {
                self.preview_debounce_at = Some(Instant::now() + DEBOUNCE);
                if self.overlay_drag.is_some() || self.active_text_box.is_some() {
                    self.preview_status = PreviewStatus::Editing;
                } else if draft_changed || !matches!(self.preview_status, PreviewStatus::Synced) {
                    self.preview_status = PreviewStatus::Updating;
                }
            } else {
                self.preview_debounce_at = None;
                self.preview_status = PreviewStatus::Idle;
                return;
            }
        }

        if !self.edit_draft.is_dirty() {
            return;
        }
        if self.overlay_drag.is_some() || self.active_text_box.is_some() {
            self.preview_debounce_at = Some(Instant::now() + DEBOUNCE);
            if !matches!(self.preview_status, PreviewStatus::Editing) {
                self.preview_status = PreviewStatus::Editing;
            }
            return;
        }

        let Some(due) = self.preview_debounce_at else {
            // Mientras el hilo de vista previa o PDFium está procesando, pide
            // repintados breves para vaciar el canal sin esperar movimiento del ratón.
            if matches!(self.preview_status, PreviewStatus::Updating) {
                ctx.request_repaint_after(POLL_INTERVAL);
            }
            return;
        };
        let now = Instant::now();
        if now < due {
            ctx.request_repaint_after(due - now);
            return;
        }

        self.preview_debounce_at = None;
        let Some(source) = self.current_path.clone() else {
            return;
        };
        let Some(worker) = self.preview_worker.as_ref() else {
            self.preview_status = PreviewStatus::Idle;
            return;
        };

        let target_page = self
            .selected_edit_id
            .and_then(|id| self.edit_draft.find(id))
            .and_then(|(_, op)| edit_op_page(op))
            .or_else(|| {
                self.edit_draft
                    .operations()
                    .iter()
                    .any(|op| edit_op_page(op) == Some(self.current_page))
                    .then_some(self.current_page)
            })
            .or_else(|| self.edit_draft.operations().first().and_then(edit_op_page));

        let Some(page) = target_page else {
            self.preview_status = PreviewStatus::Idle;
            return;
        };
        self.preview_revision = self.preview_revision.wrapping_add(1);
        if !matches!(self.preview_status, PreviewStatus::Synced) {
            self.preview_status = PreviewStatus::Updating;
        }
        ctx.request_repaint_after(POLL_INTERVAL);
        worker.schedule(
            source,
            page,
            self.edit_draft.operations().to_vec(),
            self.open_generation,
            self.preview_revision,
        );
    }

    /// Mantiene subidas a GPU las texturas de los overlays `InsertImage` activos.
    pub(super) fn sync_edit_image_textures(&mut self, ctx: &egui::Context) {
        let active_ids: HashSet<u64> = self.edit_draft.ids().iter().copied().collect();
        self.edit_image_textures
            .retain(|id, _| active_ids.contains(id));

        for (&id, op) in self
            .edit_draft
            .ids()
            .iter()
            .zip(self.edit_draft.operations())
        {
            if self.edit_image_textures.contains_key(&id) {
                continue;
            }
            if let EditOperation::InsertImage {
                pixels,
                pixel_width,
                pixel_height,
                ..
            } = op
            {
                let size = [*pixel_width as usize, *pixel_height as usize];
                let max_tex = ctx.input(|i| i.max_texture_side).min(8192);
                let expected_len = size[0].checked_mul(size[1]).and_then(|n| n.checked_mul(4));
                if size[0] > 0
                    && size[1] > 0
                    && size[0] <= max_tex
                    && size[1] <= max_tex
                    && expected_len == Some(pixels.len())
                {
                    let img = egui::ColorImage::from_rgba_unmultiplied(size, pixels);
                    let handle = ctx.load_texture(
                        format!("edit_img_{id}"),
                        img,
                        egui::TextureOptions::LINEAR,
                    );
                    self.edit_image_textures.insert(id, handle);
                }
            }
        }
    }

    /// Abre el selector de archivo PNG e inserta la imagen centrada en la página actual.
    pub(super) fn insert_image_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter(woffices_ui::tr("Imagen PNG", "PNG image"), &["png"])
            .pick_file()
        else {
            return;
        };
        let rgba = match image::open(&path) {
            Ok(img) => img.to_rgba8(),
            Err(err) => {
                self.show_toast(if woffices_ui::is_english() {
                    format!("Could not load image: {err}")
                } else {
                    format!("No se pudo cargar la imagen: {err}")
                });
                return;
            }
        };
        let (pw, ph) = rgba.dimensions();
        if pw == 0 || ph == 0 {
            self.show_toast(woffices_ui::tr(
                "La imagen está vacía.",
                "The image is empty.",
            ));
            return;
        }
        let page = self.current_page;
        let page_size = self
            .page_sizes
            .get(page)
            .copied()
            .unwrap_or(egui::vec2(595.0, 842.0));
        let max_w = (page_size.x * 0.45).clamp(60.0, 220.0);
        let target_w = max_w.min(pw as f32);
        let target_h = (target_w * (ph as f32 / pw as f32)).max(12.0);
        let x = ((page_size.x - target_w) * 0.5).max(8.0);
        let y = ((page_size.y - target_h) * 0.5).max(8.0);
        let id = self.edit_draft.push_with_id(EditOperation::InsertImage {
            page,
            rect: PdfRect::new(x, y, target_w, target_h),
            pixels: rgba.into_raw(),
            pixel_width: pw,
            pixel_height: ph,
        });
        self.selected_edit_id = Some(id);
        self.show_toast(woffices_ui::tr(
            "Imagen insertada. Arrastra o redimensiona desde la esquina.",
            "Image inserted. Drag or resize from the corner.",
        ));
    }

    /// Agrupa y cachea los bloques de párrafo editables de cada hoja cargada.
    pub(super) fn sync_detected_text_blocks(&mut self) {
        if !self.edit_mode {
            return;
        }
        for &(page, _) in &self.edit_page_rects {
            if self.cached_text_blocks.contains_key(&page) {
                continue;
            }
            if let Some(page_text) = self.page_texts.get(&page) {
                let blocks = group_page_text_blocks(page, page_text);
                self.cached_text_blocks.insert(page, blocks);
            }
        }
    }

    pub(super) fn hit_test_detected_block(&self, screen: egui::Pos2) -> Option<EditableTextBlock> {
        for &(page, page_rect) in &self.edit_page_rects {
            if !page_rect.contains(screen) {
                continue;
            }
            let Some(blocks) = self.cached_text_blocks.get(&page) else {
                continue;
            };
            for block in blocks {
                let already_replaced = self.edit_draft.operations().iter().any(|op| {
                    matches!(
                        op,
                        EditOperation::TextBox(tb)
                            if tb.page == page
                                && tb.original_rect.is_some_and(|orig| {
                                    (orig.x - block.rect.x).abs() < 1.5
                                        && (orig.y - block.rect.y).abs() < 1.5
                                        && (orig.width - block.rect.width).abs() < 1.5
                                })
                    )
                });
                if already_replaced {
                    continue;
                }
                let r = egui::Rect::from_min_size(
                    page_rect.min + egui::vec2(block.rect.x * self.zoom, block.rect.y * self.zoom),
                    egui::vec2(block.rect.width * self.zoom, block.rect.height * self.zoom),
                )
                .expand(3.0);
                if r.contains(screen) {
                    return Some(block.clone());
                }
            }
        }
        None
    }

    pub(super) fn apply_inline_or_block_style(
        &mut self,
        mutate: impl FnMut(&mut woffices_core::TextSpanStyle),
    ) {
        let Some((active_id, Some((start, end)))) = self
            .active_text_box
            .as_ref()
            .map(|a| (a.id, a.selected_chars))
        else {
            return;
        };
        if start >= end {
            return;
        }
        self.apply_style_to_active_textbox(|tb| {
            let def = woffices_core::TextSpanStyle::new(tb.family, tb.bold, tb.italic, tb.color);
            let collapsed = woffices_core::apply_style_to_char_range(
                &mut tb.spans,
                &tb.text,
                def,
                start,
                end,
                mutate,
            );
            if let Some(uniform) = collapsed {
                tb.family = uniform.family;
                tb.bold = uniform.bold;
                tb.italic = uniform.italic;
                tb.color = uniform.color;
                tb.font_hint = None;
                tb.preserve_original_font = false;
            }
        });
        let _ = active_id;
    }

    pub(super) fn apply_style_to_active_textbox(&mut self, mutate: impl FnOnce(&mut TextBoxEdit)) {
        let Some(sel_id) = self.selected_edit_id else {
            return;
        };
        let Some((_, EditOperation::TextBox(mut tb))) =
            self.edit_draft.find(sel_id).map(|(i, o)| (i, o.clone()))
        else {
            return;
        };
        let before = EditOperation::TextBox(tb.clone());
        mutate(&mut tb);
        let after = EditOperation::TextBox(tb);
        if self
            .active_text_box
            .as_ref()
            .is_some_and(|a| a.id == sel_id)
        {
            self.edit_draft.update_in_place(sel_id, after);
        } else {
            self.edit_draft.commit_replace(sel_id, before, after);
        }
    }

    pub(super) fn commit_active_text_box(&mut self) {
        let Some(active) = self.active_text_box.take() else {
            return;
        };
        let Some((_, current)) = self.edit_draft.find(active.id).map(|(i, o)| (i, o.clone()))
        else {
            return;
        };
        let is_empty_new = matches!(
            &current,
            EditOperation::TextBox(tb) if tb.original_rect.is_none() && tb.text.trim().is_empty()
        );
        let untouched_new = active.created_on_open
            && (current == active.initial
                || textbox_only_height_changed(&active.initial, &current));
        if is_empty_new || untouched_new {
            self.edit_draft.remove(active.id);
            if self.selected_edit_id == Some(active.id) {
                self.selected_edit_id = None;
            }
            return;
        }
        if !active.created_on_open
            && current != active.initial
            && !textbox_only_height_changed(&active.initial, &current)
        {
            self.edit_draft
                .commit_replace(active.id, active.initial, current);
        }
    }

    pub(super) fn cancel_active_text_box(&mut self) {
        let Some(active) = self.active_text_box.take() else {
            return;
        };
        if active.created_on_open {
            self.edit_draft.remove(active.id);
            if self.selected_edit_id == Some(active.id) {
                self.selected_edit_id = None;
            }
        } else {
            self.edit_draft.update_in_place(active.id, active.initial);
        }
    }

    /// Dibuja el `TextEdit` multilínea directamente dentro del cuadro azul activo.
    pub(super) fn render_active_text_box_editor(&mut self, ctx: &egui::Context) {
        if !self.edit_mode || self.overlay_drag.is_some() {
            return;
        }
        let Some(active_id) = self.active_text_box.as_ref().map(|a| a.id) else {
            return;
        };
        let Some((_, EditOperation::TextBox(mut tb))) =
            self.edit_draft.find(active_id).map(|(i, o)| (i, o.clone()))
        else {
            self.active_text_box = None;
            return;
        };
        let Some((_, page_rect)) = self.edit_page_rects.iter().find(|(p, _)| *p == tb.page) else {
            return;
        };

        let modal_open = self.edit_text.is_some()
            || self.sticky_note_draft.is_some()
            || self.open_note_popup.is_some()
            || self.pending_overwrite_confirm
            || self.pending_page_op_dialog.is_some()
            || self.extract_pages_dialog.is_some()
            || self.pending_close_tab.is_some()
            || self.pending_close_app
            || self.pending_redaction_fallback.is_some();

        if !modal_open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.cancel_active_text_box();
            return;
        }

        if !page_rect.is_finite()
            || !self.zoom.is_finite()
            || self.zoom <= 0.0
            || !tb.rect.x.is_finite()
            || !tb.rect.y.is_finite()
            || !tb.rect.width.is_finite()
            || !tb.rect.height.is_finite()
        {
            return;
        }
        let box_rect = egui::Rect::from_min_size(
            page_rect.min + egui::vec2(tb.rect.x * self.zoom, tb.rect.y * self.zoom),
            egui::vec2(tb.rect.width * self.zoom, tb.rect.height * self.zoom),
        );
        if !box_rect.is_finite()
            || !self.canvas_rect.is_finite()
            || !box_rect.intersects(self.canvas_rect.expand(40.0))
        {
            return;
        }
        let box_w = box_rect.width().clamp(24.0, 4096.0);
        let raw_px = tb.font_size * self.zoom;
        let px_size = if raw_px.is_finite() {
            raw_px.clamp(7.0, 160.0)
        } else {
            11.0
        };
        let safe_lh = if tb.line_height.is_finite() {
            tb.line_height.clamp(1.05, 2.5)
        } else {
            1.3
        };
        let safe_indent = if tb.first_line_indent.is_finite() {
            tb.first_line_indent.clamp(0.0, 48.0) * self.zoom
        } else {
            0.0
        };
        let active_hint = if tb.preserve_original_font && tb.spans.is_empty() {
            tb.font_hint
        } else {
            None
        };
        let font_id =
            Theme::pdf_editor_font_hinted(tb.family, tb.bold, tb.italic, active_hint, px_size);
        let synthetic_italic =
            tb.italic && !Theme::has_pdf_editor_font_hinted(tb.family, tb.bold, true, active_hint);
        let align = tb.align;
        let leading_space = if align == PdfTextAlign::Left {
            safe_indent
        } else {
            0.0
        };
        let to_u8 = |v: f32| {
            let safe = if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            };
            (safe * 255.0).round() as u8
        };
        let fg = egui::Color32::from_rgba_unmultiplied(
            to_u8(tb.color.r),
            to_u8(tb.color.g),
            to_u8(tb.color.b),
            255,
        );
        let need_focus = !modal_open
            && self
                .active_text_box
                .as_ref()
                .is_some_and(|a| a.focus_requested);
        if !modal_open && let Some(active) = &mut self.active_text_box {
            active.focus_requested = false;
        }

        let old_text = tb.text.clone();
        let active_spans = tb.spans.clone();
        let default_span_style =
            woffices_core::TextSpanStyle::new(tb.family, tb.bold, tb.italic, tb.color);
        let mut text_changed = false;
        let mut updated_selection: Option<Option<(usize, usize)>> = None;
        let mut galley_h_px = 0.0_f32;
        let mut galley_rows_count = 0_usize;
        let mut layouter = |ui: &egui::Ui, string: &str, _wrap_width: f32| {
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = box_w;
            job.halign = egui::Align::LEFT;
            let spans_match = !active_spans.is_empty()
                && active_spans.iter().map(|s| s.text.len()).sum::<usize>() == string.len();
            if spans_match {
                for (idx, span) in active_spans.iter().enumerate() {
                    let span_font = Theme::pdf_editor_font(
                        span.style.family,
                        span.style.bold,
                        span.style.italic,
                        px_size,
                    );
                    let span_syn_italic = span.style.italic
                        && !Theme::has_pdf_editor_font(span.style.family, span.style.bold, true);
                    let span_fg = egui::Color32::from_rgba_unmultiplied(
                        to_u8(span.style.color.r),
                        to_u8(span.style.color.g),
                        to_u8(span.style.color.b),
                        255,
                    );
                    job.append(
                        &span.text,
                        if idx == 0 { leading_space } else { 0.0 },
                        egui::TextFormat {
                            font_id: span_font,
                            color: span_fg,
                            italics: span_syn_italic,
                            line_height: Some(px_size * safe_lh),
                            ..Default::default()
                        },
                    );
                }
            } else {
                job.append(
                    string,
                    leading_space,
                    egui::TextFormat {
                        font_id: font_id.clone(),
                        color: fg,
                        italics: synthetic_italic,
                        line_height: Some(px_size * safe_lh),
                        ..Default::default()
                    },
                );
            }
            let mut galley = ui.fonts(|f| f.layout_job(job));
            align_galley_rows(&mut galley, box_w, align);
            // Usamos la última pasada de layout para que al borrar un `\n`
            // no quede retenida la altura anterior.
            galley_h_px = galley.size().y;
            galley_rows_count = galley.rows.len();
            galley
        };
        // `.constrain(false)` evita que egui empuje el cuadro hacia arriba cuando
        // el bloque es alto (con zoom fuerte) y sobresale por abajo del viewport.
        egui::Area::new(egui::Id::new(("active_text_box_editor", active_id)))
            .order(egui::Order::Middle)
            .interactable(!modal_open)
            .constrain(false)
            .fixed_pos(box_rect.min)
            .show(ctx, |ui| {
                ui.set_clip_rect(self.canvas_rect.intersect(ui.clip_rect()));
                ui.set_min_width(box_w);
                ui.set_max_width(box_w);
                let edit = egui::TextEdit::multiline(&mut tb.text)
                    .id(egui::Id::new(("active_tb_input", active_id)))
                    .frame(false)
                    .margin(egui::Margin::ZERO)
                    .desired_width(box_w)
                    .layouter(&mut layouter);
                let output = edit.show(ui);
                let resp = output.response;
                if need_focus {
                    resp.request_focus();
                }
                if resp.changed() {
                    text_changed = true;
                }
                // Solo actualizamos el rango guardado mientras el TextEdit conserva el foco;
                // así abrir el selector de fuentes o pulsar B/I no borra la palabra sombreada.
                if resp.has_focus() {
                    let sel = output.cursor_range.and_then(|cr| {
                        let [a, b] = cr.sorted_cursors();
                        (a.ccursor.index < b.ccursor.index)
                            .then_some((a.ccursor.index, b.ccursor.index))
                    });
                    updated_selection = Some(sel);
                }
            });

        if let Some(sel) = updated_selection
            && let Some(active) = &mut self.active_text_box
        {
            active.selected_chars = sel;
        }

        if text_changed && !tb.spans.is_empty() {
            woffices_core::sync_text_spans(&mut tb.spans, &old_text, &tb.text, default_span_style);
        }

        let needed_h = (galley_h_px / self.zoom).max(tb.font_size * safe_lh);
        let pending_h = self
            .active_text_box
            .as_ref()
            .is_some_and(|a| a.pending_height_sync);
        let sync_height = text_changed || pending_h;
        let height_grew = needed_h.is_finite() && needed_h > tb.rect.height + 0.5;
        let height_differs = needed_h.is_finite() && (needed_h - tb.rect.height).abs() > 0.5;

        // Si en el editor no hubo ajuste automático de línea, ampliamos el ancho
        // mínimo según métricas AFM para que `wrap_text_lines` al salir/guardar
        // no mueva la última palabra a una segunda línea.
        let explicit_lines = tb.text.split('\n').count();
        let mut width_grew = false;
        if sync_height && galley_rows_count == explicit_lines {
            let max_est_w = if !tb.spans.is_empty()
                && tb.spans.iter().map(|s| s.text.len()).sum::<usize>() == tb.text.len()
            {
                let mut cur_w = if tb.align == PdfTextAlign::Left {
                    tb.first_line_indent.max(0.0)
                } else {
                    0.0
                };
                let mut best_w = 0.0_f32;
                for span in &tb.spans {
                    for (idx, seg) in span.text.split('\n').enumerate() {
                        if idx > 0 {
                            best_w = best_w.max(cur_w);
                            cur_w = 0.0;
                        }
                        cur_w += woffices_core::estimate_text_width(
                            seg,
                            tb.font_size,
                            span.style.family,
                            span.style.bold,
                        );
                    }
                }
                best_w.max(cur_w)
            } else {
                tb.text
                    .split('\n')
                    .enumerate()
                    .map(|(idx, line)| {
                        let indent = if idx == 0 && tb.align == PdfTextAlign::Left {
                            tb.first_line_indent.max(0.0)
                        } else {
                            0.0
                        };
                        woffices_core::estimate_text_width(line, tb.font_size, tb.family, tb.bold)
                            + indent
                    })
                    .fold(0.0_f32, f32::max)
            };
            if max_est_w.is_finite() {
                let raw_target_w = max_est_w + 3.0;
                let target_w = match self.page_sizes.get(tb.page) {
                    Some(size) if size.x.is_finite() => {
                        raw_target_w.min((size.x - tb.rect.x - 4.0).max(tb.rect.width))
                    }
                    _ => raw_target_w,
                };
                if target_w > tb.rect.width + 0.5 {
                    tb.rect.width = target_w;
                    width_grew = true;
                }
            }
        }

        if text_changed || height_grew || width_grew || (sync_height && height_differs) {
            if needed_h.is_finite() && (sync_height || needed_h > tb.rect.height) {
                tb.rect.height = needed_h;
            }
            self.edit_draft
                .update_in_place(active_id, EditOperation::TextBox(tb));
        }

        if let Some(active) = &mut self.active_text_box {
            if text_changed {
                // Esperamos una pasada más de layout para reflejar el texto nuevo
                // (p. ej. al borrar el último `\n` o ensanchar la última palabra).
                active.pending_height_sync = true;
            } else if active.pending_height_sync && !height_differs && !width_grew {
                active.pending_height_sync = false;
            }
        }
    }

    /// Gestiona selección, arrastre, redimensionado, doble clic y borrado de overlays.
    pub(super) fn handle_edit_overlay_interactions(&mut self, ctx: &egui::Context) {
        if self.edit_mode
            && self.edit_tool == EditorTool::Highlight
            && self.edit_text.is_none()
            && self.context_menu.is_none()
        {
            self.hovered_block = None;
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.edit_tool = EditorTool::Select;
                self.selection = None;
                return;
            }
            if ctx
                .pointer_hover_pos()
                .is_some_and(|pos| self.canvas_rect.contains(pos))
            {
                ctx.set_cursor_icon(egui::CursorIcon::Text);
            }
            return;
        }
        if !self.edit_mode
            || self.edit_tool != EditorTool::Select
            || self.edit_text.is_some()
            || self.context_menu.is_some()
        {
            self.hovered_block = None;
            return;
        }

        // No permitir que clics sobre desplegables/popups de la cinta (p. ej. el selector
        // de fuentes) atraviesen hacia el lienzo y cierren o pisen el cuadro detrás.
        let over_foreground = ctx.pointer_hover_pos().is_some_and(|pos| {
            ctx.layer_id_at(pos)
                .is_some_and(|layer| layer.order >= egui::Order::Foreground)
        });
        if self.overlay_drag.is_none()
            && (self.editor_popup_blocking_canvas
                || ctx.memory(egui::Memory::any_popup_open)
                || over_foreground)
        {
            self.hovered_block = None;
            return;
        }

        // Actualiza el bloque punteado bajo el cursor.
        let hover_pos = ctx.pointer_hover_pos();
        self.hovered_block = hover_pos
            .filter(|pos| self.canvas_rect.contains(*pos))
            .and_then(|pos| self.hit_test_detected_block(pos))
            .map(|b| (b.page, b.rect));
        if self.hovered_block.is_some() && self.overlay_drag.is_none() {
            ctx.set_cursor_icon(egui::CursorIcon::Text);
        }

        // Tecla Supr/Backspace borra y Ctrl+D duplica el overlay seleccionado si no hay foco en texto.
        let editing_text = self.active_text_box.is_some() || ctx.memory(|m| m.focused()).is_some();
        if !editing_text && let Some(sel_id) = self.selected_edit_id {
            let (do_delete, do_duplicate) = ctx.input(|i| {
                (
                    i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace),
                    i.modifiers.command && i.key_pressed(egui::Key::D),
                )
            });
            if do_delete {
                if self.edit_draft.remove(sel_id) {
                    self.selected_edit_id = None;
                    self.overlay_drag = None;
                    self.show_toast(woffices_ui::tr("Cambio eliminado.", "Change removed."));
                }
                return;
            }
            if do_duplicate {
                let copy = self
                    .edit_draft
                    .find(sel_id)
                    .and_then(|(_, op)| duplicate_edit_operation(op));
                if let Some(next_op) = copy {
                    let new_id = self.edit_draft.push_with_id(next_op);
                    self.selected_edit_id = Some(new_id);
                    self.overlay_drag = None;
                    self.show_toast(woffices_ui::tr("Cambio duplicado.", "Change duplicated."));
                } else {
                    self.show_toast(woffices_ui::tr(
                        "Este tipo de cambio no se puede duplicar.",
                        "This change type cannot be duplicated.",
                    ));
                }
                return;
            }
        }

        let (pressed, down, released, double_clicked, pos) = ctx.input(|input| {
            (
                input.pointer.primary_pressed(),
                input.pointer.primary_down(),
                input.pointer.primary_released(),
                input
                    .pointer
                    .button_double_clicked(egui::PointerButton::Primary),
                input.pointer.interact_pos(),
            )
        });
        let Some(pointer_pos) = pos else {
            if released
                && let Some(drag) = self.overlay_drag.take()
                && let Some((_, after)) = self.edit_draft.find(drag.id).map(|(i, o)| (i, o.clone()))
            {
                self.edit_draft.commit_replace(drag.id, drag.before, after);
            }
            return;
        };

        if let Some(drag) = self.overlay_drag.clone() {
            if down {
                let delta = (pointer_pos - drag.start_screen) / self.zoom.max(0.1);
                let next = transform_edit_operation_with_handle(
                    &drag.before,
                    delta,
                    drag.resize,
                    drag.box_handle,
                    drag.aspect_ratio,
                );
                self.edit_draft.update_in_place(drag.id, next);
                return;
            }
            if released {
                self.overlay_drag = None;
                if let Some((_, after)) = self.edit_draft.find(drag.id).map(|(i, o)| (i, o.clone()))
                    && self
                        .active_text_box
                        .as_ref()
                        .is_none_or(|a| a.id != drag.id)
                {
                    self.edit_draft.commit_replace(drag.id, drag.before, after);
                }
                return;
            }
        }

        if !self.canvas_rect.contains(pointer_pos) {
            return;
        }

        if double_clicked
            && let Some((id, op)) = self.hit_test_edit_overlay(pointer_pos)
            && !matches!(op, EditOperation::TextBox(_))
        {
            self.open_edit_existing_overlay(id, &op);
            return;
        }

        if pressed {
            // Prioridad 1: los 8 tiradores o el borde del TextBox seleccionado.
            if let Some(sel_id) = self.selected_edit_id
                && let Some((_, op)) = self.edit_draft.find(sel_id)
                && matches!(op, EditOperation::TextBox(_))
                && let Some(op_page) = edit_op_page(op)
                && let Some((_, page_rect)) =
                    self.edit_page_rects.iter().find(|(p, _)| *p == op_page)
                && let Some(screen_rect) = edit_operation_screen_rect(page_rect.min, op, self.zoom)
            {
                let handle = box_handle_at(screen_rect.expand(2.0), pointer_pos);
                if handle != woffices_ui::reader::BoxHandle::None {
                    self.overlay_drag = Some(OverlayDrag {
                        id: sel_id,
                        resize: handle != woffices_ui::reader::BoxHandle::Border,
                        box_handle: Some(handle),
                        start_screen: pointer_pos,
                        before: op.clone(),
                        aspect_ratio: None,
                    });
                    return;
                }
                // Clic dentro del TextBox ya activo: dejar que egui::TextEdit mueva el cursor.
                if self
                    .active_text_box
                    .as_ref()
                    .is_some_and(|a| a.id == sel_id)
                    && screen_rect.contains(pointer_pos)
                {
                    return;
                }
            }

            // Prioridad 2: asa inferior derecha para imágenes, capas y AddText clásico.
            if let Some(sel_id) = self.selected_edit_id
                && let Some((_, op)) = self.edit_draft.find(sel_id)
                && !matches!(op, EditOperation::TextBox(_))
                && let Some(op_page) = edit_op_page(op)
                && let Some((_, page_rect)) =
                    self.edit_page_rects.iter().find(|(p, _)| *p == op_page)
                && let Some(screen_rect) = edit_operation_screen_rect(page_rect.min, op, self.zoom)
                && edit_resize_handle_rect(screen_rect.expand(2.0))
                    .expand(4.0)
                    .contains(pointer_pos)
            {
                let aspect_ratio = match op {
                    EditOperation::InsertImage { rect, .. } if rect.height > 0.0 => {
                        Some(rect.width / rect.height)
                    }
                    _ => None,
                };
                self.overlay_drag = Some(OverlayDrag {
                    id: sel_id,
                    resize: true,
                    box_handle: None,
                    start_screen: pointer_pos,
                    before: op.clone(),
                    aspect_ratio,
                });
                return;
            }

            // Prioridad 3: clic en cualquier overlay ya existente.
            if let Some((id, op)) = self.hit_test_edit_overlay(pointer_pos) {
                self.commit_active_text_box();
                self.selected_edit_id = Some(id);
                if let EditOperation::TextBox(tb) = &op {
                    // Descarta la vista previa sincronizada de esta página para evitar
                    // texto duplicado debajo del TextEdit si la fuente real era más ancha.
                    self.preview_page_ready.remove(&tb.page);
                    self.active_text_box = Some(ActiveTextBox {
                        id,
                        initial: op,
                        created_on_open: false,
                        focus_requested: true,
                        pending_height_sync: false,
                        selected_chars: None,
                    });
                } else {
                    self.overlay_drag = Some(OverlayDrag {
                        id,
                        resize: false,
                        box_handle: None,
                        start_screen: pointer_pos,
                        before: op,
                        aspect_ratio: None,
                    });
                }
                return;
            }

            // Prioridad 4: clic en un párrafo punteado detectado → edición directa en tiempo real.
            if let Some(block) = self.hit_test_detected_block(pointer_pos) {
                self.commit_active_text_box();
                let max_page_w = self.page_sizes.get(block.page).map(|s| s.x);
                let bg_color = self.sample_page_bg_color(block.page, block.rect);
                let op = textbox_from_detected_block(&block, max_page_w, bg_color);
                let id = self.edit_draft.push_with_id(op.clone());
                self.selected_edit_id = Some(id);
                self.active_text_box = Some(ActiveTextBox {
                    id,
                    initial: op,
                    created_on_open: true,
                    focus_requested: true,
                    pending_height_sync: false,
                    selected_chars: None,
                });
                return;
            }

            // Clic en vacío: confirmar y cerrar el cuadro activo.
            self.commit_active_text_box();
            self.selected_edit_id = None;
        }
    }

    pub(super) fn hit_test_edit_overlay(&self, screen: egui::Pos2) -> Option<(u64, EditOperation)> {
        let ids = self.edit_draft.ids();
        let ops = self.edit_draft.operations();
        for idx in (0..ops.len()).rev() {
            let op = &ops[idx];
            let Some(op_page) = edit_op_page(op) else {
                continue;
            };
            let Some((_, page_rect)) = self.edit_page_rects.iter().find(|(p, _)| *p == op_page)
            else {
                continue;
            };
            if let Some(screen_rect) = edit_operation_screen_rect(page_rect.min, op, self.zoom)
                && screen_rect.expand(3.0).contains(screen)
            {
                let id = ids.get(idx).copied()?;
                return Some((id, op.clone()));
            }
        }
        None
    }

    pub(super) fn open_edit_existing_overlay(&mut self, id: u64, op: &EditOperation) {
        match op {
            EditOperation::AddText {
                page,
                x,
                y,
                text,
                font_size,
                color,
                family,
                bold,
                italic,
            } => {
                self.edit_text = Some(EditTextDraft {
                    editing_id: Some(id),
                    page: *page,
                    x: *x,
                    y: *y,
                    original_text: String::new(),
                    text: text.clone(),
                    font_size: *font_size,
                    font_family: *family,
                    bold: *bold,
                    italic: *italic,
                    color: *color,
                    replace_rects: Vec::new(),
                    replace_mode: ReplaceMode::Cover,
                    bg_color: PdfColor::white(),
                });
            }
            EditOperation::ReplaceText {
                page,
                rect,
                original,
                replacement,
            } => {
                self.edit_text = Some(EditTextDraft {
                    editing_id: Some(id),
                    page: *page,
                    x: rect.x,
                    y: rect.y + rect.height,
                    original_text: original.clone(),
                    text: replacement.clone(),
                    font_size: (rect.height * 0.86).clamp(6.0, 72.0),
                    font_family: PdfFontFamily::Helvetica,
                    bold: false,
                    italic: false,
                    color: PdfColor::black(),
                    replace_rects: vec![(*page, *rect)],
                    replace_mode: ReplaceMode::Native,
                    bg_color: PdfColor::white(),
                });
            }
            EditOperation::StickyNote {
                page,
                rect,
                contents,
                color,
            } => {
                self.sticky_note_draft = Some(StickyNoteDraft {
                    editing_id: Some(id),
                    page: *page,
                    rect: *rect,
                    contents: contents.clone(),
                    color: *color,
                });
            }
            _ => {}
        }
    }

    pub(super) fn render_edit_pending_pill(&mut self, ctx: &egui::Context) {
        if self.edit_mode {
            return;
        }
        let count = self.edit_draft.operations().len();
        if count == 0 && !self.saving_edit_copy {
            return;
        }
        let canvas = self.canvas_rect;
        if canvas.width() < 260.0 || canvas.height() < 120.0 {
            return;
        }
        let mut do_undo = false;
        let mut do_redo = false;
        let mut do_save = false;
        let mut do_discard = false;

        egui::Area::new(egui::Id::new("reader_edit_pending_pill"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2(canvas.left() + 16.0, canvas.bottom() - 50.0))
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(Theme::bg_surface())
                    .stroke(egui::Stroke::new(1.0_f32, Theme::border_card()))
                    .rounding(egui::Rounding::same(woffices_ui::theme::RADIUS_PILL))
                    .inner_margin(egui::Margin::symmetric(12.0, 5.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let status = if self.saving_edit_copy {
                                woffices_ui::tr("Guardando copia…", "Saving copy…").to_owned()
                            } else if woffices_ui::is_english() {
                                if count == 1 {
                                    "1 unsaved change".to_owned()
                                } else {
                                    format!("{count} unsaved changes")
                                }
                            } else if count == 1 {
                                "1 cambio sin guardar".to_owned()
                            } else {
                                format!("{count} cambios sin guardar")
                            };
                            ui.label(
                                egui::RichText::new(status)
                                    .size(11.5)
                                    .color(Theme::warning()),
                            );
                            if !self.saving_edit_copy {
                                if self.edit_draft.can_undo()
                                    && woffices_ui::ghost_button(
                                        ui,
                                        woffices_ui::icons::CARET_DOUBLE_LEFT,
                                        false,
                                    )
                                    .on_hover_text(woffices_ui::tr(
                                        "Deshacer cambio (Ctrl Z)",
                                        "Undo change (Ctrl Z)",
                                    ))
                                    .clicked()
                                {
                                    do_undo = true;
                                }
                                if self.edit_draft.can_redo()
                                    && woffices_ui::ghost_button(
                                        ui,
                                        woffices_ui::icons::CARET_DOUBLE_RIGHT,
                                        false,
                                    )
                                    .on_hover_text(woffices_ui::tr(
                                        "Rehacer cambio (Ctrl Y)",
                                        "Redo change (Ctrl Y)",
                                    ))
                                    .clicked()
                                {
                                    do_redo = true;
                                }
                                if woffices_ui::ghost_button(ui, woffices_ui::icons::X, false)
                                    .on_hover_text(woffices_ui::tr(
                                        "Descartar cambios sin guardar",
                                        "Discard unsaved changes",
                                    ))
                                    .clicked()
                                {
                                    do_discard = true;
                                }
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new(woffices_ui::tr(
                                                "Guardar copia…",
                                                "Save copy…",
                                            ))
                                            .size(11.5)
                                            .strong()
                                            .color(egui::Color32::WHITE),
                                        )
                                        .fill(Theme::accent_fill())
                                        .rounding(
                                            egui::Rounding::same(woffices_ui::theme::RADIUS_PILL),
                                        ),
                                    )
                                    .clicked()
                                {
                                    do_save = true;
                                }
                            }
                        });
                    });
            });

        if do_undo {
            self.undo_edit();
        }
        if do_redo {
            self.redo_edit();
        }
        if do_discard {
            self.edit_draft.clear();
            self.selected_edit_id = None;
            self.overlay_drag = None;
            self.active_text_box = None;
            self.edit_image_textures.clear();
            self.reset_edit_preview_state();
            if let Some(path) = self.current_path.as_ref() {
                self.edit_drafts.remove(path);
            }
            self.show_toast(woffices_ui::tr(
                "Cambios descartados.",
                "Changes discarded.",
            ));
        }
        if do_save {
            self.save_edit_copy();
        }
    }

    pub(super) fn render_close_tab_confirm(&mut self, ctx: &egui::Context) {
        let Some(index) = self.pending_close_tab else {
            return;
        };
        let count = self.edit_draft.operations().len();
        let mut save = false;
        let mut discard = false;
        let mut cancel = false;

        egui::Window::new(woffices_ui::tr("Cambios sin guardar", "Unsaved changes"))
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_min_width(340.0);
                ui.set_max_width(420.0);
                ui.label(if woffices_ui::is_english() {
                    format!("There are {count} unsaved edit(s) in this tab.")
                } else {
                    format!("Hay {count} cambio(s) de edición sin guardar en esta pestaña.")
                });
                ui.add_space(8.0);
                render_wip_edit_warning(ui);
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(woffices_ui::tr(
                                    "Guardar copia…",
                                    "Save copy…",
                                ))
                                .strong()
                                .color(egui::Color32::WHITE),
                            )
                            .fill(Theme::accent_fill()),
                        )
                        .clicked()
                    {
                        save = true;
                    }
                    if ui.button(woffices_ui::tr("Descartar", "Discard")).clicked() {
                        discard = true;
                    }
                    if ui.button(woffices_ui::tr("Cancelar", "Cancel")).clicked()
                        || ctx.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        cancel = true;
                    }
                });
            });

        if save {
            self.pending_close_tab = None;
            self.save_edit_copy();
        } else if discard {
            self.pending_close_tab = None;
            self.force_close_tab(index);
        } else if cancel {
            self.pending_close_tab = None;
        }
    }

    pub(super) fn render_shortcuts_dialog_and_overlays(&mut self, ctx: &egui::Context) {
        render_shortcuts_dialog(ctx, &mut self.show_shortcuts);
        self.render_extract_pages_dialog(ctx);
        self.render_close_app_confirm(ctx);
    }

    pub(super) fn open_extract_pages_dialog(&mut self) {
        if self.saving_edit_copy {
            self.show_toast(woffices_ui::tr(
                "Ya hay un guardado en curso…",
                "A save operation is already running…",
            ));
            return;
        }
        let Some(source) = self.current_path.clone() else {
            return;
        };
        if self.total_pages < 2 {
            return;
        }
        let default_range = format!("{}", self.current_page + 1);
        self.extract_pages_dialog = Some(ExtractPagesDialog {
            source,
            total_pages: self.total_pages,
            range_input: default_range,
            error: None,
        });
    }

    pub(super) fn start_merge_pdfs_dialog(&mut self) {
        if self.saving_edit_copy {
            self.show_toast(woffices_ui::tr(
                "Ya hay un guardado en curso…",
                "A save operation is already running…",
            ));
            return;
        }
        let Some(sources) = rfd::FileDialog::new()
            .set_title(woffices_ui::tr(
                "Selecciona dos o más PDFs para unir",
                "Select two or more PDFs to merge",
            ))
            .add_filter("PDF", &["pdf"])
            .pick_files()
        else {
            return;
        };
        if sources.len() < 2 {
            self.show_toast(woffices_ui::tr(
                "Selecciona al menos dos archivos PDF para unir.",
                "Select at least two PDF files to merge.",
            ));
            return;
        }
        let Some(target) = rfd::FileDialog::new()
            .set_title(woffices_ui::tr("Guardar PDF unido", "Save merged PDF"))
            .set_file_name(woffices_ui::tr(
                "documento-unido.pdf",
                "merged-document.pdf",
            ))
            .add_filter("PDF", &["pdf"])
            .save_file()
        else {
            return;
        };
        match spawn_merge_pdfs(sources, target, self.edit_save_sender.clone()) {
            Ok(()) => {
                self.saving_edit_copy = true;
                self.show_toast(woffices_ui::tr("Uniendo PDFs…", "Merging PDFs…"));
            }
            Err(err) => {
                self.show_toast(format!("No se pudo iniciar la unión: {err}"));
            }
        }
    }

    fn render_extract_pages_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.extract_pages_dialog.take() else {
            return;
        };
        let mut submit = false;
        let mut cancel = false;

        egui::Window::new(woffices_ui::tr("Extraer páginas", "Extract pages"))
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_min_width(340.0);
                ui.set_max_width(420.0);
                ui.label(if woffices_ui::is_english() {
                    format!(
                        "Enter pages or ranges from 1 to {} (e.g. 1-3, 5):",
                        dialog.total_pages
                    )
                } else {
                    format!(
                        "Indica páginas o rangos del 1 al {} (p. ej. 1-3, 5):",
                        dialog.total_pages
                    )
                });
                ui.add_space(6.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut dialog.range_input)
                        .desired_width(f32::INFINITY),
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    submit = true;
                }
                if let Some(err) = &dialog.error {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(err).size(11.5).color(Theme::danger()));
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(woffices_ui::tr("Extraer…", "Extract…"))
                                    .strong()
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(Theme::accent_fill()),
                        )
                        .clicked()
                    {
                        submit = true;
                    }
                    if ui.button(woffices_ui::tr("Cancelar", "Cancel")).clicked()
                        || ctx.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        cancel = true;
                    }
                });
            });

        if cancel {
            return;
        }
        if submit {
            match woffices_pdf_edit::parse_page_range(&dialog.range_input, dialog.total_pages) {
                Ok(pages) => {
                    let stem = dialog
                        .source
                        .file_stem()
                        .and_then(|n| n.to_str())
                        .unwrap_or("documento");
                    if let Some(target) = rfd::FileDialog::new()
                        .set_title(woffices_ui::tr(
                            "Guardar páginas extraídas",
                            "Save extracted pages",
                        ))
                        .set_file_name(format!("{stem} (extracto).pdf"))
                        .add_filter("PDF", &["pdf"])
                        .save_file()
                    {
                        match spawn_extract_pages(
                            dialog.source,
                            target,
                            pages,
                            self.edit_save_sender.clone(),
                        ) {
                            Ok(()) => {
                                self.saving_edit_copy = true;
                                self.show_toast(woffices_ui::tr(
                                    "Extrayendo páginas…",
                                    "Extracting pages…",
                                ));
                            }
                            Err(err) => {
                                self.show_toast(format!("No se pudo iniciar la extracción: {err}"));
                            }
                        }
                    }
                }
                Err(err) => {
                    dialog.error = Some(err.to_string());
                    self.extract_pages_dialog = Some(dialog);
                }
            }
        } else {
            self.extract_pages_dialog = Some(dialog);
        }
    }

    pub(super) fn render_close_app_confirm(&mut self, ctx: &egui::Context) {
        if !self.pending_close_app {
            return;
        }
        let mut dirty_items: Vec<(Option<PathBuf>, String, usize)> = Vec::new();
        if self.edit_draft.is_dirty() {
            let name = self
                .current_path
                .as_deref()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or("PDF")
                .to_owned();
            dirty_items.push((
                self.current_path.clone(),
                name,
                self.edit_draft.operations().len(),
            ));
        }
        for (path, count) in self.edit_drafts.dirty_docs() {
            if self.current_path.as_ref() == Some(&path) {
                continue;
            }
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("PDF")
                .to_owned();
            dirty_items.push((Some(path), name, count));
        }
        let total_docs = dirty_items.len();
        let total_ops: usize = dirty_items.iter().map(|(_, _, n)| *n).sum();
        let saving = self.saving_edit_copy;
        let current_dirty = self.edit_draft.is_dirty();

        let mut save_action = false;
        let mut close_anyway = false;
        let mut cancel = false;

        egui::Window::new(woffices_ui::tr(
            "Guardar antes de cerrar",
            "Save before closing",
        ))
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            ui.set_min_width(360.0);
            ui.set_max_width(440.0);
            if saving {
                ui.add(
                    egui::Label::new(woffices_ui::tr(
                        "Hay un guardado de PDF en curso. Si cierras ahora, el archivo podría quedar incompleto.",
                        "A PDF save operation is still running. Closing now could leave the file incomplete.",
                    ))
                    .wrap(),
                );
            } else {
                ui.add(
                    egui::Label::new(if woffices_ui::is_english() {
                        format!(
                            "You have {total_ops} unsaved edit(s) in {total_docs} document(s). Save a copy before closing?"
                        )
                    } else {
                        format!(
                            "Tienes {total_ops} cambio(s) sin guardar en {total_docs} documento(s). ¿Quieres guardar una copia antes de cerrar?"
                        )
                    })
                    .wrap(),
                );
            }
            if !dirty_items.is_empty() {
                ui.add_space(6.0);
                for (_, name, count) in dirty_items.iter().take(5) {
                    ui.label(
                        egui::RichText::new(if woffices_ui::is_english() {
                            format!("• {name} ({count})")
                        } else {
                            format!("• {name} ({count} cambio/s)")
                        })
                        .size(11.5)
                        .color(Theme::text_secondary()),
                    );
                }
                if dirty_items.len() > 5 {
                    let extra = dirty_items.len() - 5;
                    ui.label(
                        egui::RichText::new(if woffices_ui::is_english() {
                            format!("… and {extra} more")
                        } else {
                            format!("… y {extra} más")
                        })
                        .size(11.0)
                        .color(Theme::text_muted()),
                    );
                }
            }
            ui.add_space(8.0);
            render_wip_edit_warning(ui);
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if !saving && !dirty_items.is_empty() {
                    let save_label = if current_dirty {
                        woffices_ui::tr("Guardar copia…", "Save copy…")
                    } else {
                        woffices_ui::tr("Ir a guardar…", "Go to save…")
                    };
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(save_label)
                                    .strong()
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(Theme::accent_fill()),
                        )
                        .clicked()
                    {
                        save_action = true;
                    }
                }
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new(woffices_ui::tr(
                                "Cerrar sin guardar",
                                "Close without saving",
                            ))
                            .color(Theme::danger()),
                        ),
                    )
                    .clicked()
                {
                    close_anyway = true;
                }
                if ui.button(woffices_ui::tr("Cancelar", "Cancel")).clicked()
                    || ctx.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    cancel = true;
                }
            });
        });

        if save_action {
            self.pending_close_app = false;
            if current_dirty {
                self.save_edit_copy();
            } else if let Some((Some(path), _, _)) = dirty_items.into_iter().next() {
                if let Some(tab_idx) = self.tabs.items().iter().position(|t| t.path == path) {
                    self.switch_to_tab(tab_idx);
                    self.screen = Screen::Reader;
                    self.save_edit_copy();
                } else {
                    self.load_active(&path, None);
                    self.screen = Screen::Reader;
                    self.save_edit_copy();
                }
            }
        } else if close_anyway {
            self.pending_close_app = false;
            self.allow_close_app = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if cancel {
            self.pending_close_app = false;
        }
    }

    pub(super) fn render_redaction_fallback_dialog(&mut self, ctx: &egui::Context) {
        let Some(fallback) = self.pending_redaction_fallback.clone() else {
            return;
        };
        let mut convert_and_save = false;
        let mut cancel = false;

        let (title, lead, warning, button_label) = if fallback.is_text_edit {
            (
                woffices_ui::tr(
                    "No se pudo editar el texto nativo",
                    "Could not edit native text",
                ),
                if woffices_ui::is_english() {
                    format!(
                        "Could not rewrite original text on page {}: {}",
                        fallback.page + 1,
                        fallback.detail
                    )
                } else {
                    format!(
                        "No se pudo reescribir el texto original en la página {}: {}",
                        fallback.page + 1,
                        fallback.detail
                    )
                },
                woffices_ui::tr(
                    "Puedes usar tapado visual y escribir el texto nuevo encima (el original seguirá dentro del PDF).",
                    "You can use a visual cover and place the new text on top (original remains in the PDF).",
                ),
                woffices_ui::tr("Tapar y escribir encima", "Cover and write on top"),
            )
        } else {
            (
                woffices_ui::tr(
                    "No se puede eliminar definitivamente",
                    "Cannot permanently redact",
                ),
                if woffices_ui::is_english() {
                    format!(
                        "Could not permanently remove content on page {}: {}",
                        fallback.page + 1,
                        fallback.detail
                    )
                } else {
                    format!(
                        "No se pudo borrar de forma permanente en la página {}: {}",
                        fallback.page + 1,
                        fallback.detail
                    )
                },
                woffices_ui::tr(
                    "Puedes cambiar a tapado visual: el área quedará cubierta en blanco, pero el contenido original seguirá dentro del archivo PDF.",
                    "You can switch to a visual cover: the area turns white, but original content remains inside the PDF.",
                ),
                woffices_ui::tr("Cambiar a tapado visual", "Switch to visual cover"),
            )
        };

        egui::Window::new(title)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_min_width(340.0);
                ui.set_max_width(420.0);
                ui.add(egui::Label::new(lead).wrap());
                ui.add_space(8.0);
                ui.add(
                    egui::Label::new(egui::RichText::new(warning).color(Theme::text_secondary()))
                        .wrap(),
                );
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(button_label)
                                    .strong()
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(Theme::accent_fill()),
                        )
                        .clicked()
                    {
                        convert_and_save = true;
                    }
                    if ui.button(woffices_ui::tr("Cancelar", "Cancel")).clicked() {
                        cancel = true;
                    }
                });
            });

        if convert_and_save {
            self.pending_redaction_fallback = None;
            if self.current_path.as_ref() == Some(&fallback.source) {
                let converted = if fallback.is_text_edit {
                    self.edit_draft
                        .replace_native_text_with_overlays(PdfColor::white())
                } else {
                    self.edit_draft
                        .replace_redactions_with_covers(PdfColor::white())
                };
                if converted > 0 {
                    let ops = self.edit_draft.operations().to_vec();
                    match spawn_save_copy(
                        fallback.source,
                        fallback.target,
                        ops,
                        self.edit_save_sender.clone(),
                    ) {
                        Ok(()) => {
                            self.saving_edit_copy = true;
                            self.show_toast(if fallback.is_text_edit {
                                woffices_ui::tr(
                                    "Cambiado a tapado y texto encima. Guardando copia…",
                                    "Switched to cover + overlay. Saving copy…",
                                )
                            } else {
                                woffices_ui::tr(
                                    "Cambiado a tapado visual. Guardando copia…",
                                    "Switched to visual cover. Saving copy…",
                                )
                            });
                        }
                        Err(err) => {
                            self.show_toast(if woffices_ui::is_english() {
                                format!("Could not start save: {err}")
                            } else {
                                format!("No se pudo iniciar el guardado: {err}")
                            });
                        }
                    }
                }
            }
        } else if cancel {
            self.pending_redaction_fallback = None;
        }
    }

    /// Crea una anotación estándar `/Highlight` a partir de la selección actual.
    pub(super) fn highlight_selection(&mut self) {
        let rects = self.selection_rects();
        if rects.is_empty() {
            self.show_toast(woffices_ui::tr(
                "Selecciona texto primero para resaltar.",
                "Select text first to highlight.",
            ));
            return;
        }
        let mut by_page: BTreeMap<usize, Vec<PdfRect>> = BTreeMap::new();
        for (page, rect) in rects {
            by_page.entry(page).or_default().push(rect);
        }
        let mut count = 0_usize;
        for (page, page_rects) in by_page {
            count += 1;
            self.edit_draft.push(EditOperation::Highlight {
                page,
                rects: page_rects,
                color: self.highlight_color,
            });
        }
        self.selection = None;
        self.show_toast(if woffices_ui::is_english() {
            format!("Highlight added ({count} page(s)). Save to persist as PDF annotation.")
        } else {
            format!("Resaltado añadido ({count} pág.). Guarda para escribir la anotación PDF.")
        });
    }

    pub(super) fn prompt_page_operation(
        &mut self,
        op: woffices_pdf_edit::PageOperation,
        label: String,
    ) {
        if self.saving_edit_copy {
            self.show_toast(woffices_ui::tr(
                "Ya hay un guardado en curso…",
                "A save operation is already running…",
            ));
            return;
        }
        if self.edit_draft.is_dirty() {
            self.show_toast(woffices_ui::tr(
                "Guarda o descarta los cambios de texto antes de modificar páginas.",
                "Save or discard text edits before modifying pages.",
            ));
            return;
        }
        let Some(source) = self.current_path.clone() else {
            return;
        };
        self.pending_page_op_dialog = Some(PendingPageOpDialog {
            source,
            op: PendingFileOp::Page(op),
            label,
        });
    }

    pub(super) fn prompt_annotation_operation(
        &mut self,
        op: woffices_pdf_edit::AnnotationOperation,
        label: String,
    ) {
        if self.saving_edit_copy {
            self.show_toast(woffices_ui::tr(
                "Espera a que termine el guardado actual.",
                "Wait for the current save to finish.",
            ));
            return;
        }
        let Some(source) = self.current_path.clone() else {
            self.show_toast(woffices_ui::tr(
                "No hay ningún documento abierto.",
                "No document is currently open.",
            ));
            return;
        };
        self.pending_page_op_dialog = Some(PendingPageOpDialog {
            source,
            op: PendingFileOp::Annotation(op),
            label,
        });
    }

    pub(super) fn request_overwrite_edits(&mut self) {
        if self.saving_edit_copy || !self.edit_draft.is_dirty() {
            return;
        }
        let Some(source) = self.current_path.clone() else {
            return;
        };
        let reply_id = self.overwrite_reply_seq;
        self.overwrite_reply_seq = self.overwrite_reply_seq.wrapping_add(1);
        let ops = self.edit_draft.operations().to_vec();
        self.reset_edit_preview_state();
        self.saving_edit_copy = true;
        self.pending_overwrite = Some(PendingOverwrite::Edits {
            source,
            operations: ops,
            reply_id,
        });
        let _ = self
            .requests
            .send(RenderRequest::CloseDocument { reply_id });
        self.show_toast(woffices_ui::tr(
            "Creando respaldo .bak y sobrescribiendo original…",
            "Creating .bak backup and overwriting original…",
        ));
    }

    pub(super) fn request_overwrite_page_op(
        &mut self,
        source: PathBuf,
        op: woffices_pdf_edit::PageOperation,
    ) {
        if self.saving_edit_copy {
            return;
        }
        let reply_id = self.overwrite_reply_seq;
        self.overwrite_reply_seq = self.overwrite_reply_seq.wrapping_add(1);
        self.reset_edit_preview_state();
        self.saving_edit_copy = true;
        self.pending_overwrite = Some(PendingOverwrite::PageOp {
            source,
            op,
            reply_id,
        });
        let _ = self
            .requests
            .send(RenderRequest::CloseDocument { reply_id });
        self.show_toast(woffices_ui::tr(
            "Creando respaldo .bak y aplicando operación de página…",
            "Creating .bak backup and applying page operation…",
        ));
    }

    pub(super) fn request_overwrite_annot_op(
        &mut self,
        source: PathBuf,
        op: woffices_pdf_edit::AnnotationOperation,
    ) {
        if self.saving_edit_copy {
            return;
        }
        let reply_id = self.overwrite_reply_seq;
        self.overwrite_reply_seq = self.overwrite_reply_seq.wrapping_add(1);
        self.reset_edit_preview_state();
        self.saving_edit_copy = true;
        self.pending_overwrite = Some(PendingOverwrite::AnnotOp {
            source,
            op,
            reply_id,
        });
        let _ = self
            .requests
            .send(RenderRequest::CloseDocument { reply_id });
        self.show_toast(woffices_ui::tr(
            "Creando respaldo .bak y actualizando anotación…",
            "Creating .bak backup and updating annotation…",
        ));
    }

    pub(super) fn start_pending_overwrite(&mut self, pending: PendingOverwrite) {
        let res = match pending {
            PendingOverwrite::Edits {
                source, operations, ..
            } => spawn_save_overwrite(source, operations, self.edit_save_sender.clone()),
            PendingOverwrite::PageOp { source, op, .. } => {
                spawn_page_operation(source, None, op, self.edit_save_sender.clone())
            }
            PendingOverwrite::AnnotOp { source, op, .. } => {
                spawn_annotation_operation(source, None, op, self.edit_save_sender.clone())
            }
        };
        if let Err(err) = res {
            self.saving_edit_copy = false;
            if let Some(path) = self.current_path.clone() {
                let restore = Some((self.current_page, self.zoom, self.scroll_offset.y));
                self.load_active(&path, restore);
            }
            self.show_toast(if woffices_ui::is_english() {
                format!("Could not start overwrite: {err}")
            } else {
                format!("No se pudo iniciar la sobrescritura: {err}")
            });
        }
    }

    pub(super) fn render_sticky_note_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut draft) = self.sticky_note_draft.take() else {
            return;
        };
        let mut save = false;
        let mut cancel = false;

        egui::Window::new(woffices_ui::tr("Nota adhesiva PDF", "PDF sticky note"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_min_width(300.0);
                ui.add(
                    egui::TextEdit::multiline(&mut draft.contents)
                        .desired_rows(4)
                        .desired_width(300.0)
                        .hint_text(woffices_ui::tr(
                            "Escribe el contenido de la nota…",
                            "Write the note contents…",
                        )),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(woffices_ui::tr("Color:", "Color:"))
                            .size(11.5)
                            .color(Theme::text_secondary()),
                    );
                    for (r, g, b, label) in [
                        (1.0, 0.88, 0.32, woffices_ui::tr("Ámbar", "Amber")),
                        (0.45, 0.78, 1.0, woffices_ui::tr("Azul", "Blue")),
                        (0.48, 0.88, 0.62, woffices_ui::tr("Verde", "Green")),
                    ] {
                        let c = PdfColor::rgba(r, g, b, 1.0);
                        let active = (draft.color.r - r).abs() < 0.05
                            && (draft.color.g - g).abs() < 0.05
                            && (draft.color.b - b).abs() < 0.05;
                        if woffices_ui::ghost_button(ui, label, active).clicked() {
                            draft.color = c;
                        }
                    }
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(woffices_ui::tr("Guardar nota", "Save note"))
                                    .strong()
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(Theme::accent_fill()),
                        )
                        .clicked()
                    {
                        save = true;
                    }
                    if ui.button(woffices_ui::tr("Cancelar", "Cancel")).clicked()
                        || ctx.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        cancel = true;
                    }
                });
            });

        if save {
            let op = EditOperation::StickyNote {
                page: draft.page,
                rect: draft.rect,
                contents: draft.contents,
                color: draft.color,
            };
            if let Some(id) = draft.editing_id
                && let Some((_, before)) = self.edit_draft.find(id).map(|(i, o)| (i, o.clone()))
            {
                self.edit_draft.commit_replace(id, before, op);
            } else {
                let id = self.edit_draft.push_with_id(op);
                self.selected_edit_id = Some(id);
            }
            self.show_toast(woffices_ui::tr(
                "Nota adhesiva añadida al borrador.",
                "Sticky note added to draft.",
            ));
        } else if !cancel {
            self.sticky_note_draft = Some(draft);
        }
    }

    fn render_highlight_color_picker(&mut self, ui: &mut egui::Ui) {
        let popup_id = ui.make_persistent_id("edit_highlight_color_popup");
        let is_open = ui.memory(|m| m.is_popup_open(popup_id));
        let (rect, response) = ui.allocate_exact_size(egui::vec2(28.0, 22.0), egui::Sense::click());
        let response = response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(woffices_ui::tr("Color del resaltado", "Highlight color"));
        if ui.is_rect_visible(rect) {
            let p = ui.painter();
            if is_open || response.hovered() {
                p.rect_filled(
                    rect,
                    egui::Rounding::same(woffices_ui::theme::RADIUS_SM),
                    Theme::bg_hover(),
                );
            }
            if response.has_focus() {
                woffices_ui::theme::paint_focus_ring(
                    p,
                    rect,
                    egui::Rounding::same(woffices_ui::theme::RADIUS_SM),
                );
            }
            let cur = pdf_color_to_color32(self.highlight_color);
            p.circle(
                egui::pos2(rect.left() + 9.0, rect.center().y),
                5.0,
                cur,
                egui::Stroke::new(1.0_f32, Theme::border_subtle()),
            );
            p.text(
                egui::pos2(rect.right() - 7.0, rect.center().y),
                egui::Align2::CENTER_CENTER,
                woffices_ui::icons::CARET_DOWN,
                egui::FontId::proportional(9.5),
                Theme::text_muted(),
            );
        }
        if response.clicked() {
            ui.memory_mut(|m| m.toggle_popup(popup_id));
        }

        egui::popup_below_widget(
            ui,
            popup_id,
            &response,
            egui::PopupCloseBehavior::CloseOnClickOutside,
            |ui| {
                ui.set_min_width(120.0);
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    egui::RichText::new(woffices_ui::tr("RESALTADO", "HIGHLIGHT"))
                        .size(9.5)
                        .strong()
                        .color(Theme::text_muted()),
                );
                for (color, es_name, en_name) in HIGHLIGHT_PRESETS {
                    let active = (self.highlight_color.r - color.r).abs() < 0.02
                        && (self.highlight_color.g - color.g).abs() < 0.02
                        && (self.highlight_color.b - color.b).abs() < 0.02;
                    let (row_rect, row_resp) =
                        ui.allocate_exact_size(egui::vec2(116.0, 24.0), egui::Sense::click());
                    let row_resp = row_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if ui.is_rect_visible(row_rect) {
                        let p = ui.painter();
                        if active || row_resp.hovered() {
                            p.rect_filled(
                                row_rect,
                                egui::Rounding::same(woffices_ui::theme::RADIUS_SM),
                                if active {
                                    Theme::accent_subtle()
                                } else {
                                    Theme::bg_hover()
                                },
                            );
                        }
                        p.circle(
                            egui::pos2(row_rect.left() + 12.0, row_rect.center().y),
                            5.5,
                            pdf_color_to_color32(color),
                            egui::Stroke::new(1.0_f32, Theme::border_subtle()),
                        );
                        p.text(
                            egui::pos2(row_rect.left() + 24.0, row_rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            woffices_ui::tr(es_name, en_name),
                            egui::FontId::proportional(11.5),
                            Theme::text_primary(),
                        );
                        if active {
                            p.text(
                                egui::pos2(row_rect.right() - 10.0, row_rect.center().y),
                                egui::Align2::CENTER_CENTER,
                                woffices_ui::icons::CHECK,
                                egui::FontId::proportional(11.0),
                                Theme::accent(),
                            );
                        }
                    }
                    if row_resp.clicked() {
                        self.highlight_color = color;
                        ui.memory_mut(|m| m.close_popup());
                    }
                }
            },
        );
    }

    fn render_font_family_picker(
        &self,
        ui: &mut egui::Ui,
        current: PdfFontFamily,
        next_family: &mut Option<PdfFontFamily>,
    ) {
        let popup_id = ui.make_persistent_id("edit_font_family_popup");
        let is_open = ui.memory(|m| m.is_popup_open(popup_id));
        let label = format!("{} {}", current.label(), woffices_ui::icons::CARET_DOWN);
        let resp = woffices_ui::ghost_button(ui, label, is_open).on_hover_text(woffices_ui::tr(
            "Elegir familia tipográfica (Base-14 o OFL integrada)",
            "Choose font family (Base-14 or embedded OFL)",
        ));
        if resp.clicked() {
            ui.memory_mut(|m| m.toggle_popup(popup_id));
        }

        egui::popup_below_widget(
            ui,
            popup_id,
            &resp,
            egui::PopupCloseBehavior::CloseOnClickOutside,
            |ui| {
                ui.set_min_width(196.0);
                egui::ScrollArea::vertical()
                    .max_height(340.0)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for (heading, families) in [
                            (
                                woffices_ui::tr("ESTÁNDAR PDF (BASE-14)", "PDF STANDARD (BASE-14)"),
                                PdfFontFamily::STANDARD.as_slice(),
                            ),
                            (
                                woffices_ui::tr("INTEGRADAS (OFL)", "EMBEDDED (OFL)"),
                                PdfFontFamily::EMBEDDED.as_slice(),
                            ),
                        ] {
                            ui.label(
                                egui::RichText::new(heading)
                                    .size(9.5)
                                    .strong()
                                    .color(Theme::text_muted()),
                            );
                            for &fam in families {
                                let active = fam == current;
                                let (row_rect, row_resp) = ui.allocate_exact_size(
                                    egui::vec2(188.0, 26.0),
                                    egui::Sense::click(),
                                );
                                let row_resp =
                                    row_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                if ui.is_rect_visible(row_rect) {
                                    let p = ui.painter();
                                    if active || row_resp.hovered() {
                                        p.rect_filled(
                                            row_rect,
                                            egui::Rounding::same(woffices_ui::theme::RADIUS_SM),
                                            if active {
                                                Theme::accent_subtle()
                                            } else {
                                                Theme::bg_hover()
                                            },
                                        );
                                    }
                                    if row_resp.has_focus() {
                                        woffices_ui::theme::paint_focus_ring(
                                            p,
                                            row_rect,
                                            egui::Rounding::same(woffices_ui::theme::RADIUS_SM),
                                        );
                                    }
                                    let preview_font =
                                        Theme::pdf_editor_font(fam, false, false, 12.5);
                                    p.text(
                                        egui::pos2(row_rect.left() + 10.0, row_rect.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        fam.label(),
                                        preview_font,
                                        Theme::text_primary(),
                                    );
                                    if active {
                                        p.text(
                                            egui::pos2(
                                                row_rect.right() - 10.0,
                                                row_rect.center().y,
                                            ),
                                            egui::Align2::CENTER_CENTER,
                                            woffices_ui::icons::CHECK,
                                            egui::FontId::proportional(11.0),
                                            Theme::accent(),
                                        );
                                    }
                                }
                                if row_resp.clicked() {
                                    *next_family = Some(fam);
                                    ui.memory_mut(|m| m.close_popup());
                                }
                            }
                            ui.add_space(3.0);
                        }
                    });
            },
        );
    }

    fn render_changes_popover(
        &self,
        ui: &mut egui::Ui,
        count: usize,
    ) -> (Option<(u64, Option<usize>)>, Option<u64>) {
        let popup_id = ui.make_persistent_id("edit_changes_list_popup");
        let is_open = ui.memory(|m| m.is_popup_open(popup_id));
        let label = format!(
            "{} {} ({count})",
            woffices_ui::icons::LIST,
            woffices_ui::tr("Cambios", "Changes")
        );
        let response =
            woffices_ui::ghost_button(ui, label, is_open).on_hover_text(woffices_ui::tr(
                "Ver y gestionar cambios pendientes en el borrador",
                "Inspect and manage pending draft changes",
            ));
        if response.clicked() {
            ui.memory_mut(|m| m.toggle_popup(popup_id));
        }

        let mut jump_to = None;
        let mut remove_id = None;
        egui::popup_below_widget(
            ui,
            popup_id,
            &response,
            egui::PopupCloseBehavior::CloseOnClickOutside,
            |ui| {
                ui.set_min_width(270.0);
                ui.label(
                    egui::RichText::new(woffices_ui::tr("CAMBIOS SIN GUARDAR", "UNSAVED CHANGES"))
                        .size(9.5)
                        .strong()
                        .color(Theme::text_muted()),
                );
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .id_salt("edit_changes_popover_scroll")
                    .max_height(260.0)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for (id, op) in self
                            .edit_draft
                            .ids()
                            .iter()
                            .copied()
                            .zip(self.edit_draft.operations())
                        {
                            let page = edit_op_page(op);
                            let selected = self.selected_edit_id == Some(id);
                            let summary = edit_operation_summary(op);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let row_w = 232.0;
                                let (row_rect, row_resp) = ui.allocate_exact_size(
                                    egui::vec2(row_w, 24.0),
                                    egui::Sense::click(),
                                );
                                let row_resp =
                                    row_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                if ui.is_rect_visible(row_rect) {
                                    let p = ui.painter();
                                    if selected || row_resp.hovered() {
                                        p.rect_filled(
                                            row_rect,
                                            egui::Rounding::same(woffices_ui::theme::RADIUS_SM),
                                            if selected {
                                                Theme::accent_subtle()
                                            } else {
                                                Theme::bg_hover()
                                            },
                                        );
                                    }
                                    let page_text =
                                        page.map(|pg| format!("p. {}", pg + 1)).unwrap_or_default();
                                    p.text(
                                        egui::pos2(row_rect.left() + 6.0, row_rect.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        summary,
                                        egui::FontId::proportional(11.5),
                                        Theme::text_primary(),
                                    );
                                    if !page_text.is_empty() {
                                        p.text(
                                            egui::pos2(row_rect.right() - 6.0, row_rect.center().y),
                                            egui::Align2::RIGHT_CENTER,
                                            page_text,
                                            egui::FontId::monospace(10.0),
                                            Theme::text_muted(),
                                        );
                                    }
                                }
                                if row_resp.clicked() {
                                    jump_to = Some((id, page));
                                    ui.memory_mut(|m| m.close_popup());
                                }
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new(woffices_ui::icons::TRASH)
                                                .size(12.0)
                                                .color(Theme::text_secondary()),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_text(woffices_ui::tr(
                                        "Eliminar cambio",
                                        "Delete change",
                                    ))
                                    .clicked()
                                {
                                    remove_id = Some(id);
                                }
                            });
                        }
                    });
            },
        );
        (jump_to, remove_id)
    }

    pub(super) fn render_overwrite_confirm_dialog(&mut self, ctx: &egui::Context) {
        if !self.pending_overwrite_confirm {
            return;
        }
        let mut confirm = false;
        let mut cancel = false;
        let filename = self
            .current_path
            .as_deref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("PDF");

        egui::Window::new(woffices_ui::tr(
            "Sobrescribir archivo original",
            "Overwrite original file",
        ))
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            ui.set_min_width(340.0);
            ui.set_max_width(420.0);
            ui.add(
                egui::Label::new(if woffices_ui::is_english() {
                    format!("Overwrite \"{filename}\" directly on disk?")
                } else {
                    format!("¿Sobrescribir \"{filename}\" directamente en disco?")
                })
                .wrap(),
            );
            ui.add_space(6.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(woffices_ui::tr(
                        "Antes de escribir se guardará una copia de respaldo (.bak) junto al archivo original.",
                        "A backup copy (.bak) will be saved next to the original file before writing.",
                    ))
                    .color(Theme::text_secondary()),
                )
                .wrap(),
            );
            ui.add_space(8.0);
            render_wip_edit_warning(ui);
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new(woffices_ui::tr(
                                "Sobrescribir con .bak",
                                "Overwrite with .bak",
                            ))
                            .strong()
                            .color(egui::Color32::WHITE),
                        )
                        .fill(Theme::danger_fill()),
                    )
                    .clicked()
                {
                    confirm = true;
                }
                if ui.button(woffices_ui::tr("Cancelar", "Cancel")).clicked()
                    || ctx.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    cancel = true;
                }
            });
        });

        if confirm {
            self.pending_overwrite_confirm = false;
            self.request_overwrite_edits();
        } else if cancel {
            self.pending_overwrite_confirm = false;
        }
    }

    pub(super) fn render_page_op_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.pending_page_op_dialog.clone() else {
            return;
        };
        let mut save_copy = false;
        let mut overwrite = false;
        let mut cancel = false;

        let title = match dialog.op {
            PendingFileOp::Page(_) => woffices_ui::tr("Operación de página", "Page operation"),
            PendingFileOp::Annotation(_) => {
                woffices_ui::tr("Anotación guardada", "Saved annotation")
            }
        };
        egui::Window::new(title)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_min_width(340.0);
                ui.set_max_width(420.0);
                ui.add(egui::Label::new(&dialog.label).wrap());
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(woffices_ui::tr(
                            "Elige guardar una copia nueva (recomendado) o sobrescribir el original creando respaldo .bak.",
                            "Choose saving a new copy (recommended) or overwriting the original with a .bak backup.",
                        ))
                        .color(Theme::text_secondary()),
                    )
                    .wrap(),
                );
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(woffices_ui::tr(
                                    "Guardar copia…",
                                    "Save copy…",
                                ))
                                .strong()
                                .color(egui::Color32::WHITE),
                            )
                            .fill(Theme::accent_fill()),
                        )
                        .clicked()
                    {
                        save_copy = true;
                    }
                    if ui
                        .button(woffices_ui::tr("Sobrescribir (.bak)", "Overwrite (.bak)"))
                        .clicked()
                    {
                        overwrite = true;
                    }
                    if ui.button(woffices_ui::tr("Cancelar", "Cancel")).clicked()
                        || ctx.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        cancel = true;
                    }
                });
            });

        if save_copy {
            self.pending_page_op_dialog = None;
            let stem = dialog
                .source
                .file_stem()
                .and_then(|n| n.to_str())
                .unwrap_or("documento");
            let default_suffix = match dialog.op {
                PendingFileOp::Page(_) => "paginas",
                PendingFileOp::Annotation(_) => "anotaciones",
            };
            if let Some(target) = rfd::FileDialog::new()
                .set_title(woffices_ui::tr("Guardar copia editada", "Save edited copy"))
                .set_file_name(format!("{stem} ({default_suffix}).pdf"))
                .add_filter("PDF", &["pdf"])
                .save_file()
            {
                let res = match dialog.op {
                    PendingFileOp::Page(op) => spawn_page_operation(
                        dialog.source,
                        Some(target),
                        op,
                        self.edit_save_sender.clone(),
                    ),
                    PendingFileOp::Annotation(op) => spawn_annotation_operation(
                        dialog.source,
                        Some(target),
                        op,
                        self.edit_save_sender.clone(),
                    ),
                };
                match res {
                    Ok(()) => {
                        self.saving_edit_copy = true;
                        self.show_toast(woffices_ui::tr(
                            "Guardando cambios en copia nueva…",
                            "Saving changes to a new copy…",
                        ));
                    }
                    Err(err) => {
                        self.show_toast(format!("No se pudo iniciar el guardado: {err}"));
                    }
                }
            }
        } else if overwrite {
            self.pending_page_op_dialog = None;
            match dialog.op {
                PendingFileOp::Page(op) => self.request_overwrite_page_op(dialog.source, op),
                PendingFileOp::Annotation(op) => self.request_overwrite_annot_op(dialog.source, op),
            }
        } else if cancel {
            self.pending_page_op_dialog = None;
        }
    }
}

fn render_wip_edit_warning(ui: &mut egui::Ui) {
    egui::Frame::none()
        .fill(Theme::warning().gamma_multiply(0.12))
        .stroke(egui::Stroke::new(
            1.0_f32,
            Theme::warning().gamma_multiply(0.6),
        ))
        .rounding(egui::Rounding::same(woffices_ui::theme::RADIUS_SM))
        .inner_margin(egui::Margin::symmetric(8.0, 6.0))
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(format!(
                        "{} {}",
                        woffices_ui::icons::WARNING,
                        woffices_ui::tr(
                            "Edición en desarrollo (WIP): el resultado puede variar o fallar en algunos PDFs. Revisa la copia guardada antes de sustituir el original.",
                            "Editing is work in progress (WIP): results may vary or fail on some PDFs. Review the saved copy before replacing the original.",
                        )
                    ))
                    .size(11.5)
                    .color(Theme::warning()),
                )
                .wrap(),
            );
        });
}

fn pdf_color_to_color32(color: PdfColor) -> egui::Color32 {
    let ch = |v: f32| {
        if v.is_finite() {
            (v.clamp(0.0, 1.0) * 255.0).round() as u8
        } else {
            0
        }
    };
    egui::Color32::from_rgb(ch(color.r), ch(color.g), ch(color.b))
}
