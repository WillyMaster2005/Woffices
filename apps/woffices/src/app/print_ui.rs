//! Diálogo y ciclo de vida de la impresión nativa GDI (ADR-0020).

use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Receiver;

use woffices_core::{
    PrintDuplex, PrintJob, PrintOrientation, PrintRangeMode, PrintScale, PrinterInfo,
    parse_page_ranges,
};

use super::*;

type PreparedPrintResult = (u64, Result<Vec<u8>, String>);

struct PrintTarget {
    path: PathBuf,
    total_pages: usize,
    title: String,
}

/// Estado efímero del diálogo de impresión y del trabajo en curso.
pub(super) struct PrintDialogState {
    pub(super) open: bool,
    /// Documento explícito cuando se imprime desde la biblioteca sin salir al lector.
    target_override: Option<PrintTarget>,
    printers: Vec<PrinterInfo>,
    selected_printer: Option<String>,
    load_error: Option<String>,
    range_mode: PrintRangeMode,
    custom_range: String,
    copies: u16,
    orientation: PrintOrientation,
    scale: PrintScale,
    duplex: PrintDuplex,
    as_image: bool,
    include_edits: bool,
    validation_error: Option<String>,
    pub(super) active_job_id: Option<u64>,
    preparing_edits: bool,
    pub(super) progress: (usize, usize),
    pub(super) cancel_flag: Option<Arc<AtomicBool>>,
    prepared_rx: Option<Receiver<PreparedPrintResult>>,
    pending_job: Option<PrintJob>,
    pending_source: Option<PathBuf>,
}

impl Default for PrintDialogState {
    fn default() -> Self {
        Self {
            open: false,
            target_override: None,
            printers: Vec::new(),
            selected_printer: None,
            load_error: None,
            range_mode: PrintRangeMode::All,
            custom_range: String::new(),
            copies: 1,
            orientation: PrintOrientation::Auto,
            scale: PrintScale::FitToPage,
            duplex: PrintDuplex::Simplex,
            as_image: false,
            include_edits: false,
            validation_error: None,
            active_job_id: None,
            preparing_edits: false,
            progress: (0, 0),
            cancel_flag: None,
            prepared_rx: None,
            pending_job: None,
            pending_source: None,
        }
    }
}

impl PrintDialogState {
    pub(super) fn from_config(settings: &crate::config::PrintSettings) -> Self {
        Self {
            selected_printer: (!settings.last_printer.trim().is_empty())
                .then(|| settings.last_printer.clone()),
            orientation: settings.orientation.to_core(),
            scale: settings.scale.to_core(),
            duplex: settings.duplex.to_core(),
            as_image: settings.as_image,
            ..Self::default()
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.active_job_id.is_some()
    }

    pub(super) fn clear_job(&mut self) {
        self.active_job_id = None;
        self.preparing_edits = false;
        self.progress = (0, 0);
        self.cancel_flag = None;
        self.prepared_rx = None;
        self.pending_job = None;
        self.pending_source = None;
    }
}

impl WofficesApp {
    /// Abre el diálogo de impresión (`Ctrl + P`) para el documento activo en el lector.
    pub(super) fn open_print_dialog(&mut self) {
        if self.total_pages == 0 || self.current_path.is_none() {
            return;
        }
        if !self.print_dialog.is_busy() {
            self.print_dialog.target_override = None;
            self.refresh_print_dialog_printers();
            self.print_dialog.include_edits = self.edit_draft.is_dirty();
            self.print_dialog.validation_error = None;
            if self.print_dialog.custom_range.trim().is_empty() {
                self.print_dialog.custom_range = format!("{}", self.current_page + 1);
            }
        }
        self.print_dialog.open = true;
    }

