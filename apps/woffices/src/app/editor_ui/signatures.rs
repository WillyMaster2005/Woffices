//! Diálogo de firmas reutilizables (trazo libre o PNG) y utilidades PDF offline.

use std::path::{Path, PathBuf};

use eframe::egui;
use woffices_core::{EditOperation, PdfRect};
use woffices_pdf_edit::{
    ImagePageFit, PageNumberOptions, PageNumberPosition, WatermarkOptions, apply_page_numbers,
    apply_watermark, compress_images_in_pdf, create_pdf_from_images,
};

use super::super::*;

const SIGNATURES_DIR_NAME: &str = "signatures";
const SIGNATURE_CANVAS_W: f32 = 360.0;
const SIGNATURE_CANVAS_H: f32 = 130.0;

/// Estado del diálogo modal para crear, guardar e insertar firmas reutilizables.
#[derive(Clone, Debug)]
pub(in crate::app) struct SignatureDialogState {
    pub(in crate::app) open: bool,
    pub(in crate::app) name: String,
    pub(in crate::app) strokes: Vec<Vec<egui::Pos2>>,
    pub(in crate::app) active_stroke: Vec<egui::Pos2>,
    pub(in crate::app) ink_color: egui::Color32,
    pub(in crate::app) stroke_width: f32,
    pub(in crate::app) imported_png: Option<image::RgbaImage>,
    pub(in crate::app) saved_cache: Vec<(String, PathBuf)>,
    pub(in crate::app) cache_dirty: bool,
}

impl Default for SignatureDialogState {
    fn default() -> Self {
        Self {
            open: false,
            name: String::new(),
            strokes: Vec::new(),
            active_stroke: Vec::new(),
            ink_color: egui::Color32::from_rgb(20, 28, 48),
            stroke_width: 2.6,
            imported_png: None,
            saved_cache: Vec::new(),
            cache_dirty: true,
        }
    }
}

/// Estado de los diálogos de utilidades PDF (marca de agua, numeración y compresión).
#[derive(Clone, Debug)]
pub(in crate::app) enum PdfUtilityDialog {
    Watermark(WatermarkOptions),
    PageNumbers(PageNumberOptions),
    CompressImages { quality: u8 },
}

fn signatures_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(SIGNATURES_DIR_NAME)
}

fn sanitize_signature_name(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_' || *c == ' ')
        .take(40)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "firma".to_owned()
    } else {
        trimmed.replace(' ', "_")
    }
}

/// Recorta los bordes transparentes de una firma dejando un margen seguro de `pad` píxeles.
#[must_use]
pub(super) fn trim_transparent_rgba(img: &image::RgbaImage, pad: u32) -> image::RgbaImage {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return img.clone();
    }
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0_u32;
    let mut max_y = 0_u32;
    let mut found = false;
    for (x, y, px) in img.enumerate_pixels() {
        if px[3] > 8 {
            found = true;
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }
    if !found {
        return img.clone();
    }
    let x0 = min_x.saturating_sub(pad);
    let y0 = min_y.saturating_sub(pad);
    let x1 = max_x.saturating_add(pad + 1).min(w);
    let y1 = max_y.saturating_add(pad + 1).min(h);
    let cw = x1.saturating_sub(x0).max(1);
    let ch = y1.saturating_sub(y0).max(1);
    image::imageops::crop_imm(img, x0, y0, cw, ch).to_image()
}

