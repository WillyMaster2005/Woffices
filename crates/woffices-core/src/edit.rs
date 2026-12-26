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

/// Familia tipográfica disponible para texto añadido y cuadros de texto.
///
/// Incluye las 3 familias Base-14 estándar del PDF y 7 familias libres (OFL)
/// embebidas íntegramente en el archivo PDF mediante `/FontFile2`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PdfFontFamily {
    #[default]
    Helvetica,
    Times,
    Courier,
    OpenSans,
    Montserrat,
    Lora,
    Roboto,
    Poppins,
    Merriweather,
    JetBrainsMono,
}

impl PdfFontFamily {
    /// Familias Base-14 estándar (no requieren incrustar `.ttf`).
    pub const STANDARD: [Self; 3] = [Self::Helvetica, Self::Times, Self::Courier];

    /// Familias libres (OFL) integradas que se incrustan en el PDF al guardar.
    pub const EMBEDDED: [Self; 7] = [
        Self::OpenSans,
        Self::Montserrat,
        Self::Lora,
        Self::Roboto,
        Self::Poppins,
        Self::Merriweather,
        Self::JetBrainsMono,
    ];

    /// Todas las familias disponibles en orden de presentación.
    pub const ALL: [Self; 10] = [
        Self::Helvetica,
        Self::Times,
        Self::Courier,
        Self::OpenSans,
        Self::Montserrat,
        Self::Lora,
        Self::Roboto,
        Self::Poppins,
        Self::Merriweather,
        Self::JetBrainsMono,
    ];

    /// `true` cuando la familia se incrusta como TrueType `/FontFile2` desde `assets/fonts/`.
    #[must_use]
    pub const fn is_embedded(self) -> bool {
        !matches!(self, Self::Helvetica | Self::Times | Self::Courier)
    }

    /// `true` cuando la familia es serif.
    #[must_use]
    pub const fn is_serif(self) -> bool {
        matches!(self, Self::Times | Self::Lora | Self::Merriweather)
    }

    /// `true` cuando la familia es monoespaciada.
    #[must_use]
    pub const fn is_monospace(self) -> bool {
        matches!(self, Self::Courier | Self::JetBrainsMono)
    }

    /// Nombre `BaseFont` PDF (estándar Base-14 o PostScript para las OFL integradas).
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
            (Self::OpenSans, false, false) => "OpenSans-Regular",
            (Self::OpenSans, true, false) => "OpenSans-Bold",
            (Self::OpenSans, false, true) => "OpenSans-Italic",
            (Self::OpenSans, true, true) => "OpenSans-BoldItalic",
            (Self::Montserrat, false, false) => "Montserrat-Regular",
            (Self::Montserrat, true, false) => "Montserrat-Bold",
            (Self::Montserrat, false, true) => "Montserrat-Italic",
            (Self::Montserrat, true, true) => "Montserrat-BoldItalic",
            (Self::Lora, false, false) => "Lora-Regular",
            (Self::Lora, true, false) => "Lora-Bold",
            (Self::Lora, false, true) => "Lora-Italic",
            (Self::Lora, true, true) => "Lora-BoldItalic",
            (Self::Roboto, false, false) => "Roboto-Regular",
            (Self::Roboto, true, false) => "Roboto-Bold",
            (Self::Roboto, false, true) => "Roboto-Italic",
            (Self::Roboto, true, true) => "Roboto-BoldItalic",
            (Self::Poppins, false, false) => "Poppins-Regular",
            (Self::Poppins, true, false) => "Poppins-Bold",
            (Self::Poppins, false, true) => "Poppins-Italic",
            (Self::Poppins, true, true) => "Poppins-BoldItalic",
            (Self::Merriweather, false, false) => "Merriweather-Regular",
            (Self::Merriweather, true, false) => "Merriweather-Bold",
            (Self::Merriweather, false, true) => "Merriweather-Italic",
            (Self::Merriweather, true, true) => "Merriweather-BoldItalic",
            (Self::JetBrainsMono, false, false) => "JetBrainsMono-Regular",
            (Self::JetBrainsMono, true, false) => "JetBrainsMono-Bold",
            (Self::JetBrainsMono, false, true) => "JetBrainsMono-Italic",
            (Self::JetBrainsMono, true, true) => "JetBrainsMono-BoldItalic",
        }
    }

    /// Etiqueta corta para la barra de estilo.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Helvetica => "Helvetica",
            Self::Times => "Times",
            Self::Courier => "Courier",
            Self::OpenSans => "Open Sans",
            Self::Montserrat => "Montserrat",
            Self::Lora => "Lora",
            Self::Roboto => "Roboto",
            Self::Poppins => "Poppins",
            Self::Merriweather => "Merriweather",
            Self::JetBrainsMono => "JetBrains Mono",
        }
    }

    /// Avanza a la siguiente familia disponible.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Helvetica => Self::Times,
            Self::Times => Self::Courier,
            Self::Courier => Self::OpenSans,
            Self::OpenSans => Self::Montserrat,
            Self::Montserrat => Self::Lora,
            Self::Lora => Self::Roboto,
            Self::Roboto => Self::Poppins,
            Self::Poppins => Self::Merriweather,
            Self::Merriweather => Self::JetBrainsMono,
            Self::JetBrainsMono => Self::Helvetica,
        }
    }
}

/// Alineación horizontal de un cuadro o párrafo de texto editable.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PdfTextAlign {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

impl PdfTextAlign {
    /// Etiqueta corta para la cinta de edición.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Left => "Izq.",
            Self::Center => "Centro",
            Self::Right => "Der.",
            Self::Justify => "Just.",
        }
    }
}

/// Estilo de lista simple (prefijo textual) aplicable a líneas de un cuadro editable.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PdfListKind {
    Bullets,
    Numbers,
}

/// Posición vertical de un tramo de texto (normal, superíndice o subíndice).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PdfTextScript {
    #[default]
    Normal,
    Superscript,
    Subscript,
}

impl PdfTextScript {
    /// Factor de escala del tamaño de fuente respecto al texto base.
    #[must_use]
    pub const fn size_scale(self) -> f32 {
        match self {
            Self::Normal => 1.0,
            Self::Superscript | Self::Subscript => 0.62,
        }
    }

    /// Desplazamiento vertical de la línea base en múltiplos de `font_size` (positivo hacia abajo).
    #[must_use]
    pub const fn baseline_offset_em(self) -> f32 {
        match self {
            Self::Normal => 0.0,
            Self::Superscript => -0.34,
            Self::Subscript => 0.16,
        }
    }
}

/// Estilo inline de un tramo de texto dentro de un párrafo editable.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TextSpanStyle {
    pub family: PdfFontFamily,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub script: PdfTextScript,
    pub color: PdfColor,
}

impl TextSpanStyle {
    #[must_use]
    pub const fn new(family: PdfFontFamily, bold: bool, italic: bool, color: PdfColor) -> Self {
        Self {
            family,
            bold,
            italic,
            underline: false,
            strikethrough: false,
            script: PdfTextScript::Normal,
            color,
        }
    }

    /// Devuelve una copia con los indicadores de subrayado y tachado indicados.
    #[must_use]
    pub const fn with_decoration(mut self, underline: bool, strikethrough: bool) -> Self {
        self.underline = underline;
        self.strikethrough = strikethrough;
        self
    }

    /// Devuelve una copia con la posición vertical (`Normal`, `Superscript`, `Subscript`).
    #[must_use]
    pub const fn with_script(mut self, script: PdfTextScript) -> Self {
        self.script = script;
        self
    }

    fn from_char_style(style: crate::TextStyle) -> Self {
        let family = if style.is_monospace {
            PdfFontFamily::Courier
        } else if style.is_serif {
            PdfFontFamily::Times
        } else {
            PdfFontFamily::Helvetica
        };
        let color = PdfColor::rgba(
            f32::from(style.color[0]) / 255.0,
            f32::from(style.color[1]) / 255.0,
            f32::from(style.color[2]) / 255.0,
            1.0,
        );
        Self {
            family,
            bold: style.is_bold,
            italic: style.is_italic,
            underline: false,
            strikethrough: false,
            script: PdfTextScript::Normal,
            color,
        }
    }
}

/// Tramo contiguo de texto que comparte el mismo estilo inline.
#[derive(Clone, PartialEq, Debug)]
pub struct TextSpan {
    pub text: String,
    pub style: TextSpanStyle,
}

/// Bloque de párrafo detectado automáticamente desde la capa de texto de una página.
#[derive(Clone, PartialEq, Debug)]
pub struct EditableTextBlock {
    pub page: usize,
    pub rect: PdfRect,
    pub text: String,
    /// Tramos con estilos mezclados (negrita, cursiva, color, familia). Vacío si todo el bloque es uniforme.
    pub spans: Vec<TextSpan>,
    pub font_size: f32,
    pub line_height: f32,
    pub first_line_indent: f32,
    pub align: PdfTextAlign,
    pub family: PdfFontFamily,
    pub bold: bool,
    pub italic: bool,
    pub color: PdfColor,
    /// Fuente del sistema coincidente con la original del PDF para evitar salto visual al editar.
    pub font_hint: Option<crate::SystemFontHint>,
}

