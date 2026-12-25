//! Tipos y ejecución en segundo plano para la edición de PDFs (overlay y redacción).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex};

use eframe::egui;
use woffices_core::{EditDraft, EditOperation, PdfColor, PdfFontFamily, PdfRect};
use woffices_pdf_edit::{EditReport, PreviewDocCache};

/// Herramienta activa dentro de la barra de edición del lector.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum EditorTool {
    /// Selección normal de texto o imagen.
    #[default]
    Select,
    /// Un clic sobre cualquier página abre el cuadro para añadir texto.
    AddText,
}

/// Qué hacer con el texto original cuando se reemplaza una selección.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ReplaceMode {
    /// Reescribe el operador `Tj`/`TJ` dentro del PDF conservando la tipografía original.
    #[default]
    Native,
    /// Tapa el texto original con un recuadro del color de fondo (solo visual).
    Cover,
    /// Elimina definitivamente el texto original del archivo al guardar la copia.
    Redact,
}

/// Arrastre activo (mover o redimensionar) sobre un overlay ya colocado.
#[derive(Clone, Debug)]
pub struct OverlayDrag {
    pub id: u64,
    pub resize: bool,
    pub start_screen: egui::Pos2,
    pub before: EditOperation,
    pub aspect_ratio: Option<f32>,
}

/// Estado temporal del editor en línea para añadir o reemplazar texto sobre una página.
#[derive(Clone, Debug)]
pub struct EditTextDraft {
    /// Identificador del overlay existente si se está reeditando.
    pub editing_id: Option<u64>,
    pub page: usize,
    pub x: f32,
    pub y: f32,
    pub original_text: String,
    pub text: String,
    pub font_size: f32,
    pub font_family: PdfFontFamily,
    pub bold: bool,
    pub italic: bool,
    pub color: PdfColor,
    /// Áreas del texto original que se reemplazarán (vacío en modo «Añadir texto»).
    pub replace_rects: Vec<(usize, PdfRect)>,
    pub replace_mode: ReplaceMode,
    pub bg_color: PdfColor,
}

impl EditTextDraft {
    /// Indica si el borrador reemplaza texto existente en lugar de añadirlo libremente.
    #[must_use]
    pub fn is_replace(&self) -> bool {
        !self.replace_rects.is_empty()
    }

    /// Genera las operaciones de edición correspondientes al borrador.
    #[must_use]
    pub fn build_operations(&self, text: String) -> Vec<EditOperation> {
        if self.replace_mode == ReplaceMode::Native
            && let Some(&(page, rect)) = self.replace_rects.first()
        {
            return vec![EditOperation::ReplaceText {
                page,
                rect,
                original: self.original_text.clone(),
                replacement: text,
            }];
        }
        let mut ops = Vec::with_capacity(self.replace_rects.len() + 1);
        for &(page, rect) in &self.replace_rects {
            match self.replace_mode {
                ReplaceMode::Cover => ops.push(EditOperation::CoverRect {
                    page,
                    rect,
                    color: self.bg_color,
                }),
                ReplaceMode::Redact => ops.push(EditOperation::RedactRect { page, rect }),
                ReplaceMode::Native => {}
            }
        }
        ops.push(EditOperation::AddText {
            page: self.page,
            x: self.x,
            y: self.y,
            text,
            font_size: self.font_size.clamp(6.0, 72.0),
            color: self.color,
            family: self.font_family,
            bold: self.bold,
            italic: self.italic,
        });
        ops
    }
}

/// Resultado del guardado de copia editada ejecutado en segundo plano.
pub enum EditSaveEvent {
    Saved {
        source: PathBuf,
        report: EditReport,
    },
    UnsupportedRedaction {
        source: PathBuf,
        target: PathBuf,
        page: usize,
        detail: String,
    },
    UnsupportedTextEdit {
        source: PathBuf,
        target: PathBuf,
        page: usize,
        detail: String,
    },
    Failed(String),
}

/// Borradores de edición conservados en memoria por ruta de documento.
#[derive(Default)]
pub struct DraftStore {
    by_path: HashMap<PathBuf, EditDraft>,
}

impl DraftStore {
    /// Guarda `draft` bajo `path` (si está vacío, elimina la entrada).
    pub fn store(&mut self, path: &PathBuf, draft: EditDraft) {
        if draft.is_dirty() {
            self.by_path.insert(path.clone(), draft);
        } else {
            self.by_path.remove(path);
        }
    }

