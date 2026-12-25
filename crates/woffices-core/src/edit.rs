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

/// Familia tipográfica estándar PDF disponible para texto añadido (`AddText`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PdfFontFamily {
    #[default]
    Helvetica,
    Times,
    Courier,
}

impl PdfFontFamily {
    /// Nombre `BaseFont` estándar PDF-1.4 para la combinación de peso y cursiva.
    #[must_use]
    pub const fn base_font_name(self, bold: bool, italic: bool) -> &'static str {
        match (self, bold, italic) {
            (Self::Helvetica, false, false) => "Helvetica",
            (Self::Helvetica, true, false) => "Helvetica-Bold",
            (Self::Helvetica, false, true) => "Helvetica-Oblique",
            (Self::Helvetica, true, true) => "Helvetica-BoldOblique",
            (Self::Times, false, false) => "Times-Roman",
            (Self::Times, true, false) => "Times-Bold",
            (Self::Times, false, true) => "Times-Italic",
            (Self::Times, true, true) => "Times-BoldItalic",
            (Self::Courier, false, false) => "Courier",
            (Self::Courier, true, false) => "Courier-Bold",
            (Self::Courier, false, true) => "Courier-Oblique",
            (Self::Courier, true, true) => "Courier-BoldOblique",
        }
    }

    /// Etiqueta corta para la barra de estilo.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Helvetica => "Helvetica",
            Self::Times => "Times",
            Self::Courier => "Courier",
        }
    }

    /// Avanza a la siguiente familia disponible.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Helvetica => Self::Times,
            Self::Times => Self::Courier,
            Self::Courier => Self::Helvetica,
        }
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
    /// Dibuja texto sobre la página (admite saltos de línea `\n`).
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
        /// Familia tipográfica estándar PDF.
        family: PdfFontFamily,
        /// `true` para peso en negrita.
        bold: bool,
        /// `true` para estilo inclinado/cursiva.
        italic: bool,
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

#[derive(Clone, Debug, PartialEq)]
enum DraftAction {
    Add {
        id: u64,
        op: EditOperation,
    },
    Remove {
        index: usize,
        id: u64,
        op: EditOperation,
    },
    Replace {
        index: usize,
        id: u64,
        before: EditOperation,
        after: EditOperation,
    },
    ReplaceAll {
        before: Vec<(u64, EditOperation)>,
        after: Vec<(u64, EditOperation)>,
    },
}

/// Borrador de edición en memoria, con IDs estables y deshacer/rehacer por acción.
#[derive(Clone, Debug, PartialEq)]
pub struct EditDraft {
    ids: Vec<u64>,
    operations: Vec<EditOperation>,
    next_id: u64,
    revision: u64,
    undo_stack: Vec<DraftAction>,
    redo_stack: Vec<DraftAction>,
}

impl Default for EditDraft {
    fn default() -> Self {
        Self {
            ids: Vec::new(),
            operations: Vec::new(),
            next_id: 1,
            revision: 0,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }
}

impl EditDraft {
    /// Crea un borrador vacío.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Contador monótono que avanza con cada cambio sobre el borrador.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Agrega una operación y descarta la pila de rehacer.
    pub fn push(&mut self, op: EditOperation) {
        let _ = self.push_with_id(op);
    }

    /// Agrega una operación y devuelve su identificador estable.
    pub fn push_with_id(&mut self, op: EditOperation) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        self.revision = self.revision.wrapping_add(1);
        self.ids.push(id);
        self.operations.push(op.clone());
        self.undo_stack.push(DraftAction::Add { id, op });
        self.redo_stack.clear();
        id
    }

    /// Identificadores estables paralelos a [`Self::operations`].
    #[must_use]
    pub fn ids(&self) -> &[u64] {
        &self.ids
    }

    /// Busca una operación por su identificador estable.
    #[must_use]
    pub fn find(&self, id: u64) -> Option<(usize, &EditOperation)> {
        let index = self.ids.iter().position(|&candidate| candidate == id)?;
        Some((index, self.operations.get(index)?))
    }

    /// Sustituye una operación sin apilar deshacer (para fotogramas de arrastre).
    pub fn update_in_place(&mut self, id: u64, next: EditOperation) -> bool {
        let Some(index) = self.ids.iter().position(|&candidate| candidate == id) else {
            return false;
        };
        if let Some(slot) = self.operations.get_mut(index) {
            *slot = next;
            self.revision = self.revision.wrapping_add(1);
            true
        } else {
            false
        }
    }