/// Cuadro de texto editable (párrafo PDF reemplazado o texto añadido con reflow).
#[derive(Clone, PartialEq, Debug)]
pub struct TextBoxEdit {
    /// Índice de página, base 0.
    pub page: usize,
    /// Si existe, área original que se cubre en `bg_color` (deja el papel limpio al mover).
    pub original_rect: Option<PdfRect>,
    /// Color de cubierta para `original_rect`.
    pub bg_color: PdfColor,
    /// Rectángulo actual del cuadro en puntos PDF (origen arriba-izquierda).
    pub rect: PdfRect,
    /// Contenido editable (acepta saltos manuales `\n` y reflow automático por ancho).
    pub text: String,
    /// Tramos de estilo inline (vacío cuando todo el cuadro comparte estilo uniforme).
    pub spans: Vec<TextSpan>,
    /// Tamaño de fuente en puntos.
    pub font_size: f32,
    /// Multiplicador de interlineado (p. ej. `1.25` o `1.55`).
    pub line_height: f32,
    /// Sangría de primera línea en puntos PDF.
    pub first_line_indent: f32,
    /// Alineación horizontal de cada línea ajustada.
    pub align: PdfTextAlign,
    pub color: PdfColor,
    pub family: PdfFontFamily,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    /// Posición vertical cuando todo el cuadro comparte superíndice/subíndice.
    pub script: PdfTextScript,
    /// Espaciado extra entre caracteres (tracking `Tc`) en puntos PDF.
    pub letter_spacing: f32,
    /// Fuente del sistema usada en el editor mientras `preserve_original_font` esté activo.
    pub font_hint: Option<crate::SystemFontHint>,
    /// Intenta reutilizar la fuente original exacta del PDF al reemplazar glifos
    /// (se desactiva si el usuario cambia familia, negrita o cursiva en la cinta).
    pub preserve_original_font: bool,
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
    /// Cuadro de texto editable con ajuste de línea (*word-wrap*), alineación e interlineado.
    TextBox(TextBoxEdit),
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
    /// Mueve, redimensiona, rota, voltea o reemplaza sin pérdida una imagen `XObject` existente.
    TransformImage {
        /// Índice de página, base 0.
        page: usize,
        /// Caja original de la imagen en puntos PDF (origen arriba-izquierda).
        original_rect: PdfRect,
        /// Caja destino deseada en puntos PDF (origen arriba-izquierda).
        rect: PdfRect,
        /// Giros de 90° en sentido horario (`0..=3`).
        quarter_turns: u8,
        /// Espejo horizontal en pantalla (aplicado tras rotar).
        flip_x: bool,
        /// Espejo vertical en pantalla (aplicado tras rotar).
        flip_y: bool,
        /// Imagen RGBA8 opcional que reemplaza al `XObject` original sin tocar texto solapado.
        replacement: Option<Box<ReplacementImage>>,
    },
    /// Resaltado estándar PDF (`/Annot /Subtype /Highlight`).
    Highlight {
        /// Índice de página, base 0.
        page: usize,
        /// Rectángulos a resaltar en puntos PDF (origen arriba-izquierda).
        rects: Vec<PdfRect>,
        /// Color RGB del resaltado.
        color: PdfColor,
    },
    /// Nota adhesiva estándar PDF (`/Annot /Subtype /Text`).
    StickyNote {
        /// Índice de página, base 0.
        page: usize,
        /// Rectángulo del icono de nota en puntos PDF (origen arriba-izquierda).
        rect: PdfRect,
        /// Texto de la nota en Unicode (se codifica en UTF-16BE con BOM).
        contents: String,
        /// Color RGB de la anotación.
        color: PdfColor,
    },
}

/// Píxeles RGBA8 sin premultiplicar usados para reemplazar una imagen existente del PDF.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplacementImage {
    /// Píxeles RGBA8 (`pixel_width * pixel_height * 4`).
    pub pixels: Vec<u8>,
    /// Ancho en píxeles.
    pub pixel_width: u32,
    /// Alto en píxeles.
    pub pixel_height: u32,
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

