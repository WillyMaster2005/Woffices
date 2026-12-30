//! Diálogos de guardado, cierre, páginas, notas y avisos WIP de edición.

use super::super::*;

impl WofficesApp {
    pub(in crate::app) fn render_close_tab_confirm(&mut self, ctx: &egui::Context) {
        let Some(index) = self.pending_close_tab else {
            return;
        };
        let count = self.edit_draft.operations().len();
        let mut save = false;
        let mut discard = false;
        let mut cancel = false;

        let close_req = woffices_ui::modal_dialog(
            ctx,
            woffices_ui::ModalConfig {
                id: "close_tab_confirm",
                title: woffices_ui::tr("Cambios sin guardar", "Unsaved changes"),
                icon: woffices_ui::icons::WARNING,
                tone: woffices_ui::ModalTone::Warning,
                width: 440.0,
            },
            |ui| {
                woffices_ui::modal_body(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(if woffices_ui::is_english() {
                                format!("There are {count} unsaved edit(s) in this tab.")
                            } else {
                                format!(
                                    "Hay {count} cambio(s) de edición sin guardar en esta pestaña."
                                )
                            })
                            .size(13.0)
                            .color(Theme::text_secondary()),
                        )
                        .wrap(),
                    );
                    render_wip_edit_warning(ui);
                });
                woffices_ui::modal_footer(
                    ui,
                    |ui| {
                        if woffices_ui::modal_danger_button(
                            ui,
                            woffices_ui::tr("Descartar", "Discard"),
                            false,
                        ) {
                            discard = true;
                        }
                    },
                    |ui| {
                        if woffices_ui::modal_primary_button(
                            ui,
                            woffices_ui::tr("Guardar copia…", "Save copy…"),
                        ) {
                            save = true;
                        }
                        if woffices_ui::modal_secondary_button(
                            ui,
                            woffices_ui::tr("Cancelar", "Cancel"),
                        ) {
                            cancel = true;
                        }
                    },
                );
            },
        );
        cancel |= close_req;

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

    pub(in crate::app) fn render_shortcuts_dialog_and_overlays(&mut self, ctx: &egui::Context) {
        const APP_LICENSE_TEXT: &str = include_str!("../../../../../LICENSE");
        const THIRD_PARTY_LICENSES_TEXT: &str =
            include_str!("../../../../../THIRD_PARTY_LICENSES.md");

        render_shortcuts_dialog(ctx, &mut self.overlays.show_shortcuts);
        render_licenses_dialog(
            ctx,
            &mut self.overlays.show_licenses,
            APP_LICENSE_TEXT,
            THIRD_PARTY_LICENSES_TEXT,
        );
        self.render_extract_pages_dialog(ctx);
        self.render_signature_dialog(ctx);
        self.render_pdf_utility_dialog(ctx);
        self.render_duplicates_dialog(ctx);
        self.render_close_app_confirm(ctx);
    }

    pub(in crate::app) fn open_extract_pages_dialog(&mut self) {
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

    pub(in crate::app) fn start_merge_pdfs_dialog(&mut self) {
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
                self.show_toast(if woffices_ui::is_english() {
                    format!("Could not start merge: {err}")
                } else {
                    format!("No se pudo iniciar la unión: {err}")
                });
            }
        }
    }

    pub(super) fn render_extract_pages_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.extract_pages_dialog.take() else {
            return;
        };
        let mut submit = false;
        let mut cancel = false;

        let close_req = woffices_ui::modal_dialog(
            ctx,
            woffices_ui::ModalConfig {
                id: "extract_pages",
                title: woffices_ui::tr("Extraer páginas", "Extract pages"),
                icon: woffices_ui::icons::SCISSORS,
                tone: woffices_ui::ModalTone::Accent,
                width: 430.0,
            },
            |ui| {
                woffices_ui::modal_body(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(if woffices_ui::is_english() {
                                format!(
                                    "Enter pages or ranges from 1 to {} (e.g. 1-3, 5):",
                                    dialog.total_pages
                                )
                            } else {
                                format!(
                                    "Indica páginas o rangos del 1 al {} (p. ej. 1-3, 5):",
                                    dialog.total_pages
                                )
                            })
                            .size(13.0)
                            .color(Theme::text_secondary()),
                        )
                        .wrap(),
                    );
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut dialog.range_input)
                            .desired_width(f32::INFINITY)
                            .margin(egui::Margin::symmetric(10.0, 8.0)),
                    );
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        submit = true;
                    }
                    if let Some(err) = &dialog.error {
                        woffices_ui::modal_callout(
                            ui,
                            woffices_ui::ModalTone::Danger,
                            woffices_ui::icons::X_CIRCLE,
                            err,
                        );
                    }
                });
                woffices_ui::modal_footer(
                    ui,
                    |_| {},
                    |ui| {
                        if woffices_ui::modal_primary_button(
                            ui,
                            woffices_ui::tr("Extraer…", "Extract…"),
                        ) {
                            submit = true;
                        }
                        if woffices_ui::modal_secondary_button(
                            ui,
                            woffices_ui::tr("Cancelar", "Cancel"),
                        ) {
                            cancel = true;
                        }
                    },
                );
            },
        );
        cancel |= close_req;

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
                                self.show_toast(if woffices_ui::is_english() {
                                    format!("Could not start extraction: {err}")
                                } else {
                                    format!("No se pudo iniciar la extracción: {err}")
                                });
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

    pub(in crate::app) fn render_close_app_confirm(&mut self, ctx: &egui::Context) {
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

        let close_req = woffices_ui::modal_dialog(
            ctx,
            woffices_ui::ModalConfig {
                id: "close_app_confirm",
                title: woffices_ui::tr("Guardar antes de cerrar", "Save before closing"),
                icon: woffices_ui::icons::WARNING,
                tone: woffices_ui::ModalTone::Warning,
                width: 460.0,
            },
            |ui| {
                woffices_ui::modal_body(ui, |ui| {
                    let message = if saving {
                        woffices_ui::tr(
                            "Hay un guardado de PDF en curso. Si cierras ahora, el archivo podría quedar incompleto.",
                            "A PDF save operation is still running. Closing now could leave the file incomplete.",
                        )
                        .to_owned()
                    } else if woffices_ui::is_english() {
                        format!(
                            "You have {total_ops} unsaved edit(s) in {total_docs} document(s). Save a copy before closing?"
                        )
                    } else {
                        format!(
                            "Tienes {total_ops} cambio(s) sin guardar en {total_docs} documento(s). ¿Quieres guardar una copia antes de cerrar?"
                        )
                    };
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(message)
                                .size(13.0)
                                .color(Theme::text_secondary()),
                        )
                        .wrap(),
                    );
                    if !dirty_items.is_empty() {
                        egui::Frame::none()
                            .fill(Theme::bg_subtle())
                            .stroke(egui::Stroke::new(1.0_f32, Theme::border_subtle()))
                            .rounding(egui::Rounding::same(woffices_ui::theme::RADIUS_CONTROL))
                            .inner_margin(egui::Margin::symmetric(12.0, 9.0))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.spacing_mut().item_spacing.y = 6.0;
                                for (_, name, count) in dirty_items.iter().take(5) {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        ui.label(
                                            egui::RichText::new(woffices_ui::icons::FILE_PDF)
                                                .size(13.0)
                                                .color(Theme::text_muted()),
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                Theme::semibold(name, 12.0)
                                                    .color(Theme::text_primary()),
                                            )
                                            .truncate(),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    egui::RichText::new(
                                                        if woffices_ui::is_english() {
                                                            format!("{count}")
                                                        } else {
                                                            format!("{count} cambio/s")
                                                        },
                                                    )
                                                    .size(11.0)
                                                    .color(Theme::text_muted()),
                                                );
                                            },
                                        );
                                    });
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
                            });
                    }
                    render_wip_edit_warning(ui);
                });
                woffices_ui::modal_footer(
                    ui,
                    |ui| {
                        if woffices_ui::modal_danger_button(
                            ui,
                            woffices_ui::tr("Cerrar sin guardar", "Close without saving"),
                            false,
                        ) {
                            close_anyway = true;
                        }
                    },
                    |ui| {
                        if !saving && !dirty_items.is_empty() {
                            let save_label = if current_dirty {
                                woffices_ui::tr("Guardar copia…", "Save copy…")
                            } else {
                                woffices_ui::tr("Ir a guardar…", "Go to save…")
                            };
                            if woffices_ui::modal_primary_button(ui, save_label) {
                                save_action = true;
                            }
                        }
                        if woffices_ui::modal_secondary_button(
                            ui,
                            woffices_ui::tr("Cancelar", "Cancel"),
                        ) {
                            cancel = true;
                        }
                    },
                );
            },
        );
        cancel |= close_req;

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

    pub(in crate::app) fn render_redaction_fallback_dialog(&mut self, ctx: &egui::Context) {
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

        let close_req = woffices_ui::modal_dialog(
            ctx,
            woffices_ui::ModalConfig {
                id: "redaction_fallback",
                title,
                icon: woffices_ui::icons::WARNING,
                tone: woffices_ui::ModalTone::Warning,
                width: 450.0,
            },
            |ui| {
                woffices_ui::modal_body(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(lead)
                                .size(13.0)
                                .color(Theme::text_secondary()),
                        )
                        .wrap(),
                    );
                    woffices_ui::modal_callout(
                        ui,
                        woffices_ui::ModalTone::Warning,
                        woffices_ui::icons::INFO,
                        warning,
                    );
                });
                woffices_ui::modal_footer(
                    ui,
                    |_| {},
                    |ui| {
                        if woffices_ui::modal_primary_button(ui, button_label) {
                            convert_and_save = true;
                        }
                        if woffices_ui::modal_secondary_button(
                            ui,
                            woffices_ui::tr("Cancelar", "Cancel"),
                        ) {
                            cancel = true;
                        }
                    },
                );
            },
        );
        cancel |= close_req;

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
    pub(in crate::app) fn highlight_selection(&mut self) {
        self.apply_markup_to_selection(woffices_core::MarkupKind::Highlight);
    }

    /// Crea una anotación de marcado (`/Highlight`, `/Underline` o `/StrikeOut`) sobre la selección.
    pub(in crate::app) fn apply_markup_to_selection(&mut self, kind: woffices_core::MarkupKind) {
        let rects = self.selection_rects();
        if rects.is_empty() {
            let msg = match kind {
                woffices_core::MarkupKind::Highlight => woffices_ui::tr(
                    "Selecciona texto primero para resaltar.",
                    "Select text first to highlight.",
                ),
                woffices_core::MarkupKind::Underline => woffices_ui::tr(
                    "Selecciona texto primero para subrayar.",
                    "Select text first to underline.",
                ),
                woffices_core::MarkupKind::StrikeOut => woffices_ui::tr(
                    "Selecciona texto primero para tachar.",
                    "Select text first to strike out.",
                ),
            };
            self.show_toast(msg);
            return;
        }
        let color = match kind {
            woffices_core::MarkupKind::Highlight => self.highlight_color,
            woffices_core::MarkupKind::Underline => PdfColor::rgba(0.14, 0.44, 0.90, 1.0),
            woffices_core::MarkupKind::StrikeOut => PdfColor::rgba(0.84, 0.22, 0.22, 1.0),
        };
        let mut by_page: BTreeMap<usize, Vec<PdfRect>> = BTreeMap::new();
        for (page, rect) in rects {
            by_page.entry(page).or_default().push(rect);
        }
        let mut count = 0_usize;
        for (page, page_rects) in by_page {
            count += 1;
            let op = match kind {
                woffices_core::MarkupKind::Highlight => EditOperation::Highlight {
                    page,
                    rects: page_rects,
                    color,
                },
                woffices_core::MarkupKind::Underline | woffices_core::MarkupKind::StrikeOut => {
                    EditOperation::TextMarkup {
                        page,
                        rects: page_rects,
                        kind,
                        color,
                    }
                }
            };
            self.edit_draft.push(op);
        }
        self.selection = None;
        let label = match (kind, woffices_ui::is_english()) {
            (woffices_core::MarkupKind::Highlight, true) => "Highlight",
            (woffices_core::MarkupKind::Highlight, false) => "Resaltado",
            (woffices_core::MarkupKind::Underline, true) => "Underline",
            (woffices_core::MarkupKind::Underline, false) => "Subrayado",
            (woffices_core::MarkupKind::StrikeOut, true) => "Strikeout",
            (woffices_core::MarkupKind::StrikeOut, false) => "Tachado",
        };
        self.show_toast(if woffices_ui::is_english() {
            format!("{label} added ({count} page(s)). Save to persist as PDF annotation.")
        } else {
            format!("{label} añadido ({count} pág.). Guarda para escribir la anotación PDF.")
        });
    }

    pub(in crate::app) fn prompt_page_operation(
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

    pub(in crate::app) fn prompt_annotation_operation(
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

    pub(in crate::app) fn request_overwrite_edits(&mut self) {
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

    pub(in crate::app) fn request_overwrite_page_op(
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

    pub(in crate::app) fn request_overwrite_annot_op(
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

    pub(in crate::app) fn start_pending_overwrite(&mut self, pending: PendingOverwrite) {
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

    pub(in crate::app) fn render_sticky_note_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut draft) = self.sticky_note_draft.take() else {
            return;
        };
        let mut save = false;
        let mut cancel = false;

        let close_req = woffices_ui::modal_dialog(
            ctx,
            woffices_ui::ModalConfig {
                id: "sticky_note",
                title: woffices_ui::tr("Nota adhesiva PDF", "PDF sticky note"),
                icon: woffices_ui::icons::NOTE_PENCIL,
                tone: woffices_ui::ModalTone::Accent,
                width: 400.0,
            },
            |ui| {
                woffices_ui::modal_body(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut draft.contents)
                            .desired_rows(5)
                            .desired_width(f32::INFINITY)
                            .margin(egui::Margin::same(10.0))
                            .hint_text(woffices_ui::tr(
                                "Escribe el contenido de la nota…",
                                "Write the note contents…",
                            )),
                    );
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(woffices_ui::tr("Color:", "Color:"))
                                .size(12.0)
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
                });
                woffices_ui::modal_footer(
                    ui,
                    |_| {},
                    |ui| {
                        if woffices_ui::modal_primary_button(
                            ui,
                            woffices_ui::tr("Guardar nota", "Save note"),
                        ) {
                            save = true;
                        }
                        if woffices_ui::modal_secondary_button(
                            ui,
                            woffices_ui::tr("Cancelar", "Cancel"),
                        ) {
                            cancel = true;
                        }
                    },
                );
            },
        );
        cancel |= close_req;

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

    pub(in crate::app) fn render_overwrite_confirm_dialog(&mut self, ctx: &egui::Context) {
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

        let close_req = woffices_ui::modal_dialog(
            ctx,
            woffices_ui::ModalConfig {
                id: "overwrite_confirm",
                title: woffices_ui::tr("Sobrescribir archivo original", "Overwrite original file"),
                icon: woffices_ui::icons::WARNING,
                tone: woffices_ui::ModalTone::Danger,
                width: 450.0,
            },
            |ui| {
                woffices_ui::modal_body(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(if woffices_ui::is_english() {
                                format!("Overwrite \"{filename}\" directly on disk?")
                            } else {
                                format!("¿Sobrescribir \"{filename}\" directamente en disco?")
                            })
                            .size(13.0)
                            .color(Theme::text_primary()),
                        )
                        .wrap(),
                    );
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(woffices_ui::tr(
                                "Antes de escribir se guardará una copia de respaldo (.bak) junto al archivo original.",
                                "A backup copy (.bak) will be saved next to the original file before writing.",
                            ))
                            .size(12.5)
                            .color(Theme::text_secondary()),
                        )
                        .wrap(),
                    );
                    render_wip_edit_warning(ui);
                });
                woffices_ui::modal_footer(
                    ui,
                    |_| {},
                    |ui| {
                        if woffices_ui::modal_danger_button(
                            ui,
                            woffices_ui::tr("Sobrescribir con .bak", "Overwrite with .bak"),
                            true,
                        ) {
                            confirm = true;
                        }
                        if woffices_ui::modal_secondary_button(
                            ui,
                            woffices_ui::tr("Cancelar", "Cancel"),
                        ) {
                            cancel = true;
                        }
                    },
                );
            },
        );
        cancel |= close_req;

        if confirm {
            self.pending_overwrite_confirm = false;
            self.request_overwrite_edits();
        } else if cancel {
            self.pending_overwrite_confirm = false;
        }
    }

    pub(in crate::app) fn render_page_op_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.pending_page_op_dialog.clone() else {
            return;
        };
        let mut save_copy = false;
        let mut overwrite = false;
        let mut cancel = false;

        let (title, icon) = match dialog.op {
            PendingFileOp::Page(_) => (
                woffices_ui::tr("Operación de página", "Page operation"),
                woffices_ui::icons::FILE_PDF,
            ),
            PendingFileOp::Annotation(_) => (
                woffices_ui::tr("Anotación guardada", "Saved annotation"),
                woffices_ui::icons::NOTE,
            ),
        };
        let close_req = woffices_ui::modal_dialog(
            ctx,
            woffices_ui::ModalConfig {
                id: "page_op",
                title,
                icon,
                tone: woffices_ui::ModalTone::Accent,
                width: 450.0,
            },
            |ui| {
                woffices_ui::modal_body(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&dialog.label)
                                .size(13.0)
                                .color(Theme::text_primary()),
                        )
                        .wrap(),
                    );
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(woffices_ui::tr(
                                "Elige guardar una copia nueva (recomendado) o sobrescribir el original creando respaldo .bak.",
                                "Choose saving a new copy (recommended) or overwriting the original with a .bak backup.",
                            ))
                            .size(12.5)
                            .color(Theme::text_secondary()),
                        )
                        .wrap(),
                    );
                });
                woffices_ui::modal_footer(
                    ui,
                    |ui| {
                        if woffices_ui::modal_secondary_button(
                            ui,
                            woffices_ui::tr("Sobrescribir (.bak)", "Overwrite (.bak)"),
                        ) {
                            overwrite = true;
                        }
                    },
                    |ui| {
                        if woffices_ui::modal_primary_button(
                            ui,
                            woffices_ui::tr("Guardar copia…", "Save copy…"),
                        ) {
                            save_copy = true;
                        }
                        if woffices_ui::modal_secondary_button(
                            ui,
                            woffices_ui::tr("Cancelar", "Cancel"),
                        ) {
                            cancel = true;
                        }
                    },
                );
            },
        );
        cancel |= close_req;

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
                        self.show_toast(if woffices_ui::is_english() {
                            format!("Could not start save: {err}")
                        } else {
                            format!("No se pudo iniciar el guardado: {err}")
                        });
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

pub(super) fn render_wip_edit_warning(ui: &mut egui::Ui) {
    woffices_ui::modal_callout(
        ui,
        woffices_ui::ModalTone::Warning,
        woffices_ui::icons::WARNING,
        woffices_ui::tr(
            "Edición en desarrollo (WIP): el resultado puede variar o fallar en algunos PDFs. Revisa la copia guardada antes de sustituir el original.",
            "Editing is work in progress (WIP): results may vary or fail on some PDFs. Review the saved copy before replacing the original.",
        ),
    );
}
