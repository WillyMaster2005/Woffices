//! Diálogo guiado de resolución de duplicados (BLAKE3).

use std::path::PathBuf;

use eframe::egui;
use woffices_store::DuplicateGroup;

use super::WofficesApp;
use woffices_ui::Theme;

/// Estado temporal del diálogo guiado de duplicados.
#[derive(Clone, Debug, Default)]
pub(super) struct DuplicatesDialogState {
    pub(super) open: bool,
    pub(super) groups: Vec<DuplicateGroup>,
    /// Confirmación explícita antes de enviar un archivo a la Papelera de Windows.
    pub(super) pending_recycle: Option<(String, PathBuf)>,
}

impl WofficesApp {
    pub(super) fn open_duplicates_dialog(&mut self) {
        self.duplicates_dialog.open = true;
        self.duplicates_dialog.pending_recycle = None;
        self.reload_duplicate_groups();
    }

    pub(super) fn reload_duplicate_groups(&mut self) {
        let Some(catalog) = self.catalog.as_ref() else {
            self.duplicates_dialog.groups.clear();
            return;
        };
        match catalog.find_duplicate_groups() {
            Ok(groups) => self.duplicates_dialog.groups = groups,
            Err(error) => {
                self.library_error = Some(error.to_string());
                self.duplicates_dialog.groups.clear();
            }
        }
    }