#[inline]
fn finite_clamp(value: f32, fallback: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

/// Agrupa los glifos de `page_text` en bloques de párrafo editables (líneas y párrafos).
#[must_use]
pub fn group_page_text_blocks(page: usize, page_text: &crate::PageText) -> Vec<EditableTextBlock> {
    struct RawLine {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        height: f32,
        text: String,
        styles: Vec<crate::TextStyle>,
        char_styles: Vec<TextSpanStyle>,
    }

    let mut lines: Vec<RawLine> = Vec::new();
    let mut current: Option<RawLine> = None;

    for ch in &page_text.chars {
        if ch.ch == '\r' {
            continue;
        }
        if ch.ch == '\n' {
            if let Some(line) = current.take()
                && !line.text.trim().is_empty()
            {
                lines.push(line);
            }
            continue;
        }
        if !ch.x.is_finite() || !ch.y.is_finite() || !ch.width.is_finite() || !ch.height.is_finite()
        {
            continue;
        }
        let ch_h = ch.height.clamp(4.0, 200.0);
        let ch_x0 = ch.x;
        let ch_x1 = ch.x + ch.width.clamp(0.0, 20_000.0);
        let ch_y0 = ch.y;
        let ch_y1 = ch.y + ch_h;

        let starts_new_line = current.as_ref().is_some_and(|line| {
            let ref_h = line.height.max(ch_h);
            let vertical_break = (ch_y0 - line.y0).abs() > ref_h * 0.65;
            let column_gap = ch_x0 - line.x1 > ref_h * 1.8 && !ch.ch.is_whitespace();
            let backtrack = ch_x1 < line.x0 - ref_h * 1.5;
            vertical_break || column_gap || backtrack
        });

        if starts_new_line
            && let Some(line) = current.take()
            && !line.text.trim().is_empty()
        {
            lines.push(line);
        }

        if let Some(line) = &mut current {
            // Añade espacio implícito si hay separación de palabra sin carácter `' '`.
            let gap = ch_x0 - line.x1;
            let ref_h = line.height.max(ch_h);
            let span_style = TextSpanStyle::from_char_style(ch.style);
            if !ch.ch.is_whitespace()
                && !line.text.ends_with(' ')
                && gap > ref_h * 0.16
                && ch.width > 0.0
            {
                line.text.push(' ');
                let space_style = line.char_styles.last().copied().unwrap_or(span_style);
                line.char_styles.push(space_style);
            }
            line.text.push(ch.ch);
            line.char_styles.push(span_style);
            if !ch.ch.is_whitespace() {
                line.styles.push(ch.style);
            }
            if ch.width > 0.0 {
                line.x0 = line.x0.min(ch_x0);
                line.x1 = line.x1.max(ch_x1);
            }
            line.y0 = line.y0.min(ch_y0);
            line.y1 = line.y1.max(ch_y1);
            line.height = line.height.max(ch_h);
        } else if !ch.ch.is_whitespace() {
            current = Some(RawLine {
                x0: ch_x0,
                y0: ch_y0,
                x1: ch_x1,
                y1: ch_y1,
                height: ch_h,
                text: ch.ch.to_string(),
                styles: vec![ch.style],
                char_styles: vec![TextSpanStyle::from_char_style(ch.style)],
            });
        }
    }
    if let Some(line) = current
        && !line.text.trim().is_empty()
    {
        lines.push(line);
    }

    if lines.is_empty() {
        return Vec::new();
    }

    // Etapa 2: ordenar por fila visual (y_center, x0) y coser fragmentos de la
    // misma línea física (p. ej. corridas separadas por '\n', orden de flujo PDF
    // desordenado o espaciado justificado).
    lines.sort_by(|a, b| {
        let ay = (a.y0 + a.y1) * 0.5;
        let by = (b.y0 + b.y1) * 0.5;
        ay.total_cmp(&by).then_with(|| a.x0.total_cmp(&b.x0))
    });
    let mut rows: Vec<Vec<RawLine>> = Vec::new();
    for line in lines {
        let line_yc = (line.y0 + line.y1) * 0.5;
        let same_row = rows.last().is_some_and(|row| {
            let row_yc = row
                .iter()
                .map(|item| (item.y0 + item.y1) * 0.5)
                .sum::<f32>()
                / row.len() as f32;
            let row_h = row.iter().map(|item| item.height).fold(4.0_f32, f32::max);
            let ref_h = row_h.max(line.height);
            (line_yc - row_yc).abs() <= ref_h * 0.45
        });
        if same_row && let Some(row) = rows.last_mut() {
            row.push(line);
        } else {
            rows.push(vec![line]);
        }
    }

    let mut visual_lines: Vec<RawLine> = Vec::with_capacity(rows.len());
    for mut row in rows {
        row.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        let mut iter = row.into_iter();
        let Some(mut acc) = iter.next() else {
            continue;
        };
        for next in iter {
            let max_h = acc.height.max(next.height).max(4.0);
            let min_h = acc.height.min(next.height).max(4.0);
            let size_similar = max_h / min_h <= 1.35;
            let gap = next.x0 - acc.x1;
            // Mantiene separadas columnas de tabla (p. ej. hueco > 1.8 * h).
            let same_line_gap = gap >= -max_h * 0.5 && gap <= max_h * 1.8;
            if size_similar && same_line_gap {
                let left_trimmed = next.text.trim_start();
                let acc_trimmed = acc.text.trim_end();
                let needs_space = gap > max_h * 0.16
                    && !acc_trimmed.is_empty()
                    && !left_trimmed.is_empty()
                    && !acc.text.ends_with(' ')
                    && !next.text.starts_with(' ');
                if needs_space {
                    acc.text.push(' ');
                    let space_style = acc
                        .char_styles
                        .last()
                        .or_else(|| next.char_styles.first())
                        .copied()
                        .unwrap_or(TextSpanStyle::new(
                            PdfFontFamily::Helvetica,
                            false,
                            false,
                            PdfColor::black(),
                        ));
                    acc.char_styles.push(space_style);
                }
                acc.text.push_str(&next.text);
                acc.char_styles.extend(next.char_styles);
                acc.x0 = acc.x0.min(next.x0);
                acc.x1 = acc.x1.max(next.x1);
                acc.y0 = acc.y0.min(next.y0);
                acc.y1 = acc.y1.max(next.y1);
                acc.height = acc.height.max(next.height);
                acc.styles.extend(next.styles);
            } else {
                if !acc.text.trim().is_empty() {
                    visual_lines.push(acc);
                }
                acc = next;
            }
        }
        if !acc.text.trim().is_empty() {
            visual_lines.push(acc);
        }
    }

    let mut blocks: Vec<EditableTextBlock> = Vec::new();
    let mut group: Vec<RawLine> = Vec::new();

    let flush_group = |group: &mut Vec<RawLine>, blocks: &mut Vec<EditableTextBlock>| {
        if group.is_empty() {
            return;
        }
        let mut x0 = f32::INFINITY;
        let mut y0 = f32::INFINITY;
        let mut x1 = f32::NEG_INFINITY;
        let mut y1 = f32::NEG_INFINITY;
        let mut heights = Vec::with_capacity(group.len());
        let mut real_sizes = Vec::new();
        let mut mono_votes = 0_usize;
        let mut serif_votes = 0_usize;
        let mut bold_votes = 0_usize;
        let mut italic_votes = 0_usize;
        let mut total_styles = 0_usize;
        let mut hint_votes = [0_usize; crate::SystemFontHint::ALL.len()];
        let mut first_color = [0_u8, 0, 0];
        let mut has_color = false;
        let mut text = String::new();
        let mut char_styles: Vec<TextSpanStyle> = Vec::new();
        for (idx, line) in group.iter().enumerate() {
            x0 = x0.min(line.x0);
            y0 = y0.min(line.y0);
            x1 = x1.max(line.x1);
            y1 = y1.max(line.y1);
            heights.push(line.height);
            for st in &line.styles {
                total_styles += 1;
                if st.font_size.is_finite() && st.font_size > 1.0 {
                    real_sizes.push(st.font_size);
                }
                if st.is_monospace {
                    mono_votes += 1;
                }
                if st.is_serif {
                    serif_votes += 1;
                }
                if st.is_bold {
                    bold_votes += 1;
                }
                if st.is_italic {
                    italic_votes += 1;
                }
                if let Some(hint) = st.font_hint {
                    hint_votes[hint.index()] += 1;
                }
                if !has_color {
                    first_color = st.color;
                    has_color = true;
                }
            }
            let lead_ws = line.text.chars().take_while(|c| c.is_whitespace()).count();
            let trimmed = line.text.trim();
            let trimmed_len = trimmed.chars().count();
            if idx > 0 && !text.is_empty() {
                if text.ends_with('-') && !text.ends_with(" -") {
                    text.pop();
                    char_styles.pop();
                } else {
                    text.push(' ');
                    let space_style = char_styles
                        .last()
                        .copied()
                        .or_else(|| line.char_styles.get(lead_ws).copied())
                        .unwrap_or(TextSpanStyle::new(
                            PdfFontFamily::Helvetica,
                            false,
                            false,
                            PdfColor::black(),
                        ));
                    char_styles.push(space_style);
                }
            }
            text.push_str(trimmed);
            if line.char_styles.len() >= lead_ws + trimmed_len {
                char_styles.extend_from_slice(&line.char_styles[lead_ws..lead_ws + trimmed_len]);
            }
        }
        if !x0.is_finite() || !y0.is_finite() || !x1.is_finite() || !y1.is_finite() {
            group.clear();
            return;
        }
        heights.sort_by(f32::total_cmp);
        let median_h = finite_clamp(heights[heights.len() / 2], 11.0, 6.0, 200.0);
        let font_size = if !real_sizes.is_empty() {
            real_sizes.sort_by(f32::total_cmp);
            finite_clamp(real_sizes[real_sizes.len() / 2], 11.0, 6.0, 72.0)
        } else {
            finite_clamp(median_h * 0.92, 11.0, 6.0, 72.0)
        };
        let half = total_styles / 2;
        let family = if mono_votes > half {
            PdfFontFamily::Courier
        } else if serif_votes > half {
            PdfFontFamily::Times
        } else {
            PdfFontFamily::Helvetica
        };
        let bold = bold_votes > half && total_styles > 0;
        let italic = italic_votes > half && total_styles > 0;
        let font_hint = hint_votes
            .iter()
            .enumerate()
            .filter(|(_, votes)| **votes > half && total_styles > 0)
            .max_by_key(|(_, votes)| **votes)
            .map(|(idx, _)| crate::SystemFontHint::ALL[idx]);
        let color = PdfColor::rgba(
            f32::from(first_color[0]) / 255.0,
            f32::from(first_color[1]) / 255.0,
            f32::from(first_color[2]) / 255.0,
            1.0,
        );
        let line_height = if group.len() >= 2 {
            let mut steps: Vec<f32> = group
                .windows(2)
                .map(|w| (w[1].y0 - w[0].y0).max(font_size * 1.05))
                .collect();
            steps.sort_by(f32::total_cmp);
            finite_clamp(steps[steps.len() / 2] / font_size, 1.28, 1.1, 2.0)
        } else {
            1.28
        };
        let left_gap = group[0].x0 - x0;
        let right_gap = x1 - group[0].x1;
        let align = if group.len() >= 2 {
            let min_x0 = group.iter().map(|l| l.x0).fold(f32::INFINITY, f32::min);
            let max_x0 = group.iter().map(|l| l.x0).fold(f32::NEG_INFINITY, f32::max);
            if max_x0 - min_x0 > font_size * 0.6 {
                let block_cx = (x0 + x1) * 0.5;
                let all_centered = group
                    .iter()
                    .all(|l| ((l.x0 + l.x1) * 0.5 - block_cx).abs() <= font_size * 0.6);
                let all_right = group.iter().all(|l| (x1 - l.x1).abs() <= font_size * 0.45);
                if all_centered {
                    PdfTextAlign::Center
                } else if all_right {
                    PdfTextAlign::Right
                } else {
                    PdfTextAlign::Left
                }
            } else {
                PdfTextAlign::Left
            }
        } else {
            PdfTextAlign::Left
        };
        // En títulos centrados de varias líneas la primera línea más corta queda
        // desplazada simétricamente respecto a ambos bordes: no es una sangría.
        let is_centered_lead =
            group.len() >= 2 && left_gap > 4.0 && (left_gap - right_gap).abs() <= font_size * 0.5;
        let first_line_indent = if align != PdfTextAlign::Left || is_centered_lead {
            0.0
        } else {
            finite_clamp(left_gap, 0.0, 0.0, 48.0)
        };
        let width = finite_clamp(x1 - x0, 28.0, 28.0, 20_000.0);
        let height = finite_clamp(y1 - y0, font_size * 1.2, font_size * 1.2, 20_000.0);
        let spans = build_mixed_spans(&text, &char_styles);
        blocks.push(EditableTextBlock {
            page,
            rect: PdfRect::new(x0, y0, width, height),
            text,
            spans,
            font_size,
            line_height,
            first_line_indent,
            align,
            family,
            bold,
            italic,
            color,
            font_hint,
        });
        group.clear();
    };

    // Etapa 3: agrupar líneas visuales consecutivas en párrafos usando los
    // márgenes, el interlineado y la compatibilidad tipográfica dominante.
    let line_style_summary = |styles: &[crate::TextStyle]| {
        let mut sizes: Vec<f32> = styles
            .iter()
            .filter_map(|s| (s.font_size.is_finite() && s.font_size > 1.0).then_some(s.font_size))
            .collect();
        sizes.sort_by(f32::total_cmp);
        let median_fs = (!sizes.is_empty()).then(|| sizes[sizes.len() / 2]);
        let total = styles.len();
        let bold = styles.iter().filter(|s| s.is_bold).count();
        let italic = styles.iter().filter(|s| s.is_italic).count();
        let mono = styles.iter().filter(|s| s.is_monospace).count();
        let serif = styles.iter().filter(|s| s.is_serif).count();
        let family = if total > 0 && mono * 2 > total {
            PdfFontFamily::Courier
        } else if total > 0 && serif * 2 > total {
            PdfFontFamily::Times
        } else {
            PdfFontFamily::Helvetica
        };
        (median_fs, bold, italic, total, family)
    };
    let styles_conflict = |prev_s: &[crate::TextStyle], next_s: &[crate::TextStyle]| -> bool {
        let (p_fs, p_bold, p_italic, p_total, p_fam) = line_style_summary(prev_s);
        let (n_fs, n_bold, n_italic, n_total, n_fam) = line_style_summary(next_s);
        if p_total == 0 || n_total == 0 {
            return false;
        }
        if let (Some(a), Some(b)) = (p_fs, n_fs)
            && a.max(b) / a.min(b).max(1.0) > 1.12
        {
            return true;
        }
        if p_fam != n_fam {
            return true;
        }
        let strongly_differs = |a: usize, at: usize, b: usize, bt: usize| {
            (a * 4 >= at * 3 && b * 4 <= bt) || (b * 4 >= bt * 3 && a * 4 <= at)
        };
        strongly_differs(p_bold, p_total, n_bold, n_total)
            || strongly_differs(p_italic, p_total, n_italic, n_total)
    };

    for line in visual_lines {
        let should_merge = group.last().is_some_and(|prev| {
            let max_h = prev.height.max(line.height).max(4.0);
            let min_h = prev.height.min(line.height).max(4.0);
            let height_similar = max_h / min_h <= 1.25;
            let style_compatible = !styles_conflict(&prev.styles, &line.styles);
            let gap = line.y0 - prev.y1;
            let close_vertically = gap >= -max_h * 0.35 && gap <= max_h * 1.15;
            let group_x0 = group.iter().map(|l| l.x0).fold(f32::INFINITY, f32::min);
            let group_x1 = group.iter().map(|l| l.x1).fold(f32::NEG_INFINITY, f32::max);
            let group_cx = (group_x0 + group_x1) * 0.5;
            let horiz_overlap =
                line.x0 <= group_x1 + max_h * 2.0 && group_x0 <= line.x1 + max_h * 2.0;
            let left_aligned = (line.x0 - group_x0).abs() <= max_h * 3.5;
            let group_center_aligned = group
                .iter()
                .all(|l| (((l.x0 + l.x1) * 0.5) - group_cx).abs() <= max_h * 0.8);
            let center_aligned = group_center_aligned
                && (((line.x0 + line.x1) * 0.5) - group_cx).abs() <= max_h * 0.8;
            let group_right_aligned = group.iter().all(|l| (group_x1 - l.x1).abs() <= max_h * 0.8);
            let right_aligned = group_right_aligned && (line.x1 - group_x1).abs() <= max_h * 0.8;

            // Si el párrafo ya estableció un interlineado y este salto es
            // claramente mayor, empieza un párrafo nuevo.
            let extra_para_gap = if group.len() >= 2 {
                let mut gaps: Vec<f32> = group
                    .windows(2)
                    .map(|w| (w[1].y0 - w[0].y1).max(0.0))
                    .collect();
                gaps.sort_by(f32::total_cmp);
                let typical_gap = gaps[gaps.len() / 2];
                gap > typical_gap + max_h * 0.45 && gap > max_h * 0.45
            } else {
                false
            };
            // En tipografía editorial clásica, una nueva sangría tras una línea
            // alineada al margen izquierdo indica otro párrafo aunque no haya hueco extra.
            let new_indented_para = group.len() >= 2
                && !center_aligned
                && !right_aligned
                && (prev.x0 - group_x0).abs() <= max_h * 0.4
                && line.x0 - group_x0 > max_h * 0.6;

            height_similar
                && style_compatible
                && close_vertically
                && horiz_overlap
                && !extra_para_gap
                && !new_indented_para
                && (left_aligned || center_aligned || right_aligned)
        });
        if !should_merge {
            flush_group(&mut group, &mut blocks);
        }
        group.push(line);
    }
    flush_group(&mut group, &mut blocks);

    blocks
}

/// Ancho estimado de una cadena en puntos PDF según métricas AFM Base-14
/// (`Helvetica`/`Times`/`Courier`), para que `wrap_text_lines` coincida con
/// el ancho real de `Arial`/`Helvetica` en pantalla y al escribir el PDF.
// Anchos métricos exactos (en milésimas de em) de Arial / Arial Bold /
// Times New Roman / Times New Roman Bold (compatibles 1:1 con Adobe Base-14
// Helvetica y Times usados por PDFium en Windows) para U+0020..=U+007E.
const HELVETICA_W: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667,
    611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500,
    222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];
