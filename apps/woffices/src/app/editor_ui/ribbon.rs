//! Cinta superior de edición y popover de cambios pendientes.

use super::super::*;
use super::{
    ActiveTextStyle, PendingTextStyleActions, active_text_style_for, render_inline_style_buttons,
    render_text_color_picker,
};

impl WofficesApp {
    pub(in crate::app) fn render_edit_mode_bar(&mut self, ctx: &egui::Context) {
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
                EditOperation::TextBox(tb) => Some(active_text_style_for(tb, inline_range)),
                _ => None,
            })
            .unwrap_or(ActiveTextStyle {
                family: self.text_box_defaults.family,
                font_size: self.text_box_defaults.font_size,
                bold: self.text_box_defaults.bold,
                italic: self.text_box_defaults.italic,
                underline: self.text_box_defaults.underline,
                strikethrough: self.text_box_defaults.strikethrough,
                script: woffices_core::PdfTextScript::Normal,
                letter_spacing: self.text_box_defaults.letter_spacing,
                color: self.text_box_defaults.color,
                align: self.text_box_defaults.align,
                line_height: self.text_box_defaults.line_height,
                first_line_indent: self.text_box_defaults.first_line_indent,
            });

        let mut close_mode = false;
        let mut select_clicked = false;
        let mut do_undo = false;
        let mut do_redo = false;
        let mut do_save = false;
        let mut do_overwrite_prompt = false;
        let mut do_highlight = false;
        let mut do_underline = false;
        let mut do_strikeout = false;
        let mut do_insert_image = false;
        let mut do_open_signatures = false;
        let mut do_convert_visual: Option<PreviewIssueKind> = None;
        let mut delete_selected = None;
        let mut style_actions = PendingTextStyleActions::default();
        let mut jump_to_change: Option<(u64, Option<usize>)> = None;
        let mut remove_change_id: Option<u64> = None;
        let count = self.edit_draft.operations().len();
        let popup_was_open = ctx.memory(egui::Memory::any_popup_open);

        egui::TopBottomPanel::top("reader_edit_ribbon")
            .frame(
                egui::Frame::none()
                    .fill(Theme::bg_card())
                    .inner_margin(egui::Margin::symmetric(12.0, 6.0)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().button_padding = egui::vec2(8.0, 4.0);
                ui.spacing_mut().interact_size.y = 24.0;
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 0.0);

                // Fila 1: herramientas de edición (izquierda) y estado/guardado/salida (derecha).
                let row1_right_id = egui::Id::new("reader_edit_ribbon_r1_right_w");
                let row1_fallback_w = if count > 0 { 410.0 } else { 180.0 };
                let last_row1_right_w = ui
                    .data(|d| d.get_temp::<f32>(row1_right_id))
                    .unwrap_or(row1_fallback_w);
                egui::ScrollArea::horizontal()
                    .id_salt("reader_edit_ribbon_row1")
                    .auto_shrink([false, true])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(4.0, 0.0);

                            let select_active = self.edit_tool == EditorTool::Select;
                            if woffices_ui::ghost_button(
                                ui,
                                format!(
                                    "{} {}",
                                    woffices_ui::icons::PENCIL_SIMPLE,
                                    woffices_ui::tr("Editar texto", "Edit text")
                                ),
                                select_active,
                            )
                            .on_hover_text(if select_active {
                                woffices_ui::tr(
                                    "Modo activo: haz clic en cualquier párrafo punteado para editarlo en el sitio",
                                    "Active mode: click any dashed paragraph to edit it in place",
                                )
                            } else {
                                woffices_ui::tr(
                                    "Volver a editar párrafos en el sitio",
                                    "Return to editing paragraphs in place",
                                )
                            })
                            .clicked()
                            {
                                select_clicked = true;
                            }
                            ribbon_status_pill(
                                ui,
                                woffices_ui::icons::WARNING,
                                "WIP",
                                Theme::text_muted(),
                                0.06,
                                0.28,
                            )
                            .on_hover_text(woffices_ui::tr(
                                "Edición en desarrollo (WIP): puede variar o fallar en algunos PDFs. Revisa el resultado antes de sobrescribir el original; por defecto se guarda una copia segura.",
                                "Editing is work in progress (WIP): results may vary or fail on some PDFs. Review the output before overwriting the original; saving a safe copy is the default.",
                            ));
                            let risks = self.current_page_edit_risks();
                            if risks.any() {
                                let mut details = Vec::new();
                                if risks.type3_fonts {
                                    details.push(woffices_ui::tr(
                                        "• Fuentes Type3 personalizadas",
                                        "• Custom Type3 fonts",
                                    ));
                                }
                                if risks.inline_images {
                                    details.push(woffices_ui::tr(
                                        "• Imágenes inline (BI/ID/EI)",
                                        "• Inline images (BI/ID/EI)",
                                    ));
                                }
                                if risks.fonts_without_tounicode {
                                    details.push(woffices_ui::tr(
                                        "• Fuentes Type0 sin tabla /ToUnicode",
                                        "• Type0 fonts without /ToUnicode table",
                                    ));
                                }
                                let tooltip = format!(
                                    "{}\n{}",
                                    woffices_ui::tr(
                                        "Riesgos detectados en esta página:",
                                        "Risks detected on this page:"
                                    ),
                                    details.join("\n")
                                );
                                ribbon_status_pill(
                                    ui,
                                    woffices_ui::icons::WARNING,
                                    woffices_ui::tr(
                                        "Esta página usa fuentes/imágenes que la edición puede no conservar",
                                        "This page uses fonts/images editing may not preserve",
                                    ),
                                    Theme::warning(),
                                    0.14,
                                    0.55,
                                )
                                .on_hover_text(tooltip);
                            }
                            ribbon_divider(ui);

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
                            if woffices_ui::ghost_button(
                                ui,
                                format!(
                                    "{} {}",
                                    woffices_ui::icons::PENCIL_SIMPLE,
                                    woffices_ui::tr("Firmar", "Sign")
                                ),
                                self.signature_dialog.open,
                            )
                            .on_hover_text(woffices_ui::tr(
                                "Crear, gestionar o insertar firmas reutilizables",
                                "Create, manage, or insert reusable signatures",
                            ))
                            .clicked()
                            {
                                do_open_signatures = true;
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
                            let underline_active = self.edit_tool == EditorTool::Underline;
                            if woffices_ui::ghost_button(
                                ui,
                                woffices_ui::icons::TEXT_UNDERLINE,
                                underline_active,
                            )
                            .on_hover_text(woffices_ui::tr(
                                "Subrayar texto (/Annot /Underline)",
                                "Underline text (/Annot /Underline)",
                            ))
                            .clicked()
                            {
                                do_underline = true;
                            }
                            let strike_active = self.edit_tool == EditorTool::StrikeOut;
                            if woffices_ui::ghost_button(
                                ui,
                                woffices_ui::icons::TEXT_STRIKETHROUGH,
                                strike_active,
                            )
                            .on_hover_text(woffices_ui::tr(
                                "Tachar texto (/Annot /StrikeOut)",
                                "Strike out text (/Annot /StrikeOut)",
                            ))
                            .clicked()
                            {
                                do_strikeout = true;
                            }
                            let note_active = self.edit_tool == EditorTool::StickyNote;
                            if woffices_ui::ghost_button(
                                ui,
                                woffices_ui::icons::NOTE_PENCIL,
                                note_active,
                            )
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

                            ribbon_divider(ui);
                            ui.add_enabled_ui(self.edit_draft.can_undo(), |ui| {
                                if woffices_ui::ghost_button(
                                    ui,
                                    format!(
                                        "{} {}",
                                        woffices_ui::icons::ARROW_COUNTER_CLOCKWISE,
                                        woffices_ui::tr("Deshacer", "Undo")
                                    ),
                                    false,
                                )
                                .on_hover_text(woffices_ui::tr(
                                    "Deshacer (Ctrl Z)",
                                    "Undo (Ctrl Z)",
                                ))
                                .clicked()
                                {
                                    do_undo = true;
                                }
                            });
                            ui.add_enabled_ui(self.edit_draft.can_redo(), |ui| {
                                if woffices_ui::ghost_button(
                                    ui,
                                    format!(
                                        "{} {}",
                                        woffices_ui::icons::ARROW_CLOCKWISE,
                                        woffices_ui::tr("Rehacer", "Redo")
                                    ),
                                    false,
                                )
                                .on_hover_text(woffices_ui::tr(
                                    "Rehacer (Ctrl Y)",
                                    "Redo (Ctrl Y)",
                                ))
                                .clicked()
                                {
                                    do_redo = true;
                                }
                            });

                            ribbon_divider(ui);
                            if woffices_ui::ghost_button(
                                ui,
                                format!(
                                    "{} {}",
                                    if self.show_content_borders {
                                        woffices_ui::icons::CHECK
                                    } else {
                                        woffices_ui::icons::SQUARES_FOUR
                                    },
                                    woffices_ui::tr("Bordes", "Borders")
                                ),
                                self.show_content_borders,
                            )
                            .on_hover_text(woffices_ui::tr(
                                "Mostrar borde punteado del contenido",
                                "Show dashed content borders",
                            ))
                            .clicked()
                            {
                                self.show_content_borders = !self.show_content_borders;
                            }

                            let gap = (ui.available_width() - last_row1_right_w).max(12.0);
                            ui.add_space(gap);

                            let right_rect = ui
                                .horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = egui::vec2(4.0, 0.0);

                                    if count == 0 {
                                        close_changes_popup_if_open(ui.ctx());
                                        ribbon_status_pill(
                                            ui,
                                            woffices_ui::icons::CHECK,
                                            woffices_ui::tr("Sin cambios", "No changes"),
                                            Theme::text_muted(),
                                            0.08,
                                            0.28,
                                        );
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
                                                ribbon_status_pill(
                                                    ui,
                                                    woffices_ui::icons::PENCIL_SIMPLE,
                                                    woffices_ui::tr("Editando…", "Editing…"),
                                                    Theme::text_secondary(),
                                                    0.10,
                                                    0.35,
                                                );
                                            }
                                            PreviewStatus::Updating => {
                                                ribbon_status_pill(
                                                    ui,
                                                    woffices_ui::icons::ARROWS_CLOCKWISE,
                                                    woffices_ui::tr("Actualizando…", "Updating…"),
                                                    Theme::text_secondary(),
                                                    0.10,
                                                    0.35,
                                                );
                                            }
                                            PreviewStatus::Synced => {
                                                ribbon_status_pill(
                                                    ui,
                                                    woffices_ui::icons::CHECK,
                                                    woffices_ui::tr("Sincronizado", "Synced"),
                                                    Theme::success(),
                                                    0.12,
                                                    0.45,
                                                );
                                            }
                                            PreviewStatus::Warning { page, detail, kind } => {
                                                ribbon_status_pill(
                                                    ui,
                                                    woffices_ui::icons::WARNING,
                                                    woffices_ui::tr("Modo visual", "Visual mode"),
                                                    Theme::warning(),
                                                    0.14,
                                                    0.55,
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
                                                    Theme::semibold(
                                                        woffices_ui::tr("Guardar…", "Save…"),
                                                        11.5,
                                                    )
                                                    .color(egui::Color32::WHITE),
                                                )
                                                .fill(Theme::accent_fill())
                                                .stroke(egui::Stroke::NONE)
                                                .rounding(egui::Rounding::same(
                                                    woffices_ui::theme::RADIUS_CONTROL,
                                                )),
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
                                        && woffices_ui::ghost_button(
                                            ui,
                                            woffices_ui::icons::FLOPPY_DISK,
                                            false,
                                        )
                                        .on_hover_text(woffices_ui::tr(
                                            "Sobrescribir el archivo original (crea respaldo .bak)",
                                            "Overwrite original file (creates .bak backup)",
                                        ))
                                        .clicked()
                                    {
                                        do_overwrite_prompt = true;
                                    }
                                    if self.fullscreen {
                                        ribbon_divider(ui);
                                        if woffices_ui::ghost_button(
                                            ui,
                                            format!(
                                                "{} {}",
                                                woffices_ui::icons::X,
                                                woffices_ui::tr("Salir", "Exit")
                                            ),
                                            false,
                                        )
                                        .on_hover_text(woffices_ui::tr(
                                            "Salir del modo edición",
                                            "Exit edit mode",
                                        ))
                                        .clicked()
                                        {
                                            close_mode = true;
                                        }
                                    }
                                })
                                .response
                                .rect;
                            if (right_rect.width() - last_row1_right_w).abs() > 1.0 {
                                ui.data_mut(|d| d.insert_temp(row1_right_id, right_rect.width()));
                                ui.ctx().request_repaint();
                            }
                        });
                    });

                ui.add_space(4.0);
                let row_sep_rect = ui.max_rect().expand2(egui::vec2(12.0, 0.0));
                let row_sep_y = ui.cursor().top();
                ui.painter().hline(
                    row_sep_rect.x_range(),
                    row_sep_y + 0.5,
                    egui::Stroke::new(1.0_f32, Theme::border_subtle().gamma_multiply(0.75)),
                );
                ui.add_space(6.0);

                // Fila 2: propiedades tipográficas (izquierda) y vista/borrado (derecha).
                let row2_right_id = egui::Id::new("reader_edit_ribbon_r2_right_w");
                let row2_fallback_w = if self.selected_edit_id.is_some() {
                    90.0
                } else {
                    0.0
                };
                let last_row2_right_w = ui
                    .data(|d| d.get_temp::<f32>(row2_right_id))
                    .unwrap_or(row2_fallback_w);
                egui::ScrollArea::horizontal()
                    .id_salt("reader_edit_ribbon_row2")
                    .auto_shrink([false, true])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(4.0, 0.0);

                            self.render_font_family_picker(
                                ui,
                                active_style.family,
                                "edit_font_family_popup",
                                &mut style_actions.next_family,
                            );
                            if self.active_text_box.is_some()
                                && let Some(reason) = &self.active_box_approx_font
                            {
                                ribbon_status_pill(
                                    ui,
                                    woffices_ui::icons::INFO,
                                    woffices_ui::tr("Aprox.", "Approx."),
                                    Theme::warning(),
                                    0.12,
                                    0.45,
                                )
                                .on_hover_text(reason);
                            }
                            self.render_font_size_picker(
                                ui,
                                active_style.font_size,
                                "edit_font_size_popup",
                                &mut style_actions.next_size,
                            );
                            if woffices_ui::ghost_button(ui, "A+", false)
                                .on_hover_text(woffices_ui::tr(
                                    "Aumentar tamaño de fuente",
                                    "Increase font size",
                                ))
                                .clicked()
                            {
                                style_actions.next_size =
                                    Some((active_style.font_size + 1.0).min(72.0));
                            }
                            if woffices_ui::ghost_button(ui, "A−", false)
                                .on_hover_text(woffices_ui::tr(
                                    "Reducir tamaño de fuente",
                                    "Decrease font size",
                                ))
                                .clicked()
                            {
                                style_actions.next_size =
                                    Some((active_style.font_size - 1.0).max(6.0));
                            }
                            ribbon_divider(ui);

                            render_inline_style_buttons(ui, active_style, &mut style_actions);
                            render_text_color_picker(
                                ui,
                                active_style.color,
                                "edit_text_color_popup",
                                &mut style_actions.next_color,
                            );
                            ribbon_divider(ui);

                            for (align, icon, tip) in [
                                (
                                    PdfTextAlign::Left,
                                    woffices_ui::icons::TEXT_ALIGN_LEFT,
                                    woffices_ui::tr("Alinear a la izquierda", "Align left"),
                                ),
                                (
                                    PdfTextAlign::Center,
                                    woffices_ui::icons::TEXT_ALIGN_CENTER,
                                    woffices_ui::tr("Centrar", "Center"),
                                ),
                                (
                                    PdfTextAlign::Right,
                                    woffices_ui::icons::TEXT_ALIGN_RIGHT,
                                    woffices_ui::tr("Alinear a la derecha", "Align right"),
                                ),
                                (
                                    PdfTextAlign::Justify,
                                    woffices_ui::icons::TEXT_ALIGN_JUSTIFY,
                                    woffices_ui::tr("Justificar", "Justify"),
                                ),
                            ] {
                                if woffices_ui::ghost_button(ui, icon, active_style.align == align)
                                    .on_hover_text(tip)
                                    .clicked()
                                {
                                    style_actions.next_align = Some(align);
                                }
                            }
                            ribbon_divider(ui);

                            self.render_line_height_picker(
                                ui,
                                active_style.line_height,
                                "edit_line_height_popup",
                                &mut style_actions.next_line_height,
                            );
                            self.render_letter_spacing_picker(
                                ui,
                                active_style.letter_spacing,
                                "edit_letter_spacing_popup",
                                &mut style_actions.next_letter_spacing,
                            );
                            if woffices_ui::ghost_button(
                                ui,
                                woffices_ui::icons::LIST_BULLETS,
                                false,
                            )
                            .on_hover_text(woffices_ui::tr(
                                "Alternar lista con viñetas (• )",
                                "Toggle bullet list (• )",
                            ))
                            .clicked()
                            {
                                style_actions.toggle_list = Some(woffices_core::PdfListKind::Bullets);
                            }
                            if woffices_ui::ghost_button(
                                ui,
                                woffices_ui::icons::LIST_NUMBERS,
                                false,
                            )
                            .on_hover_text(woffices_ui::tr(
                                "Alternar lista numerada (1. )",
                                "Toggle numbered list (1. )",
                            ))
                            .clicked()
                            {
                                style_actions.toggle_list = Some(woffices_core::PdfListKind::Numbers);
                            }
                            if woffices_ui::ghost_button(
                                ui,
                                woffices_ui::icons::TEXT_OUTDENT,
                                false,
                            )
                            .on_hover_text(woffices_ui::tr(
                                "Disminuir sangría de primera línea",
                                "Decrease first-line indent",
                            ))
                            .clicked()
                            {
                                style_actions.next_indent =
                                    Some((active_style.first_line_indent - 8.0).max(0.0));
                            }
                            if woffices_ui::ghost_button(ui, woffices_ui::icons::TEXT_INDENT, false)
                                .on_hover_text(woffices_ui::tr(
                                    "Aumentar sangría de primera línea",
                                    "Increase first-line indent",
                                ))
                                .clicked()
                            {
                                style_actions.next_indent =
                                    Some((active_style.first_line_indent + 8.0).min(48.0));
                            }
                            ribbon_divider(ui);

                            let painter_active = self.format_painter_style.is_some();
                            if woffices_ui::ghost_button(
                                ui,
                                woffices_ui::icons::BROOM,
                                painter_active,
                            )
                            .on_hover_text(if painter_active {
                                woffices_ui::tr(
                                    "Aplicar formato copiado a la selección o cuadro actual",
                                    "Apply copied format to current selection or box",
                                )
                            } else {
                                woffices_ui::tr(
                                    "Copiar formato del texto actual",
                                    "Copy format from current text",
                                )
                            })
                            .clicked()
                            {
                                style_actions.do_format_painter = true;
                            }
                            if woffices_ui::ghost_button(
                                ui,
                                woffices_ui::icons::TEXT_T_SLASH,
                                false,
                            )
                            .on_hover_text(woffices_ui::tr(
                                "Limpiar formato del texto o selección",
                                "Clear formatting from text or selection",
                            ))
                            .clicked()
                            {
                                style_actions.do_clear_format = true;
                            }

                            let gap = (ui.available_width() - last_row2_right_w).max(12.0);
                            ui.add_space(gap);

                            let right_rect = ui
                                .horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = egui::vec2(6.0, 0.0);

                                    let multi_count = self.selected_edit_ids.len();
                                    if multi_count > 1 {
                                        ui.label(
                                            Theme::semibold(
                                                if woffices_ui::is_english() {
                                                    format!("{multi_count} selected")
                                                } else {
                                                    format!("{multi_count} selecc.")
                                                },
                                                11.0,
                                            )
                                            .color(Theme::accent_text()),
                                        );
                                    }
                                    if let Some(sel_id) = self.selected_edit_id {
                                        self.render_precision_inspector_button(ui, sel_id);
                                        let delete_label = if multi_count > 1 {
                                            format!(
                                                "{} {} ({multi_count})",
                                                woffices_ui::icons::TRASH,
                                                woffices_ui::tr("Quitar", "Delete")
                                            )
                                        } else {
                                            format!(
                                                "{} {}",
                                                woffices_ui::icons::TRASH,
                                                woffices_ui::tr("Quitar", "Delete")
                                            )
                                        };
                                        if woffices_ui::ghost_button(ui, delete_label, false)
                                            .on_hover_text(woffices_ui::tr(
                                                "Eliminar selección (Supr)",
                                                "Delete selection (Del)",
                                            ))
                                            .clicked()
                                        {
                                            delete_selected = Some(sel_id);
                                        }
                                    }
                                })
                                .response
                                .rect;
                            if (right_rect.width() - last_row2_right_w).abs() > 1.0 {
                                ui.data_mut(|d| d.insert_temp(row2_right_id, right_rect.width()));
                                ui.ctx().request_repaint();
                            }
                        });
                    });

                woffices_ui::bottom_rule(ui, egui::vec2(12.0, 6.0));
            });

        // Si un popup de la cinta estaba abierto al empezar el fotograma (p. ej. al hacer
        // clic en una fuente) o sigue abierto, bloqueamos los clics al lienzo detrás de él.
        let popup_still_open = ctx.memory(egui::Memory::any_popup_open);
        self.editor_popup_blocking_canvas = popup_was_open
            || popup_still_open
            || self.text_box_context_menu.is_some()
            || self.image_context_menu.is_some()
            || self.pending_image_overlap_confirm.is_some();

        // No contamina `text_box_defaults` cuando el usuario solo ajusta un bloque existente.
        let editing_existing_textbox = self
            .selected_edit_id
            .and_then(|id| self.edit_draft.find(id))
            .is_some_and(|(_, op)| matches!(op, EditOperation::TextBox(_)));
        self.apply_text_style_actions(active_style, style_actions, !editing_existing_textbox, true);

        if select_clicked {
            let was_select = self.edit_tool == EditorTool::Select;
            self.edit_tool = EditorTool::Select;
            if !was_select {
                self.show_content_borders = true;
            } else if !self.show_content_borders {
                self.show_content_borders = true;
                self.show_toast(woffices_ui::tr(
                    "Bordes de párrafos editables visibles. Haz clic en cualquier párrafo punteado.",
                    "Editable paragraph borders shown. Click any dashed paragraph.",
                ));
            } else if self
                .cached_text_blocks
                .get(&self.current_page)
                .is_some_and(|blocks| !blocks.is_empty())
            {
                self.show_toast(woffices_ui::tr(
                    "Modo «Editar texto» activo: haz clic en cualquier párrafo punteado para editarlo.",
                    "'Edit text' mode active: click any dashed paragraph to edit it.",
                ));
            } else if self.page_texts.contains_key(&self.current_page) {
                self.show_toast(woffices_ui::tr(
                    "Esta página no tiene texto editable (posible escaneo). Usa «+ Texto» para añadir un cuadro.",
                    "This page has no editable text (possible scan). Use '+ Text' to add a box.",
                ));
            } else {
                self.show_toast(woffices_ui::tr(
                    "Analizando el texto de esta página…",
                    "Analyzing text on this page…",
                ));
            }
        }
        if do_insert_image {
            self.insert_image_dialog();
        }
        if do_open_signatures {
            self.open_signature_dialog();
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
        if do_underline {
            if !self.selection_rects().is_empty() {
                self.apply_markup_to_selection(woffices_core::MarkupKind::Underline);
            } else if self.edit_tool == EditorTool::Underline {
                self.edit_tool = EditorTool::Select;
                self.selection = None;
            } else {
                self.commit_active_text_box();
                self.selected_edit_id = None;
                self.overlay_drag = None;
                self.edit_tool = EditorTool::Underline;
                self.show_toast(woffices_ui::tr(
                    "Modo subrayado: arrastra o haz doble clic sobre el texto.",
                    "Underline mode: drag or double-click text to underline.",
                ));
            }
        }
        if do_strikeout {
            if !self.selection_rects().is_empty() {
                self.apply_markup_to_selection(woffices_core::MarkupKind::StrikeOut);
            } else if self.edit_tool == EditorTool::StrikeOut {
                self.edit_tool = EditorTool::Select;
                self.selection = None;
            } else {
                self.commit_active_text_box();
                self.selected_edit_id = None;
                self.overlay_drag = None;
                self.edit_tool = EditorTool::StrikeOut;
                self.show_toast(woffices_ui::tr(
                    "Modo tachado: arrastra o haz doble clic sobre el texto.",
                    "Strikeout mode: drag or double-click text to strike out.",
                ));
            }
        }
        if let Some(sel_id) = delete_selected {
            self.active_text_box = None;
            let removed_any = if self.selected_edit_ids.len() > 1 {
                let batch = std::mem::take(&mut self.selected_edit_ids);
                self.edit_draft.remove_many(&batch) > 0
            } else {
                self.selected_edit_ids.clear();
                self.edit_draft.remove(sel_id)
            };
            if removed_any {
                self.selected_edit_id = None;
                self.snap_guides.clear();
                self.show_toast(woffices_ui::tr("Cambio eliminado.", "Change removed."));
            }
            if self.edit_draft.operations().is_empty() {
                close_changes_popup_if_open(ctx);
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
            if self.edit_draft.operations().is_empty() {
                close_changes_popup_if_open(ctx);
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
            if self.edit_draft.operations().is_empty() {
                close_changes_popup_if_open(ctx);
            }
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
            close_changes_popup_if_open(ctx);
            self.edit_mode = false;
            self.edit_tool = EditorTool::Select;
            self.selected_edit_id = None;
            self.overlay_drag = None;
            self.hovered_block = None;
            self.text_box_context_menu = None;
            self.image_context_menu = None;
            self.pending_image_overlap_confirm = None;
            self.format_painter_style = None;
        }
    }

    pub(super) fn render_changes_popover(
        &self,
        ui: &mut egui::Ui,
        count: usize,
    ) -> (Option<(u64, Option<usize>)>, Option<u64>) {
        let popup_id = changes_popup_id();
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
                    Theme::semibold(
                        woffices_ui::tr("CAMBIOS SIN GUARDAR", "UNSAVED CHANGES"),
                        9.5,
                    )
                    .color(Theme::text_muted()),
                );
                ui.add_space(4.0);
                woffices_ui::smooth_scroll_show(
                    ui,
                    "edit_changes_popover_scroll",
                    egui::ScrollArea::vertical().max_height(260.0),
                    |ui| {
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
                    },
                );
            },
        );
        (jump_to, remove_id)
    }
}

