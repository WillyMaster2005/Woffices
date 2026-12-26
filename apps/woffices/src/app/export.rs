//! Exportación de páginas/objetos a PNG y extracción de imágenes embebidas.

use super::*;

impl WofficesApp {
    pub(super) fn save_rgba_png(
        path: &std::path::Path,
        image: &woffices_core::RasterImage,
    ) -> Result<(), String> {
        let img =
            image::RgbaImage::from_raw(image.width as u32, image.height as u32, image.rgba.clone())
                .ok_or_else(|| "los datos de imagen no son válidos".to_owned())?;

        let tmp = path.with_extension("png.tmp");
        img.save_with_format(&tmp, image::ImageFormat::Png)
            .map_err(|error| {
                let _ = std::fs::remove_file(&tmp);
                error.to_string()
            })?;
        std::fs::rename(&tmp, path).map_err(|error| {
            let _ = std::fs::remove_file(&tmp);
            error.to_string()
        })
    }

    pub(super) fn export_page_as_image(&mut self, page: usize) {
        const PAGE_EXPORT_SCALE: f32 = 1.5;

        let Some(size) = self.page_sizes.get(page).copied() else {
            self.toast = Some(Toast {
                text: "No hay una página cargada para exportar.".to_owned(),
                since: Instant::now(),
            });
            return;
        };
        if self.pending_region_export.is_some() {
            self.toast = Some(Toast {
                text: "Ya hay una exportación de imagen en curso.".to_owned(),
                since: Instant::now(),
            });
            return;
        }

        let default_name = page_export_filename(self.current_path.as_deref(), page);
        let Some(target) = rfd::FileDialog::new()
            .set_title("Exportar página como PNG")
            .set_file_name(&default_name)
            .add_filter("PNG", &["png"])
            .save_file()
        else {
            return;
        };
        let target = if target.extension().is_none() {
            target.with_extension("png")
        } else {
            target
        };

        let rect = PdfRect::new(0.0, 0.0, size.x.max(1.0), size.y.max(1.0));
        self.pending_region_export = Some(target);
        let _ = self.requests.send(RenderRequest::ExportRegion {
            page,
            rect,
            scale: PAGE_EXPORT_SCALE,
            theme: ReaderTheme::Light,
            generation: self.generation,
        });
        self.toast = Some(Toast {
            text: format!("Exportando página {} como PNG...", page + 1),
            since: Instant::now(),
        });
    }

    pub(super) fn export_selected_object_as_image(&mut self) {
        let Some(selection) = self.object_selection.clone() else {
            self.toast = Some(Toast {
                text: "Selecciona un objeto primero (Alt + arrastrar).".to_owned(),
                since: Instant::now(),
            });
            return;
        };
        if selection.objects.is_empty() {
            return;
        }

        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for object in &selection.objects {
            let b = object.bounds;
            min_x = min_x.min(b.x);
            min_y = min_y.min(b.y);
            max_x = max_x.max(b.x + b.width);
            max_y = max_y.max(b.y + b.height);
        }
        if !min_x.is_finite() || !min_y.is_finite() || !max_x.is_finite() || !max_y.is_finite() {
            return;
        }
        let rect = PdfRect::new(
            min_x,
            min_y,
            (max_x - min_x).max(1.0),
            (max_y - min_y).max(1.0),
        );

        let stem = self
            .current_path
            .as_ref()
            .and_then(|path| path.file_stem())
            .and_then(|name| name.to_str())
            .unwrap_or("documento")
            .to_owned();
        let page_number = selection.page + 1;
        let default_name = format!("{stem} - p{page_number} - objeto.png");
        let Some(target) = rfd::FileDialog::new()
            .set_title("Exportar objeto como imagen")
            .set_file_name(&default_name)
            .add_filter("PNG", &["png"])
            .save_file()
        else {
            return;
        };

        self.pending_region_export = Some(target);
        let _ = self.requests.send(RenderRequest::ExportRegion {
            page: selection.page,
            rect,
            scale: 3.0,
            theme: ReaderTheme::Light,
            generation: self.generation,
        });
        self.toast = Some(Toast {
            text: "Exportando selección como imagen...".to_owned(),
            since: Instant::now(),
        });
    }