const HELVETICA_BOLD_W: [u16; 95] = [
    278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 333, 333, 584, 584, 584, 611, 975, 722, 722, 722, 722, 667,
    611, 778, 722, 278, 556, 722, 611, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 333, 278, 333, 584, 556, 333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556,
    278, 889, 611, 611, 611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, 389, 280, 389, 584,
];
const TIMES_W: [u16; 95] = [
    250, 333, 408, 500, 500, 833, 778, 180, 333, 333, 500, 564, 250, 333, 250, 278, 500, 500, 500,
    500, 500, 500, 500, 500, 500, 500, 278, 278, 564, 564, 564, 444, 921, 722, 667, 667, 722, 611,
    556, 722, 722, 333, 389, 722, 611, 889, 722, 722, 556, 722, 667, 556, 611, 722, 722, 944, 722,
    722, 611, 333, 278, 333, 469, 500, 333, 444, 500, 444, 500, 444, 333, 500, 500, 278, 278, 500,
    278, 778, 500, 500, 500, 500, 333, 389, 278, 500, 500, 722, 500, 500, 444, 480, 200, 480, 541,
];
const TIMES_BOLD_W: [u16; 95] = [
    250, 333, 555, 500, 500, 1000, 833, 278, 333, 333, 500, 570, 250, 333, 250, 278, 500, 500, 500,
    500, 500, 500, 500, 500, 500, 500, 333, 333, 570, 570, 570, 500, 930, 722, 667, 722, 722, 667,
    611, 778, 778, 389, 500, 778, 667, 944, 722, 778, 611, 778, 722, 556, 667, 722, 722, 1000, 722,
    722, 667, 333, 278, 333, 581, 500, 333, 500, 556, 444, 556, 444, 333, 500, 556, 278, 333, 556,
    278, 833, 556, 500, 556, 556, 444, 389, 333, 556, 500, 722, 500, 500, 444, 394, 220, 394, 520,
];

fn char_width_em(ch: char, family: PdfFontFamily, bold: bool) -> f32 {
    if family.is_embedded()
        && let (Some(bytes), Some(metrics)) = (
            crate::fonts::embedded_font_bytes(family, bold, false),
            crate::fonts::embedded_font_metrics(family, bold, false),
        )
    {
        return metrics.char_width_em(ch, bytes);
    }
    if matches!(family, PdfFontFamily::Courier) {
        return 0.600;
    }
    let ch_norm = if ch == '\u{00a0}' { ' ' } else { ch };
    if (' '..='~').contains(&ch_norm) {
        let idx = (ch_norm as usize) - 0x20;
        let table = match (family, bold) {
            (PdfFontFamily::Helvetica, false) => &HELVETICA_W,
            (PdfFontFamily::Helvetica, true) => &HELVETICA_BOLD_W,
            (PdfFontFamily::Times, false) => &TIMES_W,
            (PdfFontFamily::Times, true) => &TIMES_BOLD_W,
            _ => &HELVETICA_W,
        };
        return f32::from(table[idx]) * 0.001;
    }
    let units: u16 = match (family, bold, ch) {
        (_, _, '—' | '…') => 1000,
        (PdfFontFamily::Helvetica, _, '–') => 556,
        (PdfFontFamily::Times, _, '–') => 500,
        (PdfFontFamily::Helvetica, _, '•') => 350,
        (PdfFontFamily::Times, _, '•') => 350,
        (_, _, '°') => 400,
        (_, _, '¡' | '·') => 333,
        (PdfFontFamily::Helvetica, _, '«' | '»' | '€') => 556,
        (PdfFontFamily::Times, _, '«' | '»' | '€') => 500,
        (PdfFontFamily::Helvetica, _, '¿') => 611,
        (PdfFontFamily::Times, false, '¿') => 444,
        (PdfFontFamily::Times, true, '¿') => 500,
        (PdfFontFamily::Helvetica, false, '‘' | '’') => 222,
        (PdfFontFamily::Helvetica, true, '‘' | '’') => 278,
        (PdfFontFamily::Times, _, '‘' | '’') => 333,
        (PdfFontFamily::Helvetica, false, '“' | '”') => 333,
        (PdfFontFamily::Helvetica, true, '“' | '”') => 500,
        (PdfFontFamily::Times, false, '“' | '”') => 444,
        (PdfFontFamily::Times, true, '“' | '”') => 500,
        // Letras latinas acentuadas: mismo avance que su letra base en Arial/Times.
        (
            _,
            _,
            'Á' | 'À' | 'Â' | 'Ä' | 'Ç' | 'É' | 'È' | 'Ê' | 'Ë' | 'Í' | 'Ì' | 'Î' | 'Ï' | 'Ñ' | 'Ó'
            | 'Ò' | 'Ô' | 'Ö' | 'Ú' | 'Ù' | 'Û' | 'Ü' | 'á' | 'à' | 'â' | 'ä' | 'ç' | 'é' | 'è'
            | 'ê' | 'ë' | 'í' | 'ì' | 'î' | 'ï' | 'ñ' | 'ó' | 'ò' | 'ô' | 'ö' | 'ú' | 'ù' | 'û'
            | 'ü',
        ) => {
            let base = match ch {
                'Á' | 'À' | 'Â' | 'Ä' => 'A',
                'Ç' => 'C',
                'É' | 'È' | 'Ê' | 'Ë' => 'E',
                'Í' | 'Ì' | 'Î' | 'Ï' => 'I',
                'Ñ' => 'N',
                'Ó' | 'Ò' | 'Ô' | 'Ö' => 'O',
                'Ú' | 'Ù' | 'Û' | 'Ü' => 'U',
                'á' | 'à' | 'â' | 'ä' => 'a',
                'ç' => 'c',
                'é' | 'è' | 'ê' | 'ë' => 'e',
                'í' | 'ì' | 'î' | 'ï' => 'i',
                'ñ' => 'n',
                'ó' | 'ò' | 'ô' | 'ö' => 'o',
                _ => 'u',
            };
            return char_width_em(base, family, bold);
        }
        (PdfFontFamily::Times, _, _) => 500,
        _ => 556,
    };
    f32::from(units) * 0.001
}

#[must_use]
pub fn estimate_text_width(text: &str, font_size: f32, family: PdfFontFamily, bold: bool) -> f32 {
    if !font_size.is_finite() || font_size <= 0.0 {
        return 0.0;
    }
    let total_em: f32 = text.chars().map(|ch| char_width_em(ch, family, bold)).sum();
    total_em * font_size
}

/// Estima el ancho de `text` en puntos PDF incluyendo espaciado extra entre caracteres (`Tc`).
#[must_use]
pub fn estimate_text_width_with_tracking(
    text: &str,
    font_size: f32,
    family: PdfFontFamily,
    bold: bool,
    letter_spacing: f32,
) -> f32 {
    let base = estimate_text_width(text, font_size, family, bold);
    if !letter_spacing.is_finite() || letter_spacing.abs() < 0.001 {
        return base;
    }
    let chars = text.chars().count();
    (base + (chars as f32) * letter_spacing).max(0.0)
}

/// Divide una palabra en fragmentos tras guiones internos (`"UNEFA-GUACARA"` →
/// `[("UNEFA-", false), ("GUACARA", true)]`) para emular el salto de línea de `egui`.
fn split_hyphen_word(word: &str) -> Vec<(&str, bool)> {
    let mut parts = Vec::new();
    let mut start = 0_usize;
    let chars: Vec<(usize, char)> = word.char_indices().collect();
    for i in 0..chars.len() {
        if chars[i].1 == '-'
            && i > 0
            && i + 1 < chars.len()
            && chars[i - 1].1.is_alphanumeric()
            && chars[i + 1].1.is_alphanumeric()
        {
            let end = chars[i + 1].0;
            parts.push((&word[start..end], start > 0));
            start = end;
        }
    }
    parts.push((&word[start..], start > 0));
    parts
}

/// Divide una palabra con estilos por carácter en fragmentos tras guiones internos.
fn split_styled_hyphen_word(
    word: &[char],
    styles: &[TextSpanStyle],
) -> Vec<(String, Vec<TextSpanStyle>, bool)> {
    let mut parts = Vec::new();
    let mut start = 0_usize;
    for i in 0..word.len() {
        if word[i] == '-'
            && i > 0
            && i + 1 < word.len()
            && word[i - 1].is_alphanumeric()
            && word[i + 1].is_alphanumeric()
        {
            let end = i + 1;
            parts.push((
                word[start..end].iter().collect(),
                styles[start..end].to_vec(),
                start > 0,
            ));
            start = end;
        }
    }
    parts.push((
        word[start..].iter().collect(),
        styles[start..].to_vec(),
        start > 0,
    ));
    parts
}

