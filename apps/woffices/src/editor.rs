//! Tipos y ejecución en segundo plano para la edición de PDFs (overlay y redacción).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::Sender;

use woffices_core::{EditDraft, EditOperation, PdfColor, PdfRect};
use woffices_pdf_edit::EditReport;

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

/// Estado temporal del diálogo para añadir o reemplazar texto sobre una página.
#[derive(Clone, Debug)]
pub struct EditTextDraft {
    pub page: usize,
    pub x: f32,
    pub y: f32,
    pub original_text: String,
    pub text: String,
    pub font_size: f32,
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
            color: PdfColor::black(),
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
            page: 0,
            x: rect.x,
            y: rect.y + 10.0,
            original_text: "Viejo".to_owned(),
            text: "Nuevo".to_owned(),
            font_size: 10.5,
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
}