    /// Extrae el borrador guardado para `path`, o uno vacío si no existe.
    pub fn take(&mut self, path: &PathBuf) -> EditDraft {
        self.by_path.remove(path).unwrap_or_default()
    }

    /// Descarta el borrador asociado a `path`.
    pub fn remove(&mut self, path: &PathBuf) {
        self.by_path.remove(path);
    }

    /// Indica si `path` tiene cambios sin guardar.
    #[cfg(test)]
    pub fn is_dirty(&self, path: &PathBuf) -> bool {
        self.by_path.get(path).is_some_and(EditDraft::is_dirty)
    }
}

/// Página (base 0) afectada por una operación de edición.
#[must_use]
pub fn edit_op_page(op: &EditOperation) -> Option<usize> {
    match op {
        EditOperation::CoverRect { page, .. }
        | EditOperation::RedactRect { page, .. }
        | EditOperation::ReplaceText { page, .. }
        | EditOperation::AddText { page, .. }
        | EditOperation::InsertImage { page, .. } => Some(*page),
        _ => None,
    }
}

/// Desplaza o redimensiona una operación de edición según un delta en puntos PDF.
#[must_use]
pub fn transform_edit_operation(
    before: &EditOperation,
    delta_pdf: egui::Vec2,
    resize: bool,
    aspect_ratio: Option<f32>,
) -> EditOperation {
    match before.clone() {
        EditOperation::CoverRect { page, rect, color } => EditOperation::CoverRect {
            page,
            rect: transform_rect(rect, delta_pdf, resize, None),
            color,
        },
        EditOperation::RedactRect { page, rect } => EditOperation::RedactRect {
            page,
            rect: transform_rect(rect, delta_pdf, resize, None),
        },
        EditOperation::ReplaceText {
            page,
            rect,
            original,
            replacement,
        } => EditOperation::ReplaceText {
            page,
            rect: transform_rect(rect, delta_pdf, resize, None),
            original,
            replacement,
        },
        EditOperation::InsertImage {
            page,
            rect,
            pixels,
            pixel_width,
            pixel_height,
        } => EditOperation::InsertImage {
            page,
            rect: transform_rect(rect, delta_pdf, resize, aspect_ratio),
            pixels,
            pixel_width,
            pixel_height,
        },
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
            if resize {
                let next_size = (font_size + delta_pdf.y * 0.4).clamp(6.0, 72.0);
                EditOperation::AddText {
                    page,
                    x,
                    y,
                    text,
                    font_size: next_size,
                    color,
                    family,
                    bold,
                    italic,
                }
            } else {
                EditOperation::AddText {
                    page,
                    x: (x + delta_pdf.x).max(0.0),
                    y: (y + delta_pdf.y).max(font_size),
                    text,
                    font_size,
                    color,
                    family,
                    bold,
                    italic,
                }
            }
        }
        other => other,
    }
}

fn transform_rect(
    rect: PdfRect,
    delta: egui::Vec2,
    resize: bool,
    aspect_ratio: Option<f32>,
) -> PdfRect {
    if !resize {
        return PdfRect::new(
            (rect.x + delta.x).max(0.0),
            (rect.y + delta.y).max(0.0),
            rect.width,
            rect.height,
        );
    }
    let width = (rect.width + delta.x).max(12.0);
    let height = if let Some(ratio) = aspect_ratio.filter(|r| *r > 0.0) {
        (width / ratio).max(12.0)
    } else {
        (rect.height + delta.y).max(10.0)
    };
    PdfRect::new(rect.x, rect.y, width, height)
}

/// Lanza `woffices_pdf_edit::apply_edits` en un hilo de fondo sin bloquear la UI.
pub fn spawn_save_copy(
    source: PathBuf,
    target: PathBuf,
    operations: Vec<EditOperation>,
    sender: Sender<EditSaveEvent>,
) -> Result<(), std::io::Error> {
    std::thread::Builder::new()
        .name("woffices-pdf-save".to_owned())
        .spawn(move || {
            let event = match woffices_pdf_edit::apply_edits(&source, &target, &operations) {
                Ok(report) => EditSaveEvent::Saved { source, report },
                Err(woffices_pdf_edit::PdfEditError::UnsupportedRedaction { page, detail }) => {
                    EditSaveEvent::UnsupportedRedaction {
                        source,
                        target,
                        page,
                        detail,
                    }
                }
                Err(woffices_pdf_edit::PdfEditError::UnsupportedTextEdit { page, detail }) => {
                    EditSaveEvent::UnsupportedTextEdit {
                        source,
                        target,
                        page,
                        detail,
                    }
                }
                Err(error) => EditSaveEvent::Failed(error.to_string()),
            };
            let _ = sender.send(event);
        })
        .map(|_handle| ())
}