/// Alterna prefijos simples de viñetas (`• `) o numeración (`1. `) en las líneas no vacías.
#[must_use]
pub fn toggle_list_prefix(text: &str, kind: PdfListKind) -> String {
    fn strip_number_prefix(line: &str) -> Option<&str> {
        let digits = line.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 && line.as_bytes().get(digits..digits + 2) == Some(b". ") {
            Some(&line[digits + 2..])
        } else {
            None
        }
    }

    fn strip_any_list_prefix(line: &str) -> &str {
        if let Some(rest) = line.strip_prefix("• ") {
            rest
        } else if let Some(rest) = strip_number_prefix(line) {
            rest
        } else {
            line
        }
    }

    let lines: Vec<&str> = text.split('\n').collect();
    let non_empty: Vec<&&str> = lines.iter().filter(|l| !l.trim().is_empty()).collect();
    let all_have_target = !non_empty.is_empty()
        && non_empty.iter().all(|l| match kind {
            PdfListKind::Bullets => l.starts_with("• "),
            PdfListKind::Numbers => strip_number_prefix(l).is_some(),
        });

    let mut index = 0_usize;
    let out: Vec<String> = lines
        .into_iter()
        .map(|line| {
            if line.trim().is_empty() {
                return line.to_owned();
            }
            if all_have_target {
                return match kind {
                    PdfListKind::Bullets => line.strip_prefix("• ").unwrap_or(line).to_owned(),
                    PdfListKind::Numbers => strip_number_prefix(line).unwrap_or(line).to_owned(),
                };
            }
            index += 1;
            let body = strip_any_list_prefix(line);
            match kind {
                PdfListKind::Bullets => format!("• {body}"),
                PdfListKind::Numbers => format!("{index}. {body}"),
            }
        })
        .collect();
    out.join("\n")
}

/// Ajusta `text` en líneas visuales para que quepa en `max_width` puntos PDF.
#[must_use]
pub fn wrap_text_lines(
    text: &str,
    max_width: f32,
    font_size: f32,
    family: PdfFontFamily,
    bold: bool,
    first_line_indent: f32,
) -> Vec<String> {
    wrap_text_lines_with_tracking(
        text,
        max_width,
        font_size,
        family,
        bold,
        first_line_indent,
        0.0,
    )
}

/// Ajusta `text` en líneas visuales teniendo en cuenta `letter_spacing` (`Tc`).
#[must_use]
pub fn wrap_text_lines_with_tracking(
    text: &str,
    max_width: f32,
    font_size: f32,
    family: PdfFontFamily,
    bold: bool,
    first_line_indent: f32,
    letter_spacing: f32,
) -> Vec<String> {
    let font_size = finite_clamp(font_size, 11.0, 1.0, 200.0);
    let first_line_indent = finite_clamp(first_line_indent, 0.0, 0.0, 500.0);
    let tracking = finite_clamp(letter_spacing, 0.0, -1.0, 10.0);
    let width_limit = finite_clamp(max_width, font_size * 1.5, font_size * 1.5, 20_000.0);
    let measure = |s: &str| estimate_text_width_with_tracking(s, font_size, family, bold, tracking);
    let mut result = Vec::new();
    let mut is_first_line = true;

    for raw_para in text.split('\n') {
        let trimmed = raw_para.trim_end();
        if trimmed.is_empty() {
            result.push(String::new());
            is_first_line = false;
            continue;
        }
        let mut line = String::new();
        for word in trimmed.split_whitespace() {
            for (part, after_hyphen) in split_hyphen_word(word) {
                let avail = if is_first_line {
                    (width_limit - first_line_indent.max(0.0)).max(font_size * 1.5)
                } else {
                    width_limit
                };
                let candidate = if line.is_empty() {
                    part.to_owned()
                } else if after_hyphen {
                    format!("{line}{part}")
                } else {
                    format!("{line} {part}")
                };
                if line.is_empty() || measure(&candidate) <= avail {
                    if line.is_empty() && measure(part) > avail {
                        // Si un solo fragmento excede el ancho del cuadro (p. ej. "AGUAFUERTENosé"),
                        // se parte por carácter igual que `egui` para no salirse del borde.
                        let mut chunk = String::new();
                        for ch in part.chars() {
                            let mut probe = chunk.clone();
                            probe.push(ch);
                            if !chunk.is_empty() && measure(&probe) > avail {
                                result.push(std::mem::take(&mut chunk));
                                is_first_line = false;
                            }
                            chunk.push(ch);
                        }
                        line = chunk;
                    } else {
                        line = candidate;
                    }
                } else {
                    result.push(std::mem::take(&mut line));
                    is_first_line = false;
                    let next_avail = width_limit;
                    if measure(part) > next_avail {
                        let mut chunk = String::new();
                        for ch in part.chars() {
                            let mut probe = chunk.clone();
                            probe.push(ch);
                            if !chunk.is_empty() && measure(&probe) > next_avail {
                                result.push(std::mem::take(&mut chunk));
                            }
                            chunk.push(ch);
                        }
                        line = chunk;
                    } else {
                        line.push_str(part);
                    }
                }
            }
        }
        if !line.is_empty() {
            result.push(line);
            is_first_line = false;
        }
    }

    if result.is_empty() {
        result.push(String::new());
    }
    result
}

/// Construye `Vec<TextSpan>` solo cuando los caracteres no-espacio presentan
/// al menos 2 estilos distintos (negrita, cursiva, familia o color).
fn build_mixed_spans(text: &str, char_styles: &[TextSpanStyle]) -> Vec<TextSpan> {
    if char_styles.len() != text.chars().count() {
        return Vec::new();
    }
    let mut non_ws_ref: Option<TextSpanStyle> = None;
    let mut has_mixed = false;
    for (ch, &st) in text.chars().zip(char_styles.iter()) {
        if ch.is_whitespace() {
            continue;
        }
        if let Some(first) = non_ws_ref {
            if first != st {
                has_mixed = true;
                break;
            }
        } else {
            non_ws_ref = Some(st);
        }
    }
    if !has_mixed {
        return Vec::new();
    }
    let mut spans: Vec<TextSpan> = Vec::new();
    for (ch, &style) in text.chars().zip(char_styles.iter()) {
        push_styled_char(&mut spans, ch, style);
    }
    spans
}

fn push_styled_char(spans: &mut Vec<TextSpan>, ch: char, style: TextSpanStyle) {
    if let Some(last) = spans.last_mut()
        && last.style == style
    {
        last.text.push(ch);
    } else {
        spans.push(TextSpan {
            text: ch.to_string(),
            style,
        });
    }
}

