//! Capas flotantes del lector: nota guardada, editor de texto inline, menú contextual y minimapa.

use eframe::egui;
use woffices_core::PdfColor;
use woffices_ui::{PAGE_GAP, Theme, ToolbarAction};

use super::Screen;
use super::WofficesApp;
use crate::editor::ReplaceMode;

impl WofficesApp {
    pub(super) fn render_saved_note_popup(&mut self, ctx: &egui::Context) {
        let Some((page, annot)) = self.open_note_popup.clone() else {
            return;
        };
        let mut close = false;
        let mut copy_text = false;
        let mut save_edit = false;
        let mut delete_note = false;
        let dirty = self.open_note_draft.trim() != annot.contents.trim()
            && !self.open_note_draft.trim().is_empty();
        let title = if woffices_ui::is_english() {
            format!("Note · Page {}", page + 1)
        } else {
            format!("Nota · Página {}", page + 1)
        };
        let save_label = format!(
            "{} {}",
            woffices_ui::icons::FLOPPY_DISK,
            woffices_ui::tr("Guardar…", "Save…")
        );
        let copy_label = format!(
            "{} {}",
            woffices_ui::icons::CLIPBOARD,
            woffices_ui::tr("Copiar", "Copy")
        );
        let delete_label = format!(
            "{} {}",
            woffices_ui::icons::TRASH,
            woffices_ui::tr("Eliminar…", "Delete…")
        );
        let close_req = woffices_ui::modal_dialog(
            ctx,
            woffices_ui::ModalConfig {
                id: "saved_note_popup",
                title: &title,
                icon: woffices_ui::icons::NOTE,
                tone: woffices_ui::ModalTone::Accent,
                width: 460.0,
            },
            |ui| {
                woffices_ui::modal_body(ui, |ui| {
                    ui.label(
                        egui::RichText::new(woffices_ui::tr(
                            "Guardada en el PDF · puedes copiar, editar o eliminar.",
                            "Saved in the PDF · you can copy, edit, or delete.",
                        ))
                        .size(11.5)
                        .color(Theme::text_muted()),
                    );
                    woffices_ui::smooth_scroll_show(
                        ui,
                        "saved_pdf_note_scroll",
                        egui::ScrollArea::vertical().max_height(240.0),
                        |ui| {
                            ui.add_sized(
                                [ui.available_width(), 108.0],
                                egui::TextEdit::multiline(&mut self.open_note_draft)
                                    .font(egui::TextStyle::Body)
                                    .margin(egui::Margin::same(10.0)),
                            );
                        },
                    );
                });
                woffices_ui::modal_footer(
                    ui,
                    |ui| {
                        if woffices_ui::modal_danger_button(ui, &delete_label, false) {
                            delete_note = true;
                        }
                    },
                    |ui| {
                        if woffices_ui::modal_primary_button_enabled(ui, dirty, &save_label) {
                            save_edit = true;
                        }
                        if woffices_ui::modal_secondary_button(ui, &copy_label) {
                            copy_text = true;
                        }
                        if woffices_ui::modal_secondary_button(
                            ui,
                            woffices_ui::tr("Cerrar", "Close"),
                        ) {
                            close = true;
                        }
                    },
                );
            },
        );
        close |= close_req;
        if copy_text {
            ctx.copy_text(self.open_note_draft.clone());
            self.show_toast(woffices_ui::tr("Nota copiada.", "Note copied."));
        }
        if save_edit {
            let new_text = self.open_note_draft.trim().to_owned();
            self.open_note_popup = None;
            self.open_note_draft.clear();
            let label = if woffices_ui::is_english() {
                format!("Update note on page {}", page + 1)
            } else {
                format!("Actualizar nota de la página {}", page + 1)
            };
            self.prompt_annotation_operation(
                woffices_pdf_edit::AnnotationOperation::UpdateContents {
                    page,
                    annot_index: annot.annot_index,
                    contents: new_text,
                },
                label,
            );
        } else if delete_note {
            self.open_note_popup = None;
            self.open_note_draft.clear();
            let label = if woffices_ui::is_english() {
                format!("Delete note on page {}", page + 1)
            } else {
                format!("Eliminar nota de la página {}", page + 1)
            };
            self.prompt_annotation_operation(
                woffices_pdf_edit::AnnotationOperation::Delete {
                    page,
                    annot_index: annot.annot_index,
                },
                label,
            );
        } else if close {
            self.open_note_popup = None;
            self.open_note_draft.clear();
        }
    }