/// Rasteriza trazos vectoriales libres sobre fondo transparente y recorta el sobrante.
#[must_use]
pub(super) fn rasterize_signature_strokes(
    strokes: &[Vec<egui::Pos2>],
    canvas_size: egui::Vec2,
    color: egui::Color32,
    stroke_width: f32,
) -> Option<image::RgbaImage> {
    if !strokes.iter().any(|s| !s.is_empty()) {
        return None;
    }
    let scale = 2.0_f32;
    let w = (canvas_size.x * scale).round().max(16.0) as u32;
    let h = (canvas_size.y * scale).round().max(16.0) as u32;
    let mut img = image::RgbaImage::new(w, h);
    let radius = (stroke_width * scale * 0.5).max(1.0);
    let rgb = [color.r(), color.g(), color.b()];

    let mut blend = |px: i32, py: i32, alpha: f32| {
        if px < 0 || py < 0 || px >= w as i32 || py >= h as i32 {
            return;
        }
        let dst = img.get_pixel_mut(px as u32, py as u32);
        let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
        if a > dst[3] {
            *dst = image::Rgba([rgb[0], rgb[1], rgb[2], a]);
        }
    };

    for stroke in strokes {
        if stroke.is_empty() {
            continue;
        }
        if stroke.len() == 1 {
            let p = stroke[0] * scale;
            stamp_disc(p.x, p.y, radius, &mut blend);
            continue;
        }
        for pair in stroke.windows(2) {
            let p0 = pair[0] * scale;
            let p1 = pair[1] * scale;
            let min_x = (p0.x.min(p1.x) - radius - 1.5).floor() as i32;
            let max_x = (p0.x.max(p1.x) + radius + 1.5).ceil() as i32;
            let min_y = (p0.y.min(p1.y) - radius - 1.5).floor() as i32;
            let max_y = (p0.y.max(p1.y) + radius + 1.5).ceil() as i32;
            let seg = p1 - p0;
            let len_sq = seg.length_sq();
            for y in min_y..=max_y {
                for x in min_x..=max_x {
                    let pt = egui::pos2(x as f32 + 0.5, y as f32 + 0.5);
                    let t = if len_sq > 0.0001 {
                        ((pt - p0).dot(seg) / len_sq).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let closest = p0 + seg * t;
                    let dist = pt.distance(closest);
                    if dist <= radius + 1.0 {
                        let coverage = (radius + 0.8 - dist).clamp(0.0, 1.0);
                        blend(x, y, coverage);
                    }
                }
            }
        }
    }

    Some(trim_transparent_rgba(&img, 8))
}

fn stamp_disc(cx: f32, cy: f32, radius: f32, blend: &mut impl FnMut(i32, i32, f32)) {
    let min_x = (cx - radius - 1.5).floor() as i32;
    let max_x = (cx + radius + 1.5).ceil() as i32;
    let min_y = (cy - radius - 1.5).floor() as i32;
    let max_y = (cy + radius + 1.5).ceil() as i32;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let d = egui::pos2(x as f32 + 0.5, y as f32 + 0.5).distance(egui::pos2(cx, cy));
            if d <= radius + 1.0 {
                blend(x, y, (radius + 0.8 - d).clamp(0.0, 1.0));
            }
        }
    }
}

/// Guarda una firma RGBA como PNG de forma atómica bajo `dir`.
pub(super) fn save_signature_png(
    dir: &Path,
    name: &str,
    img: &image::RgbaImage,
) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let stem = sanitize_signature_name(name);
    let mut target = dir.join(format!("{stem}.png"));
    let mut suffix = 2_u32;
    while target.exists() {
        target = dir.join(format!("{stem}_{suffix}.png"));
        suffix = suffix.saturating_add(1);
    }
    let tmp = dir.join(format!(".{stem}.tmp.png"));
    let mut bytes = Vec::new();
    img.write_to(
        &mut std::io::Cursor::new(&mut bytes),
        image::ImageFormat::Png,
    )
    .map_err(std::io::Error::other)?;
    std::fs::write(&tmp, bytes)?;
    if let Err(err) = std::fs::rename(&tmp, &target) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(target)
}

/// Enumera las firmas PNG guardadas localmente, ordenadas alfabéticamente.
#[must_use]
pub(super) fn list_signatures(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("png"))
        {
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("firma")
                .replace('_', " ");
            out.push((name, path));
        }
    }
    out.sort_by_key(|a| a.0.to_lowercase());
    out
}

/// Elimina una firma local.
pub(super) fn delete_signature(path: &Path) -> std::io::Result<()> {
    std::fs::remove_file(path)
}

impl WofficesApp {
    pub(in crate::app) fn open_signature_dialog(&mut self) {
        self.signature_dialog.open = true;
        self.signature_dialog.cache_dirty = true;
    }