    /// Abre el diálogo de impresión para un documento listo desde la biblioteca.
    pub(super) fn open_print_dialog_for_document(&mut self, id: &str) {
        if self.print_dialog.is_busy() {
            self.print_dialog.open = true;
            return;
        }
        let Some(record) = self
            .records
            .iter()
            .find(|r| r.id == id && r.status == DocumentStatus::Ready)
        else {
            return;
        };
        let total_pages = record.page_count as usize;
        if total_pages == 0 {
            self.show_toast(woffices_ui::tr(
                "El documento aún no tiene páginas disponibles para imprimir.",
                "Document has no pages ready to print yet.",
            ));
            return;
        }
        let path = PathBuf::from(&record.path);
        let title = if record.title.trim().is_empty() {
            path.file_name()
                .and_then(std::ffi::OsStr::to_str)
                .unwrap_or("Woffices Docs")
                .to_owned()
        } else {
            record.title.clone()
        };
        self.print_dialog.target_override = Some(PrintTarget {
            path,
            total_pages,
            title,
        });
        self.refresh_print_dialog_printers();
        self.print_dialog.range_mode = PrintRangeMode::All;
        self.print_dialog.include_edits = false;
        self.print_dialog.validation_error = None;
        self.print_dialog.custom_range = "1".to_owned();
        self.print_dialog.open = true;
    }

    fn refresh_print_dialog_printers(&mut self) {
        match woffices_pdf::list_printers() {
            Ok(printers) => {
                let keep = self
                    .print_dialog
                    .selected_printer
                    .as_deref()
                    .filter(|cur| printers.iter().any(|p| p.name == *cur))
                    .map(str::to_owned);
                self.print_dialog.selected_printer = keep.or_else(|| {
                    printers
                        .iter()
                        .find(|p| p.is_default)
                        .or_else(|| printers.first())
                        .map(|p| p.name.clone())
                });
                self.print_dialog.printers = printers;
                self.print_dialog.load_error = None;
            }
            Err(err) => {
                self.print_dialog.printers.clear();
                self.print_dialog.load_error = Some(err.to_string());
            }
        }
    }

    /// Comprueba si terminó la preparación en segundo plano de una copia con cambios sin guardar.
    pub(super) fn poll_print_preparation(&mut self) {
        let Some(rx) = self.print_dialog.prepared_rx.as_ref() else {
            return;
        };
        let Ok((job_id, result)) = rx.try_recv() else {
            return;
        };
        self.print_dialog.prepared_rx = None;
        self.print_dialog.preparing_edits = false;
        if self.print_dialog.active_job_id != Some(job_id) {
            return;
        }
        let Some(job) = self.print_dialog.pending_job.take() else {
            self.print_dialog.clear_job();
            return;
        };
        let Some(path) = self.print_dialog.pending_source.take() else {
            self.print_dialog.clear_job();
            return;
        };
        match result {
            Ok(bytes) => {
                let cancel = self
                    .print_dialog
                    .cancel_flag
                    .clone()
                    .unwrap_or_else(|| Arc::new(AtomicBool::new(false)));
                self.print_dialog.cancel_flag = Some(cancel.clone());
                let _ = self.requests.send(RenderRequest::PrintDocument {
                    path,
                    pdf_bytes: Some(bytes),
                    job,
                    cancel,
                    job_id,
                });
            }
            Err(message) => {
                self.print_dialog.clear_job();
                self.print_dialog.validation_error = Some(message.clone());
                self.show_toast(if woffices_ui::is_english() {
                    format!("Could not prepare edited copy for printing: {message}")
                } else {
                    format!("No se pudo preparar la copia editada para imprimir: {message}")
                });
            }
        }
    }