    /// Registra un reemplazo ya completado (p. ej. al soltar un arrastre) como un solo paso de deshacer.
    pub fn commit_replace(&mut self, id: u64, before: EditOperation, after: EditOperation) {
        if before == after {
            return;
        }
        let Some(index) = self.ids.iter().position(|&candidate| candidate == id) else {
            return;
        };
        if let Some(slot) = self.operations.get_mut(index) {
            *slot = after.clone();
        }
        self.undo_stack.push(DraftAction::Replace {
            index,
            id,
            before,
            after,
        });
        self.redo_stack.clear();
        self.revision = self.revision.wrapping_add(1);
    }

    /// Reemplaza una operación por su ID y registra el paso en la pila de deshacer.
    pub fn update(&mut self, id: u64, next: EditOperation) -> bool {
        let Some(index) = self.ids.iter().position(|&candidate| candidate == id) else {
            return false;
        };
        let Some(slot) = self.operations.get_mut(index) else {
            return false;
        };
        if *slot == next {
            return false;
        }
        let before = std::mem::replace(slot, next.clone());
        self.undo_stack.push(DraftAction::Replace {
            index,
            id,
            before,
            after: next,
        });
        self.redo_stack.clear();
        self.revision = self.revision.wrapping_add(1);
        true
    }

    /// Elimina una operación por su ID registrando el paso para deshacer.
    pub fn remove(&mut self, id: u64) -> bool {
        let Some(index) = self.ids.iter().position(|&candidate| candidate == id) else {
            return false;
        };
        let removed_id = self.ids.remove(index);
        let op = self.operations.remove(index);
        self.undo_stack.push(DraftAction::Remove {
            index,
            id: removed_id,
            op,
        });
        self.redo_stack.clear();
        self.revision = self.revision.wrapping_add(1);
        true
    }

    /// Deshace la última acción.
    pub fn undo(&mut self) -> bool {
        let Some(action) = self.undo_stack.pop() else {
            return false;
        };
        match &action {
            DraftAction::Add { id, .. } => {
                if let Some(index) = self.ids.iter().position(|candidate| candidate == id) {
                    self.ids.remove(index);
                    self.operations.remove(index);
                }
            }
            DraftAction::Remove { index, id, op } => {
                let at = (*index).min(self.ids.len());
                self.ids.insert(at, *id);
                self.operations.insert(at, op.clone());
            }
            DraftAction::Replace {
                id, before, index, ..
            } => {
                if let Some(pos) = self
                    .ids
                    .iter()
                    .position(|candidate| candidate == id)
                    .or_else(|| (*index < self.operations.len()).then_some(*index))
                {
                    self.operations[pos] = before.clone();
                }
            }
            DraftAction::ReplaceAll { before, .. } => {
                self.ids = before.iter().map(|(id, _)| *id).collect();
                self.operations = before.iter().map(|(_, op)| op.clone()).collect();
            }
        }
        self.redo_stack.push(action);
        self.revision = self.revision.wrapping_add(1);
        true
    }