/// Tipo de advertencia reportada por la vista previa en vivo del motor PDF.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PreviewIssueKind {
    UnsupportedRedaction,
    UnsupportedTextEdit,
    Failed,
}

/// Estado visible de sincronización entre el borrador y PDFium en memoria.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PreviewStatus {
    #[default]
    Idle,
    Updating,
    Synced,
    Warning {
        page: usize,
        detail: String,
        kind: PreviewIssueKind,
    },
}

/// Resultado del hilo `woffices-pdf-preview`.
pub enum PreviewEvent {
    Ready {
        generation: u64,
        revision: u64,
        page: usize,
        pdf_bytes: Vec<u8>,
    },
    UnsupportedRedaction {
        generation: u64,
        revision: u64,
        page: usize,
        detail: String,
    },
    UnsupportedTextEdit {
        generation: u64,
        revision: u64,
        page: usize,
        detail: String,
    },
    Failed {
        generation: u64,
        revision: u64,
        page: usize,
        detail: String,
    },
}

enum PreviewJob {
    Render {
        source: PathBuf,
        page: usize,
        operations: Vec<EditOperation>,
        generation: u64,
        revision: u64,
    },
    Clear,
    Shutdown,
}

/// Hilo dedicado con caché de `lopdf::Document` y cola *latest-wins* para
/// generar bytes de vista previa en memoria sin saturar la CPU al teclear.
pub struct PreviewWorker {
    slot: Arc<(Mutex<Option<PreviewJob>>, Condvar)>,
}

impl PreviewWorker {
    /// Arranca el hilo de vista previa que publica eventos en `sender`.
    pub fn spawn(sender: Sender<PreviewEvent>) -> Result<Self, std::io::Error> {
        let slot: Arc<(Mutex<Option<PreviewJob>>, Condvar)> =
            Arc::new((Mutex::new(None), Condvar::new()));
        let worker_slot = Arc::clone(&slot);

        std::thread::Builder::new()
            .name("woffices-pdf-preview".to_owned())
            .spawn(move || {
                let mut cache = PreviewDocCache::new();
                loop {
                    let job = {
                        let Ok(mut guard) = worker_slot.0.lock() else {
                            break;
                        };
                        while guard.is_none() {
                            guard = match worker_slot.1.wait(guard) {
                                Ok(g) => g,
                                Err(_) => return,
                            };
                        }
                        guard.take()
                    };

                    match job {
                        Some(PreviewJob::Shutdown) | None => break,
                        Some(PreviewJob::Clear) => cache.clear(),
                        Some(PreviewJob::Render {
                            source,
                            page,
                            operations,
                            generation,
                            revision,
                        }) => {
                            let event = match cache.render_page_to_bytes(&source, page, &operations)
                            {
                                Ok(pdf_bytes) => PreviewEvent::Ready {
                                    generation,
                                    revision,
                                    page,
                                    pdf_bytes,
                                },
                                Err(woffices_pdf_edit::PdfEditError::UnsupportedRedaction {
                                    page,
                                    detail,
                                }) => PreviewEvent::UnsupportedRedaction {
                                    generation,
                                    revision,
                                    page,
                                    detail,
                                },
                                Err(woffices_pdf_edit::PdfEditError::UnsupportedTextEdit {
                                    page,
                                    detail,
                                }) => PreviewEvent::UnsupportedTextEdit {
                                    generation,
                                    revision,
                                    page,
                                    detail,
                                },
                                Err(error) => PreviewEvent::Failed {
                                    generation,
                                    revision,
                                    page,
                                    detail: error.to_string(),
                                },
                            };
                            let _ = sender.send(event);
                        }
                    }
                }
            })?;

        Ok(Self { slot })
    }