    fn start_print_job(&mut self) {
        if self.print_dialog.is_busy() {
            return;
        }
        let is_override = self.print_dialog.target_override.is_some();
        let (source, total_pages, document_title) =
            if let Some(target) = self.print_dialog.target_override.as_ref() {
                (
                    target.path.clone(),
                    target.total_pages,
                    target.title.clone(),
                )
            } else {
                let Some(path) = self.current_path.clone() else {
                    return;
                };
                let title = path
                    .file_name()
                    .and_then(std::ffi::OsStr::to_str)
                    .unwrap_or("Woffices Docs")
                    .to_owned();
                (path, self.total_pages, title)
            };
        let Some(printer_name) = self.print_dialog.selected_printer.clone() else {
            self.print_dialog.validation_error =
                Some(woffices_ui::tr("Selecciona una impresora.", "Select a printer.").to_owned());
            return;
        };
        let pages = match self.print_dialog.range_mode {
            PrintRangeMode::All => (0..total_pages).collect(),
            PrintRangeMode::Current => {
                let idx = if is_override { 0 } else { self.current_page };
                vec![idx.min(total_pages.saturating_sub(1))]
            }
            PrintRangeMode::Custom => {
                match parse_page_ranges(&self.print_dialog.custom_range, total_pages) {
                    Ok(list) => list,
                    Err(err) => {
                        self.print_dialog.validation_error = Some(err.to_string());
                        return;
                    }
                }
            }
        };
        if pages.is_empty() {
            self.print_dialog.validation_error = Some(
                woffices_ui::tr(
                    "No hay páginas seleccionadas para imprimir.",
                    "No pages selected to print.",
                )
                .to_owned(),
            );
            return;
        }
        let copies = self.print_dialog.copies.clamp(1, 99);
        let total = pages.len().saturating_mul(usize::from(copies));
        self.config.print = crate::config::PrintSettings {
            last_printer: printer_name.clone(),
            orientation: crate::config::PrintOrientationSetting::from_core(
                self.print_dialog.orientation,
            ),
            scale: crate::config::PrintScaleSetting::from_core(self.print_dialog.scale),
            duplex: crate::config::PrintDuplexSetting::from_core(self.print_dialog.duplex),
            as_image: self.print_dialog.as_image,
        };
        self.save_config_or_notify();
        let job = PrintJob {
            printer_name,
            pages,
            copies,
            orientation: self.print_dialog.orientation,
            scale: self.print_dialog.scale,
            duplex: self.print_dialog.duplex,
            as_image: self.print_dialog.as_image,
            document_title,
        };
        self.next_print_job_id = self.next_print_job_id.wrapping_add(1).max(1);
        let job_id = self.next_print_job_id;
        let cancel = Arc::new(AtomicBool::new(false));

        self.print_dialog.validation_error = None;
        self.print_dialog.active_job_id = Some(job_id);
        self.print_dialog.progress = (0, total);
        self.print_dialog.cancel_flag = Some(cancel.clone());

        if !is_override && self.print_dialog.include_edits && self.edit_draft.is_dirty() {
            self.commit_active_text_box();
            let ops = self.edit_draft.operations().to_vec();
            let (tx, rx) = std::sync::mpsc::channel();
            self.print_dialog.preparing_edits = true;
            self.print_dialog.prepared_rx = Some(rx);
            self.print_dialog.pending_job = Some(job);
            self.print_dialog.pending_source = Some(source.clone());
            let spawned = std::thread::Builder::new()
                .name("woffices-print-prep".to_owned())
                .spawn(move || {
                    let temp_path = std::env::temp_dir().join(format!(
                        "woffices-print-{}-{job_id}.pdf",
                        std::process::id()
                    ));
                    let result = woffices_pdf_edit::apply_edits(&source, &temp_path, &ops)
                        .map_err(|err| err.to_string())
                        .and_then(|_| {
                            let bytes = std::fs::read(&temp_path).map_err(|err| err.to_string());
                            let _ = std::fs::remove_file(&temp_path);
                            bytes
                        });
                    if result.is_err() {
                        let _ = std::fs::remove_file(&temp_path);
                    }
                    let _ = tx.send((job_id, result));
                });
            if let Err(err) = spawned {
                self.print_dialog.clear_job();
                self.print_dialog.validation_error = Some(err.to_string());
            }
        } else {
            let _ = self.requests.send(RenderRequest::PrintDocument {
                path: source,
                pdf_bytes: None,
                job,
                cancel,
                job_id,
            });
        }
    }

    fn cancel_print_job(&mut self) {
        if let Some(flag) = &self.print_dialog.cancel_flag {
            flag.store(true, Ordering::Relaxed);
        }
        if self.print_dialog.preparing_edits {
            self.print_dialog.clear_job();
            self.show_toast(woffices_ui::tr(
                "Impresión cancelada.",
                "Printing cancelled.",
            ));
        }
    }

    /// Dibuja el diálogo modal de impresión del lector.
    pub(super) fn render_print_dialog(&mut self, ctx: &egui::Context) {
        if !self.print_dialog.open {
            return;
        }
        let is_busy = self.print_dialog.is_busy();
        if !is_busy && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.print_dialog.open = false;
            return;
        }