pub(super) fn ribbon_divider(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(9.0, 18.0), egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        let x = rect.center().x;
        ui.painter().vline(
            x,
            rect.y_range().shrink(2.0),
            egui::Stroke::new(1.0_f32, Theme::border_subtle()),
        );
    }
}

pub(super) fn ribbon_status_pill(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    color: egui::Color32,
    fill_alpha: f32,
    stroke_alpha: f32,
) -> egui::Response {
    egui::Frame::none()
        .fill(color.gamma_multiply(fill_alpha))
        .stroke(egui::Stroke::new(
            1.0_f32,
            color.gamma_multiply(stroke_alpha),
        ))
        .rounding(egui::Rounding::same(woffices_ui::theme::RADIUS_PILL))
        .inner_margin(egui::Margin::symmetric(7.0, 2.5))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.add(
                    egui::Label::new(egui::RichText::new(icon).size(10.5).color(color))
                        .wrap_mode(egui::TextWrapMode::Extend),
                );
                ui.add(
                    egui::Label::new(Theme::semibold(label, 10.5).color(color))
                        .wrap_mode(egui::TextWrapMode::Extend),
                );
            });
        })
        .response
}

impl super::super::WofficesApp {
    /// Devuelve los riesgos de edición de la página actual, cacheados por ruta y página.
    pub(in crate::app) fn current_page_edit_risks(&mut self) -> woffices_pdf_edit::EditRisks {
        let Some(path) = self.current_path.as_ref() else {
            return woffices_pdf_edit::EditRisks::default();
        };
        let key = (path.clone(), self.current_page);
        if let Some(&cached) = self.page_risk_cache.get(&key) {
            return cached;
        }
        let risks = woffices_pdf_edit::page_edit_risks(path, self.current_page).unwrap_or_default();
        self.page_risk_cache.insert(key, risks);
        risks
    }
}

