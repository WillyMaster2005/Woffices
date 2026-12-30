//! Inserción, transformación sin pérdida y menús de imágenes en edición.

use super::super::*;

impl WofficesApp {
    /// Abre el selector de archivo PNG e inserta la imagen centrada en la página actual.
    pub(in crate::app) fn insert_image_dialog(&mut self) {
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
            rotation_deg: 0.0,
        });
        self.selected_edit_id = Some(id);
        self.show_toast(woffices_ui::tr(
            "Imagen insertada. Arrastra o redimensiona desde la esquina.",
            "Image inserted. Drag or resize from the corner.",
        ));
    }

    /// Comprueba si `rect` se solapa con caracteres visibles de la capa de texto de `page`.
    pub(super) fn image_overlaps_text(&self, page: usize, rect: PdfRect) -> bool {
        if let Some(text) = self.page_texts.get(&page) {
            let char_rects: Vec<PdfRect> = text
                .chars
                .iter()
                .filter(|c| !c.ch.is_whitespace() && c.width > 0.0 && c.height > 0.0)
                .map(|c| PdfRect::new(c.x, c.y, c.width, c.height))
                .collect();
            return rect_overlaps_any(rect, &char_rects, 1.5);
        }
        if let Some(blocks) = self.cached_text_blocks.get(&page) {
            let block_rects: Vec<PdfRect> = blocks.iter().map(|b| b.rect).collect();
            return rect_overlaps_any(rect, &block_rects, 1.5);
        }
        false
    }

    /// Devuelve `(page, object_index, bounds)` de la imagen PDF original bajo `screen`,
    /// excluyendo aquellas cuya área original ya fue marcada con `RedactRect`.
    pub(in crate::app) fn hit_test_detected_image(
        &self,
        screen: egui::Pos2,
    ) -> Option<(usize, usize, PdfRect)> {
        for &(page, page_rect) in &self.edit_page_rects {
            if !page_rect.contains(screen) {
                continue;
            }
            let Some(objects) = self.page_objects.get(&page) else {
                continue;
            };
            let local = (screen - page_rect.min) / self.zoom.max(0.05);
            for obj in objects.items.iter().rev() {
                if obj.kind != woffices_core::PageObjectKind::Image {
                    continue;
                }
                let b = obj.bounds;
                if local.x < b.x
                    || local.x > b.x + b.width
                    || local.y < b.y
                    || local.y > b.y + b.height
                {
                    continue;
                }
                let already_converted = self.edit_draft.operations().iter().any(|op| match op {
                    EditOperation::RedactRect { page: p, rect: r } => {
                        *p == page && rects_match_approx(*r, b, 2.0)
                    }
                    EditOperation::TransformImage {
                        page: p,
                        original_rect,
                        ..
                    } => *p == page && rects_match_approx(*original_rect, b, 2.0),
                    _ => false,
                });
                if !already_converted {
                    return Some((page, obj.index, b));
                }
            }
        }
        None
    }

    /// Inicia el ajuste sin pérdida (`TransformImage`, matriz `cm`) de una imagen PDF existente.
    pub(in crate::app) fn begin_edit_existing_image(
        &mut self,
        page: usize,
        object_index: usize,
        rect: PdfRect,
    ) {
        let already_converted = self.edit_draft.operations().iter().any(|op| match op {
            EditOperation::RedactRect { page: p, rect: r } => {
                *p == page && rects_match_approx(*r, rect, 2.0)
            }
            EditOperation::TransformImage {
                page: p,
                original_rect,
                ..
            } => *p == page && rects_match_approx(*original_rect, rect, 2.0),
            _ => false,
        });
        if already_converted {
            self.edit_mode = true;
            self.show_toast(woffices_ui::tr(
                "Esta imagen ya está en modo editable.",
                "This image is already editable.",
            ));
            return;
        }
        self.queue_edit_existing_image(PendingImageEdit {
            page,
            object_index,
            rect,
        });
    }

    pub(super) fn queue_edit_existing_image(&mut self, pending: PendingImageEdit) {
        if self
            .pending_image_edits
            .iter()
            .any(|p| p.page == pending.page && p.object_index == pending.object_index)
        {
            return;
        }
        self.pending_image_edits.push(pending);
        let _ = self.requests.send(RenderRequest::ExtractImage {
            page: pending.page,
            object_index: pending.object_index,
            generation: self.generation,
        });
        self.show_toast(woffices_ui::tr(
            "Preparando imagen para edición…",
            "Preparing image for editing…",
        ));
    }

    pub(in crate::app) fn finish_edit_existing_image(
        &mut self,
        ctx: &egui::Context,
        pending: PendingImageEdit,
        image: woffices_core::RasterImage,
    ) {
        let expected = image.width.saturating_mul(image.height).saturating_mul(4);
        if image.width == 0 || image.height == 0 || image.rgba.len() < expected {
            self.show_toast(woffices_ui::tr(
                "No se pudieron leer los píxeles de la imagen.",
                "Could not read the image pixels.",
            ));
            return;
        }
        // Usa `TransformImage` (reescritura nativa de la matriz `cm` en `lopdf`).
        // Por defecto `BehindText` saca la imagen de su recorte `W n` y la coloca detrás
        // del texto para moverla libremente sin tapar títulos ni párrafos.
        let img_id = self.edit_draft.push_with_id(EditOperation::TransformImage {
            page: pending.page,
            original_rect: pending.rect,
            rect: pending.rect,
            quarter_turns: 0,
            flip_x: false,
            flip_y: false,
            replacement: None,
            layer: woffices_core::ImageLayer::BehindText,
            rotation_deg: 0.0,
        });
        let color_image = egui::ColorImage::from_rgba_unmultiplied(
            [image.width, image.height],
            &image.rgba[..expected],
        );
        let tex = ctx.load_texture(
            format!("edit-img-{img_id}"),
            color_image,
            egui::TextureOptions::LINEAR,
        );
        self.edit_image_textures.insert(img_id, tex);
        self.object_selection = None;
        self.selected_edit_id = Some(img_id);
        self.edit_mode = true;
        self.show_toast(woffices_ui::tr(
            "Imagen lista (sin pérdida): arrastra, redimensiona (Shift libre) o clic derecho para rotar.",
            "Image ready (lossless): drag, resize (Shift free), or right-click to rotate.",
        ));
    }

    pub(super) fn rotate_edit_image_90(&mut self, img_id: u64) {
        let Some((_, current)) = self.edit_draft.find(img_id).map(|(i, o)| (i, o.clone())) else {
            return;
        };
        match current {
            EditOperation::TransformImage {
                page,
                original_rect,
                rect,
                quarter_turns,
                flip_x,
                flip_y,
                replacement,
                layer,
                rotation_deg,
            } => {
                let cx = rect.x + rect.width * 0.5;
                let cy = rect.y + rect.height * 0.5;
                let next_rect = PdfRect::new(
                    (cx - rect.height * 0.5).max(0.0),
                    (cy - rect.width * 0.5).max(0.0),
                    rect.height,
                    rect.width,
                );
                let before = EditOperation::TransformImage {
                    page,
                    original_rect,
                    rect,
                    quarter_turns,
                    flip_x,
                    flip_y,
                    replacement: replacement.clone(),
                    layer,
                    rotation_deg,
                };
                let after = EditOperation::TransformImage {
                    page,
                    original_rect,
                    rect: next_rect,
                    quarter_turns: (quarter_turns + 1) % 4,
                    flip_x,
                    flip_y,
                    replacement,
                    layer,
                    rotation_deg,
                };
                self.edit_draft.commit_replace(img_id, before, after);
                self.show_toast(woffices_ui::tr("Imagen rotada 90°.", "Image rotated 90°."));
            }
            EditOperation::InsertImage {
                page,
                rect,
                pixels,
                pixel_width,
                pixel_height,
                rotation_deg,
            } => {
                let Some((rot_pixels, new_w, new_h)) =
                    rotate_rgba_90_cw(&pixels, pixel_width, pixel_height)
                else {
                    self.show_toast(woffices_ui::tr(
                        "No se pudo rotar la imagen.",
                        "Could not rotate the image.",
                    ));
                    return;
                };
                let cx = rect.x + rect.width * 0.5;
                let cy = rect.y + rect.height * 0.5;
                let next_rect = PdfRect::new(
                    (cx - rect.height * 0.5).max(0.0),
                    (cy - rect.width * 0.5).max(0.0),
                    rect.height,
                    rect.width,
                );
                let before = EditOperation::InsertImage {
                    page,
                    rect,
                    pixels,
                    pixel_width,
                    pixel_height,
                    rotation_deg,
                };
                let after = EditOperation::InsertImage {
                    page,
                    rect: next_rect,
                    pixels: rot_pixels,
                    pixel_width: new_w,
                    pixel_height: new_h,
                    rotation_deg,
                };
                self.edit_image_textures.remove(&img_id);
                self.edit_draft.commit_replace(img_id, before, after);
                self.show_toast(woffices_ui::tr("Imagen rotada 90°.", "Image rotated 90°."));
            }
            _ => {}
        }
    }

    pub(super) fn flip_edit_image(&mut self, img_id: u64, horizontal: bool) {
        let Some((_, current)) = self.edit_draft.find(img_id).map(|(i, o)| (i, o.clone())) else {
            return;
        };
        match current {
            EditOperation::TransformImage {
                page,
                original_rect,
                rect,
                quarter_turns,
                flip_x,
                flip_y,
                replacement,
                layer,
                rotation_deg,
            } => {
                let before = EditOperation::TransformImage {
                    page,
                    original_rect,
                    rect,
                    quarter_turns,
                    flip_x,
                    flip_y,
                    replacement: replacement.clone(),
                    layer,
                    rotation_deg,
                };
                let after = EditOperation::TransformImage {
                    page,
                    original_rect,
                    rect,
                    quarter_turns,
                    flip_x: if horizontal { !flip_x } else { flip_x },
                    flip_y: if horizontal { flip_y } else { !flip_y },
                    replacement,
                    layer,
                    rotation_deg,
                };
                self.edit_draft.commit_replace(img_id, before, after);
                self.show_toast(if horizontal {
                    woffices_ui::tr(
                        "Imagen volteada horizontalmente.",
                        "Image flipped horizontally.",
                    )
                } else {
                    woffices_ui::tr(
                        "Imagen volteada verticalmente.",
                        "Image flipped vertically.",
                    )
                });
            }
            EditOperation::InsertImage {
                page,
                rect,
                pixels,
                pixel_width,
                pixel_height,
                rotation_deg,
            } => {
                let Some(flipped) =
                    crate::editor::flip_rgba(&pixels, pixel_width, pixel_height, horizontal)
                else {
                    self.show_toast(woffices_ui::tr(
                        "No se pudo voltear la imagen.",
                        "Could not flip the image.",
                    ));
                    return;
                };
                let before = EditOperation::InsertImage {
                    page,
                    rect,
                    pixels,
                    pixel_width,
                    pixel_height,
                    rotation_deg,
                };
                let after = EditOperation::InsertImage {
                    page,
                    rect,
                    pixels: flipped,
                    pixel_width,
                    pixel_height,
                    rotation_deg,
                };
                self.edit_image_textures.remove(&img_id);
                self.edit_draft.commit_replace(img_id, before, after);
                self.show_toast(if horizontal {
                    woffices_ui::tr(
                        "Imagen volteada horizontalmente.",
                        "Image flipped horizontally.",
                    )
                } else {
                    woffices_ui::tr(
                        "Imagen volteada verticalmente.",
                        "Image flipped vertically.",
                    )
                });
            }
            _ => {}
        }
    }

    pub(super) fn replace_image_dialog(&mut self, img_id: u64) {
        let Some((_, before)) = self.edit_draft.find(img_id).map(|(i, o)| (i, o.clone())) else {
            return;
        };
        if !matches!(
            before,
            EditOperation::InsertImage { .. } | EditOperation::TransformImage { .. }
        ) {
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter(
                woffices_ui::tr("Imagen (PNG / JPEG)", "Image (PNG / JPEG)"),
                &["png", "jpg", "jpeg"],
            )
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
        let after = match before.clone() {
            EditOperation::InsertImage {
                page,
                rect,
                rotation_deg,
                ..
            } => {
                let next_h = (rect.width * (ph as f32 / pw as f32)).max(12.0);
                EditOperation::InsertImage {
                    page,
                    rect: PdfRect::new(rect.x, rect.y, rect.width, next_h),
                    pixels: rgba.into_raw(),
                    pixel_width: pw,
                    pixel_height: ph,
                    rotation_deg,
                }
            }
            EditOperation::TransformImage {
                page,
                original_rect,
                rect,
                quarter_turns,
                flip_x,
                flip_y,
                layer,
                rotation_deg,
                ..
            } => {
                let next_h = (rect.width * (ph as f32 / pw as f32)).max(12.0);
                EditOperation::TransformImage {
                    page,
                    original_rect,
                    rect: PdfRect::new(rect.x, rect.y, rect.width, next_h),
                    quarter_turns,
                    flip_x,
                    flip_y,
                    replacement: Some(Box::new(woffices_core::ReplacementImage {
                        pixels: rgba.into_raw(),
                        pixel_width: pw,
                        pixel_height: ph,
                    })),
                    layer,
                    rotation_deg,
                }
            }
            other => other,
        };
        self.edit_image_textures.remove(&img_id);
        self.edit_draft.commit_replace(img_id, before, after);
        self.show_toast(woffices_ui::tr("Imagen reemplazada.", "Image replaced."));
    }

    /// Aviso antes de mover/redimensionar una imagen existente que tiene texto encima.
    pub(in crate::app) fn render_image_overlap_confirm(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.pending_image_overlap_confirm else {
            return;
        };
        let mut cancel = false;
        let mut proceed = false;
        let close_req = woffices_ui::modal_dialog(
            ctx,
            woffices_ui::ModalConfig {
                id: "image_overlap_confirm",
                title: woffices_ui::tr(
                    "Texto superpuesto sobre la imagen",
                    "Text overlaps this image",
                ),
                icon: woffices_ui::icons::WARNING,
                tone: woffices_ui::ModalTone::Warning,
                width: 440.0,
            },
            |ui| {
                woffices_ui::modal_body(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            Theme::semibold(
                                woffices_ui::tr(
                                    "Hay texto dentro del área de esta imagen.",
                                    "There is text inside this image's area.",
                                ),
                                13.5,
                            )
                            .color(Theme::text_primary()),
                        )
                        .wrap(),
                    );
                    woffices_ui::modal_callout(
                        ui,
                        woffices_ui::ModalTone::Warning,
                        woffices_ui::icons::INFO,
                        woffices_ui::tr(
                            "Eliminar definitivamente esta imagen borra su rectángulo original del PDF al guardar la copia, lo que también podría afectar al texto que esté encima (p. ej. marcas de agua o fondos).",
                            "Permanently removing this image deletes its original rectangle from the PDF on save, which may also affect overlapping text (e.g. watermarks or backgrounds).",
                        ),
                    );
                });
                woffices_ui::modal_footer(
                    ui,
                    |_| {},
                    |ui| {
                        if woffices_ui::modal_primary_button(
                            ui,
                            woffices_ui::tr("Continuar de todos modos", "Continue anyway"),
                        ) {
                            proceed = true;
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
            self.pending_image_overlap_confirm = None;
        } else if proceed {
            self.pending_image_overlap_confirm = None;
            self.edit_draft.remove(pending.transform_id);
            self.edit_image_textures.remove(&pending.transform_id);
            if self.selected_edit_id == Some(pending.transform_id) {
                self.selected_edit_id = None;
            }
            self.edit_draft.push_with_id(EditOperation::RedactRect {
                page: pending.page,
                rect: pending.rect,
            });
            self.show_toast(woffices_ui::tr(
                "Imagen marcada para eliminar al guardar.",
                "Image marked for removal on save.",
            ));
        }
    }

    /// Menú contextual para ajustar una imagen editable (`InsertImage`).
    pub(in crate::app) fn render_image_context_menu(&mut self, ctx: &egui::Context) {
        let Some((img_id, pos)) = self.image_context_menu else {
            return;
        };
        let Some((_, op_snap)) = self.edit_draft.find(img_id).map(|(i, o)| (i, o.clone())) else {
            self.image_context_menu = None;
            return;
        };
        let current_layer = match op_snap {
            EditOperation::TransformImage { layer, .. } => Some(layer),
            _ => None,
        };
        let is_native_transform = current_layer.is_some();
        let mut close = false;
        let mut do_rotate = false;
        let mut do_flip_h = false;
        let mut do_flip_v = false;
        let mut do_replace = false;
        let mut next_layer: Option<woffices_core::ImageLayer> = None;
        let mut do_duplicate = false;
        let mut do_delete = false;
        let mut do_redact_native = false;
        let area = egui::Area::new(egui::Id::new("edit_image_context_menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .constrain_to(ctx.screen_rect().shrink(8.0))
            .show(ctx, |ui| {
                woffices_ui::context_menu_frame().show(ui, |ui| {
                    ui.set_min_width(220.0);
                    if woffices_ui::context_menu_item(
                        ui,
                        woffices_ui::icons::ARROW_CLOCKWISE,
                        woffices_ui::tr("Rotar 90° horario", "Rotate 90° clockwise"),
                        None,
                        true,
                    ) {
                        do_rotate = true;
                        close = true;
                    }
                    if woffices_ui::context_menu_item(
                        ui,
                        woffices_ui::icons::FLIP_HORIZONTAL,
                        woffices_ui::tr("Voltear horizontal", "Flip horizontal"),
                        None,
                        true,
                    ) {
                        do_flip_h = true;
                        close = true;
                    }
                    if woffices_ui::context_menu_item(
                        ui,
                        woffices_ui::icons::FLIP_VERTICAL,
                        woffices_ui::tr("Voltear vertical", "Flip vertical"),
                        None,
                        true,
                    ) {
                        do_flip_v = true;
                        close = true;
                    }
                    if woffices_ui::context_menu_item(
                        ui,
                        woffices_ui::icons::IMAGE,
                        woffices_ui::tr("Reemplazar imagen…", "Replace image…"),
                        None,
                        true,
                    ) {
                        do_replace = true;
                        close = true;
                    }
                    if let Some(active_layer) = current_layer {
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.add_space(10.0);
                            ui.label(
                                Theme::semibold(woffices_ui::tr("CAPA", "LAYER"), 9.5)
                                    .color(Theme::text_muted()),
                            );
                        });
                        for (layer, label, tip) in [
                            (
                                woffices_core::ImageLayer::Front,
                                woffices_ui::tr("Traer al frente", "Bring to front"),
                                woffices_ui::tr(
                                    "Sin recorte, encima del texto y de los demás elementos.",
                                    "Unclipped, drawn above text and other content.",
                                ),
                            ),
                            (
                                woffices_core::ImageLayer::BehindText,
                                woffices_ui::tr("Detrás del texto", "Send behind text"),
                                woffices_ui::tr(
                                    "Sin recorte, detrás del primer bloque de texto de la página.",
                                    "Unclipped, drawn behind the page's first text block.",
                                ),
                            ),
                            (
                                woffices_core::ImageLayer::OriginalSlot,
                                woffices_ui::tr("En su casilla original", "Original frame"),
                                woffices_ui::tr(
                                    "Conserva la máscara de recorte y el orden original del PDF.",
                                    "Keeps the original PDF clipping path and layer order.",
                                ),
                            ),
                        ] {
                            let icon = if active_layer == layer {
                                woffices_ui::icons::CHECK
                            } else {
                                woffices_ui::icons::CORNERS_OUT
                            };
                            if woffices_ui::context_menu_item_tipped(
                                ui,
                                icon,
                                label,
                                None,
                                true,
                                Some(tip),
                            ) {
                                if active_layer != layer {
                                    next_layer = Some(layer);
                                }
                                close = true;
                            }
                        }
                    }
                    ui.separator();
                    if duplicate_edit_operation(&op_snap).is_some()
                        && woffices_ui::context_menu_item(
                            ui,
                            woffices_ui::icons::COPY,
                            woffices_ui::tr("Duplicar imagen", "Duplicate image"),
                            Some("Ctrl D"),
                            true,
                        )
                    {
                        do_duplicate = true;
                        close = true;
                    }
                    if is_native_transform {
                        if woffices_ui::context_menu_item(
                            ui,
                            woffices_ui::icons::ARROW_COUNTER_CLOCKWISE,
                            woffices_ui::tr("Restaurar original", "Restore original"),
                            None,
                            true,
                        ) {
                            do_delete = true;
                            close = true;
                        }
                        if woffices_ui::context_menu_item_tipped(
                            ui,
                            woffices_ui::icons::ERASER,
                            woffices_ui::tr("Eliminar definitivamente", "Remove permanently"),
                            None,
                            true,
                            Some(woffices_ui::tr(
                                "Elimina el área original del PDF al guardar.",
                                "Removes the original area from the PDF on save.",
                            )),
                        ) {
                            do_redact_native = true;
                            close = true;
                        }
                    } else if woffices_ui::context_menu_item(
                        ui,
                        woffices_ui::icons::TRASH,
                        woffices_ui::tr("Quitar imagen", "Delete image"),
                        Some("Supr"),
                        true,
                    ) {
                        do_delete = true;
                        close = true;
                    }
                });
            });
        if do_rotate {
            self.rotate_edit_image_90(img_id);
        }
        if do_flip_h {
            self.flip_edit_image(img_id, true);
        }
        if do_flip_v {
            self.flip_edit_image(img_id, false);
        }
        if do_replace {
            self.replace_image_dialog(img_id);
        }
        if let Some(target_layer) = next_layer
            && let EditOperation::TransformImage {
                page,
                original_rect,
                rect,
                quarter_turns,
                flip_x,
                flip_y,
                replacement,
                rotation_deg,
                ..
            } = op_snap.clone()
        {
            let before = op_snap.clone();
            let after = EditOperation::TransformImage {
                page,
                original_rect,
                rect,
                quarter_turns,
                flip_x,
                flip_y,
                replacement,
                layer: target_layer,
                rotation_deg,
            };
            self.edit_draft.commit_replace(img_id, before, after);
            self.show_toast(match target_layer {
                woffices_core::ImageLayer::Front => woffices_ui::tr(
                    "Imagen al frente (encima del texto).",
                    "Image brought to front (above text).",
                ),
                woffices_core::ImageLayer::BehindText => woffices_ui::tr(
                    "Imagen detrás del texto (sin recorte).",
                    "Image sent behind text (unclipped).",
                ),
                woffices_core::ImageLayer::OriginalSlot => woffices_ui::tr(
                    "Imagen dentro de su casilla original.",
                    "Image kept inside its original frame.",
                ),
            });
        }
        if do_duplicate && let Some(copy) = duplicate_edit_operation(&op_snap) {
            let new_id = self.edit_draft.push_with_id(copy);
            self.selected_edit_id = Some(new_id);
            self.show_toast(woffices_ui::tr("Imagen duplicada.", "Image duplicated."));
        }
        if do_redact_native
            && let EditOperation::TransformImage {
                page,
                original_rect,
                ..
            } = op_snap
        {
            if self.image_overlaps_text(page, original_rect) {
                self.pending_image_overlap_confirm = Some(PendingImageDelete {
                    transform_id: img_id,
                    page,
                    rect: original_rect,
                });
            } else {
                self.edit_draft.remove(img_id);
                self.edit_image_textures.remove(&img_id);
                self.selected_edit_id = None;
                self.edit_draft.push_with_id(EditOperation::RedactRect {
                    page,
                    rect: original_rect,
                });
                self.show_toast(woffices_ui::tr(
                    "Imagen marcada para eliminar al guardar.",
                    "Image marked for removal on save.",
                ));
            }
        }
        if do_delete && self.edit_draft.remove(img_id) {
            self.edit_image_textures.remove(&img_id);
            if self.selected_edit_id == Some(img_id) {
                self.selected_edit_id = None;
            }
            self.show_toast(if is_native_transform {
                woffices_ui::tr("Imagen restaurada.", "Image restored.")
            } else {
                woffices_ui::tr("Imagen eliminada.", "Image removed.")
            });
        }
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let clicked_outside = ctx.input(|i| i.pointer.any_pressed())
            && ctx
                .pointer_interact_pos()
                .is_some_and(|p| !area.response.rect.contains(p));
        if close || escape || clicked_outside {
            self.image_context_menu = None;
        }
    }
}