    fn insert_rgba_as_signature(&mut self, rgba: image::RgbaImage) {
        let trimmed = trim_transparent_rgba(&rgba, 4);
        let (pw, ph) = trimmed.dimensions();
        if pw == 0 || ph == 0 {
            self.show_toast(woffices_ui::tr(
                "La firma está vacía.",
                "The signature is empty.",
            ));
            return;
        }
        let page = self.current_page;
        let page_size = self
            .page_sizes
            .get(page)
            .copied()
            .unwrap_or(egui::vec2(595.0, 842.0));
        let target_w = (page_size.x * 0.28).clamp(80.0, 170.0);
        let target_h = (target_w * (ph as f32 / pw as f32)).max(16.0);
        let x = ((page_size.x - target_w) * 0.5).max(12.0);
        let y = (page_size.y * 0.65).clamp(12.0, (page_size.y - target_h - 12.0).max(12.0));
        let id = self.edit_draft.push_with_id(EditOperation::InsertImage {
            page,
            rect: PdfRect::new(x, y, target_w, target_h),
            pixels: trimmed.into_raw(),
            pixel_width: pw,
            pixel_height: ph,
            rotation_deg: 0.0,
        });
        self.selected_edit_id = Some(id);
        self.selected_edit_ids = vec![id];
        self.edit_mode = true;
        self.show_toast(woffices_ui::tr(
            "Firma insertada. Arrastra, redimensiona o gira desde el asa.",
            "Signature inserted. Drag, resize, or rotate using the handle.",
        ));
    }

