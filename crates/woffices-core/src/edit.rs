//! Modelo de edición por capas (overlay) para PDFs.
//!
//! Casi todas las operaciones describen cambios visuales que se aplican sobre
//! una página sin reescribir el contenido original. [`EditOperation::RedactRect`]
//! es la excepción: elimina contenido real bajo el área al guardar la copia.
//! Las coordenadas usan puntos PDF con origen en la esquina superior izquierda
//! de la página, igual que [`crate::TextHit`].

/// Rectángulo en puntos PDF, origen arriba-izquierda.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PdfRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl PdfRect {
    /// Crea un rectángulo normalizado (ancho/alto no negativos).
    #[must_use]
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width: width.max(0.0),
            height: height.max(0.0),
        }
    }

    /// Indica si el rectángulo tiene área visible.
    #[must_use]
    pub fn is_visible(&self) -> bool {
        self.width > 0.0 && self.height > 0.0
    }
}

/// Color RGBA en el rango 0.0..=1.0.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PdfColor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl PdfColor {
    #[must_use]
    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    #[must_use]
    pub const fn black() -> Self {
        Self::rgba(0.0, 0.0, 0.0, 1.0)
    }

    #[must_use]
    pub const fn white() -> Self {
        Self::rgba(1.0, 1.0, 1.0, 1.0)
    }
}

/// Operación de edición visual sobre una página.
#[derive(Clone, PartialEq, Debug)]
#[non_exhaustive]
pub enum EditOperation {
    /// Cubre un área con un color sólido (ocultación visual; el contenido sigue en el PDF).
    CoverRect {
        /// Índice de página, base 0.
        page: usize,
        rect: PdfRect,
        color: PdfColor,
    },
    /// Elimina del PDF el texto y las imágenes bajo el área al guardar la copia.
    ///
    /// A diferencia de [`Self::CoverRect`], reescribe el contenido de la página.
    /// El original nunca se modifica porque el resultado se guarda como copia.
    RedactRect {
        /// Índice de página, base 0.
        page: usize,
        rect: PdfRect,
    },
    /// Reemplaza el texto nativo dentro de un operador `Tj`/`TJ` conservando
    /// la fuente y posición originales cuando es compatible.
    ReplaceText {
        /// Índice de página, base 0.
        page: usize,
        /// Área aproximada del texto original en puntos PDF (origen arriba-izquierda).
        rect: PdfRect,
        /// Texto original esperado dentro del operador.
        original: String,
        /// Texto nuevo que sustituye al original.
        replacement: String,
    },
    /// Dibuja texto sobre la página.
    AddText {
        /// Índice de página, base 0.
        page: usize,
        /// Posición X del inicio del texto, en puntos PDF.
        x: f32,
        /// Posición Y de la línea base, en puntos PDF (origen arriba-izquierda).
        y: f32,
        text: String,
        /// Tamaño de fuente en puntos.
        font_size: f32,
        color: PdfColor,
    },
    /// Inserta una imagen raster (RGBA8) sobre la página.
    InsertImage {
        /// Índice de página, base 0.
        page: usize,
        rect: PdfRect,
        /// Píxeles RGBA8 sin premultiplicar.
        pixels: Vec<u8>,
        /// Ancho de la imagen en píxeles.
        pixel_width: u32,
        /// Alto de la imagen en píxeles.
        pixel_height: u32,
    },
}

/// Borrador de edición en memoria, con deshacer/rehacer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditDraft {
    operations: Vec<EditOperation>,
    undone: Vec<EditOperation>,
}

impl EditDraft {
    /// Crea un borrador vacío.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Agrega una operación y descarta la pila de rehacer.
    pub fn push(&mut self, op: EditOperation) {
        self.operations.push(op);
        self.undone.clear();
    }

    /// Deshace la última operación.
    pub fn undo(&mut self) -> bool {
        let Some(op) = self.operations.pop() else {
            return false;
        };
        self.undone.push(op);
        true
    }

    /// Rehace la última operación deshecha.
    pub fn redo(&mut self) -> bool {
        let Some(op) = self.undone.pop() else {
            return false;
        };
        self.operations.push(op);
        true
    }

