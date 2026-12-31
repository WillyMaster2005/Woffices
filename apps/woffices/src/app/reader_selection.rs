//! Selección de texto y objetos, portapapeles, muestreo de color y deshacer/rehacer del editor.

use eframe::egui;
use woffices_core::{
    AnnotationKind, EditOperation, PageAnnotation, PdfColor, PdfRect, ReaderTheme, TextBoxEdit,
    TextPoint, TextSelection,
};
use woffices_pdf::RenderRequest;
use woffices_ui::reader::{ObjectDrag, TextClick, TextClickKind, TextDrag};

use super::library_helpers::selection_rects_for_pages;
use super::{ObjectSelectionState, TEXT_IN_FLIGHT, WofficesApp};
use crate::editor::{ActiveTextBox, EditorTool};

impl WofficesApp {
    /// Convierte el arrastre del puntero en una selección de objetos.
    pub(super) fn handle_object_drag(&mut self, drag: ObjectDrag) {
        let x0 = drag.start.x.min(drag.current.x);
        let y0 = drag.start.y.min(drag.current.y);
        let x1 = drag.start.x.max(drag.current.x);
        let y1 = drag.start.y.max(drag.current.y);
        let rect = PdfRect::new(x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0));
        self.object_marquee = Some((drag.page, rect));