    /// Rehace la última acción deshecha.
    pub fn redo(&mut self) -> bool {
        let Some(action) = self.redo_stack.pop() else {
            return false;
        };
        match &action {
            DraftAction::Add { id, op } => {
                self.ids.push(*id);
                self.operations.push(op.clone());
            }
            DraftAction::Remove { id, .. } => {
                if let Some(index) = self.ids.iter().position(|candidate| candidate == id) {
                    self.ids.remove(index);
                    self.operations.remove(index);
                }
            }
            DraftAction::Replace {
                id, after, index, ..
            } => {
                if let Some(pos) = self
                    .ids
                    .iter()
                    .position(|candidate| candidate == id)
                    .or_else(|| (*index < self.operations.len()).then_some(*index))
                {
                    self.operations[pos] = after.clone();
                }
            }
            DraftAction::ReplaceAll { after, .. } => {
                self.ids = after.iter().map(|(id, _)| *id).collect();
                self.operations = after.iter().map(|(_, op)| op.clone()).collect();
            }
        }
        self.undo_stack.push(action);
        self.revision = self.revision.wrapping_add(1);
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

    /// Indica si hay una acción que se pueda deshacer.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// Indica si hay una acción que se pueda rehacer.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Limpia el borrador.
    pub fn clear(&mut self) {
        self.ids.clear();
        self.operations.clear();
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.revision = self.revision.wrapping_add(1);
    }

    /// Convierte todas las operaciones [`EditOperation::RedactRect`] en
    /// [`EditOperation::CoverRect`] con el color indicado y devuelve cuántas
    /// se convirtieron.
    pub fn replace_redactions_with_covers(&mut self, color: PdfColor) -> usize {
        let before: Vec<(u64, EditOperation)> = self
            .ids
            .iter()
            .copied()
            .zip(self.operations.iter().cloned())
            .collect();
        let mut converted = 0;
        for op in &mut self.operations {
            if let EditOperation::RedactRect { page, rect } = *op {
                *op = EditOperation::CoverRect { page, rect, color };
                converted += 1;
            }
        }
        if converted > 0 {
            let after: Vec<(u64, EditOperation)> = self
                .ids
                .iter()
                .copied()
                .zip(self.operations.iter().cloned())
                .collect();
            self.undo_stack
                .push(DraftAction::ReplaceAll { before, after });
            self.redo_stack.clear();
            self.revision = self.revision.wrapping_add(1);
        }
        converted
    }

    /// Convierte todas las operaciones [`EditOperation::ReplaceText`] en
    /// [`EditOperation::CoverRect`] + [`EditOperation::AddText`] y devuelve
    /// cuántas se convirtieron.
    pub fn replace_native_text_with_overlays(&mut self, bg_color: PdfColor) -> usize {
        let before: Vec<(u64, EditOperation)> = self
            .ids
            .iter()
            .copied()
            .zip(self.operations.iter().cloned())
            .collect();
        let mut converted = 0;
        let prev_ids = std::mem::take(&mut self.ids);
        let previous = std::mem::take(&mut self.operations);
        for (id, op) in prev_ids.into_iter().zip(previous) {
            if let EditOperation::ReplaceText {
                page,
                rect,
                replacement,
                ..
            } = op
            {
                let font_size = (rect.height * 0.9).clamp(6.0, 72.0);
                let cover_id = self.next_id;
                self.next_id = self.next_id.saturating_add(1);
                self.ids.push(cover_id);
                self.operations.push(EditOperation::CoverRect {
                    page,
                    rect,
                    color: bg_color,
                });
                self.ids.push(id);
                self.operations.push(EditOperation::AddText {
                    page,
                    x: rect.x,
                    y: rect.y + font_size,
                    text: replacement,
                    font_size,
                    color: PdfColor::black(),
                    family: PdfFontFamily::Helvetica,
                    bold: false,
                    italic: false,
                });
                converted += 1;
            } else {
                self.ids.push(id);
                self.operations.push(op);
            }
        }
        if converted > 0 {
            let after: Vec<(u64, EditOperation)> = self
                .ids
                .iter()
                .copied()
                .zip(self.operations.iter().cloned())
                .collect();
            self.undo_stack
                .push(DraftAction::ReplaceAll { before, after });
            self.redo_stack.clear();
            self.revision = self.revision.wrapping_add(1);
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
            family: PdfFontFamily::Helvetica,
            bold: false,
            italic: false,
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

    #[test]
    fn stable_ids_survive_update_remove_and_undo_redo() {
        let mut draft = EditDraft::new();
        let id1 = draft.push_with_id(EditOperation::CoverRect {
            page: 0,
            rect: PdfRect::new(1.0, 2.0, 10.0, 5.0),
            color: PdfColor::white(),
        });
        let id2 = draft.push_with_id(EditOperation::AddText {
            page: 0,
            x: 10.0,
            y: 20.0,
            text: "uno".to_owned(),
            font_size: 12.0,
            color: PdfColor::black(),
            family: PdfFontFamily::Times,
            bold: true,
            italic: false,
        });
        assert_ne!(id1, id2);
        assert!(draft.update(
            id2,
            EditOperation::AddText {
                page: 0,
                x: 15.0,
                y: 25.0,
                text: "dos".to_owned(),
                font_size: 14.0,
                color: PdfColor::black(),
                family: PdfFontFamily::Courier,
                bold: false,
                italic: true,
            }
        ));
        assert!(draft.remove(id1));
        assert_eq!(draft.ids(), &[id2]);

        assert!(draft.undo());
        assert_eq!(draft.ids(), &[id1, id2]);
        assert!(draft.undo());
        assert!(matches!(
            draft.find(id2).map(|(_, op)| op),
            Some(EditOperation::AddText { text, .. }) if text == "uno"
        ));
        assert!(draft.redo());
        assert!(matches!(
            draft.find(id2).map(|(_, op)| op),
            Some(EditOperation::AddText { text, .. }) if text == "dos"
        ));
    }

    #[test]
    fn font_family_maps_to_standard_pdf_names() {
        assert_eq!(
            PdfFontFamily::Helvetica.base_font_name(false, false),
            "Helvetica"
        );
        assert_eq!(
            PdfFontFamily::Helvetica.base_font_name(true, true),
            "Helvetica-BoldOblique"
        );
        assert_eq!(
            PdfFontFamily::Times.base_font_name(false, false),
            "Times-Roman"
        );
        assert_eq!(
            PdfFontFamily::Courier.base_font_name(true, false),
            "Courier-Bold"
        );
    }
}