    /// Operaciones actuales, en orden de aplicación.
    #[must_use]
    pub fn operations(&self) -> &[EditOperation] {
        &self.operations
    }

    /// Indica si hay cambios.
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        !self.operations.is_empty()
    }

    /// Indica si hay una operación que se pueda deshacer.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.operations.is_empty()
    }

    /// Indica si hay una operación que se pueda rehacer.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    /// Limpia el borrador.
    pub fn clear(&mut self) {
        self.operations.clear();
        self.undone.clear();
    }

    /// Convierte todas las operaciones [`EditOperation::RedactRect`] en
    /// [`EditOperation::CoverRect`] con el color indicado y devuelve cuántas
    /// se convirtieron.
    pub fn replace_redactions_with_covers(&mut self, color: PdfColor) -> usize {
        let mut converted = 0;
        for op in &mut self.operations {
            if let EditOperation::RedactRect { page, rect } = *op {
                *op = EditOperation::CoverRect { page, rect, color };
                converted += 1;
            }
        }
        converted
    }

    /// Convierte todas las operaciones [`EditOperation::ReplaceText`] en
    /// [`EditOperation::CoverRect`] + [`EditOperation::AddText`] y devuelve
    /// cuántas se convirtieron.
    pub fn replace_native_text_with_overlays(&mut self, bg_color: PdfColor) -> usize {
        let mut converted = 0;
        let previous = std::mem::take(&mut self.operations);
        for op in previous {
            if let EditOperation::ReplaceText {
                page,
                rect,
                replacement,
                ..
            } = op
            {
                let font_size = (rect.height * 0.9).clamp(6.0, 72.0);
                self.operations.push(EditOperation::CoverRect {
                    page,
                    rect,
                    color: bg_color,
                });
                self.operations.push(EditOperation::AddText {
                    page,
                    x: rect.x,
                    y: rect.y + font_size,
                    text: replacement,
                    font_size,
                    color: PdfColor::black(),
                });
                converted += 1;
            } else {
                self.operations.push(op);
            }
        }
        converted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draft_undo_redo() {
        let mut draft = EditDraft::new();
        draft.push(EditOperation::CoverRect {
            page: 0,
            rect: PdfRect::new(10.0, 10.0, 20.0, 5.0),
            color: PdfColor::white(),
        });
        assert!(draft.is_dirty());
        assert!(draft.can_undo());
        assert!(!draft.can_redo());
        assert_eq!(draft.operations().len(), 1);

        assert!(draft.undo());
        assert!(!draft.is_dirty());
        assert!(!draft.can_undo());
        assert!(draft.can_redo());
        assert_eq!(draft.operations().len(), 0);

        assert!(draft.redo());
        assert_eq!(draft.operations().len(), 1);
    }

    #[test]
    fn push_clears_redo_stack() {
        let mut draft = EditDraft::new();
        draft.push(EditOperation::CoverRect {
            page: 0,
            rect: PdfRect::new(0.0, 0.0, 1.0, 1.0),
            color: PdfColor::white(),
        });
        assert!(draft.undo());
        draft.push(EditOperation::CoverRect {
            page: 0,
            rect: PdfRect::new(1.0, 1.0, 1.0, 1.0),
            color: PdfColor::black(),
        });
        assert!(!draft.redo());
    }

    #[test]
    fn replace_redactions_with_covers_preserves_other_ops() {
        let mut draft = EditDraft::new();
        draft.push(EditOperation::RedactRect {
            page: 0,
            rect: PdfRect::new(1.0, 2.0, 30.0, 10.0),
        });
        draft.push(EditOperation::AddText {
            page: 0,
            x: 5.0,
            y: 6.0,
            text: "hola".to_owned(),
            font_size: 12.0,
            color: PdfColor::black(),
        });

        let converted = draft.replace_redactions_with_covers(PdfColor::white());

        assert_eq!(converted, 1);
        assert_eq!(
            draft.operations()[0],
            EditOperation::CoverRect {
                page: 0,
                rect: PdfRect::new(1.0, 2.0, 30.0, 10.0),
                color: PdfColor::white(),
            }
        );
        assert!(matches!(
            draft.operations()[1],
            EditOperation::AddText { .. }
        ));
    }
}