        let mut close = false;
        let mut do_print = false;
        let mut do_cancel_job = false;
        let mut refresh_printers = false;
        let mut open_props = false;
        let is_override = self.print_dialog.target_override.is_some();
        let effective_pages = self
            .print_dialog
            .target_override
            .as_ref()
            .map_or(self.total_pages, |t| t.total_pages);
        let dirty_edits = !is_override && self.edit_draft.is_dirty();
        let dirty_count = self.edit_draft.operations().len();

        let print_btn_label = format!(
            "{}  {}",
            woffices_ui::icons::PRINTER,
            woffices_ui::tr("Imprimir", "Print")
        );
        let close_req = woffices_ui::modal_dialog(
            ctx,
            woffices_ui::ModalConfig {
                id: "print_document",
                title: woffices_ui::tr("Imprimir documento", "Print document"),
                icon: woffices_ui::icons::PRINTER,
                tone: woffices_ui::ModalTone::Accent,
                width: 440.0,
            },
            |ui| {
                woffices_ui::modal_body(ui, |ui| {
                    ui.add_enabled_ui(!is_busy, |ui| {
                        // Impresora
                        ui.horizontal(|ui| {
                            ui.label(
                                Theme::semibold(woffices_ui::tr("Impresora", "Printer"), 12.0)
                                    .color(Theme::text_primary()),
                            );
                            let selected_label = self
                                .print_dialog
                                .selected_printer
                                .as_deref()
                                .unwrap_or_else(|| {
                                    woffices_ui::tr("Sin impresoras", "No printers found")
                                });
                            egui::ComboBox::from_id_salt("print_printer_combo")
                                .width(235.0)
                                .selected_text(selected_label)
                                .show_ui(ui, |ui| {
                                    for printer in &self.print_dialog.printers {
                                        let label = if printer.is_default {
                                            format!(
                                                "{} ({})",
                                                printer.name,
                                                woffices_ui::tr("Predeterminada", "Default")
                                            )
                                        } else {
                                            printer.name.clone()
                                        };
                                        let selected = self.print_dialog.selected_printer.as_deref()
                                            == Some(printer.name.as_str());
                                        if ui.selectable_label(selected, label).clicked() {
                                            self.print_dialog.selected_printer =
                                                Some(printer.name.clone());
                                        }
                                    }
                                });
                            let reload_tip = woffices_ui::tr(
                                "Actualizar lista de impresoras",
                                "Refresh printers",
                            );
                            let reload_resp = woffices_ui::ghost_button(
                                ui,
                                woffices_ui::icons::ARROWS_CLOCKWISE,
                                false,
                            )
                            .on_hover_text(reload_tip);
                            reload_resp.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::WidgetType::Button,
                                    true,
                                    reload_tip,
                                )
                            });
                            if reload_resp.clicked() {
                                refresh_printers = true;
                            }
                            let props_tip = woffices_ui::tr(
                                "Propiedades de la impresora…",
                                "Printer properties…",
                            );
                            let props_enabled = self.print_dialog.selected_printer.is_some();
                            let props_resp = ui
                                .add_enabled(
                                    props_enabled,
                                    egui::Button::new(
                                        egui::RichText::new(woffices_ui::icons::GEAR)
                                            .size(13.0)
                                            .color(Theme::text_secondary()),
                                    )
                                    .fill(egui::Color32::TRANSPARENT)
                                    .stroke(egui::Stroke::NONE),
                                )
                                .on_hover_text(props_tip);
                            props_resp.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::WidgetType::Button,
                                    props_enabled,
                                    props_tip,
                                )
                            });
                            if props_resp.clicked() {
                                open_props = true;
                            }
                        });
                        if let Some(err) = &self.print_dialog.load_error {
                            woffices_ui::modal_callout(
                                ui,
                                woffices_ui::ModalTone::Danger,
                                woffices_ui::icons::X_CIRCLE,
                                err,
                            );
                        }