    /// Programa un nuevo trabajo de vista previa, sobrescribiendo cualquier otro
    /// pendiente que aún no haya empezado.
    pub fn schedule(
        &self,
        source: PathBuf,
        page: usize,
        operations: Vec<EditOperation>,
        generation: u64,
        revision: u64,
    ) {
        if let Ok(mut guard) = self.slot.0.lock() {
            *guard = Some(PreviewJob::Render {
                source,
                page,
                operations,
                generation,
                revision,
            });
            self.slot.1.notify_one();
        }
    }

    /// Libera el documento cacheado en el worker (al cambiar de pestaña o descartar).
    pub fn clear_cache(&self) {
        if let Ok(mut guard) = self.slot.0.lock() {
            *guard = Some(PreviewJob::Clear);
            self.slot.1.notify_one();
        }
    }
}

impl Drop for PreviewWorker {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.slot.0.lock() {
            *guard = Some(PreviewJob::Shutdown);
            self.slot.1.notify_one();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use woffices_core::{PdfColor, PdfRect};

    #[test]
    fn switching_documents_preserves_each_edit_draft() {
        let mut store = DraftStore::default();
        let a = PathBuf::from("a.pdf");
        let b = PathBuf::from("b.pdf");

        let mut draft_a = EditDraft::new();
        draft_a.push(EditOperation::CoverRect {
            page: 0,
            rect: PdfRect::new(1.0, 2.0, 10.0, 10.0),
            color: PdfColor::white(),
        });
        store.store(&a, draft_a);

        let draft_b = store.take(&b);
        assert!(!draft_b.is_dirty());
        store.store(&b, draft_b);

        let restored_a = store.take(&a);
        assert_eq!(restored_a.operations().len(), 1);
        assert!(!store.is_dirty(&a));
    }

    #[test]
    fn edit_text_draft_replaces_with_cover_or_redact_and_add_text() {
        let rect = PdfRect::new(10.0, 20.0, 80.0, 12.0);
        let mut draft = EditTextDraft {
            editing_id: None,
            page: 0,
            x: rect.x,
            y: rect.y + 10.0,
            original_text: "Viejo".to_owned(),
            text: "Nuevo".to_owned(),
            font_size: 10.5,
            font_family: PdfFontFamily::Helvetica,
            bold: false,
            italic: false,
            color: PdfColor::black(),
            replace_rects: vec![(0, rect)],
            replace_mode: ReplaceMode::Cover,
            bg_color: PdfColor::white(),
        };
        assert!(draft.is_replace());

        let cover_ops = draft.build_operations("Nuevo".to_owned());
        assert_eq!(cover_ops.len(), 2);
        assert!(matches!(cover_ops[0], EditOperation::CoverRect { .. }));
        assert!(matches!(cover_ops[1], EditOperation::AddText { .. }));

        draft.replace_mode = ReplaceMode::Redact;
        let redact_ops = draft.build_operations("Nuevo".to_owned());
        assert_eq!(redact_ops.len(), 2);
        assert!(matches!(redact_ops[0], EditOperation::RedactRect { .. }));
        assert!(matches!(redact_ops[1], EditOperation::AddText { .. }));

        draft.replace_mode = ReplaceMode::Native;
        let native_ops = draft.build_operations("Nuevo".to_owned());
        assert_eq!(native_ops.len(), 1);
        assert!(matches!(native_ops[0], EditOperation::ReplaceText { .. }));
    }

    #[test]
    fn transform_edit_operation_moves_and_keeps_image_aspect_ratio() {
        let img = EditOperation::InsertImage {
            page: 0,
            rect: PdfRect::new(10.0, 20.0, 100.0, 50.0),
            pixels: vec![0; 4],
            pixel_width: 1,
            pixel_height: 1,
        };
        assert!(matches!(
            transform_edit_operation(&img, egui::vec2(15.0, -5.0), false, None),
            EditOperation::InsertImage { rect, .. }
                if rect == PdfRect::new(25.0, 15.0, 100.0, 50.0)
        ));
        assert!(matches!(
            transform_edit_operation(&img, egui::vec2(40.0, 99.0), true, Some(2.0)),
            EditOperation::InsertImage { rect, .. }
                if (rect.width - 140.0).abs() < 0.01 && (rect.height - 70.0).abs() < 0.01
        ));
    }
}