/// Actualiza `spans` tras una edición de texto conservando los estilos del
/// prefijo y sufijo sin modificar. Los caracteres nuevos heredan el estilo del
/// punto de inserción (o `fallback_style` si no hay contexto).
pub fn sync_text_spans(
    spans: &mut Vec<TextSpan>,
    old_text: &str,
    new_text: &str,
    fallback_style: TextSpanStyle,
) {
    if spans.is_empty() || old_text == new_text {
        return;
    }
    let mut old_styles: Vec<TextSpanStyle> = Vec::with_capacity(old_text.chars().count());
    for span in spans.iter() {
        for _ in span.text.chars() {
            old_styles.push(span.style);
        }
    }
    let old_chars: Vec<char> = old_text.chars().collect();
    if old_styles.len() != old_chars.len() {
        spans.clear();
        return;
    }
    let new_chars: Vec<char> = new_text.chars().collect();

    let mut prefix = 0_usize;
    let min_len = old_chars.len().min(new_chars.len());
    while prefix < min_len && old_chars[prefix] == new_chars[prefix] {
        prefix += 1;
    }
    let mut suffix = 0_usize;
    while suffix < (min_len - prefix)
        && old_chars[old_chars.len() - 1 - suffix] == new_chars[new_chars.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let old_tail_start = old_chars.len() - suffix;
    let new_mid_end = new_chars.len() - suffix;
    let insert_style = if old_tail_start > prefix {
        old_chars[prefix..old_tail_start]
            .iter()
            .zip(old_styles[prefix..old_tail_start].iter())
            .find_map(|(ch, &st)| (!ch.is_whitespace()).then_some(st))
            .unwrap_or(old_styles[prefix])
    } else if prefix > 0 {
        old_styles[prefix - 1]
    } else if let Some(&s) = old_styles.get(prefix) {
        s
    } else {
        fallback_style
    };

    let mut updated: Vec<TextSpan> = Vec::with_capacity(spans.len().saturating_add(2));
    for i in 0..prefix {
        push_styled_char(&mut updated, new_chars[i], old_styles[i]);
    }
    for &ch in &new_chars[prefix..new_mid_end] {
        push_styled_char(&mut updated, ch, insert_style);
    }
    for (offset, &ch) in new_chars[new_mid_end..].iter().enumerate() {
        push_styled_char(&mut updated, ch, old_styles[old_tail_start + offset]);
    }
    *spans = updated;
}

/// Devuelve el estilo efectivo del primer carácter no-espacio en `[char_start, char_end)`.
#[must_use]
pub fn style_at_char_range(
    spans: &[TextSpan],
    text: &str,
    default_style: TextSpanStyle,
    char_start: usize,
    char_end: usize,
) -> TextSpanStyle {
    let total = text.chars().count();
    let start = char_start.min(total);
    let end = char_end.min(total);
    if spans.is_empty() || start >= end {
        return default_style;
    }
    let mut char_styles: Vec<TextSpanStyle> = Vec::with_capacity(total);
    for span in spans {
        for _ in span.text.chars() {
            char_styles.push(span.style);
        }
    }
    if char_styles.len() != total {
        return default_style;
    }
    text.chars()
        .zip(char_styles.iter())
        .skip(start)
        .take(end - start)
        .find_map(|(ch, &st)| (!ch.is_whitespace()).then_some(st))
        .unwrap_or(char_styles[start])
}

/// Aplica `mutate` únicamente a los caracteres `[char_start, char_end)` de `text`.
///
/// Devuelve `Some(uniform_style)` si tras el cambio todos los caracteres visibles
/// comparten el mismo estilo (y `spans` queda vacío), o `None` si persisten tramos mixtos.
pub fn apply_style_to_char_range(
    spans: &mut Vec<TextSpan>,
    text: &str,
    default_style: TextSpanStyle,
    char_start: usize,
    char_end: usize,
    mut mutate: impl FnMut(&mut TextSpanStyle),
) -> Option<TextSpanStyle> {
    let total = text.chars().count();
    let start = char_start.min(total);
    let end = char_end.min(total);
    if start >= end {
        return None;
    }
    let mut char_styles: Vec<TextSpanStyle> = Vec::with_capacity(total);
    if !spans.is_empty() && spans.iter().map(|s| s.text.chars().count()).sum::<usize>() == total {
        for span in spans.iter() {
            for _ in span.text.chars() {
                char_styles.push(span.style);
            }
        }
    } else {
        char_styles.resize(total, default_style);
    }
    for st in &mut char_styles[start..end] {
        mutate(st);
    }
    let mixed = build_mixed_spans(text, &char_styles);
    if mixed.is_empty() {
        let uniform = text
            .chars()
            .zip(char_styles.iter())
            .find_map(|(ch, &st)| (!ch.is_whitespace()).then_some(st))
            .unwrap_or(char_styles[start]);
        spans.clear();
        Some(uniform)
    } else {
        *spans = mixed;
        None
    }
}

/// Ajusta `text` en líneas visuales conservando el estilo inline de cada carácter.
#[must_use]
pub fn wrap_styled_lines(
    text: &str,
    spans: &[TextSpan],
    max_width: f32,
    font_size: f32,
    default_style: TextSpanStyle,
    first_line_indent: f32,
) -> Vec<Vec<TextSpan>> {
    wrap_styled_lines_with_tracking(
        text,
        spans,
        max_width,
        font_size,
        default_style,
        first_line_indent,
        0.0,
    )
}

/// Ajusta `text` en líneas visuales con estilo inline, escala de super/subíndice y `letter_spacing` (`Tc`).
#[must_use]
pub fn wrap_styled_lines_with_tracking(
    text: &str,
    spans: &[TextSpan],
    max_width: f32,
    font_size: f32,
    default_style: TextSpanStyle,
    first_line_indent: f32,
    letter_spacing: f32,
) -> Vec<Vec<TextSpan>> {
    let tracking = finite_clamp(letter_spacing, 0.0, -1.0, 10.0);
    let mut char_styles: Vec<TextSpanStyle> = Vec::with_capacity(text.chars().count());
    for span in spans {
        for _ in span.text.chars() {
            char_styles.push(span.style);
        }
    }
    let total_chars = text.chars().count();
    if char_styles.len() != total_chars {
        return wrap_text_lines_with_tracking(
            text,
            max_width,
            font_size * default_style.script.size_scale(),
            default_style.family,
            default_style.bold,
            first_line_indent,
            tracking,
        )
        .into_iter()
        .map(|line| {
            if line.is_empty() {
                Vec::new()
            } else {
                vec![TextSpan {
                    text: line,
                    style: default_style,
                }]
            }
        })
        .collect();
    }

    let font_size = finite_clamp(font_size, 11.0, 1.0, 200.0);
    let first_line_indent = finite_clamp(first_line_indent, 0.0, 0.0, 500.0);
    let width_limit = finite_clamp(max_width, font_size * 1.5, font_size * 1.5, 20_000.0);
    let mut result: Vec<Vec<TextSpan>> = Vec::new();
    let mut is_first_line = true;
    let mut cursor = 0_usize;

    for raw_para in text.split('\n') {
        let para_chars: Vec<char> = raw_para.chars().collect();
        let para_styles = &char_styles[cursor..cursor + para_chars.len()];
        cursor += para_chars.len() + 1;

        let trimmed_len = para_chars
            .iter()
            .rposition(|c| !c.is_whitespace())
            .map_or(0, |idx| idx + 1);
        if trimmed_len == 0 {
            result.push(Vec::new());
            is_first_line = false;
            continue;
        }

        // Extrae palabras `(chars, styles)` separadas por espacio.
        let mut words: Vec<(String, Vec<TextSpanStyle>)> = Vec::new();
        let mut i = 0_usize;
        while i < trimmed_len {
            while i < trimmed_len && para_chars[i].is_whitespace() {
                i += 1;
            }
            let start = i;
            while i < trimmed_len && !para_chars[i].is_whitespace() {
                i += 1;
            }
            if i > start {
                let w: String = para_chars[start..i].iter().collect();
                let ws = para_styles[start..i].to_vec();
                words.push((w, ws));
            }
        }

        let measure_spans = |items: &[TextSpan]| -> f32 {
            items
                .iter()
                .map(|s| {
                    estimate_text_width_with_tracking(
                        &s.text,
                        font_size * s.style.script.size_scale(),
                        s.style.family,
                        s.style.bold,
                        tracking,
                    )
                })
                .sum()
        };

        let mut line_spans: Vec<TextSpan> = Vec::new();
        for (word, word_styles) in words {
            let word_chars: Vec<char> = word.chars().collect();
            for (part, part_styles, after_hyphen) in
                split_styled_hyphen_word(&word_chars, &word_styles)
            {
                let avail = if is_first_line {
                    (width_limit - first_line_indent.max(0.0)).max(font_size * 1.5)
                } else {
                    width_limit
                };
                let mut candidate = line_spans.clone();
                if !candidate.is_empty() && !after_hyphen {
                    let sp_style = candidate
                        .last()
                        .map(|s| s.style)
                        .or_else(|| part_styles.first().copied())
                        .unwrap_or(default_style);
                    push_styled_char(&mut candidate, ' ', sp_style);
                }
                for (ch, st) in part.chars().zip(part_styles.iter().copied()) {
                    push_styled_char(&mut candidate, ch, st);
                }

                if line_spans.is_empty() || measure_spans(&candidate) <= avail {
                    if line_spans.is_empty() && measure_spans(&candidate) > avail {
                        let mut chunk: Vec<TextSpan> = Vec::new();
                        for (ch, st) in part.chars().zip(part_styles.iter().copied()) {
                            let mut probe = chunk.clone();
                            push_styled_char(&mut probe, ch, st);
                            if !chunk.is_empty() && measure_spans(&probe) > avail {
                                result.push(std::mem::take(&mut chunk));
                                is_first_line = false;
                            }
                            push_styled_char(&mut chunk, ch, st);
                        }
                        line_spans = chunk;
                    } else {
                        line_spans = candidate;
                    }
                } else {
                    result.push(std::mem::take(&mut line_spans));
                    is_first_line = false;
                    let mut single: Vec<TextSpan> = Vec::new();
                    for (ch, st) in part.chars().zip(part_styles.iter().copied()) {
                        push_styled_char(&mut single, ch, st);
                    }
                    if measure_spans(&single) > width_limit {
                        let mut chunk: Vec<TextSpan> = Vec::new();
                        for (ch, st) in part.chars().zip(part_styles.iter().copied()) {
                            let mut probe = chunk.clone();
                            push_styled_char(&mut probe, ch, st);
                            if !chunk.is_empty() && measure_spans(&probe) > width_limit {
                                result.push(std::mem::take(&mut chunk));
                            }
                            push_styled_char(&mut chunk, ch, st);
                        }
                        line_spans = chunk;
                    } else {
                        line_spans = single;
                    }
                }
            }
        }
        if !line_spans.is_empty() {
            result.push(line_spans);
            is_first_line = false;
        }
    }

    if result.is_empty() {
        result.push(Vec::new());
    }
    result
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

    #[test]
    fn group_page_text_blocks_splits_paragraphs_and_preserves_indent() {
        let mut chars = Vec::new();
        let push_line = |chars: &mut Vec<crate::TextChar>, x0: f32, y: f32, text: &str| {
            let mut x = x0;
            for ch in text.chars() {
                chars.push(crate::TextChar {
                    ch,
                    x,
                    y,
                    width: 6.0,
                    height: 11.0,
                    style: crate::TextStyle::default(),
                });
                x += 6.0;
            }
        };
        push_line(&mut chars, 64.0, 50.0, "Decisiones estrategicas:");
        push_line(&mut chars, 50.0, 64.0, "Segunda linea del mismo parrafo.");
        push_line(&mut chars, 64.0, 96.0, "Decisiones tacticas:");
        push_line(&mut chars, 50.0, 110.0, "Otro parrafo distinto abajo.");

        let blocks = group_page_text_blocks(0, &crate::PageText { chars });
        assert_eq!(blocks.len(), 2, "blocks: {blocks:?}");
        assert!(blocks[0].text.starts_with("Decisiones estrategicas:"));
        assert!(blocks[0].first_line_indent > 10.0);
        assert!(blocks[1].text.starts_with("Decisiones tacticas:"));
    }

    #[test]
    fn group_page_text_blocks_does_not_indent_centered_lines() {
        let mut chars = Vec::new();
        let push_line = |chars: &mut Vec<crate::TextChar>, x0: f32, y: f32, text: &str| {
            let mut x = x0;
            for ch in text.chars() {
                chars.push(crate::TextChar {
                    ch,
                    x,
                    y,
                    width: 10.0,
                    height: 20.0,
                    style: crate::TextStyle {
                        font_size: 20.0,
                        ..crate::TextStyle::default()
                    },
                });
                x += 10.0;
            }
        };
        // Línea 1 centrada: 10 chars (100 pt) entre x=120..220; línea 2: 14 chars (140 pt) x=100..240.
        push_line(&mut chars, 120.0, 50.0, "DONQUIJOTE");
        push_line(&mut chars, 100.0, 74.0, "DELAMANCHAABCD");

        let blocks = group_page_text_blocks(0, &crate::PageText { chars });
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].first_line_indent, 0.0);
    }

    #[test]
    fn wrap_text_lines_reflows_according_to_box_width() {
        let text = "Una decision puede considerarse estrategica cuando afecta al futuro.";
        let wide = wrap_text_lines(text, 400.0, 11.0, PdfFontFamily::Helvetica, false, 0.0);
        let narrow = wrap_text_lines(text, 120.0, 11.0, PdfFontFamily::Helvetica, false, 0.0);
        assert!(wide.len() < narrow.len());
        assert_eq!(narrow.join(" "), text);
    }

    #[test]
    fn group_page_text_blocks_ignores_non_finite_chars_and_sizes() {
        let chars = vec![
            crate::TextChar {
                ch: 'X',
                x: f32::NAN,
                y: 10.0,
                width: 6.0,
                height: 11.0,
                style: crate::TextStyle::default(),
            },
            crate::TextChar {
                ch: 'Y',
                x: 20.0,
                y: f32::INFINITY,
                width: 6.0,
                height: 11.0,
                style: crate::TextStyle::default(),
            },
            crate::TextChar {
                ch: 'A',
                x: 40.0,
                y: 50.0,
                width: 7.0,
                height: 12.0,
                style: crate::TextStyle {
                    font_size: f32::NAN,
                    ..crate::TextStyle::default()
                },
            },
            crate::TextChar {
                ch: 'B',
                x: 47.0,
                y: 50.0,
                width: 7.0,
                height: 12.0,
                style: crate::TextStyle {
                    font_size: f32::INFINITY,
                    ..crate::TextStyle::default()
                },
            },
        ];
        let blocks = group_page_text_blocks(0, &crate::PageText { chars });
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].text, "AB");
        assert!(blocks[0].rect.x.is_finite());
        assert!(blocks[0].rect.y.is_finite());
        assert!(blocks[0].rect.width.is_finite());
        assert!(blocks[0].rect.height.is_finite());
        assert!(blocks[0].font_size.is_finite() && blocks[0].font_size >= 6.0);
        assert!(blocks[0].line_height.is_finite());
        assert!(blocks[0].first_line_indent.is_finite());
    }

    #[test]
    fn wrap_text_lines_handles_non_finite_inputs() {
        let lines = wrap_text_lines(
            "hola mundo",
            f32::NAN,
            f32::INFINITY,
            PdfFontFamily::Helvetica,
            false,
            f32::NAN,
        );
        assert!(!lines.is_empty());
        assert_eq!(
            estimate_text_width("hola", f32::NAN, PdfFontFamily::Helvetica, false),
            0.0
        );
        assert_eq!(
            estimate_text_width("hola", f32::INFINITY, PdfFontFamily::Helvetica, false),
            0.0
        );
    }

    #[test]
    fn estimate_text_width_matches_helvetica_afm_metrics() {
        // Ancho AFM exacto de "escritor" en Helvetica 11pt:
        // e(556)+s(500)+c(500)+r(333)+i(222)+t(278)+o(556)+r(333) = 3278 / 1000 * 11 = 36.058 pt.
        let w = estimate_text_width("escritor", 11.0, PdfFontFamily::Helvetica, false);
        assert!((w - 36.058).abs() < 0.05, "w: {w}");
        // Con fuente en negrita debe ser estrictamente mayor.
        let w_bold = estimate_text_width("escritor", 11.0, PdfFontFamily::Helvetica, true);
        assert!(w_bold > w, "w_bold: {w_bold}, w: {w}");

        // Validación contra métricas reales de arialbd.ttf y timesbd.ttf.
        let mach = estimate_text_width("Miguel de Machetete", 10.0, PdfFontFamily::Helvetica, true);
        assert!((mach - 97.80).abs() < 0.25, "mach: {mach}");
        let mancha = estimate_text_width("DE LA MANCHA", 10.0, PdfFontFamily::Helvetica, true);
        assert!((mancha - 77.22).abs() < 0.25, "mancha: {mancha}");
        let em_dash = estimate_text_width("NOSé ————", 10.0, PdfFontFamily::Times, true);
        assert!((em_dash - 67.50).abs() < 0.25, "em_dash: {em_dash}");
    }

    #[test]
    fn wrap_lines_breaks_on_internal_hyphens_without_overflow() {
        let lines = wrap_text_lines(
            "DON QUIJOTE DE LA MANCHA UNEFA-GUACARA",
            100.0,
            12.0,
            PdfFontFamily::Helvetica,
            true,
            0.0,
        );
        assert!(
            lines.iter().any(|l| l == "UNEFA-") && lines.iter().any(|l| l == "GUACARA"),
            "debe dividir UNEFA-GUACARA tras el guion: {lines:?}"
        );

        let bold = TextSpanStyle::new(PdfFontFamily::Helvetica, true, false, PdfColor::black());
        let spans = vec![TextSpan {
            text: "UNEFA-GUACARA".to_owned(),
            style: bold,
        }];
        let styled = wrap_styled_lines("UNEFA-GUACARA", &spans, 70.0, 12.0, bold, 0.0);
        let texts: Vec<String> = styled
            .iter()
            .map(|row| row.iter().map(|s| s.text.as_str()).collect())
            .collect();
        assert_eq!(texts, vec!["UNEFA-", "GUACARA"]);

        // Palabra sin espacios más ancha que el cuadro: se parte por carácter sin desbordar.
        let long = wrap_text_lines(
            "AGUAFUERTENosé",
            95.0,
            16.0,
            PdfFontFamily::Times,
            true,
            0.0,
        );
        assert!(long.len() >= 2, "debe partir AGUAFUERTENosé: {long:?}");
        for row in &long {
            assert!(
                estimate_text_width(row, 16.0, PdfFontFamily::Times, true) <= 95.0,
                "línea desbordada: {row:?} en {long:?}"
            );
        }
        assert_eq!(long.concat(), "AGUAFUERTENosé");
    }

    #[test]
    fn group_page_text_blocks_detects_center_and_right_alignment() {
        let push_line = |chars: &mut Vec<crate::TextChar>, x0: f32, y: f32, text: &str| {
            let mut x = x0;
            for ch in text.chars() {
                chars.push(crate::TextChar {
                    ch,
                    x,
                    y,
                    width: 8.0,
                    height: 14.0,
                    style: crate::TextStyle {
                        font_size: 14.0,
                        ..crate::TextStyle::default()
                    },
                });
                x += 8.0;
            }
        };

        let mut center_chars = Vec::new();
        push_line(&mut center_chars, 140.0, 40.0, "TITULO");
        push_line(&mut center_chars, 108.0, 58.0, "SUBTITULO LARGO");
        let center_blocks = group_page_text_blocks(
            0,
            &crate::PageText {
                chars: center_chars,
            },
        );
        assert_eq!(center_blocks.len(), 1);
        assert_eq!(center_blocks[0].align, PdfTextAlign::Center);
        assert_eq!(center_blocks[0].first_line_indent, 0.0);

        let mut right_chars = Vec::new();
        push_line(&mut right_chars, 220.0, 120.0, "UNO");
        push_line(&mut right_chars, 164.0, 138.0, "DERECHA123");
        let right_blocks = group_page_text_blocks(0, &crate::PageText { chars: right_chars });
        assert_eq!(right_blocks.len(), 1);
        assert_eq!(right_blocks[0].align, PdfTextAlign::Right);
    }

    #[test]
    fn group_page_text_blocks_keeps_adjacent_table_columns_separate() {
        let mut chars = Vec::new();
        let push_line = |chars: &mut Vec<crate::TextChar>, x0: f32, y: f32, text: &str| {
            let mut x = x0;
            for ch in text.chars() {
                chars.push(crate::TextChar {
                    ch,
                    x,
                    y,
                    width: 6.0,
                    height: 11.0,
                    style: crate::TextStyle {
                        font_size: 11.0,
                        ..crate::TextStyle::default()
                    },
                });
                x += 6.0;
            }
        };
        push_line(&mut chars, 40.0, 80.0, "Columna1");
        push_line(&mut chars, 120.0, 80.0, "Columna2");
        let blocks = group_page_text_blocks(0, &crate::PageText { chars });
        assert_eq!(
            blocks.len(),
            2,
            "debe separar columnas de tabla: {blocks:?}"
        );
    }

    #[test]
    fn group_page_text_blocks_stitches_same_line_fragments_and_out_of_order_runs() {
        let mut chars = Vec::new();
        let push_run = |chars: &mut Vec<crate::TextChar>, x0: f32, y: f32, text: &str| {
            let mut x = x0;
            for ch in text.chars() {
                chars.push(crate::TextChar {
                    ch,
                    x,
                    y,
                    width: 6.0,
                    height: 12.0,
                    style: crate::TextStyle {
                        font_size: 12.0,
                        ..crate::TextStyle::default()
                    },
                });
                x += 6.0;
            }
            chars.push(crate::TextChar {
                ch: '\n',
                x,
                y,
                width: 0.0,
                height: 12.0,
                style: crate::TextStyle::default(),
            });
        };

        // Corridas desordenadas de la misma línea física separadas por '\n'.
        push_run(&mut chars, 50.0, 50.0, "El Ingenioso");
        push_run(&mut chars, 266.0, 50.0, "la Mancha, escrita por el");
        push_run(&mut chars, 128.0, 50.5, "Hidalgo Don Quijote de");
        // Segunda línea con interlineado amplio (gap = 10 pt ≈ 0.83 * h).
        push_run(&mut chars, 50.0, 72.0, "celebre escritor");
        push_run(&mut chars, 152.0, 72.0, "espanol Miguel de Cervantes");

        let blocks = group_page_text_blocks(0, &crate::PageText { chars });
        assert_eq!(blocks.len(), 1, "blocks: {blocks:?}");
        assert_eq!(
            blocks[0].text,
            "El Ingenioso Hidalgo Don Quijote de la Mancha, escrita por el celebre escritor espanol Miguel de Cervantes"
        );
    }

    #[test]
    fn group_page_text_blocks_handles_airy_spacing_and_splits_on_wider_para_gap() {
        let mut chars = Vec::new();
        let push_line = |chars: &mut Vec<crate::TextChar>, x0: f32, y: f32, text: &str| {
            let mut x = x0;
            for ch in text.chars() {
                chars.push(crate::TextChar {
                    ch,
                    x,
                    y,
                    width: 6.0,
                    height: 11.0,
                    style: crate::TextStyle {
                        font_size: 11.0,
                        ..crate::TextStyle::default()
                    },
                });
                x += 6.0;
            }
        };
        // Párrafo 1 con interlineado 2× uniforme (gap = 11 pt = 1.0 * h).
        push_line(&mut chars, 50.0, 40.0, "Primera linea del parrafo.");
        push_line(&mut chars, 50.0, 62.0, "Segunda linea del parrafo.");
        push_line(&mut chars, 50.0, 84.0, "Tercera linea del parrafo.");
        // Párrafo 2 tras un hueco mayor (gap = 22 pt = 2.0 * h).
        push_line(&mut chars, 50.0, 117.0, "Inicio del segundo parrafo.");

        let blocks = group_page_text_blocks(0, &crate::PageText { chars });
        assert_eq!(blocks.len(), 2, "blocks: {blocks:?}");
        assert!(blocks[0].text.contains("Primera linea"));
        assert!(blocks[0].text.contains("Tercera linea"));
        assert!(blocks[1].text.starts_with("Inicio del segundo"));
    }

    #[test]
    fn group_page_text_blocks_splits_on_indented_new_paragraph_without_extra_gap() {
        let mut chars = Vec::new();
        let push_line = |chars: &mut Vec<crate::TextChar>, x0: f32, y: f32, text: &str| {
            let mut x = x0;
            for ch in text.chars() {
                chars.push(crate::TextChar {
                    ch,
                    x,
                    y,
                    width: 6.0,
                    height: 11.0,
                    style: crate::TextStyle {
                        font_size: 11.0,
                        ..crate::TextStyle::default()
                    },
                });
                x += 6.0;
            }
        };
        push_line(&mut chars, 72.0, 50.0, "Primer parrafo con sangria.");
        push_line(&mut chars, 50.0, 65.0, "Continuacion al margen.");
        push_line(&mut chars, 72.0, 80.0, "Segundo parrafo con sangria.");
        push_line(&mut chars, 50.0, 95.0, "Continuacion del segundo.");

        let blocks = group_page_text_blocks(0, &crate::PageText { chars });
        assert_eq!(blocks.len(), 2, "blocks: {blocks:?}");
        assert!(blocks[0].text.contains("Primer parrafo"));
        assert!(blocks[1].text.contains("Segundo parrafo"));
    }

    #[test]
    fn group_page_text_blocks_splits_on_font_size_and_dominant_style() {
        let mut chars = Vec::new();
        let push_styled = |chars: &mut Vec<crate::TextChar>,
                           x0: f32,
                           y: f32,
                           text: &str,
                           fs: f32,
                           bold: bool,
                           italic: bool| {
            let mut x = x0;
            for ch in text.chars() {
                chars.push(crate::TextChar {
                    ch,
                    x,
                    y,
                    width: fs * 0.5,
                    height: fs,
                    style: crate::TextStyle {
                        font_size: fs,
                        is_bold: bold,
                        is_italic: italic,
                        ..crate::TextStyle::default()
                    },
                });
                x += fs * 0.5;
            }
        };
        push_styled(
            &mut chars,
            50.0,
            40.0,
            "A. PLANIFICACION",
            14.0,
            true,
            false,
        );
        push_styled(
            &mut chars,
            50.0,
            58.0,
            "(ENGAGEMENT LETTER)",
            14.0,
            true,
            true,
        );
        push_styled(
            &mut chars,
            50.0,
            76.0,
            "1. Marco Juridico y Metodologico",
            12.0,
            true,
            false,
        );
        // Un párrafo normal con una palabra en negrita al principio debe mantenerse unido.
        push_styled(&mut chars, 50.0, 120.0, "La Carta ", 11.0, true, false);
        push_styled(
            &mut chars,
            99.5,
            120.0,
            "de compromiso legal y formal.",
            11.0,
            false,
            false,
        );
        push_styled(
            &mut chars,
            50.0,
            135.0,
            "Define alcance y responsabilidades.",
            11.0,
            false,
            false,
        );

        let blocks = group_page_text_blocks(0, &crate::PageText { chars });
        assert_eq!(blocks.len(), 4, "blocks: {blocks:?}");
        assert_eq!(blocks[0].font_size, 14.0);
        assert!(!blocks[0].italic);
        assert!(blocks[1].italic);
        assert_eq!(blocks[2].font_size, 12.0);
        assert!(blocks[3].text.contains("La Carta de compromiso"));
        assert!(blocks[3].text.contains("Define alcance"));
        assert!(
            blocks[3]
                .spans
                .iter()
                .any(|s| s.style.bold && s.text.contains("Carta")),
            "debe conservar el tramo en negrita dentro del párrafo: {:?}",
            blocks[3].spans
        );
        assert!(
            blocks[3]
                .spans
                .iter()
                .any(|s| !s.style.bold && s.text.contains("Define alcance")),
            "debe conservar el tramo normal dentro del párrafo: {:?}",
            blocks[3].spans
        );
    }

    #[test]
    fn sync_and_wrap_styled_lines_preserve_inline_bold_and_italic() {
        let regular = TextSpanStyle::new(PdfFontFamily::Helvetica, false, false, PdfColor::black());
        let bold = TextSpanStyle::new(PdfFontFamily::Helvetica, true, false, PdfColor::black());
        let bold_italic =
            TextSpanStyle::new(PdfFontFamily::Helvetica, true, true, PdfColor::black());
        let old = "La Carta (Letter) formal.";
        let mut spans = vec![
            TextSpan {
                text: "La ".to_owned(),
                style: regular,
            },
            TextSpan {
                text: "Carta ".to_owned(),
                style: bold,
            },
            TextSpan {
                text: "(Letter)".to_owned(),
                style: bold_italic,
            },
            TextSpan {
                text: " formal.".to_owned(),
                style: regular,
            },
        ];

        // Añadir texto al final mantiene intactos negrita y negrita+cursiva.
        let appended = "La Carta (Letter) formal. texto de edicion";
        sync_text_spans(&mut spans, old, appended, regular);
        assert_eq!(
            spans.iter().map(|s| s.text.as_str()).collect::<String>(),
            appended
        );
        assert_eq!(spans[1].style, bold);
        assert_eq!(spans[2].style, bold_italic);
        assert_eq!(spans[3].style, regular);

        // Editar dentro de la palabra en negrita hereda negrita sin tocar el resto.
        let edited = "La Guía (Letter) formal. texto de edicion";
        sync_text_spans(&mut spans, appended, edited, regular);
        assert_eq!(
            spans.iter().map(|s| s.text.as_str()).collect::<String>(),
            edited
        );
        assert!(
            spans
                .iter()
                .any(|s| s.style == bold && s.text.contains("Guía"))
        );
        assert!(
            spans
                .iter()
                .any(|s| s.style == bold_italic && s.text == "(Letter)")
        );

        let wrapped = wrap_styled_lines(edited, &spans, 95.0, 11.0, regular, 0.0);
        assert!(
            wrapped.len() >= 2,
            "debe envolver en varias líneas: {wrapped:?}"
        );
        let flat: Vec<&TextSpan> = wrapped.iter().flat_map(|l| l.iter()).collect();
        assert!(
            flat.iter()
                .any(|s| s.style == bold && s.text.contains("Guía"))
        );
        assert!(
            flat.iter()
                .any(|s| s.style == bold_italic && s.text.contains("Letter"))
        );
    }

    #[test]
    fn apply_style_to_char_range_styles_single_word_and_collapses_when_uniform() {
        let base = TextSpanStyle::new(PdfFontFamily::Helvetica, false, false, PdfColor::black());
        let text = "Hola AGONIA adiós";
        let mut spans = Vec::new();

        // Cambia solo "AGONIA" (índices 5..11) a Lora + negrita.
        let uniform = apply_style_to_char_range(&mut spans, text, base, 5, 11, |st| {
            st.family = PdfFontFamily::Lora;
            st.bold = true;
        });
        assert!(uniform.is_none());
        assert_eq!(
            spans.iter().map(|s| s.text.as_str()).collect::<String>(),
            text
        );
        let word_style = style_at_char_range(&spans, text, base, 5, 11);
        assert_eq!(word_style.family, PdfFontFamily::Lora);
        assert!(word_style.bold);
        assert_eq!(
            style_at_char_range(&spans, text, base, 0, 4).family,
            PdfFontFamily::Helvetica
        );

        // Si se selecciona todo el párrafo con el mismo estilo, colapsa a spans vacío.
        let collapsed = apply_style_to_char_range(&mut spans, text, base, 0, 17, |st| {
            st.family = PdfFontFamily::Poppins;
            st.bold = false;
        });
        assert_eq!(collapsed.map(|s| s.family), Some(PdfFontFamily::Poppins));
        assert!(spans.is_empty());
    }

    #[test]
    fn toggle_list_prefix_switches_and_removes_bullets_and_numbers() {
        let raw = "Uno\n\nDos\nTres";
        let bulleted = toggle_list_prefix(raw, PdfListKind::Bullets);
        assert_eq!(bulleted, "• Uno\n\n• Dos\n• Tres");
        assert_eq!(toggle_list_prefix(&bulleted, PdfListKind::Bullets), raw);

        let numbered = toggle_list_prefix(&bulleted, PdfListKind::Numbers);
        assert_eq!(numbered, "1. Uno\n\n2. Dos\n3. Tres");
        assert_eq!(toggle_list_prefix(&numbered, PdfListKind::Numbers), raw);
    }

    #[test]
    fn apply_style_to_char_range_handles_underline_and_strikethrough() {
        let base = TextSpanStyle::new(PdfFontFamily::Helvetica, false, false, PdfColor::black());
        let text = "Texto subrayado y tachado";
        let mut spans = Vec::new();
        assert!(
            apply_style_to_char_range(&mut spans, text, base, 6, 15, |st| st.underline = true)
                .is_none()
        );
        assert!(
            apply_style_to_char_range(&mut spans, text, base, 18, 25, |st| {
                st.strikethrough = true;
            })
            .is_none()
        );
        assert!(style_at_char_range(&spans, text, base, 6, 15).underline);
        assert!(!style_at_char_range(&spans, text, base, 6, 15).strikethrough);
        assert!(style_at_char_range(&spans, text, base, 18, 25).strikethrough);
    }

    #[test]
    fn script_scaling_and_tracking_affect_widths_and_wrapping() {
        let normal_w = estimate_text_width("H2O", 12.0, PdfFontFamily::Helvetica, false);
        let tracked_w =
            estimate_text_width_with_tracking("H2O", 12.0, PdfFontFamily::Helvetica, false, 2.0);
        assert!((tracked_w - (normal_w + 6.0)).abs() < 0.01);

        let wrapped = wrap_text_lines_with_tracking(
            "AAAA BBBB",
            60.0,
            12.0,
            PdfFontFamily::Helvetica,
            false,
            0.0,
            3.0,
        );
        assert!(wrapped.len() >= 2, "tracking debe forzar salto de línea");

        let base = TextSpanStyle::new(PdfFontFamily::Helvetica, false, false, PdfColor::black());
        let text = "x2 + y2";
        let mut spans = Vec::new();
        assert!(
            apply_style_to_char_range(&mut spans, text, base, 1, 2, |st| {
                st.script = PdfTextScript::Superscript;
            })
            .is_none()
        );
        assert!(
            apply_style_to_char_range(&mut spans, text, base, 6, 7, |st| {
                st.script = PdfTextScript::Subscript;
            })
            .is_none()
        );
        assert_eq!(
            style_at_char_range(&spans, text, base, 1, 2).script,
            PdfTextScript::Superscript
        );
        assert_eq!(
            style_at_char_range(&spans, text, base, 6, 7).script,
            PdfTextScript::Subscript
        );
        assert!((PdfTextScript::Superscript.size_scale() - 0.62).abs() < 0.001);
    }
}