                        // Páginas
                        woffices_ui::hairline_divider_spaced(ui, 2.0);
                        ui.label(
                            Theme::semibold(woffices_ui::tr("Páginas", "Pages"), 12.0)
                                .color(Theme::text_primary()),
                        );
                        ui.horizontal(|ui| {
                            ui.radio_value(
                                &mut self.print_dialog.range_mode,
                                PrintRangeMode::All,
                                if woffices_ui::is_english() {
                                    format!("All ({effective_pages})")
                                } else {
                                    format!("Todas ({effective_pages})")
                                },
                            );
                            if !is_override {
                                ui.radio_value(
                                    &mut self.print_dialog.range_mode,
                                    PrintRangeMode::Current,
                                    if woffices_ui::is_english() {
                                        format!("Current ({})", self.current_page + 1)
                                    } else {
                                        format!("Actual ({})", self.current_page + 1)
                                    },
                                );
                            }
                            ui.radio_value(
                                &mut self.print_dialog.range_mode,
                                PrintRangeMode::Custom,
                                woffices_ui::tr("Rango", "Range"),
                            );
                        });
                        if self.print_dialog.range_mode == PrintRangeMode::Custom {
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut self.print_dialog.custom_range)
                                    .hint_text(woffices_ui::tr("Ej.: 1-3, 5", "E.g.: 1-3, 5"))
                                    .desired_width(200.0)
                                    .margin(egui::Margin::symmetric(10.0, 6.0)),
                            );
                            resp.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::WidgetType::TextEdit,
                                    true,
                                    woffices_ui::tr("Rango de páginas", "Page range"),
                                )
                            });
                        }

                        // Copias, orientación y escala
                        woffices_ui::hairline_divider_spaced(ui, 2.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(woffices_ui::tr("Copias", "Copies"))
                                    .size(12.0)
                                    .color(Theme::text_primary()),
                            );
                            if woffices_ui::ghost_button(ui, woffices_ui::icons::MINUS, false)
                                .clicked()
                            {
                                self.print_dialog.copies =
                                    self.print_dialog.copies.saturating_sub(1).max(1);
                            }
                            ui.label(
                                Theme::semibold(format!("{}", self.print_dialog.copies), 12.0)
                                    .color(Theme::text_primary()),
                            );
                            if woffices_ui::ghost_button(ui, woffices_ui::icons::PLUS, false)
                                .clicked()
                            {
                                self.print_dialog.copies = (self.print_dialog.copies + 1).min(99);
                            }
                            ui.add_space(16.0);
                            ui.label(
                                egui::RichText::new(woffices_ui::tr("Orientación", "Orientation"))
                                    .size(12.0)
                                    .color(Theme::text_primary()),
                            );
                            egui::ComboBox::from_id_salt("print_orientation_combo")
                                .width(130.0)
                                .selected_text(match self.print_dialog.orientation {
                                    PrintOrientation::Auto => woffices_ui::tr("Automática", "Auto"),
                                    PrintOrientation::Portrait => {
                                        woffices_ui::tr("Vertical", "Portrait")
                                    }
                                    PrintOrientation::Landscape => {
                                        woffices_ui::tr("Horizontal", "Landscape")
                                    }
                                })
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        &mut self.print_dialog.orientation,
                                        PrintOrientation::Auto,
                                        woffices_ui::tr("Automática", "Auto"),
                                    );
                                    ui.selectable_value(
                                        &mut self.print_dialog.orientation,
                                        PrintOrientation::Portrait,
                                        woffices_ui::tr("Vertical", "Portrait"),
                                    );
                                    ui.selectable_value(
                                        &mut self.print_dialog.orientation,
                                        PrintOrientation::Landscape,
                                        woffices_ui::tr("Horizontal", "Landscape"),
                                    );
                                });
                        });

                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(woffices_ui::tr("Escala", "Scale"))
                                    .size(12.0)
                                    .color(Theme::text_primary()),
                            );
                            ui.radio_value(
                                &mut self.print_dialog.scale,
                                PrintScale::FitToPage,
                                woffices_ui::tr("Ajustar a página", "Fit to page"),
                            );
                            ui.radio_value(
                                &mut self.print_dialog.scale,
                                PrintScale::ActualSize,
                                woffices_ui::tr("Tamaño real (100 %)", "Actual size (100%)"),
                            );
                        });

                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(woffices_ui::tr("Doble cara", "Duplex"))
                                    .size(12.0)
                                    .color(Theme::text_primary()),
                            );
                            egui::ComboBox::from_id_salt("print_duplex_combo")
                                .width(190.0)
                                .selected_text(match self.print_dialog.duplex {
                                    PrintDuplex::Simplex => {
                                        woffices_ui::tr("Una cara", "One-sided")
                                    }
                                    PrintDuplex::LongEdge => {
                                        woffices_ui::tr("Borde largo (libro)", "Long edge")
                                    }
                                    PrintDuplex::ShortEdge => {
                                        woffices_ui::tr("Borde corto (bloc)", "Short edge")
                                    }
                                })
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        &mut self.print_dialog.duplex,
                                        PrintDuplex::Simplex,
                                        woffices_ui::tr("Una cara", "One-sided"),
                                    );
                                    ui.selectable_value(
                                        &mut self.print_dialog.duplex,
                                        PrintDuplex::LongEdge,
                                        woffices_ui::tr("Borde largo (libro)", "Long edge"),
                                    );
                                    ui.selectable_value(
                                        &mut self.print_dialog.duplex,
                                        PrintDuplex::ShortEdge,
                                        woffices_ui::tr("Borde corto (bloc)", "Short edge"),
                                    );
                                });
                        });

                        ui.checkbox(
                            &mut self.print_dialog.as_image,
                            woffices_ui::tr(
                                "Imprimir como imagen (300 DPI)",
                                "Print as image (300 DPI)",
                            ),
                        )
                        .on_hover_text(woffices_ui::tr(
                            "Respaldo útil si un controlador antiguo imprime mal transparencias o fuentes.",
                            "Fallback useful when an older driver misprints transparencies or fonts.",
                        ));

                        if dirty_edits {
                            ui.checkbox(
                                &mut self.print_dialog.include_edits,
                                if woffices_ui::is_english() {
                                    format!("Include unsaved edits ({dirty_count}, WIP)")
                                } else {
                                    format!("Incluir cambios sin guardar ({dirty_count}, WIP)")
                                },
                            );
                        }
                    });

                    if let Some(err) = &self.print_dialog.validation_error {
                        woffices_ui::modal_callout(
                            ui,
                            woffices_ui::ModalTone::Danger,
                            woffices_ui::icons::X_CIRCLE,
                            err,
                        );
                    }

                    if is_busy {
                        let (done, total) = self.print_dialog.progress;
                        let fraction = if total > 0 {
                            (done as f32 / total as f32).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        let status = if self.print_dialog.preparing_edits {
                            woffices_ui::tr(
                                "Preparando copia con cambios…",
                                "Preparing edited copy…",
                            )
                            .to_owned()
                        } else if woffices_ui::is_english() {
                            format!("Printing page {done} of {total}…")
                        } else {
                            format!("Imprimiendo página {done} de {total}…")
                        };
                        ui.add(egui::ProgressBar::new(fraction).text(status));
                        ctx.request_repaint_after(Duration::from_millis(80));
                    }
                });

                woffices_ui::modal_footer(
                    ui,
                    |_| {},
                    |ui| {
                        if is_busy {
                            if woffices_ui::modal_secondary_button(
                                ui,
                                woffices_ui::tr("Cancelar", "Cancel"),
                            ) {
                                do_cancel_job = true;
                            }
                        } else {
                            let can_print = self.print_dialog.selected_printer.is_some();
                            if woffices_ui::modal_primary_button_enabled(
                                ui,
                                can_print,
                                &print_btn_label,
                            ) {
                                do_print = true;
                            }
                            if woffices_ui::modal_secondary_button(
                                ui,
                                woffices_ui::tr("Cerrar", "Close"),
                            ) {
                                close = true;
                            }
                        }
                    },
                );
            },
        );
        if close_req {
            if is_busy {
                do_cancel_job = true;
            } else {
                close = true;
            }
        }

        if refresh_printers {
            self.refresh_print_dialog_printers();
        }
        if open_props && let Some(name) = self.print_dialog.selected_printer.clone() {
            let _ = std::thread::Builder::new()
                .name("woffices-printer-props".to_owned())
                .spawn(move || {
                    let _ = woffices_pdf::open_printer_properties(&name);
                });
        }
        if do_print {
            self.start_print_job();
        }
        if do_cancel_job {
            self.cancel_print_job();
        }
        if close {
            self.print_dialog.open = false;
        }
    }
}