    /// Editor de texto en línea posicionado directamente sobre la hoja PDF.
    pub(super) fn render_edit_text_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut draft) = self.edit_text.take() else {
            return;
        };
        let is_replace = draft.is_replace();
        let needs_focus = ctx.memory(|memory| memory.focused().is_none());
        let mut save = false;
        let mut cancel = false;

        let (paper_bg, _) = woffices_ui::paper_swatch(self.page_theme);
        let luminance = u16::from(paper_bg.r()) + u16::from(paper_bg.g()) + u16::from(paper_bg.b());
        let paper_ink = if luminance > 384 {
            egui::Color32::from_rgb(24, 24, 28)
        } else {
            egui::Color32::from_rgb(240, 242, 246)
        };

        let target_screen = self
            .edit_page_rects
            .iter()
            .find(|(p, _)| *p == draft.page)
            .map(|(_, page_rect)| {
                page_rect.min
                    + egui::vec2(draft.x * self.zoom, (draft.y - draft.font_size) * self.zoom)
            })
            .unwrap_or_else(|| self.canvas_rect.center() - egui::vec2(120.0, 24.0));

        let box_w = if let Some((_, rect)) = draft.replace_rects.first() {
            (rect.width * self.zoom).clamp(160.0, 420.0)
        } else {
            240.0
        };
        let max_x =
            (self.canvas_rect.right() - box_w.max(280.0) - 12.0).max(self.canvas_rect.left() + 8.0);
        let max_y = (self.canvas_rect.bottom() - 120.0).max(self.canvas_rect.top() + 58.0);
        let anchor = egui::pos2(
            target_screen.x.clamp(self.canvas_rect.left() + 8.0, max_x),
            target_screen.y.clamp(self.canvas_rect.top() + 58.0, max_y),
        );

        let font_px = (draft.font_size * self.zoom).clamp(11.0, 40.0);
        let text_font = if draft.font_family.is_monospace() {
            egui::FontId::monospace(font_px)
        } else {
            egui::FontId::proportional(font_px)
        };

        egui::Area::new(egui::Id::new("inline_pdf_text_editor"))
            .order(egui::Order::Foreground)
            .fixed_pos(anchor)
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(paper_bg)
                    .stroke(egui::Stroke::new(1.5_f32, Theme::accent()))
                    .rounding(egui::Rounding::same(woffices_ui::theme::RADIUS_SM))
                    .shadow(egui::Shadow {
                        offset: egui::vec2(0.0, 6.0),
                        blur: 18.0,
                        spread: 0.0,
                        color: Theme::shadow_color(34, 120),
                    })
                    .inner_margin(egui::Margin::symmetric(6.0, 4.0))
                    .show(ui, |ui| {
                        let edit = if is_replace {
                            egui::TextEdit::singleline(&mut draft.text)
                        } else {
                            egui::TextEdit::multiline(&mut draft.text).desired_rows(2)
                        }
                        .id(egui::Id::new("inline_pdf_text_input"))
                        .frame(false)
                        .font(text_font)
                        .text_color(if is_replace {
                            paper_ink
                        } else {
                            egui::Color32::from_rgba_unmultiplied(
                                (draft.color.r.clamp(0.0, 1.0) * 255.0).round() as u8,
                                (draft.color.g.clamp(0.0, 1.0) * 255.0).round() as u8,
                                (draft.color.b.clamp(0.0, 1.0) * 255.0).round() as u8,
                                255,
                            )
                        })
                        .hint_text(if is_replace {
                            woffices_ui::tr("Nuevo texto…", "New text…")
                        } else {
                            woffices_ui::tr("Escribe aquí…", "Type here…")
                        })
                        .desired_width(box_w);
                        let resp = ui.add(edit);
                        if needs_focus {
                            resp.request_focus();
                        }
                        let (enter, ctrl_enter, escape) = ui.input(|i| {
                            (
                                i.key_pressed(egui::Key::Enter),
                                i.modifiers.ctrl && i.key_pressed(egui::Key::Enter),
                                i.key_pressed(egui::Key::Escape),
                            )
                        });
                        if escape {
                            cancel = true;
                        } else if (is_replace && enter && resp.lost_focus()) || ctrl_enter {
                            save = true;
                        }
                    });

                ui.add_space(4.0);
                let pill_frame = egui::Frame::none()
                    .fill(Theme::bg_surface())
                    .stroke(egui::Stroke::new(1.0_f32, Theme::border_card()))
                    .rounding(egui::Rounding::same(woffices_ui::theme::RADIUS_PILL))
                    .shadow(egui::Shadow {
                        offset: egui::vec2(0.0, 4.0),
                        blur: 14.0,
                        spread: 0.0,
                        color: Theme::shadow_color(34, 120),
                    })
                    .inner_margin(egui::Margin::symmetric(8.0, 4.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if is_replace {
                                for (mode, label, tip) in [
                                    (
                                        ReplaceMode::Native,
                                        woffices_ui::tr("Nativo", "Native"),
                                        woffices_ui::tr(
                                            "Reescribe el operador Tj/TJ dentro del PDF",
                                            "Rewrites Tj/TJ operator inside PDF",
                                        ),
                                    ),
                                    (
                                        ReplaceMode::Cover,
                                        woffices_ui::tr("Tapar", "Cover"),
                                        woffices_ui::tr(
                                            "Cubre visualmente y escribe encima",
                                            "Covers visually and writes on top",
                                        ),
                                    ),
                                    (
                                        ReplaceMode::Redact,
                                        woffices_ui::tr("Eliminar", "Remove"),
                                        woffices_ui::tr(
                                            "Elimina definitivamente el texto original al guardar",
                                            "Permanently removes original text when saving",
                                        ),
                                    ),
                                ] {
                                    if woffices_ui::ghost_button(
                                        ui,
                                        label,
                                        draft.replace_mode == mode,
                                    )
                                    .on_hover_text(tip)
                                    .clicked()
                                    {
                                        draft.replace_mode = mode;
                                    }
                                }
                                if draft.replace_mode == ReplaceMode::Cover {
                                    let mut rgb = [
                                        draft.bg_color.r.clamp(0.0, 1.0),
                                        draft.bg_color.g.clamp(0.0, 1.0),
                                        draft.bg_color.b.clamp(0.0, 1.0),
                                    ];
                                    if ui.color_edit_button_rgb(&mut rgb).changed() {
                                        draft.bg_color =
                                            PdfColor::rgba(rgb[0], rgb[1], rgb[2], 1.0);
                                    }
                                }
                            } else {
                                if woffices_ui::ghost_button(ui, draft.font_family.label(), false)
                                    .on_hover_text(woffices_ui::tr(
                                        "Cambiar familia tipográfica",
                                        "Cycle font family",
                                    ))
                                    .clicked()
                                {
                                    draft.font_family = draft.font_family.next();
                                }
                                if woffices_ui::ghost_button(ui, "B", draft.bold)
                                    .on_hover_text(woffices_ui::tr("Negrita", "Bold"))
                                    .clicked()
                                {
                                    draft.bold = !draft.bold;
                                }
                                if woffices_ui::ghost_button(ui, "I", draft.italic)
                                    .on_hover_text(woffices_ui::tr("Cursiva", "Italic"))
                                    .clicked()
                                {
                                    draft.italic = !draft.italic;
                                }
                                if woffices_ui::ghost_button(ui, woffices_ui::icons::MINUS, false)
                                    .clicked()
                                {
                                    draft.font_size = (draft.font_size - 1.0).max(6.0);
                                }
                                ui.label(
                                    egui::RichText::new(format!("{:.0}", draft.font_size))
                                        .size(11.0)
                                        .monospace()
                                        .color(Theme::text_secondary()),
                                );
                                if woffices_ui::ghost_button(ui, woffices_ui::icons::PLUS, false)
                                    .clicked()
                                {
                                    draft.font_size = (draft.font_size + 1.0).min(72.0);
                                }
                                let mut rgb = [
                                    draft.color.r.clamp(0.0, 1.0),
                                    draft.color.g.clamp(0.0, 1.0),
                                    draft.color.b.clamp(0.0, 1.0),
                                ];
                                if ui.color_edit_button_rgb(&mut rgb).changed() {
                                    draft.color = PdfColor::rgba(rgb[0], rgb[1], rgb[2], 1.0);
                                }
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new(woffices_ui::icons::CHECK)
                                            .size(12.0)
                                            .color(egui::Color32::WHITE),
                                    )
                                    .fill(Theme::accent_fill())
                                    .rounding(egui::Rounding::same(woffices_ui::theme::RADIUS_SM)),
                                )
                                .on_hover_text(woffices_ui::tr(
                                    "Aplicar (Ctrl+Enter)",
                                    "Apply (Ctrl+Enter)",
                                ))
                                .clicked()
                            {
                                save = true;
                            }
                            if woffices_ui::ghost_button(ui, woffices_ui::icons::X, false)
                                .on_hover_text(woffices_ui::tr("Cancelar (Esc)", "Cancel (Esc)"))
                                .clicked()
                            {
                                cancel = true;
                            }
                        });
                    });
                woffices_ui::theme::paint_top_highlight(
                    ui.painter(),
                    pill_frame.response.rect,
                    woffices_ui::theme::RADIUS_PILL,
                );
            });

        if save {
            let text = draft.text.trim_end().to_owned();
            if text.trim().is_empty() {
                self.show_toast(woffices_ui::tr(
                    "Escribe texto para continuar.",
                    "Type text to continue.",
                ));
                self.edit_text = Some(draft);
                return;
            }
            let mut ops = draft.build_operations(text);
            if let Some(editing_id) = draft.editing_id
                && ops.len() == 1
                && let Some(op) = ops.pop()
            {
                self.edit_draft.update(editing_id, op);
                self.selected_edit_id = Some(editing_id);
                self.show_toast(woffices_ui::tr("Cambio actualizado.", "Change updated."));
                return;
            }
            let mut last_id = None;
            for op in ops {
                last_id = Some(self.edit_draft.push_with_id(op));
            }
            self.selected_edit_id = last_id;
            if is_replace {
                self.selection = None;
                self.object_selection = None;
                self.object_marquee = None;
                let msg = match draft.replace_mode {
                    ReplaceMode::Native => woffices_ui::tr(
                        "Reemplazo nativo (Tj/TJ) preparado. Guarda una copia para aplicar.",
                        "Native replacement (Tj/TJ) queued. Save a copy to apply.",
                    ),
                    ReplaceMode::Cover => woffices_ui::tr(
                        "Texto reemplazado (tapado visual). Guarda una copia para aplicar.",
                        "Text replaced (visual cover). Save a copy to apply.",
                    ),
                    ReplaceMode::Redact => woffices_ui::tr(
                        "Texto reemplazado (eliminación preparada). Guarda una copia para aplicar.",
                        "Text replaced (redaction queued). Save a copy to apply.",
                    ),
                };
                self.show_toast(msg);
            } else {
                self.show_toast(woffices_ui::tr(
                    "Texto añadido. Arrastra para mover o pulsa Supr para borrar.",
                    "Text added. Drag to move or press Del to remove.",
                ));
            }
        } else if !cancel {
            self.edit_text = Some(draft);
        }
    }

    pub(super) fn render_context_menu(&mut self, ctx: &egui::Context) {
        let Some(pos) = self.context_menu else {
            return;
        };
        let mut close = false;
        let has_selection = self.selection.is_some();
        let has_image_selection = self.object_selection.as_ref().is_some_and(|sel| {
            sel.objects
                .iter()
                .any(|o| o.kind == woffices_core::PageObjectKind::Image)
        });
        let has_object_selection = self
            .object_selection
            .as_ref()
            .is_some_and(|sel| !sel.objects.is_empty());
        let page_for_menu = self
            .point_in_page(pos)
            .map(|(page, _, _)| page)
            .unwrap_or(self.current_page);
        let has_page_images = self
            .page_objects
            .get(&page_for_menu)
            .is_some_and(|objects| {
                objects
                    .items
                    .iter()
                    .any(|o| o.kind == woffices_core::PageObjectKind::Image)
            });
        let selection_query = self.selected_text_snippet();
        let area = egui::Area::new(egui::Id::new("reader_context_menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .constrain_to(ctx.screen_rect().shrink(8.0))
            .show(ctx, |ui| {
                woffices_ui::context_menu_frame().show(ui, |ui| {
                    ui.set_min_width(256.0);
                    ui.set_max_width(288.0);
                    if woffices_ui::context_menu_item(
                        ui,
                        woffices_ui::icons::CLIPBOARD,
                        woffices_ui::tr("Copiar", "Copy"),
                        Some("Ctrl C"),
                        has_selection,
                    ) {
                        self.copy_selection(ctx);
                        close = true;
                    }
                    if woffices_ui::context_menu_item(
                        ui,
                        woffices_ui::icons::MAGNIFYING_GLASS,
                        woffices_ui::tr("Buscar en biblioteca", "Search in library"),
                        None,
                        selection_query.is_some(),
                    ) && let Some(query) = selection_query
                    {
                        self.search_view.query = query;
                        self.search_filter = None;
                        self.go_to(Screen::Search);
                        self.focus_search = true;
                        close = true;
                    }
                    if woffices_ui::context_menu_item(
                        ui,
                        woffices_ui::icons::CHECK,
                        woffices_ui::tr("Seleccionar todo", "Select all"),
                        Some("Ctrl A"),
                        self.total_pages > 0,
                    ) {
                        self.select_all_text();
                        close = true;
                    }
                    if has_selection {
                        ui.separator();
                        if woffices_ui::context_menu_item(
                            ui,
                            woffices_ui::icons::HIGHLIGHTER,
                            woffices_ui::tr("Resaltar", "Highlight"),
                            None,
                            true,
                        ) {
                            self.apply_markup_to_selection(woffices_core::MarkupKind::Highlight);
                            close = true;
                        }
                        if woffices_ui::context_menu_item(
                            ui,
                            woffices_ui::icons::TEXT_UNDERLINE,
                            woffices_ui::tr("Subrayar", "Underline"),
                            None,
                            true,
                        ) {
                            self.apply_markup_to_selection(woffices_core::MarkupKind::Underline);
                            close = true;
                        }
                        if woffices_ui::context_menu_item(
                            ui,
                            woffices_ui::icons::TEXT_STRIKETHROUGH,
                            woffices_ui::tr("Tachar", "Strike out"),
                            None,
                            true,
                        ) {
                            self.apply_markup_to_selection(woffices_core::MarkupKind::StrikeOut);
                            close = true;
                        }
                    } else if has_object_selection {
                        ui.separator();
                        if has_image_selection
                            && woffices_ui::context_menu_item_tipped(
                                ui,
                                woffices_ui::icons::CORNERS_OUT,
                                woffices_ui::tr(
                                    "Mover / redimensionar imagen",
                                    "Move / resize image",
                                ),
                                None,
                                true,
                                Some(woffices_ui::tr(
                                    "Convierte la imagen en editable (extrae píxeles y elimina el área original al guardar).",
                                    "Makes the image editable (extracts pixels and removes the original area on save).",
                                )),
                            )
                            && let Some(img) = self.object_selection.as_ref().and_then(|sel| {
                                sel.objects
                                    .iter()
                                    .find(|o| o.kind == woffices_core::PageObjectKind::Image)
                                    .map(|o| (sel.page, o.index, o.bounds))
                            })
                        {
                            self.begin_edit_existing_image(img.0, img.1, img.2);
                            close = true;
                        }
                        if has_image_selection
                            && woffices_ui::context_menu_item(
                                ui,
                                woffices_ui::icons::IMAGE,
                                woffices_ui::tr(
                                    "Extraer imagen seleccionada...",
                                    "Extract selected image...",
                                ),
                                None,
                                true,
                            )
                        {
                            self.extract_selected_image();
                            close = true;
                        }
                        if woffices_ui::context_menu_item(
                            ui,
                            woffices_ui::icons::FILE_PDF,
                            woffices_ui::tr(
                                "Exportar selección como imagen...",
                                "Export selection as image...",
                            ),
                            None,
                            true,
                        ) {
                            self.export_selected_object_as_image();
                            close = true;
                        }
                        if has_image_selection
                            && woffices_ui::context_menu_item_tipped(
                                ui,
                                woffices_ui::icons::ERASER,
                                woffices_ui::tr("Eliminar definitivamente", "Remove permanently"),
                                None,
                                true,
                                Some(woffices_ui::tr(
                                    "Borra la imagen del archivo al guardar la copia.",
                                    "Removes the image from the file when saving a copy.",
                                )),
                            )
                        {
                            self.redact_selected_objects();
                            self.edit_mode = true;
                            close = true;
                        }
                        if woffices_ui::context_menu_item_tipped(
                            ui,
                            woffices_ui::icons::SQUARES_FOUR,
                            woffices_ui::tr("Tapar (solo visual)", "Cover (visual only)"),
                            None,
                            true,
                            Some(woffices_ui::tr(
                                "Cubre el objeto con un recuadro blanco; el original sigue dentro del PDF.",
                                "Covers the object with a white box; original stays inside the PDF.",
                            )),
                        ) {
                            self.cover_selected_objects();
                            self.edit_mode = true;
                            close = true;
                        }
                    } else {
                        ui.separator();
                        if woffices_ui::context_menu_item(
                            ui,
                            woffices_ui::icons::FILE_TEXT,
                            "Añadir texto aquí...",
                            None,
                            self.point_in_page(pos).is_some(),
                        ) {
                            self.open_add_text(pos);
                            close = true;
                        }
                        if woffices_ui::context_menu_item(
                            ui,
                            woffices_ui::icons::IMAGE,
                            woffices_ui::tr("Exportar página como PNG...", "Export page as PNG..."),
                            None,
                            self.total_pages > 0,
                        ) {
                            self.export_page_as_image(page_for_menu);
                            close = true;
                        }
                        if has_page_images
                            && woffices_ui::context_menu_item(
                                ui,
                                woffices_ui::icons::IMAGE,
                                "Extraer imágenes de la página...",
                                None,
                                true,
                            )
                        {
                            self.extract_page_images(page_for_menu);
                            close = true;
                        }
                    }
                    if self.edit_draft.is_dirty() {
                        ui.separator();
                        if woffices_ui::context_menu_item(
                            ui,
                            woffices_ui::icons::FILE_PDF,
                            "Guardar copia editada...",
                            None,
                            !self.saving_edit_copy,
                        ) {
                            self.save_edit_copy();
                            close = true;
                        }
                    }
                    ui.separator();
                    if woffices_ui::context_menu_item(
                        ui,
                        woffices_ui::icons::ARROWS_HORIZONTAL,
                        woffices_ui::tr("Ajustar al ancho", "Fit width"),
                        None,
                        self.total_pages > 0,
                    ) {
                        self.handle_toolbar_action(ctx, ToolbarAction::FitWidth);
                        close = true;
                    }
                });
            });

        let escape = ctx.input(|input| input.key_pressed(egui::Key::Escape));
        if close || escape || area.response.clicked_elsewhere() {
            self.context_menu = None;
        }
    }

    pub(super) fn render_minimap(&mut self, ctx: &egui::Context) {
        if !self.show_minimap
            || self.total_pages == 0
            || self.page_sizes.is_empty()
            || self.screen != Screen::Reader
        {
            return;
        }
        let total_h: f32 = self
            .page_sizes
            .iter()
            .map(|s| s.y * self.zoom + PAGE_GAP)
            .sum::<f32>()
            .max(1.0);
        let max_w = self
            .page_sizes
            .iter()
            .map(|s| s.x * self.zoom)
            .fold(1.0_f32, f32::max);

        let map_w = 112.0_f32;
        let map_h = 160.0_f32.clamp(90.0, self.viewport_height * 0.35);
        let scale = (map_w / max_w).min(map_h / total_h).min(0.25);
        let draw_w = (max_w * scale).max(40.0);
        let draw_h = (total_h * scale).max(40.0);

        let canvas = self.canvas_rect;
        if canvas.width() < 200.0 || canvas.height() < 200.0 {
            return;
        }
        let margin = 14.0;
        let origin = egui::pos2(
            canvas.right() - draw_w - margin - 10.0,
            canvas.bottom() - draw_h - margin - 64.0,
        );

        let area_id = egui::Id::new("reader_minimap");
        let area_rect = egui::Rect::from_min_size(origin, egui::vec2(draw_w + 10.0, draw_h + 10.0));
        let resp = egui::Area::new(area_id)
            .order(egui::Order::Foreground)
            .fixed_pos(area_rect.min)
            .show(ctx, |ui| {
                let (rect, response) =
                    ui.allocate_exact_size(area_rect.size(), egui::Sense::click_and_drag());
                let inner = rect.shrink(5.0);
                let painter = ui.painter();
                painter.rect_filled(
                    rect,
                    egui::Rounding::same(woffices_ui::theme::RADIUS_CARD),
                    Theme::bg_surface(),
                );
                painter.rect_stroke(
                    rect,
                    egui::Rounding::same(woffices_ui::theme::RADIUS_CARD),
                    egui::Stroke::new(1.0_f32, Theme::border_card()),
                );

                // Páginas (pista proporcional si el documento supera 80 páginas).
                if self.total_pages <= 80 {
                    let mut y = 0.0_f32;
                    for (i, size) in self.page_sizes.iter().enumerate() {
                        let ph = size.y * self.zoom * scale;
                        let pw = size.x * self.zoom * scale;
                        let px = inner.left() + ((inner.width() - pw) / 2.0).max(0.0);
                        let page_rect = egui::Rect::from_min_size(
                            egui::pos2(px, inner.top() + y),
                            egui::vec2(pw, ph.max(1.0)),
                        );
                        let fill = if i == self.current_page {
                            Theme::bg_subtle()
                        } else {
                            Theme::bg_card()
                        };
                        painter.rect_filled(
                            page_rect,
                            egui::Rounding::same(woffices_ui::theme::RADIUS_XS),
                            fill,
                        );
                        painter.rect_stroke(
                            page_rect,
                            egui::Rounding::same(woffices_ui::theme::RADIUS_XS),
                            egui::Stroke::new(0.5_f32, Theme::border_subtle()),
                        );
                        y += ph + PAGE_GAP * scale;
                    }
                } else {
                    painter.rect_filled(
                        inner.shrink2(egui::vec2(4.0, 0.0)),
                        egui::Rounding::same(woffices_ui::theme::RADIUS_XS),
                        Theme::bg_card(),
                    );
                }

                // Viewport.
                let vx = inner.left() + (self.scroll_offset.x * scale).clamp(0.0, inner.width());
                let vy = inner.top() + (self.scroll_offset.y * scale).clamp(0.0, inner.height());
                let vw = (self.viewport_width * scale).min(inner.width());
                let vh = (self.viewport_height * scale).min(inner.height());
                let view_rect = egui::Rect::from_min_size(
                    egui::pos2(vx, vy),
                    egui::vec2(vw.max(10.0), vh.max(10.0)),
                )
                .intersect(inner);
                painter.rect_filled(
                    view_rect,
                    egui::Rounding::same(woffices_ui::theme::RADIUS_XS),
                    egui::Color32::from_rgba_unmultiplied(59, 130, 246, 35),
                );
                painter.rect_stroke(
                    view_rect,
                    egui::Rounding::same(woffices_ui::theme::RADIUS_XS),
                    egui::Stroke::new(1.0_f32, Theme::accent()),
                );

                (response, inner, scale)
            });

        let (response, inner, scale) = resp.inner;
        let pointer = response.interact_pointer_pos();
        if (response.clicked() || response.dragged())
            && let Some(pos) = pointer
        {
            let local_y = (pos.y - inner.top()).clamp(0.0, inner.height());
            let local_x = (pos.x - inner.left()).clamp(0.0, inner.width());
            let target_y = (local_y / scale - self.viewport_height * 0.5).max(0.0);
            let target_x = (local_x / scale - self.viewport_width * 0.5).max(0.0);
            self.desired_scroll_offset = Some(egui::vec2(target_x, target_y));
            self.mark_interacted();
        }
    }
}