    pub(super) fn render_duplicates_dialog(&mut self, ctx: &egui::Context) {
        if !self.duplicates_dialog.open {
            return;
        }

        // Sub-diálogo de confirmación explícita para enviar un archivo a la Papelera.
        if let Some((doc_id, file_path)) = self.duplicates_dialog.pending_recycle.clone() {
            let mut confirm_recycle = false;
            let mut cancel_recycle = false;
            egui::Window::new(woffices_ui::tr(
                "Confirmar envío a la Papelera",
                "Confirm moving to Recycle Bin",
            ))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .fixed_size(egui::vec2(420.0, 0.0))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.label(woffices_ui::tr(
                    "Se moverá este archivo a la Papelera de reciclaje de Windows y se quitará del catálogo:",
                    "This file will be moved to the Windows Recycle Bin and removed from the catalog:",
                ));
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(file_path.display().to_string())
                            .monospace()
                            .size(11.0)
                            .color(Theme::text_secondary()),
                    )
                    .wrap(),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                Theme::semibold(
                                    woffices_ui::tr("Enviar a Papelera", "Move to Recycle Bin"),
                                    12.0,
                                )
                                .color(egui::Color32::WHITE),
                            )
                            .fill(Theme::danger()),
                        )
                        .clicked()
                    {
                        confirm_recycle = true;
                    }
                    if ui.button(woffices_ui::tr("Cancelar", "Cancel")).clicked()
                        || ctx.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        cancel_recycle = true;
                    }
                });
            });

            if confirm_recycle {
                self.duplicates_dialog.pending_recycle = None;
                match crate::platform::move_to_recycle_bin(&file_path) {
                    Ok(()) => {
                        if let Some(catalog) = self.catalog.clone() {
                            let _ = catalog.remove_documents(&[doc_id]);
                        }
                        self.refresh_library();
                        self.reload_duplicate_groups();
                        self.show_toast(woffices_ui::tr(
                            "Copia enviada a la Papelera y quitada del catálogo.",
                            "Copy moved to Recycle Bin and removed from catalog.",
                        ));
                    }
                    Err(error) => self.show_toast(error),
                }
            } else if cancel_recycle {
                self.duplicates_dialog.pending_recycle = None;
            }
            return;
        }

        let mut close = false;
        let mut keep_only: Option<(String, Vec<String>)> = None;
        let mut reveal_path: Option<PathBuf> = None;
        let mut recycle_request: Option<(String, PathBuf)> = None;

        egui::Window::new(woffices_ui::tr(
            "Resolver duplicados (BLAKE3)",
            "Resolve duplicates (BLAKE3)",
        ))
        .collapsible(false)
        .resizable(true)
        .default_size(egui::vec2(640.0, 440.0))
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.label(
                egui::RichText::new(woffices_ui::tr(
                    "«Conservar esta copia» solo retira las demás entradas del catálogo (no borra archivos en disco). Si deseas eliminar un archivo físico, usa «Papelera…».",
                    "\"Keep this copy\" only removes the other catalog entries (it keeps files on disk). To delete a physical file, use \"Recycle Bin…\".",
                ))
                .size(11.5)
                .color(Theme::text_secondary()),
            );
            ui.add_space(6.0);

            if self.duplicates_dialog.groups.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(24.0);
                    ui.label(
                        Theme::semibold(
                            woffices_ui::tr(
                                "No se encontraron copias duplicadas.",
                                "No duplicate copies found.",
                            ),
                            13.0,
                        )
                        .color(Theme::text_primary()),
                    );
                    ui.add_space(24.0);
                });
            } else {
                egui::ScrollArea::vertical()
                    .max_height(340.0)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 10.0;
                        for group in &self.duplicates_dialog.groups {
                            let short_hash: String = group.content_hash.chars().take(12).collect();
                            let size_kb = group
                                .documents
                                .first()
                                .map_or(0, |d| d.size_bytes / 1024);
                            egui::Frame::none()
                                .fill(Theme::bg_subtle())
                                .stroke(egui::Stroke::new(1.0_f32, Theme::border_subtle()))
                                .rounding(egui::Rounding::same(woffices_ui::theme::RADIUS_CONTROL))
                                .inner_margin(egui::Margin::same(10.0))
                                .show(ui, |ui| {
                                    ui.label(
                                        Theme::semibold(
                                            format!(
                                                "{} {} · {short_hash} · {size_kb} KB",
                                                group.documents.len(),
                                                woffices_ui::tr("copias", "copies")
                                            ),
                                            11.5,
                                        )
                                        .color(Theme::warning()),
                                    );
                                    ui.add_space(6.0);
                                    for doc in &group.documents {
                                        ui.horizontal(|ui| {
                                            ui.vertical(|ui| {
                                                ui.label(
                                                    Theme::semibold(&doc.title, 12.0)
                                                        .color(Theme::text_primary()),
                                                );
                                                ui.add(
                                                    egui::Label::new(
                                                        egui::RichText::new(&doc.path)
                                                            .size(10.0)
                                                            .monospace()
                                                            .color(Theme::text_muted()),
                                                    )
                                                    .truncate(),
                                                );
                                            });
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    ui.spacing_mut().item_spacing.x = 4.0;
                                                    if woffices_ui::ghost_button(
                                                        ui,
                                                        format!(
                                                            "{} {}",
                                                            woffices_ui::icons::TRASH,
                                                            woffices_ui::tr("Papelera…", "Bin…")
                                                        ),
                                                        false,
                                                    )
                                                    .on_hover_text(woffices_ui::tr(
                                                        "Mover este archivo a la Papelera de Windows (pide confirmación)",
                                                        "Move this file to Windows Recycle Bin (asks confirmation)",
                                                    ))
                                                    .clicked()
                                                    {
                                                        recycle_request = Some((
                                                            doc.id.clone(),
                                                            PathBuf::from(&doc.path),
                                                        ));
                                                    }
                                                    if woffices_ui::ghost_button(
                                                        ui,
                                                        woffices_ui::icons::FOLDER_OPEN,
                                                        false,
                                                    )
                                                    .on_hover_text(woffices_ui::tr(
                                                        "Mostrar en el Explorador",
                                                        "Show in Explorer",
                                                    ))
                                                    .clicked()
                                                    {
                                                        reveal_path =
                                                            Some(PathBuf::from(&doc.path));
                                                    }
                                                    if ui
                                                        .add(
                                                            egui::Button::new(
                                                                Theme::semibold(
                                                                    woffices_ui::tr(
                                                                        "Conservar esta",
                                                                        "Keep this",
                                                                    ),
                                                                    11.0,
                                                                )
                                                                .color(egui::Color32::WHITE),
                                                            )
                                                            .fill(Theme::accent_fill()),
                                                        )
                                                        .clicked()
                                                    {
                                                        let remove_ids: Vec<String> = group
                                                            .documents
                                                            .iter()
                                                            .filter(|other| other.id != doc.id)
                                                            .map(|other| other.id.clone())
                                                            .collect();
                                                        keep_only =
                                                            Some((doc.id.clone(), remove_ids));
                                                    }
                                                },
                                            );
                                        });
                                        ui.add_space(3.0);
                                    }
                                });
                        }
                    });
            }

            ui.add_space(6.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(woffices_ui::tr("Cerrar", "Close")).clicked()
                    || ctx.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    close = true;
                }
            });
        });

        if let Some(path) = reveal_path
            && let Err(err) = crate::platform::reveal_in_explorer(&path)
        {
            self.show_toast(err);
        }
        if let Some(req) = recycle_request {
            self.duplicates_dialog.pending_recycle = Some(req);
        }
        if let Some((_keep_id, remove_ids)) = keep_only
            && let Some(catalog) = self.catalog.clone()
        {
            match catalog.remove_documents(&remove_ids) {
                Ok(removed) => {
                    self.refresh_library();
                    self.reload_duplicate_groups();
                    self.show_toast(if woffices_ui::is_english() {
                        format!(
                            "Removed {removed} duplicate entry/entries from catalog (files kept on disk)."
                        )
                    } else {
                        format!(
                            "Se retiraron {removed} entrada(s) duplicada(s) del catálogo (archivos intactos en disco)."
                        )
                    });
                }
                Err(error) => self.library_error = Some(error.to_string()),
            }
        }
        if close {
            self.duplicates_dialog.open = false;
            self.duplicates_dialog.pending_recycle = None;
        }
    }
}