        if drag.finished {
            self.object_marquee = None;
            let selected = self
                .page_objects
                .get(&drag.page)
                .map(|objects| {
                    objects
                        .items
                        .iter()
                        .filter(|object| {
                            let b = object.bounds;
                            b.x < rect.x + rect.width
                                && rect.x < b.x + b.width
                                && b.y < rect.y + rect.height
                                && rect.y < b.y + b.height
                        })
                        .copied()
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            if selected.is_empty() {
                self.object_selection = None;
                self.show_toast(woffices_ui::tr(
                    "No se encontró ningún objeto en la selección.",
                    "No object found in selection.",
                ));
            } else {
                let images = selected
                    .iter()
                    .filter(|object| object.kind == woffices_core::PageObjectKind::Image)
                    .count();
                let count = selected.len();
                self.selection = None;
                self.object_selection = Some(ObjectSelectionState {
                    page: drag.page,
                    objects: selected,
                });
                let label = if woffices_ui::is_english() {
                    if count == 1 {
                        if images == 1 {
                            "1 image selected".to_owned()
                        } else {
                            "1 object selected".to_owned()
                        }
                    } else if images == count {
                        format!("{count} images selected")
                    } else if images == 0 {
                        format!("{count} objects selected")
                    } else {
                        format!("{count} objects selected ({images} images)")
                    }
                } else if count == 1 {
                    if images == 1 {
                        "1 imagen seleccionada".to_owned()
                    } else {
                        "1 objeto seleccionado".to_owned()
                    }
                } else if images == count {
                    format!("{count} imágenes seleccionadas")
                } else if images == 0 {
                    format!("{count} objetos seleccionados")
                } else {
                    format!("{count} objetos seleccionados ({images} imágenes)")
                };
                self.show_toast(label);
            }
        } else {
            // Durante el arrastre no mezclamos con seleccion de texto.
            self.selection = None;
        }
    }

    /// Convierte el arrastre del puntero en una selección de texto.
    ///
    /// Solo trabaja con el texto ya extraído de esa hoja; si aún no llegó, el
    /// arrastre no selecciona nada y la selección se descarta.
    pub(super) fn handle_text_drag(&mut self, drag: TextDrag) {
        if self.edit_mode
            && !matches!(
                self.edit_tool,
                EditorTool::Highlight | EditorTool::Underline | EditorTool::StrikeOut
            )
        {
            return;
        }
        let Some(index) = self
            .page_texts
            .get(&drag.page)
            .and_then(|text| text.char_at(drag.position.x, drag.position.y))
        else {
            return;
        };

        let point = TextPoint::new(drag.page, index);
        // El ancla se queda donde empezó el gesto aunque el arrastre siga en
        // otra hoja; solo se reinicia cuando empieza un gesto nuevo.
        if drag.started || self.selection.is_none() {
            self.object_selection = None;
            self.object_marquee = None;
            self.selection = Some(TextSelection {
                anchor: point,
                focus: point,
            });
        } else if let Some(selection) = &mut self.selection {
            selection.focus = point;
        }
    }

    /// Selecciona la palabra o el renglón de un doble o triple clic.
    pub(super) fn handle_text_click(&mut self, click: TextClick) {
        if self.edit_mode
            && !matches!(
                self.edit_tool,
                EditorTool::Highlight | EditorTool::Underline | EditorTool::StrikeOut
            )
        {
            return;
        }
        let Some(text) = self.page_texts.get(&click.page) else {
            return;
        };
        let Some(index) = text.char_at(click.position.x, click.position.y) else {
            return;
        };
        let range = match click.kind {
            TextClickKind::Word => text.word_at(index),
            TextClickKind::Line => text.line_at(index),
        };
        let Some((from, to)) = range else {
            return;
        };
        self.selection = Some(TextSelection {
            anchor: TextPoint::new(click.page, from),
            focus: TextPoint::new(click.page, to),
        });
    }

    /// Selecciona todo el documento.
    pub(super) fn select_all_text(&mut self) {
        if self.total_pages == 0 {
            return;
        }
        // El último índice no se conoce hasta tener el texto de esa hoja; el
        // rango se recorta al copiar, así que basta con un valor alto.
        self.selection = Some(TextSelection {
            anchor: TextPoint::new(0, 0),
            focus: TextPoint::new(self.total_pages - 1, usize::MAX),
        });
    }

    /// Copia al portapapeles el texto seleccionado.
    ///
    /// Si falta el texto de alguna hoja, lo pide y deja la copia en espera: se
    /// hace sola cuando llega la última hoja del rango.
    pub(super) fn copy_selection(&mut self, ctx: &egui::Context) {
        let Some(selection) = self.selection else {
            return;
        };
        if self.request_missing_text(selection) {
            self.pending_copy = Some(selection);
            return;
        }
        self.write_selection(ctx, selection);
    }

    /// Pide el texto de las hojas del rango que aún no esté cargado.
    ///
    /// Devuelve `true` si falta alguna, es decir, si la copia debe esperar.
    /// Las hojas se encolan y se piden por tandas, nunca todas de golpe.
    pub(super) fn request_missing_text(&mut self, selection: TextSelection) -> bool {
        let (start, end) = selection.ordered();
        let mut missing = false;
        for page in start.page..=end.page {
            if self.page_texts.contains_key(&page) {
                continue;
            }
            missing = true;
            self.queue_text(page);
        }
        self.pump_text_requests();
        missing
    }

    /// Apunta una hoja para pedir su texto, sin repetirla.
    pub(super) fn queue_text(&mut self, page: usize) {
        if self.page_texts.contains_key(&page)
            || self.texts_pending.contains(&page)
            || self.text_queue.contains(&page)
        {
            return;
        }
        self.text_queue.push_back(page);
    }

    /// Pide los objetos visibles de una página si aún no están cargados.
    pub(super) fn request_page_objects(&mut self, page: usize) {
        if page >= self.total_pages
            || self.page_objects.contains_key(&page)
            || self.page_objects_pending.contains(&page)
        {
            return;
        }
        self.page_objects_pending.insert(page);
        let _ = self.requests.send(RenderRequest::PageObjects {
            page,
            generation: self.generation,
        });
    }

    /// Envía peticiones de texto hasta llenar el cupo en vuelo.
    pub(super) fn pump_text_requests(&mut self) {
        while self.texts_pending.len() < TEXT_IN_FLIGHT {
            let Some(page) = self.text_queue.pop_front() else {
                break;
            };
            if self.page_texts.contains_key(&page) {
                continue;
            }
            self.texts_pending.insert(page);
            let _ = self.requests.send(RenderRequest::Text {
                page,
                generation: self.generation,
            });
        }
    }

    /// Extrae el texto actualmente seleccionado (si ya está cargado y no está vacío).
    pub(super) fn selected_text_snippet(&self) -> Option<String> {
        let selection = self.selection?;
        let (start, end) = selection.ordered();
        let mut parts: Vec<String> = Vec::new();
        for page in start.page..=end.page {
            let Some(text) = self.page_texts.get(&page) else {
                continue;
            };
            let Some((from, to)) = selection.range_in(page, text.chars.len()) else {
                continue;
            };
            let part = text.text_between(from, to);
            let trimmed = part.trim();
            if !trimmed.is_empty() {
                parts.push(trimmed.to_owned());
            }
            if parts.iter().map(String::len).sum::<usize>() >= 80 {
                break;
            }
        }
        let joined = parts.join(" ");
        let clean: String = joined.split_whitespace().collect::<Vec<_>>().join(" ");
        if clean.is_empty() {
            None
        } else {
            Some(clean.chars().take(80).collect())
        }
    }

    /// Convierte la selección actual en rectángulos agrupados por línea.
    pub(super) fn selection_rects(&self) -> Vec<(usize, PdfRect)> {
        let Some(selection) = self.selection else {
            return Vec::new();
        };
        selection_rects_for_pages(selection, &self.page_texts)
    }

    /// Cubre visualmente los objetos seleccionados (el original sigue en el PDF).
    pub(super) fn cover_selected_objects(&mut self) {
        let Some(selection) = self.object_selection.clone() else {
            return;
        };
        if selection.objects.is_empty() {
            return;
        }
        let count = selection.objects.len();
        for object in &selection.objects {
            self.edit_draft.push(EditOperation::CoverRect {
                page: selection.page,
                rect: object.bounds,
                color: woffices_core::PdfColor::white(),
                rotation_deg: 0.0,
            });
        }
        self.object_selection = None;
        let label = if woffices_ui::is_english() {
            if count == 1 {
                "Visual cover queued. Original stays in PDF.".to_owned()
            } else {
                format!("{count} objects covered (visual only). Original stays in PDF.")
            }
        } else if count == 1 {
            "Tapado visual preparado. El original sigue en el PDF.".to_owned()
        } else {
            format!("{count} objetos tapados (solo visual). El original sigue en el PDF.")
        };
        self.show_toast(&label);
    }

    pub(super) fn redact_selected_objects(&mut self) {
        let Some(selection) = self.object_selection.clone() else {
            return;
        };
        let images: Vec<_> = selection
            .objects
            .iter()
            .copied()
            .filter(|object| object.kind == woffices_core::PageObjectKind::Image)
            .collect();
        if images.is_empty() {
            self.show_toast(woffices_ui::tr(
                "Solo se pueden eliminar imágenes seleccionadas por ahora.",
                "Only selected images can be removed for now.",
            ));
            return;
        }
        let count = images.len();
        for object in &images {
            // Pequeño margen (1 pt) para compensar redondeos entre PDFium y lopdf.
            let b = object.bounds;
            let padded = PdfRect::new(
                (b.x - 1.0).max(0.0),
                (b.y - 1.0).max(0.0),
                b.width + 2.0,
                b.height + 2.0,
            );
            self.edit_draft.push(EditOperation::RedactRect {
                page: selection.page,
                rect: padded,
            });
        }
        self.object_selection = None;
        let label = if count == 1 {
            woffices_ui::tr(
                "Imagen eliminada (vista previa en tiempo real; guarda para persistir).",
                "Image removed (live preview; save to persist).",
            )
            .to_owned()
        } else if woffices_ui::is_english() {
            format!("{count} images removed (live preview; save to persist).")
        } else {
            format!(
                "{count} imágenes eliminadas (vista previa en tiempo real; guarda para persistir)."
            )
        };
        self.show_toast(&label);
    }

    /// Muestrea el color de fondo real alrededor de `rect` (p. ej. banners oscuros).
    pub(super) fn sample_page_bg_color(&self, page: usize, rect: PdfRect) -> PdfColor {
        let Some((sample_theme, sample)) = self.page_color_samples.get(&page) else {
            return PdfColor::white();
        };
        let Some(size) = self.base_page_sizes.get(page) else {
            return PdfColor::white();
        };
        let raw = sample.sample_border_color(rect, size.x, size.y);
        if *sample_theme == ReaderTheme::Light {
            return raw;
        }
        let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let orig = woffices_core::approx_unmap_rgb_from_reader_theme(
            [to_u8(raw.r), to_u8(raw.g), to_u8(raw.b)],
            *sample_theme,
        );
        PdfColor::rgba(
            f32::from(orig[0]) / 255.0,
            f32::from(orig[1]) / 255.0,
            f32::from(orig[2]) / 255.0,
            1.0,
        )
    }

    /// Busca si hay una nota adhesiva visible bajo `screen` y devuelve su rectángulo en pantalla.
    pub(super) fn annotation_at_screen(
        &self,
        screen: egui::Pos2,
    ) -> Option<(usize, PageAnnotation, egui::Rect)> {
        if self.view_rotation_steps != 0 || !self.canvas_rect.contains(screen) {
            return None;
        }
        let (page, page_rect) = self
            .edit_page_rects
            .iter()
            .find(|(_, rect)| rect.contains(screen))?;
        let objects = self.page_objects.get(page)?;
        let local = (screen - page_rect.min) / self.zoom.max(0.05);
        let pad = (4.0 / self.zoom.max(0.25)).min(8.0);
        let hit = objects.annotations.iter().rev().find(|annot| {
            annot.kind == AnnotationKind::Note
                && local.x >= annot.bounds.x - pad
                && local.x <= annot.bounds.x + annot.bounds.width + pad
                && local.y >= annot.bounds.y - pad
                && local.y <= annot.bounds.y + annot.bounds.height + pad
        })?;
        let screen_rect = egui::Rect::from_min_size(
            page_rect.min + egui::vec2(hit.bounds.x * self.zoom, hit.bounds.y * self.zoom),
            egui::vec2(hit.bounds.width * self.zoom, hit.bounds.height * self.zoom),
        );
        Some((*page, hit.clone(), screen_rect))
    }

    /// Busca si hay una imagen visible bajo `screen` y devuelve su rectángulo en pantalla.
    pub(super) fn image_at_screen(
        &self,
        screen: egui::Pos2,
    ) -> Option<(usize, woffices_core::PageObject, egui::Rect)> {
        if self.view_rotation_steps != 0 || !self.canvas_rect.contains(screen) {
            return None;
        }
        let (page, page_rect) = self
            .edit_page_rects
            .iter()
            .find(|(_, rect)| rect.contains(screen))?;
        let objects = self.page_objects.get(page)?;
        let local = (screen - page_rect.min) / self.zoom;
        let hit = objects.items.iter().rev().find(|obj| {
            obj.kind == woffices_core::PageObjectKind::Image
                && local.x >= obj.bounds.x
                && local.x <= obj.bounds.x + obj.bounds.width
                && local.y >= obj.bounds.y
                && local.y <= obj.bounds.y + obj.bounds.height
        })?;
        let screen_rect = egui::Rect::from_min_size(
            page_rect.min + egui::vec2(hit.bounds.x * self.zoom, hit.bounds.y * self.zoom),
            egui::vec2(hit.bounds.width * self.zoom, hit.bounds.height * self.zoom),
        );
        Some((*page, *hit, screen_rect))
    }

    /// Convierte un punto de pantalla en coordenadas PDF de la hoja bajo él.
    pub(super) fn point_in_page(&self, screen: egui::Pos2) -> Option<(usize, f32, f32)> {
        let (page, rect) = self
            .edit_page_rects
            .iter()
            .find(|(_, rect)| rect.contains(screen))?;
        let local = (screen - rect.min) / self.zoom;
        Some((*page, local.x.max(0.0), local.y.max(0.0)))
    }

    /// Crea un nuevo cuadro de texto editable en el punto indicado.
    pub(super) fn open_add_text(&mut self, screen: egui::Pos2) {
        let Some((page, x, y)) = self.point_in_page(screen) else {
            self.show_toast(woffices_ui::tr(
                "El clic no está sobre una página.",
                "The click is not on a page.",
            ));
            return;
        };
        self.commit_active_text_box();
        let d = self.text_box_defaults;
        let op = EditOperation::TextBox(TextBoxEdit {
            page,
            original_rect: None,
            bg_color: PdfColor::white(),
            rect: PdfRect::new(x, y, 190.0, (d.font_size * 1.8).max(24.0)),
            text: String::new(),
            spans: Vec::new(),
            font_size: d.font_size,
            line_height: d.line_height,
            first_line_indent: d.first_line_indent,
            align: d.align,
            color: d.color,
            family: d.family,
            bold: d.bold,
            italic: d.italic,
            underline: d.underline,
            strikethrough: d.strikethrough,
            script: woffices_core::PdfTextScript::Normal,
            letter_spacing: d.letter_spacing,
            font_hint: None,
            preserve_original_font: false,
            source_font_name: None,
            rotation_deg: 0.0,
        });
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
        self.context_menu = None;
    }

    pub(super) fn undo_edit(&mut self) {
        if self.edit_draft.undo() {
            self.selected_edit_ids
                .retain(|id| self.edit_draft.find(*id).is_some());
            if self
                .selected_edit_id
                .is_some_and(|id| self.edit_draft.find(id).is_none())
            {
                self.selected_edit_id = self.selected_edit_ids.last().copied();
                self.overlay_drag = None;
                self.snap_guides.clear();
            }
            self.show_toast(woffices_ui::tr(
                "Último cambio deshecho.",
                "Last change undone.",
            ));
        }
    }

    pub(super) fn redo_edit(&mut self) {
        if self.edit_draft.redo() {
            self.selected_edit_ids
                .retain(|id| self.edit_draft.find(*id).is_some());
            if self
                .selected_edit_id
                .is_some_and(|id| self.edit_draft.find(id).is_none())
            {
                self.selected_edit_id = self.selected_edit_ids.last().copied();
                self.overlay_drag = None;
                self.snap_guides.clear();
            }
            self.show_toast(woffices_ui::tr("Cambio rehecho.", "Change redone."));
        }
    }

    /// Escribe en el portapapeles el texto de una selección ya cargada.
    pub(super) fn write_selection(&mut self, ctx: &egui::Context, selection: TextSelection) {
        let (start, end) = selection.ordered();
        let mut parts: Vec<String> = Vec::new();
        for page in start.page..=end.page {
            let Some(text) = self.page_texts.get(&page) else {
                continue;
            };
            let Some((from, to)) = selection.range_in(page, text.chars.len()) else {
                continue;
            };
            let part = text.text_between(from, to);
            if !part.trim().is_empty() {
                parts.push(part);
            }
        }
        if parts.is_empty() {
            return;
        }
        ctx.copy_text(parts.join("\n"));
        self.show_toast(woffices_ui::tr("Texto copiado", "Text copied"));
    }
}