    pub(super) fn extract_page_images(&mut self, page: usize) {
        let Some(objects) = self.page_objects.get(&page) else {
            self.toast = Some(Toast {
                text: "Los objetos de la página todavía no se han cargado.".to_owned(),
                since: Instant::now(),
            });
            return;
        };
        let images: Vec<woffices_core::PageObject> = objects
            .items
            .iter()
            .copied()
            .filter(|object| object.kind == woffices_core::PageObjectKind::Image)
            .collect();
        if images.is_empty() {
            self.toast = Some(Toast {
                text: "No se encontraron imágenes en esta página.".to_owned(),
                since: Instant::now(),
            });
            return;
        }

        let stem = self
            .current_path
            .as_ref()
            .and_then(|path| path.file_stem())
            .and_then(|name| name.to_str())
            .unwrap_or("documento")
            .to_owned();
        let page_number = page + 1;

        let targets: Vec<(woffices_core::PageObject, std::path::PathBuf)> = if images.len() == 1 {
            let object = images[0];
            let default_name = format!("{stem} - p{page_number} - imagen {}.png", object.index + 1);
            let Some(target) = rfd::FileDialog::new()
                .set_title("Extraer imagen")
                .set_file_name(&default_name)
                .add_filter("PNG", &["png"])
                .save_file()
            else {
                return;
            };
            vec![(object, target)]
        } else {
            let Some(folder) = rfd::FileDialog::new()
                .set_title("Elegir carpeta para extraer imágenes")
                .pick_folder()
            else {
                return;
            };
            images
                .iter()
                .map(|object| {
                    let name = format!("{stem} - p{page_number} - imagen {}.png", object.index + 1);
                    (*object, folder.join(name))
                })
                .collect()
        };

        let mut queued = 0usize;
        for (object, target) in targets {
            if target.exists() {
                self.toast = Some(Toast {
                    text: format!("No se sobrescribió: {} ya existe.", target.display()),
                    since: Instant::now(),
                });
                continue;
            }
            self.pending_image_saves.push(PendingImageSave {
                page,
                object_index: object.index,
                path: target,
            });
            let _ = self.requests.send(RenderRequest::ExtractImage {
                page,
                object_index: object.index,
                generation: self.generation,
            });
            queued += 1;
        }

        if queued > 0 {
            let label = if queued == 1 {
                "Extrayendo imagen...".to_owned()
            } else {
                format!("Extrayendo {queued} imágenes...")
            };
            self.toast = Some(Toast {
                text: label,
                since: Instant::now(),
            });
        }
    }

    pub(super) fn extract_selected_image(&mut self) {
        let Some(selection) = self.object_selection.clone() else {
            self.toast = Some(Toast {
                text: "Selecciona una imagen primero (Alt + arrastrar).".to_owned(),
                since: Instant::now(),
            });
            return;
        };
        let images: Vec<woffices_core::PageObject> = selection
            .objects
            .iter()
            .copied()
            .filter(|object| object.kind == woffices_core::PageObjectKind::Image)
            .collect();
        if images.is_empty() {
            self.toast = Some(Toast {
                text: "La selección no contiene imágenes extraíbles.".to_owned(),
                since: Instant::now(),
            });
            return;
        }

        let stem = self
            .current_path
            .as_ref()
            .and_then(|path| path.file_stem())
            .and_then(|name| name.to_str())
            .unwrap_or("documento")
            .to_owned();
        let page_number = selection.page + 1;

        let mut targets: Vec<(woffices_core::PageObject, std::path::PathBuf)> = Vec::new();
        let mut overwrite_confirmed = false;
        if images.len() == 1 {
            let object = images[0];
            let default_name = format!("{stem} - p{page_number} - imagen {}.png", object.index + 1);
            let Some(target) = rfd::FileDialog::new()
                .set_title("Extraer imagen")
                .set_file_name(&default_name)
                .add_filter("PNG", &["png"])
                .save_file()
            else {
                return;
            };
            overwrite_confirmed = true; // el diálogo de guardar ya confirma sobrescritura
            targets.push((object, target));
        } else {
            let Some(folder) = rfd::FileDialog::new()
                .set_title("Elegir carpeta para extraer imágenes")
                .pick_folder()
            else {
                return;
            };
            targets = images
                .iter()
                .map(|object| {
                    let name = format!("{stem} - p{page_number} - imagen {}.png", object.index + 1);
                    (*object, folder.join(name))
                })
                .collect();
        }

        let mut queued = 0usize;
        for (object, target) in targets {
            if target.exists() && !overwrite_confirmed {
                // No sobrescribir sin confirmación explícita.
                self.toast = Some(Toast {
                    text: format!("No se sobrescribió: {} ya existe.", target.display()),
                    since: Instant::now(),
                });
                continue;
            }
            self.pending_image_saves.push(PendingImageSave {
                page: selection.page,
                object_index: object.index,
                path: target,
            });
            let _ = self.requests.send(RenderRequest::ExtractImage {
                page: selection.page,
                object_index: object.index,
                generation: self.generation,
            });
            queued += 1;
        }

        if queued > 0 {
            let label = if queued == 1 {
                "Extrayendo imagen...".to_owned()
            } else {
                format!("Extrayendo {queued} imágenes...")
            };
            self.toast = Some(Toast {
                text: label,
                since: Instant::now(),
            });
        }
    }
}