    pub(in crate::app) fn render_signature_dialog(&mut self, ctx: &egui::Context) {
        if !self.signature_dialog.open {
            return;
        }
        let dir = signatures_dir(&self.data_dir);
        if self.signature_dialog.cache_dirty {
            self.signature_dialog.saved_cache = list_signatures(&dir);
            self.signature_dialog.cache_dirty = false;
        }

        let mut close = false;
        let mut insert_path: Option<PathBuf> = None;
        let mut delete_path: Option<PathBuf> = None;
        let mut insert_current = false;
        let mut save_current = false;
        let mut import_png = false;

        let has_content = self.signature_dialog.imported_png.is_some()
            || !self.signature_dialog.strokes.is_empty();
        let close_req = woffices_ui::modal_dialog(
            ctx,
            woffices_ui::ModalConfig {
                id: "signatures",
                title: woffices_ui::tr("Firmas reutilizables", "Reusable signatures"),
                icon: woffices_ui::icons::PENCIL_SIMPLE,
                tone: woffices_ui::ModalTone::Accent,
                width: 460.0,
            },
            |ui| {
                woffices_ui::modal_body(ui, |ui| {
                    ui.label(
                        Theme::semibold(
                            woffices_ui::tr(
                                "DIBUJA TU FIRMA O IMPORTA UN PNG",
                                "DRAW OR IMPORT A PNG",
                            ),
                            9.5,
                        )
                        .color(Theme::text_muted()),
                    );

                    ui.vertical_centered(|ui| {
                        let (rect, resp) = ui.allocate_exact_size(
                            egui::vec2(SIGNATURE_CANVAS_W, SIGNATURE_CANVAS_H),
                            egui::Sense::drag(),
                        );
                        let painter = ui.painter_at(rect);
                        painter.rect(
                            rect,
                            egui::Rounding::same(woffices_ui::theme::RADIUS_CONTROL),
                            egui::Color32::WHITE,
                            egui::Stroke::new(1.0_f32, Theme::border_card()),
                        );
                        painter.hline(
                            rect.x_range().shrink(20.0),
                            rect.bottom() - 26.0,
                            egui::Stroke::new(1.0_f32, egui::Color32::from_gray(220)),
                        );

                        if let Some(pos) = resp.interact_pointer_pos() {
                            let local = egui::pos2(
                                (pos.x - rect.left()).clamp(0.0, SIGNATURE_CANVAS_W),
                                (pos.y - rect.top()).clamp(0.0, SIGNATURE_CANVAS_H),
                            );
                            if resp.drag_started() {
                                self.signature_dialog.imported_png = None;
                                self.signature_dialog.active_stroke.clear();
                                self.signature_dialog.active_stroke.push(local);
                            } else if resp.dragged() {
                                let should_push = self
                                    .signature_dialog
                                    .active_stroke
                                    .last()
                                    .is_none_or(|prev| prev.distance(local) >= 1.5);
                                if should_push {
                                    self.signature_dialog.active_stroke.push(local);
                                }
                            }
                        }
                        if resp.drag_stopped() && !self.signature_dialog.active_stroke.is_empty() {
                            let done = std::mem::take(&mut self.signature_dialog.active_stroke);
                            self.signature_dialog.strokes.push(done);
                        }

                        let stroke_style = egui::Stroke::new(
                            self.signature_dialog.stroke_width,
                            self.signature_dialog.ink_color,
                        );
                        for s in self
                            .signature_dialog
                            .strokes
                            .iter()
                            .chain(std::iter::once(&self.signature_dialog.active_stroke))
                        {
                            if s.len() >= 2 {
                                let pts: Vec<egui::Pos2> =
                                    s.iter().map(|p| rect.min + p.to_vec2()).collect();
                                painter.add(egui::Shape::line(pts, stroke_style));
                            }
                        }
                        if self.signature_dialog.imported_png.is_some()
                            && self.signature_dialog.strokes.is_empty()
                        {
                            painter.text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                woffices_ui::tr(
                                    "Imagen PNG cargada (lista para guardar o insertar)",
                                    "PNG loaded (ready to save or insert)",
                                ),
                                egui::FontId::proportional(11.5),
                                egui::Color32::from_gray(70),
                            );
                        }
                    });

                    ui.horizontal(|ui| {
                        for (color, label) in [
                            (egui::Color32::from_rgb(20, 28, 48), tr_s("Azul", "Blue")),
                            (egui::Color32::BLACK, tr_s("Negro", "Black")),
                            (egui::Color32::from_rgb(160, 28, 28), tr_s("Rojo", "Red")),
                        ] {
                            let selected = self.signature_dialog.ink_color == color;
                            if woffices_ui::ghost_button(ui, label, selected).clicked() {
                                self.signature_dialog.ink_color = color;
                            }
                        }
                        if woffices_ui::ghost_button(ui, woffices_ui::tr("Limpiar", "Clear"), false)
                            .clicked()
                        {
                            self.signature_dialog.strokes.clear();
                            self.signature_dialog.active_stroke.clear();
                            self.signature_dialog.imported_png = None;
                        }
                        if woffices_ui::ghost_button(
                            ui,
                            woffices_ui::tr("Importar PNG…", "Import PNG…"),
                            false,
                        )
                        .clicked()
                        {
                            import_png = true;
                        }
                    });

                    ui.horizontal(|ui| {
                        let input_w = (ui.available_width() - 96.0).max(160.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.signature_dialog.name)
                                .desired_width(input_w)
                                .margin(egui::Margin::symmetric(10.0, 6.0))
                                .hint_text(woffices_ui::tr(
                                    "Nombre (ej. Iniciales)",
                                    "Name (e.g. Initials)",
                                )),
                        );
                        if ui
                            .add_enabled(
                                has_content,
                                egui::Button::new(woffices_ui::tr("Guardar", "Save"))
                                    .min_size(egui::vec2(84.0, 30.0))
                                    .rounding(egui::Rounding::same(
                                        woffices_ui::theme::RADIUS_CONTROL,
                                    )),
                            )
                            .clicked()
                        {
                            save_current = true;
                        }
                    });

                    if !self.signature_dialog.saved_cache.is_empty() {
                        woffices_ui::hairline_divider_spaced(ui, 2.0);
                        ui.label(
                            Theme::semibold(
                                woffices_ui::tr("FIRMAS GUARDADAS", "SAVED SIGNATURES"),
                                9.5,
                            )
                            .color(Theme::text_muted()),
                        );
                        egui::Frame::none()
                            .fill(Theme::bg_subtle())
                            .stroke(egui::Stroke::new(1.0_f32, Theme::border_subtle()))
                            .rounding(egui::Rounding::same(woffices_ui::theme::RADIUS_CONTROL))
                            .inner_margin(egui::Margin::symmetric(12.0, 8.0))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.spacing_mut().item_spacing.y = 6.0;
                                for (name, path) in &self.signature_dialog.saved_cache {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            Theme::semibold(name, 12.0)
                                                .color(Theme::text_primary()),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if woffices_ui::ghost_button(
                                                    ui,
                                                    woffices_ui::icons::TRASH,
                                                    false,
                                                )
                                                .clicked()
                                                {
                                                    delete_path = Some(path.clone());
                                                }
                                                if ui
                                                    .add_enabled(
                                                        self.total_pages > 0,
                                                        egui::Button::new(woffices_ui::tr(
                                                            "Insertar", "Insert",
                                                        ))
                                                        .rounding(egui::Rounding::same(
                                                            woffices_ui::theme::RADIUS_CONTROL,
                                                        )),
                                                    )
                                                    .clicked()
                                                {
                                                    insert_path = Some(path.clone());
                                                }
                                            },
                                        );
                                    });
                                }
                            });
                    }
                });

                woffices_ui::modal_footer(
                    ui,
                    |_| {},
                    |ui| {
                        if woffices_ui::modal_primary_button_enabled(
                            ui,
                            has_content && self.total_pages > 0,
                            woffices_ui::tr("Insertar", "Insert"),
                        ) {
                            insert_current = true;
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

        if import_png
            && let Some(path) = rfd::FileDialog::new()
                .add_filter(woffices_ui::tr("Imagen PNG", "PNG image"), &["png"])
                .pick_file()
        {
            match image::open(&path) {
                Ok(img) => {
                    self.signature_dialog.strokes.clear();
                    self.signature_dialog.imported_png =
                        Some(trim_transparent_rgba(&img.to_rgba8(), 6));
                }
                Err(error) => self.show_toast(if woffices_ui::is_english() {
                    format!("Could not read PNG: {error}")
                } else {
                    format!("No se pudo leer el PNG: {error}")
                }),
            }
        }
        let current_rgba = if save_current || insert_current {
            if let Some(img) = &self.signature_dialog.imported_png {
                Some(img.clone())
            } else {
                rasterize_signature_strokes(
                    &self.signature_dialog.strokes,
                    egui::vec2(SIGNATURE_CANVAS_W, SIGNATURE_CANVAS_H),
                    self.signature_dialog.ink_color,
                    self.signature_dialog.stroke_width,
                )
            }
        } else {
            None
        };
        if save_current && let Some(rgba) = current_rgba.as_ref() {
            match save_signature_png(&dir, &self.signature_dialog.name, rgba) {
                Ok(_) => {
                    self.signature_dialog.cache_dirty = true;
                    self.signature_dialog.name.clear();
                    self.show_toast(woffices_ui::tr("Firma guardada.", "Signature saved."));
                }
                Err(error) => self.show_toast(if woffices_ui::is_english() {
                    format!("Could not save signature: {error}")
                } else {
                    format!("No se pudo guardar la firma: {error}")
                }),
            }
        }
        if insert_current && let Some(rgba) = current_rgba {
            self.insert_rgba_as_signature(rgba);
            close = true;
        }
        if let Some(path) = insert_path {
            match image::open(&path) {
                Ok(img) => {
                    self.insert_rgba_as_signature(img.to_rgba8());
                    close = true;
                }
                Err(error) => self.show_toast(if woffices_ui::is_english() {
                    format!("Could not load signature: {error}")
                } else {
                    format!("No se pudo cargar la firma: {error}")
                }),
            }
        }
        if let Some(path) = delete_path {
            let _ = delete_signature(&path);
            self.signature_dialog.cache_dirty = true;
        }
        if close {
            self.signature_dialog.open = false;
        }
    }

    pub(in crate::app) fn start_pdf_from_images_dialog(&mut self) {
        let Some(files) = rfd::FileDialog::new()
            .set_title(woffices_ui::tr(
                "Selecciona imágenes (PNG o JPEG)",
                "Select images (PNG or JPEG)",
            ))
            .add_filter(
                woffices_ui::tr("Imágenes", "Images"),
                &["png", "jpg", "jpeg"],
            )
            .pick_files()
        else {
            return;
        };
        if files.is_empty() {
            return;
        }
        let Some(target) = rfd::FileDialog::new()
            .set_title(woffices_ui::tr(
                "Guardar PDF generado",
                "Save generated PDF",
            ))
            .set_file_name("imagenes.pdf")
            .add_filter("PDF", &["pdf"])
            .save_file()
        else {
            return;
        };
        match create_pdf_from_images(&files, &target, ImagePageFit::FitA4) {
            Ok(report) => {
                self.show_toast(if woffices_ui::is_english() {
                    format!(
                        "PDF created ({} page(s)): {}",
                        report.operations_applied,
                        target.display()
                    )
                } else {
                    format!(
                        "PDF creado ({} pág.): {}",
                        report.operations_applied,
                        target.display()
                    )
                });
                self.open_in_new_tab(target);
            }
            Err(error) => self.show_toast(if woffices_ui::is_english() {
                format!("Could not create PDF: {error}")
            } else {
                format!("No se pudo crear el PDF: {error}")
            }),
        }
    }

    pub(in crate::app) fn render_pdf_utility_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.pdf_utility_dialog.take() else {
            return;
        };
        let Some(source) = self.current_path.clone() else {
            return;
        };
        let mut apply = false;
        let mut cancel = false;

        let (title, icon) = match &dialog {
            PdfUtilityDialog::Watermark(_) => (
                woffices_ui::tr("Añadir marca de agua", "Add watermark"),
                woffices_ui::icons::SWATCHES,
            ),
            PdfUtilityDialog::PageNumbers(_) => (
                woffices_ui::tr("Numerar páginas", "Number pages"),
                woffices_ui::icons::LIST_NUMBERS,
            ),
            PdfUtilityDialog::CompressImages { .. } => (
                woffices_ui::tr("Comprimir imágenes del PDF", "Compress PDF images"),
                woffices_ui::icons::IMAGE,
            ),
        };

        let close_req = woffices_ui::modal_dialog(
            ctx,
            woffices_ui::ModalConfig {
                id: "pdf_utility",
                title,
                icon,
                tone: woffices_ui::ModalTone::Accent,
                width: 400.0,
            },
            |ui| {
                woffices_ui::modal_body(ui, |ui| match &mut dialog {
                    PdfUtilityDialog::Watermark(opts) => {
                        ui.label(
                            Theme::semibold(woffices_ui::tr("Texto:", "Text:"), 12.0)
                                .color(Theme::text_primary()),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut opts.text)
                                .desired_width(f32::INFINITY)
                                .margin(egui::Margin::symmetric(10.0, 7.0)),
                        );
                        ui.add(
                            egui::Slider::new(&mut opts.opacity, 0.08..=0.80)
                                .text(woffices_ui::tr("Opacidad", "Opacity")),
                        );
                        ui.add(
                            egui::Slider::new(&mut opts.angle_deg, -90.0..=90.0)
                                .text(woffices_ui::tr("Ángulo (°)", "Angle (°)")),
                        );
                        ui.add(
                            egui::Slider::new(&mut opts.font_size, 16.0..=120.0)
                                .text(woffices_ui::tr("Tamaño (pt)", "Size (pt)")),
                        );
                    }
                    PdfUtilityDialog::PageNumbers(opts) => {
                        ui.label(
                            Theme::semibold(woffices_ui::tr("Posición:", "Position:"), 12.0)
                                .color(Theme::text_primary()),
                        );
                        ui.horizontal_wrapped(|ui| {
                            for (pos, label) in [
                                (
                                    PageNumberPosition::BottomLeft,
                                    tr_s("Inf. izq.", "Bottom L"),
                                ),
                                (
                                    PageNumberPosition::BottomCenter,
                                    tr_s("Inf. cen.", "Bottom C"),
                                ),
                                (
                                    PageNumberPosition::BottomRight,
                                    tr_s("Inf. der.", "Bottom R"),
                                ),
                                (PageNumberPosition::TopLeft, tr_s("Sup. izq.", "Top L")),
                                (PageNumberPosition::TopCenter, tr_s("Sup. cen.", "Top C")),
                                (PageNumberPosition::TopRight, tr_s("Sup. der.", "Top R")),
                            ] {
                                if woffices_ui::ghost_button(ui, label, opts.position == pos)
                                    .clicked()
                                {
                                    opts.position = pos;
                                }
                            }
                        });
                        ui.checkbox(
                            &mut opts.format_total,
                            woffices_ui::tr("Mostrar total (1 / N)", "Show total (1 / N)"),
                        );
                        ui.add(
                            egui::Slider::new(&mut opts.font_size, 7.0..=24.0)
                                .text(woffices_ui::tr("Tamaño (pt)", "Size (pt)")),
                        );
                    }
                    PdfUtilityDialog::CompressImages { quality } => {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(woffices_ui::tr(
                                    "Re-codifica imágenes RGB grandes sin transparencia a JPEG solo si reduce el tamaño del archivo.",
                                    "Re-encodes large opaque RGB images as JPEG only when it reduces file size.",
                                ))
                                .size(12.5)
                                .color(Theme::text_secondary()),
                            )
                            .wrap(),
                        );
                        ui.add(
                            egui::Slider::new(quality, 40..=92)
                                .text(woffices_ui::tr("Calidad JPEG", "JPEG quality")),
                        );
                    }
                });

                woffices_ui::modal_footer(
                    ui,
                    |_| {},
                    |ui| {
                        if woffices_ui::modal_primary_button(
                            ui,
                            woffices_ui::tr("Guardar copia…", "Save copy…"),
                        ) {
                            apply = true;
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

        if apply {
            let stem = source
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("documento");
            let suffix = match &dialog {
                PdfUtilityDialog::Watermark(_) => "marca",
                PdfUtilityDialog::PageNumbers(_) => "numerado",
                PdfUtilityDialog::CompressImages { .. } => "comprimido",
            };
            if let Some(target) = rfd::FileDialog::new()
                .set_file_name(format!("{stem} ({suffix}).pdf"))
                .add_filter("PDF", &["pdf"])
                .save_file()
            {
                let before_bytes = std::fs::metadata(&source).map(|m| m.len()).unwrap_or(0);
                let res = match &dialog {
                    PdfUtilityDialog::Watermark(opts) => apply_watermark(&source, &target, opts),
                    PdfUtilityDialog::PageNumbers(opts) => {
                        apply_page_numbers(&source, &target, opts)
                    }
                    PdfUtilityDialog::CompressImages { quality } => {
                        compress_images_in_pdf(&source, &target, *quality)
                    }
                };
                match res {
                    Ok(report) => {
                        let after_bytes = std::fs::metadata(&target).map(|m| m.len()).unwrap_or(0);
                        let msg = if matches!(dialog, PdfUtilityDialog::CompressImages { .. }) {
                            format!(
                                "{} ({} img · {} KB → {} KB)",
                                woffices_ui::tr("Copia guardada", "Copy saved"),
                                report.operations_applied,
                                before_bytes / 1024,
                                after_bytes / 1024
                            )
                        } else {
                            format!(
                                "{}: {}",
                                woffices_ui::tr("Copia guardada", "Copy saved"),
                                target.display()
                            )
                        };
                        self.show_toast(msg);
                    }
                    Err(error) => self.show_toast(if woffices_ui::is_english() {
                        format!("Could not process PDF: {error}")
                    } else {
                        format!("No se pudo procesar el PDF: {error}")
                    }),
                }
            }
        } else if !cancel {
            self.pdf_utility_dialog = Some(dialog);
        }
    }
}

fn tr_s(es: &'static str, en: &'static str) -> &'static str {
    woffices_ui::tr(es, en)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rasterize_and_trim_signature_produces_compact_rgba_and_persists() {
        let strokes = vec![vec![
            egui::pos2(80.0, 50.0),
            egui::pos2(140.0, 65.0),
            egui::pos2(200.0, 48.0),
        ]];
        let img = rasterize_signature_strokes(
            &strokes,
            egui::vec2(360.0, 130.0),
            egui::Color32::BLACK,
            3.0,
        )
        .expect("signature raster");
        assert!(img.width() < 360 * 2, "debe recortar margen vacío");
        assert!(img.height() < 130 * 2, "debe recortar margen vacío");

        let dir = std::env::temp_dir().join(format!("woffices_sigs_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let saved = save_signature_png(&dir, "Mi Firma!", &img).expect("save sig");
        let list = list_signatures(&dir);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].1, saved);
        delete_signature(&saved).expect("delete sig");
        assert!(list_signatures(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