fn changes_popup_id() -> egui::Id {
    egui::Id::new("edit_changes_list_popup")
}

/// Cierra el popover de cambios si sigue abierto en memoria de egui para evitar
/// que `any_popup_open()` bloquee el lienzo cuando el botón desaparece (`count == 0`).
fn close_changes_popup_if_open(ctx: &egui::Context) {
    let popup_id = changes_popup_id();
    if ctx.memory(|m| m.is_popup_open(popup_id)) {
        ctx.memory_mut(|m| m.close_popup());
    }
}

impl WofficesApp {
    fn render_precision_inspector_button(&mut self, ui: &mut egui::Ui, sel_id: u64) {
        let Some((_, op_snapshot)) = self.edit_draft.find(sel_id).map(|(i, o)| (i, o.clone()))
        else {
            return;
        };
        let popup_id = ui.make_persistent_id("edit_precision_inspector_popup");
        let is_open = ui.memory(|m| m.is_popup_open(popup_id));
        let btn = woffices_ui::ghost_button(
            ui,
            format!(
                "{} {}",
                woffices_ui::icons::SQUARES_FOUR,
                woffices_ui::tr("Posición", "Position")
            ),
            is_open,
        )
        .on_hover_text(woffices_ui::tr(
            "Posición exacta (X, Y, W, H, ángulo) y orden de capas Z",
            "Exact position (X, Y, W, H, angle) and Z-order",
        ));
        if btn.clicked() {
            ui.memory_mut(|m| m.toggle_popup(popup_id));
        }
        if !is_open {
            return;
        }
        let mut updated_op = op_snapshot.clone();
        let mut z_action: Option<woffices_core::ZOrderAction> = None;
        let area_resp = egui::Area::new(popup_id.with("area"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::RIGHT_TOP)
            .fixed_pos(egui::pos2(btn.rect.right(), btn.rect.bottom() + 6.0))
            .constrain_to(ui.ctx().screen_rect())
            .show(ui.ctx(), |ui| {
                woffices_ui::context_menu_frame().show(ui, |ui| {
                    ui.set_min_width(230.0);
                    ui.spacing_mut().item_spacing.y = 6.0;
                    ui.label(
                        Theme::semibold(
                            woffices_ui::tr("POSICIÓN Y TAMAÑO (PT)", "POSITION & SIZE (PT)"),
                            9.5,
                        )
                        .color(Theme::text_muted()),
                    );
                    if let Some(mut rect) = crate::editor::edit_op_rect(&updated_op) {
                        let is_add_text = matches!(updated_op, EditOperation::AddText { .. });
                        let prev_rect = rect;
                        ui.horizontal(|ui| {
                            ui.label("X");
                            ui.add(
                                egui::DragValue::new(&mut rect.x)
                                    .speed(0.5)
                                    .range(0.0..=5000.0),
                            );
                            ui.label("Y");
                            ui.add(
                                egui::DragValue::new(&mut rect.y)
                                    .speed(0.5)
                                    .range(0.0..=5000.0),
                            );
                        });
                        if !is_add_text {
                            ui.horizontal(|ui| {
                                ui.label("W");
                                ui.add(
                                    egui::DragValue::new(&mut rect.width)
                                        .speed(0.5)
                                        .range(6.0..=5000.0),
                                );
                                ui.label("H");
                                ui.add(
                                    egui::DragValue::new(&mut rect.height)
                                        .speed(0.5)
                                        .range(6.0..=5000.0),
                                );
                            });
                        }
                        if rect != prev_rect {
                            crate::editor::set_edit_op_rect(&mut updated_op, rect);
                        }
                    }
                    if let Some(mut deg) = crate::editor::edit_op_rotation_deg(&updated_op) {
                        let prev_deg = deg;
                        ui.horizontal(|ui| {
                            ui.label(woffices_ui::tr("Ángulo", "Angle"));
                            ui.add(
                                egui::DragValue::new(&mut deg)
                                    .speed(1.0)
                                    .range(-360.0..=360.0)
                                    .suffix("°"),
                            );
                            if woffices_ui::ghost_button(ui, "0°", false).clicked() {
                                deg = 0.0;
                            }
                            if woffices_ui::ghost_button(ui, "-90°", false).clicked() {
                                deg = (deg - 90.0).rem_euclid(360.0);
                            }
                            if woffices_ui::ghost_button(ui, "+90°", false).clicked() {
                                deg = (deg + 90.0).rem_euclid(360.0);
                            }
                        });
                        if (deg - prev_deg).abs() > 0.001 {
                            let norm = deg.rem_euclid(360.0);
                            crate::editor::set_edit_op_rotation_deg(
                                &mut updated_op,
                                if norm >= 359.99 { 0.0 } else { norm },
                            );
                        }
                    }
                    woffices_ui::hairline_divider_spaced(ui, 2.0);
                    ui.label(
                        Theme::semibold(woffices_ui::tr("ORDEN DE CAPAS", "LAYER ORDER"), 9.5)
                            .color(Theme::text_muted()),
                    );
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if woffices_ui::ghost_button(
                            ui,
                            woffices_ui::icons::CARET_DOUBLE_RIGHT,
                            false,
                        )
                        .on_hover_text(woffices_ui::tr("Traer al frente", "Bring to front"))
                        .clicked()
                        {
                            z_action = Some(woffices_core::ZOrderAction::BringToFront);
                        }
                        if woffices_ui::ghost_button(ui, woffices_ui::icons::ARROW_UP, false)
                            .on_hover_text(woffices_ui::tr("Adelantar una capa", "Bring forward"))
                            .clicked()
                        {
                            z_action = Some(woffices_core::ZOrderAction::BringForward);
                        }
                        if woffices_ui::ghost_button(ui, woffices_ui::icons::ARROW_DOWN, false)
                            .on_hover_text(woffices_ui::tr("Atrasar una capa", "Send backward"))
                            .clicked()
                        {
                            z_action = Some(woffices_core::ZOrderAction::SendBackward);
                        }
                        if woffices_ui::ghost_button(
                            ui,
                            woffices_ui::icons::CARET_DOUBLE_LEFT,
                            false,
                        )
                        .on_hover_text(woffices_ui::tr("Enviar atrás", "Send to back"))
                        .clicked()
                        {
                            z_action = Some(woffices_core::ZOrderAction::SendToBack);
                        }
                    });
                });
            });

        if updated_op != op_snapshot {
            self.edit_draft.update(sel_id, updated_op);
        }
        if let Some(action) = z_action {
            let _ = self.edit_draft.move_z_order(sel_id, action);
        }
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let clicked_outside = ui.input(|i| i.pointer.any_pressed())
            && !btn.contains_pointer()
            && !area_resp.response.contains_pointer();
        if esc || clicked_outside {
            ui.memory_mut(|m| m.close_popup());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_changes_popup_clears_any_popup_open_lock() {
        let ctx = egui::Context::default();
        let popup_id = changes_popup_id();
        ctx.memory_mut(|m| m.open_popup(popup_id));
        assert!(ctx.memory(egui::Memory::any_popup_open));

        close_changes_popup_if_open(&ctx);
        assert!(!ctx.memory(|m| m.is_popup_open(popup_id)));
        assert!(!ctx.memory(egui::Memory::any_popup_open));

        // No debe cerrar un popup distinto (p. ej. el selector de fuentes).
        let other = egui::Id::new("other_ribbon_popup");
        ctx.memory_mut(|m| m.open_popup(other));
        close_changes_popup_if_open(&ctx);
        assert!(ctx.memory(|m| m.is_popup_open(other)));
    }
}
