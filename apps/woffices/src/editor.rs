//! Tipos y ejecución en segundo plano para la edición de PDFs (overlay y redacción).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex};

use eframe::egui;
use woffices_core::{
    EditDraft, EditOperation, PdfColor, PdfFontFamily, PdfRect, PdfTextAlign, TextBoxEdit,
};
use woffices_pdf_edit::{AnnotationOperation, EditReport, PageOperation, PreviewDocCache};
use woffices_ui::reader::BoxHandle;

/// Herramienta activa dentro de la barra de edición del lector.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum EditorTool {
    /// Selección normal de texto o imagen.
    #[default]
    Select,
    /// Un clic sobre cualquier página abre el cuadro para añadir texto.
    AddText,
    /// Permite arrastrar o hacer doble clic sobre texto del PDF para resaltarlo.
    Highlight,
    /// Permite arrastrar o hacer doble clic sobre texto del PDF para subrayarlo.
    Underline,
    /// Permite arrastrar o hacer doble clic sobre texto del PDF para tacharlo.
    StrikeOut,
    /// Un clic sobre cualquier página coloca una nota adhesiva estándar PDF (`/Annot /Text`).
    StickyNote,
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
    pub box_handle: Option<BoxHandle>,
    pub start_screen: egui::Pos2,
    pub before: EditOperation,
    pub aspect_ratio: Option<f32>,
    /// Estado previo de otros overlays cuando se mueve una multiselección.
    pub multi_before: Vec<(u64, EditOperation)>,
}

/// Cuadro de texto actualmente abierto para escribir directamente en la página.
#[derive(Clone, Debug)]
pub struct ActiveTextBox {
    pub id: u64,
    /// Snapshot previo para restaurar con `Esc` o evitar cambios sucios si no hubo edición.
    pub initial: EditOperation,
    /// `true` cuando la entrada se creó al clicar un bloque PDF existente o texto nuevo.
    pub created_on_open: bool,
    pub focus_requested: bool,
    /// `true` tras editar texto hasta que la altura de la caja coincide con el `galley` actual
    /// (permite encoger la caja al borrar saltos de línea con `Retroceso`).
    pub pending_height_sync: bool,
    /// Rango de caracteres `(inicio, fin)` sombreado dentro del `TextEdit` activo,
    /// conservado mientras se abre el selector de fuente o se pulsa **B**/*I*/color.
    pub selected_chars: Option<(usize, usize)>,
}

/// Estilo por defecto de la cinta de edición para nuevos cuadros de texto.
#[derive(Clone, Copy, Debug)]
pub struct TextBoxDefaults {
    pub family: PdfFontFamily,
    pub font_size: f32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub letter_spacing: f32,
    pub color: PdfColor,
    pub align: PdfTextAlign,
    pub line_height: f32,
    pub first_line_indent: f32,
}

impl Default for TextBoxDefaults {
    fn default() -> Self {
        Self {
            family: PdfFontFamily::Helvetica,
            font_size: 11.0,
            bold: false,
            italic: false,
            underline: false,
            strikethrough: false,
            letter_spacing: 0.0,
            color: PdfColor::black(),
            align: PdfTextAlign::Left,
            line_height: 1.3,
            first_line_indent: 0.0,
        }
    }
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
                    rotation_deg: 0.0,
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
            rotation_deg: 0.0,
        });
        ops
    }
}

/// Resultado del guardado de copia editada ejecutado en segundo plano.
pub enum EditSaveEvent {
    Saved {
        source: PathBuf,
        report: EditReport,
        /// Ruta del respaldo `.bak` si se sobrescribió el archivo original.
        backup: Option<PathBuf>,
        /// `true` cuando el lector debe reabrir el archivo sobrescrito.
        reload: bool,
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
    Failed {
        source: Option<PathBuf>,
        message: String,
        reopen: bool,
    },
}

/// Borrador temporal de una nota adhesiva nueva o editada.
#[derive(Clone, Debug)]
pub struct StickyNoteDraft {
    pub editing_id: Option<u64>,
    pub page: usize,
    pub rect: PdfRect,
    pub contents: String,
    pub color: PdfColor,
}

/// Acción de guardado con sobrescritura pendiente de que PDFium libere el handle.
#[derive(Clone, Debug)]
pub enum PendingOverwrite {
    Edits {
        source: PathBuf,
        operations: Vec<EditOperation>,
        reply_id: u64,
    },
    PageOp {
        source: PathBuf,
        op: PageOperation,
        reply_id: u64,
    },
    AnnotOp {
        source: PathBuf,
        op: AnnotationOperation,
        reply_id: u64,
    },
}

/// Tipo de operación puntual sobre un PDF guardado que pide elegir copia o `.bak`.
#[derive(Clone, Debug)]
pub enum PendingFileOp {
    Page(PageOperation),
    Annotation(AnnotationOperation),
}

/// Estado del diálogo para extraer un rango de páginas a un PDF nuevo.
#[derive(Clone, Debug)]
pub struct ExtractPagesDialog {
    pub source: PathBuf,
    pub total_pages: usize,
    pub range_input: String,
    pub error: Option<String>,
}

/// Confirmación pendiente para una operación estructural o sobre anotaciones guardadas.
#[derive(Clone, Debug)]
pub struct PendingPageOpDialog {
    pub source: PathBuf,
    pub op: PendingFileOp,
    pub label: String,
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

    /// Cantidad de documentos con cambios sin guardar en memoria.
    #[must_use]
    pub fn dirty_count(&self) -> usize {
        self.by_path.values().filter(|d| d.is_dirty()).count()
    }

    /// Rutas y cantidad de cambios de todos los documentos con borrador pendiente.
    #[must_use]
    pub fn dirty_docs(&self) -> Vec<(PathBuf, usize)> {
        let mut docs: Vec<(PathBuf, usize)> = self
            .by_path
            .iter()
            .filter(|(_, draft)| draft.is_dirty())
            .map(|(path, draft)| (path.clone(), draft.operations().len()))
            .collect();
        docs.sort_by(|a, b| a.0.cmp(&b.0));
        docs
    }
}

/// Desplazamiento en puntos PDF aplicado al duplicar una anotación u overlay con `Ctrl+D`.
const DUPLICATE_OFFSET_PT: f32 = 12.0;

/// Colores predefinidos para resaltados PDF (`/Annot /Highlight`): ámbar, verde, azul y rosa.
pub const HIGHLIGHT_PRESETS: [(PdfColor, &str, &str); 4] = [
    (PdfColor::rgba(1.0, 0.88, 0.28, 1.0), "Ámbar", "Amber"),
    (PdfColor::rgba(0.48, 0.88, 0.62, 1.0), "Verde", "Green"),
    (PdfColor::rgba(0.45, 0.78, 1.0, 1.0), "Azul", "Blue"),
    (PdfColor::rgba(0.98, 0.56, 0.72, 1.0), "Rosa", "Rose"),
];

/// Duplica una operación de edición desplazándola `(+12, +12)` pt.
///
/// En [`EditOperation::TextBox`] limpia `original_rect` para crear un cuadro
/// nuevo sin intentar eliminar otra vez el párrafo original del PDF. Devuelve
/// `None` para operaciones vinculadas a texto o áreas fijas (`RedactRect`,
/// `ReplaceText`, `Highlight`).
#[must_use]
pub fn duplicate_edit_operation(op: &EditOperation) -> Option<EditOperation> {
    match op {
        EditOperation::TextBox(tb) => {
            let mut copy = tb.clone();
            copy.original_rect = None;
            copy.rect.x += DUPLICATE_OFFSET_PT;
            copy.rect.y += DUPLICATE_OFFSET_PT;
            Some(EditOperation::TextBox(copy))
        }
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
            rotation_deg,
        } => Some(EditOperation::AddText {
            page: *page,
            x: x + DUPLICATE_OFFSET_PT,
            y: y + DUPLICATE_OFFSET_PT,
            text: text.clone(),
            font_size: *font_size,
            color: *color,
            family: *family,
            bold: *bold,
            italic: *italic,
            rotation_deg: *rotation_deg,
        }),
        EditOperation::InsertImage {
            page,
            rect,
            pixels,
            pixel_width,
            pixel_height,
            rotation_deg,
        } => Some(EditOperation::InsertImage {
            page: *page,
            rect: PdfRect::new(
                rect.x + DUPLICATE_OFFSET_PT,
                rect.y + DUPLICATE_OFFSET_PT,
                rect.width,
                rect.height,
            ),
            pixels: pixels.clone(),
            pixel_width: *pixel_width,
            pixel_height: *pixel_height,
            rotation_deg: *rotation_deg,
        }),
        EditOperation::StickyNote {
            page,
            rect,
            contents,
            color,
        } => Some(EditOperation::StickyNote {
            page: *page,
            rect: PdfRect::new(
                rect.x + DUPLICATE_OFFSET_PT,
                rect.y + DUPLICATE_OFFSET_PT,
                rect.width,
                rect.height,
            ),
            contents: contents.clone(),
            color: *color,
        }),
        EditOperation::CoverRect {
            page,
            rect,
            color,
            rotation_deg,
        } => Some(EditOperation::CoverRect {
            page: *page,
            rect: PdfRect::new(
                rect.x + DUPLICATE_OFFSET_PT,
                rect.y + DUPLICATE_OFFSET_PT,
                rect.width,
                rect.height,
            ),
            color: *color,
            rotation_deg: *rotation_deg,
        }),
        EditOperation::RedactRect { .. }
        | EditOperation::ReplaceText { .. }
        | EditOperation::Highlight { .. }
        | EditOperation::TextMarkup { .. }
        | _ => None,
    }
}

/// Etiqueta corta localizada para mostrar una operación en la lista `Cambios (N)`.
#[must_use]
pub fn edit_operation_summary(op: &EditOperation) -> String {
    match op {
        EditOperation::TextBox(tb) => with_snippet(woffices_ui::tr("Texto", "Text"), &tb.text),
        EditOperation::AddText { text, .. } => with_snippet(woffices_ui::tr("Texto", "Text"), text),
        EditOperation::ReplaceText { replacement, .. } => {
            with_snippet(woffices_ui::tr("Reemplazo", "Replace"), replacement)
        }
        EditOperation::CoverRect { .. } => woffices_ui::tr("Tapado", "Cover").to_owned(),
        EditOperation::RedactRect { .. } => {
            woffices_ui::tr("Eliminar del PDF", "Remove from PDF").to_owned()
        }
        EditOperation::InsertImage { .. } => woffices_ui::tr("Imagen", "Image").to_owned(),
        EditOperation::TransformImage { .. } => {
            woffices_ui::tr("Imagen ajustada", "Adjusted image").to_owned()
        }
        EditOperation::Highlight { .. } => woffices_ui::tr("Resaltado", "Highlight").to_owned(),
        EditOperation::TextMarkup { kind, .. } => match kind {
            woffices_core::MarkupKind::Highlight => {
                woffices_ui::tr("Resaltado", "Highlight").to_owned()
            }
            woffices_core::MarkupKind::Underline => {
                woffices_ui::tr("Subrayado", "Underline").to_owned()
            }
            woffices_core::MarkupKind::StrikeOut => {
                woffices_ui::tr("Tachado", "Strikeout").to_owned()
            }
        },
        EditOperation::StickyNote { contents, .. } => {
            with_snippet(woffices_ui::tr("Nota", "Note"), contents)
        }
        _ => woffices_ui::tr("Cambio", "Change").to_owned(),
    }
}

fn with_snippet(kind: &str, text: &str) -> String {
    const MAX_CHARS: usize = 22;
    let normalized: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.is_empty() {
        return kind.to_owned();
    }
    let mut chars = normalized.chars();
    let head: String = chars.by_ref().take(MAX_CHARS).collect();
    if chars.next().is_some() {
        format!("{kind}: «{head}…»")
    } else {
        format!("{kind}: «{head}»")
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
        | EditOperation::InsertImage { page, .. }
        | EditOperation::TransformImage { page, .. }
        | EditOperation::Highlight { page, .. }
        | EditOperation::TextMarkup { page, .. }
        | EditOperation::StickyNote { page, .. } => Some(*page),
        EditOperation::TextBox(tb) => Some(tb.page),
        _ => None,
    }
}

/// Desplaza o redimensiona una operación de edición según un delta en puntos PDF.
#[cfg(test)]
#[must_use]
pub fn transform_edit_operation(
    before: &EditOperation,
    delta_pdf: egui::Vec2,
    resize: bool,
    aspect_ratio: Option<f32>,
) -> EditOperation {
    transform_edit_operation_with_handle(before, delta_pdf, resize, None, aspect_ratio)
}

/// Devuelve la rotación horaria en grados si la operación soporta giro libre.
#[must_use]
pub fn edit_op_rotation_deg(op: &EditOperation) -> Option<f32> {
    match op {
        EditOperation::TextBox(tb) => Some(tb.rotation_deg),
        EditOperation::CoverRect { rotation_deg, .. }
        | EditOperation::AddText { rotation_deg, .. }
        | EditOperation::InsertImage { rotation_deg, .. }
        | EditOperation::TransformImage { rotation_deg, .. } => Some(*rotation_deg),
        _ => None,
    }
}

/// Devuelve el rectángulo editable en puntos PDF de una operación, si existe.
#[must_use]
pub fn edit_op_rect(op: &EditOperation) -> Option<PdfRect> {
    match op {
        EditOperation::TextBox(tb) => Some(tb.rect),
        EditOperation::CoverRect { rect, .. }
        | EditOperation::RedactRect { rect, .. }
        | EditOperation::ReplaceText { rect, .. }
        | EditOperation::InsertImage { rect, .. }
        | EditOperation::TransformImage { rect, .. }
        | EditOperation::StickyNote { rect, .. } => Some(*rect),
        EditOperation::AddText {
            x, y, font_size, ..
        } => Some(PdfRect::new(
            *x,
            (*y - *font_size).max(0.0),
            0.0,
            *font_size,
        )),
        _ => None,
    }
}

/// Actualiza el rectángulo en puntos PDF de una operación editable.
pub fn set_edit_op_rect(op: &mut EditOperation, next: PdfRect) -> bool {
    let safe = PdfRect::new(
        next.x.max(0.0),
        next.y.max(0.0),
        next.width.max(6.0),
        next.height.max(6.0),
    );
    match op {
        EditOperation::TextBox(tb) => {
            tb.rect = safe;
            true
        }
        EditOperation::CoverRect { rect, .. }
        | EditOperation::RedactRect { rect, .. }
        | EditOperation::ReplaceText { rect, .. }
        | EditOperation::InsertImage { rect, .. }
        | EditOperation::TransformImage { rect, .. }
        | EditOperation::StickyNote { rect, .. } => {
            *rect = safe;
            true
        }
        EditOperation::AddText {
            x, y, font_size, ..
        } => {
            *x = next.x.max(0.0);
            *y = (next.y + *font_size).max(*font_size);
            true
        }
        _ => false,
    }
}

/// Actualiza la rotación horaria en grados de una operación si soporta giro libre.
pub fn set_edit_op_rotation_deg(op: &mut EditOperation, deg: f32) -> bool {
    match op {
        EditOperation::TextBox(tb) => {
            tb.rotation_deg = deg;
            true
        }
        EditOperation::CoverRect { rotation_deg, .. }
        | EditOperation::AddText { rotation_deg, .. }
        | EditOperation::InsertImage { rotation_deg, .. }
        | EditOperation::TransformImage { rotation_deg, .. } => {
            *rotation_deg = deg;
            true
        }
        _ => false,
    }
}

/// Desplaza o redimensiona una operación soportando los 8 tiradores de [`EditOperation::TextBox`].
#[must_use]
pub fn transform_edit_operation_with_handle(
    before: &EditOperation,
    delta_pdf: egui::Vec2,
    resize: bool,
    box_handle: Option<BoxHandle>,
    aspect_ratio: Option<f32>,
) -> EditOperation {
    if !delta_pdf.is_finite() {
        return before.clone();
    }
    match before.clone() {
        EditOperation::TextBox(mut tb) => {
            tb.rect =
                transform_textbox_rect_rotated(tb.rect, tb.rotation_deg, delta_pdf, box_handle);
            EditOperation::TextBox(tb)
        }
        EditOperation::CoverRect {
            page,
            rect,
            color,
            rotation_deg,
        } => EditOperation::CoverRect {
            page,
            rect: transform_rect_rotated(rect, rotation_deg, delta_pdf, resize, None),
            color,
            rotation_deg,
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
            rotation_deg,
        } => EditOperation::InsertImage {
            page,
            rect: transform_rect_rotated(rect, rotation_deg, delta_pdf, resize, aspect_ratio),
            pixels,
            pixel_width,
            pixel_height,
            rotation_deg,
        },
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
        } => EditOperation::TransformImage {
            page,
            original_rect,
            rect: transform_rect_rotated(rect, rotation_deg, delta_pdf, resize, aspect_ratio),
            quarter_turns,
            flip_x,
            flip_y,
            replacement,
            layer,
            rotation_deg,
        },
        EditOperation::StickyNote {
            page,
            rect,
            contents,
            color,
        } => EditOperation::StickyNote {
            page,
            rect: if resize {
                rect
            } else {
                transform_rect(rect, delta_pdf, false, None)
            },
            contents,
            color,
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
            rotation_deg,
        } => {
            if resize {
                let rad = rotation_deg.to_radians();
                let (sin, cos) = rad.sin_cos();
                let local_dy = -delta_pdf.x * sin + delta_pdf.y * cos;
                let next_size = (font_size + local_dy * 0.4).clamp(6.0, 72.0);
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
                    rotation_deg,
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
                    rotation_deg,
                }
            }
        }
        other => other,
    }
}

/// Calcula el ángulo horario en grados `[0, 360)` al arrastrar el asa de rotación.
///
/// Con `snap_15` (`Shift`) encaja a múltiplos de `15°`; sin él ofrece un imán
/// suave de `±2.5°` hacia `0°`, `90°`, `180°` y `270°`.
#[must_use]
pub fn rotate_textbox_deg(
    center_screen: egui::Pos2,
    pointer_screen: egui::Pos2,
    snap_15: bool,
) -> f32 {
    let raw_rad = (pointer_screen.y - center_screen.y).atan2(pointer_screen.x - center_screen.x)
        + std::f32::consts::FRAC_PI_2;
    if !raw_rad.is_finite() {
        return 0.0;
    }
    let mut deg = raw_rad.to_degrees().rem_euclid(360.0);
    if snap_15 {
        deg = (deg / 15.0).round() * 15.0;
    } else {
        for cardinal in [0.0_f32, 90.0, 180.0, 270.0, 360.0] {
            if (deg - cardinal).abs() <= 2.5 {
                deg = cardinal;
                break;
            }
        }
    }
    deg = deg.rem_euclid(360.0);
    if deg >= 359.99 { 0.0 } else { deg }
}

fn transform_textbox_rect_rotated(
    rect: PdfRect,
    rotation_deg: f32,
    delta: egui::Vec2,
    handle: Option<BoxHandle>,
) -> PdfRect {
    if matches!(
        handle,
        None | Some(BoxHandle::Border | BoxHandle::None | BoxHandle::Rotate)
    ) || !rotation_deg.is_finite()
        || rotation_deg.abs() <= 0.01
    {
        return transform_textbox_rect(rect, delta, handle);
    }
    let rad = rotation_deg.to_radians();
    let (sin, cos) = rad.sin_cos();
    let local_delta = egui::vec2(
        delta.x * cos + delta.y * sin,
        -delta.x * sin + delta.y * cos,
    );
    let old_cx = rect.x + rect.width * 0.5;
    let old_cy = rect.y + rect.height * 0.5;
    let resized = transform_textbox_rect(rect, local_delta, handle);
    let new_local_cx = resized.x + resized.width * 0.5;
    let new_local_cy = resized.y + resized.height * 0.5;
    let ldcx = new_local_cx - old_cx;
    let ldcy = new_local_cy - old_cy;
    let world_cx = old_cx + ldcx * cos - ldcy * sin;
    let world_cy = old_cy + ldcx * sin + ldcy * cos;
    PdfRect::new(
        (world_cx - resized.width * 0.5).max(0.0),
        (world_cy - resized.height * 0.5).max(0.0),
        resized.width,
        resized.height,
    )
}

fn transform_textbox_rect(rect: PdfRect, delta: egui::Vec2, handle: Option<BoxHandle>) -> PdfRect {
    const MIN_W: f32 = 36.0;
    const MIN_H: f32 = 14.0;
    let Some(handle) = handle else {
        return PdfRect::new(
            (rect.x + delta.x).max(0.0),
            (rect.y + delta.y).max(0.0),
            rect.width,
            rect.height,
        );
    };
    let mut x0 = rect.x;
    let mut y0 = rect.y;
    let mut x1 = rect.x + rect.width;
    let mut y1 = rect.y + rect.height;

    match handle {
        BoxHandle::Border | BoxHandle::None => {
            return PdfRect::new(
                (rect.x + delta.x).max(0.0),
                (rect.y + delta.y).max(0.0),
                rect.width,
                rect.height,
            );
        }
        BoxHandle::Left | BoxHandle::TopLeft | BoxHandle::BottomLeft => {
            x0 = (x0 + delta.x).clamp(0.0, x1 - MIN_W);
        }
        _ => {}
    }
    match handle {
        BoxHandle::Right | BoxHandle::TopRight | BoxHandle::BottomRight => {
            x1 = (x1 + delta.x).max(x0 + MIN_W);
        }
        _ => {}
    }
    match handle {
        BoxHandle::Top | BoxHandle::TopLeft | BoxHandle::TopRight => {
            y0 = (y0 + delta.y).clamp(0.0, y1 - MIN_H);
        }
        _ => {}
    }
    match handle {
        BoxHandle::Bottom | BoxHandle::BottomLeft | BoxHandle::BottomRight => {
            y1 = (y1 + delta.y).max(y0 + MIN_H);
        }
        _ => {}
    }
    PdfRect::new(x0, y0, x1 - x0, y1 - y0)
}

/// Muestra reducida RGB de una página renderizada para detectar el color real de fondo
/// (papel o banners oscuros/coloreados) alrededor de un bloque editable.
#[derive(Clone, Debug)]
pub struct PageColorSample {
    width: usize,
    height: usize,
    rgb: Vec<u8>,
}

impl PageColorSample {
    /// Reduce una imagen RGBA8 a como máximo `96×128` píxeles RGB (~36 KB).
    #[must_use]
    pub fn from_rgba(width: usize, height: usize, rgba: &[u8]) -> Option<Self> {
        if width == 0 || height == 0 || rgba.len() < width * height * 4 {
            return None;
        }
        let target_w = width.min(96);
        let target_h = height.min(128);
        let mut rgb = Vec::with_capacity(target_w * target_h * 3);
        for ty in 0..target_h {
            let sy = (ty * height) / target_h;
            for tx in 0..target_w {
                let sx = (tx * width) / target_w;
                let idx = (sy * width + sx) * 4;
                rgb.push(rgba[idx]);
                rgb.push(rgba[idx + 1]);
                rgb.push(rgba[idx + 2]);
            }
        }
        Some(Self {
            width: target_w,
            height: target_h,
            rgb,
        })
    }

    /// Muestrea el perímetro exterior (`1.5 pt`) de `rect` y devuelve la mediana RGB.
    #[must_use]
    pub fn sample_border_color(
        &self,
        rect: PdfRect,
        page_width: f32,
        page_height: f32,
    ) -> PdfColor {
        if self.width == 0
            || self.height == 0
            || !page_width.is_finite()
            || !page_height.is_finite()
            || page_width <= 0.0
            || page_height <= 0.0
        {
            return PdfColor::white();
        }
        let pad = 1.5_f32;
        let x0 = (rect.x - pad).clamp(0.0, page_width);
        let y0 = (rect.y - pad).clamp(0.0, page_height);
        let x1 = (rect.x + rect.width + pad).clamp(0.0, page_width);
        let y1 = (rect.y + rect.height + pad).clamp(0.0, page_height);
        let xm = (x0 + x1) * 0.5;
        let ym = (y0 + y1) * 0.5;

        let pts = [
            (x0, y0),
            (xm, y0),
            (x1, y0),
            (x1, ym),
            (x1, y1),
            (xm, y1),
            (x0, y1),
            (x0, ym),
            ((x0 + xm) * 0.5, y0),
            ((xm + x1) * 0.5, y0),
            ((x0 + xm) * 0.5, y1),
            ((xm + x1) * 0.5, y1),
        ];

        let mut rs = Vec::with_capacity(pts.len());
        let mut gs = Vec::with_capacity(pts.len());
        let mut bs = Vec::with_capacity(pts.len());
        for (px, py) in pts {
            let sx = ((px / page_width) * (self.width.saturating_sub(1) as f32)).round() as usize;
            let sy = ((py / page_height) * (self.height.saturating_sub(1) as f32)).round() as usize;
            let sx = sx.min(self.width - 1);
            let sy = sy.min(self.height - 1);
            let idx = (sy * self.width + sx) * 3;
            rs.push(self.rgb[idx]);
            gs.push(self.rgb[idx + 1]);
            bs.push(self.rgb[idx + 2]);
        }
        rs.sort_unstable();
        gs.sort_unstable();
        bs.sort_unstable();
        let mid = rs.len() / 2;
        PdfColor::rgba(
            f32::from(rs[mid]) / 255.0,
            f32::from(gs[mid]) / 255.0,
            f32::from(bs[mid]) / 255.0,
            1.0,
        )
    }
}

/// Construye un [`EditOperation::TextBox`] listo para editar desde un bloque detectado.
///
/// Añade una ligera holgura horizontal (limitada al borde de la página) para que
/// diferencias métricas mínimas entre la fuente real del PDF y Arial/Times no
/// partan una línea única en dos al abrir el cuadro.
#[must_use]
pub fn textbox_from_detected_block(
    block: &woffices_core::EditableTextBlock,
    max_page_width: Option<f32>,
    bg_color: PdfColor,
) -> EditOperation {
    // Margen mínimo de tolerancia para evitar que palabras de la línea siguiente
    // salten hacia arriba inmediatamente al hacer clic en el cuadro.
    let extra_w = 2.0_f32;
    let width = match max_page_width {
        Some(pw) if pw.is_finite() => {
            (block.rect.width + extra_w).min((pw - block.rect.x).max(block.rect.width))
        }
        _ => block.rect.width + extra_w,
    };
    let rect = PdfRect::new(block.rect.x, block.rect.y, width, block.rect.height);
    EditOperation::TextBox(TextBoxEdit {
        page: block.page,
        original_rect: Some(block.rect),
        bg_color,
        rect,
        text: block.text.clone(),
        spans: block.spans.clone(),
        font_size: block.font_size.clamp(6.0, 72.0),
        line_height: block.line_height.clamp(1.05, 2.2),
        first_line_indent: block.first_line_indent.clamp(0.0, 48.0),
        align: block.align,
        color: block.color,
        family: block.family,
        bold: block.bold,
        italic: block.italic,
        underline: false,
        strikethrough: false,
        script: woffices_core::PdfTextScript::Normal,
        letter_spacing: 0.0,
        font_hint: block.font_hint,
        preserve_original_font: true,
        source_font_name: block.source_font_name.clone(),
        rotation_deg: 0.0,
    })
}

/// Indica si el único cambio en un `TextBox` fue el autoajuste de altura del cuadro.
#[must_use]
pub fn textbox_only_height_changed(initial: &EditOperation, current: &EditOperation) -> bool {
    let (EditOperation::TextBox(a), EditOperation::TextBox(b)) = (initial, current) else {
        return false;
    };
    a.page == b.page
        && a.original_rect == b.original_rect
        && a.bg_color == b.bg_color
        && (a.rect.x - b.rect.x).abs() < 0.01
        && (a.rect.y - b.rect.y).abs() < 0.01
        && (a.rect.width - b.rect.width).abs() < 0.01
        && a.text == b.text
        && a.spans == b.spans
        && (a.font_size - b.font_size).abs() < 0.01
        && (a.line_height - b.line_height).abs() < 0.001
        && (a.first_line_indent - b.first_line_indent).abs() < 0.01
        && a.align == b.align
        && a.color == b.color
        && a.family == b.family
        && a.bold == b.bold
        && a.italic == b.italic
        && a.underline == b.underline
        && a.strikethrough == b.strikethrough
        && a.script == b.script
        && (a.letter_spacing - b.letter_spacing).abs() < 0.01
        && a.font_hint == b.font_hint
        && a.preserve_original_font == b.preserve_original_font
        && (a.rotation_deg - b.rotation_deg).abs() < 0.01
}

pub use woffices_ui::reader::align_galley_rows;

fn transform_rect_rotated(
    rect: PdfRect,
    rotation_deg: f32,
    delta: egui::Vec2,
    resize: bool,
    aspect_ratio: Option<f32>,
) -> PdfRect {
    if !resize || !rotation_deg.is_finite() || rotation_deg.abs() <= 0.01 {
        return transform_rect(rect, delta, resize, aspect_ratio);
    }
    let rad = rotation_deg.to_radians();
    let (sin, cos) = rad.sin_cos();
    let local_delta = egui::vec2(
        delta.x * cos + delta.y * sin,
        -delta.x * sin + delta.y * cos,
    );
    let resized = transform_rect(rect, local_delta, true, aspect_ratio);
    let old_cx = rect.x + rect.width * 0.5;
    let old_cy = rect.y + rect.height * 0.5;
    let ldcx = (resized.x + resized.width * 0.5) - old_cx;
    let ldcy = (resized.y + resized.height * 0.5) - old_cy;
    let world_cx = old_cx + ldcx * cos - ldcy * sin;
    let world_cy = old_cy + ldcx * sin + ldcy * cos;
    PdfRect::new(
        (world_cx - resized.width * 0.5).max(0.0),
        (world_cy - resized.height * 0.5).max(0.0),
        resized.width,
        resized.height,
    )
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

/// Indica si dos rectángulos PDF coinciden aproximadamente (tolerancia en puntos).
#[must_use]
pub fn rects_match_approx(a: PdfRect, b: PdfRect, tol: f32) -> bool {
    (a.x - b.x).abs() <= tol
        && (a.y - b.y).abs() <= tol
        && (a.width - b.width).abs() <= tol
        && (a.height - b.height).abs() <= tol
}

/// Indica si `target` (encogido en `margin` puntos por lado) se solapa con alguno de `others`.
#[must_use]
pub fn rect_overlaps_any(target: PdfRect, others: &[PdfRect], margin: f32) -> bool {
    let m = if margin.is_finite() {
        margin.max(0.0)
    } else {
        0.0
    };
    let shrink_x = m.min((target.width * 0.25).max(0.0));
    let shrink_y = m.min((target.height * 0.25).max(0.0));
    let x0 = target.x + shrink_x;
    let y0 = target.y + shrink_y;
    let x1 = target.x + target.width - shrink_x;
    let y1 = target.y + target.height - shrink_y;
    if x1 <= x0 || y1 <= y0 {
        return false;
    }
    others.iter().any(|r| {
        r.width > 0.0
            && r.height > 0.0
            && x0 < r.x + r.width
            && x1 > r.x
            && y0 < r.y + r.height
            && y1 > r.y
    })
}

/// Voltea un búfer RGBA8 horizontal o verticalmente en su lugar y devuelve el nuevo búfer.
#[must_use]
pub fn flip_rgba(pixels: &[u8], width: u32, height: u32, horizontal: bool) -> Option<Vec<u8>> {
    let w = usize::try_from(width).ok()?;
    let h = usize::try_from(height).ok()?;
    if w == 0 || h == 0 {
        return None;
    }
    let expected = w.checked_mul(h)?.checked_mul(4)?;
    if pixels.len() < expected {
        return None;
    }
    let mut out = vec![0_u8; expected];
    for y in 0..h {
        for x in 0..w {
            let src = (y * w + x) * 4;
            let (nx, ny) = if horizontal {
                (w - 1 - x, y)
            } else {
                (x, h - 1 - y)
            };
            let dst = (ny * w + nx) * 4;
            out[dst..dst + 4].copy_from_slice(&pixels[src..src + 4]);
        }
    }
    Some(out)
}

/// Rota un búfer RGBA8 90° en sentido horario y devuelve `(pixels, new_width, new_height)`.
#[must_use]
pub fn rotate_rgba_90_cw(pixels: &[u8], width: u32, height: u32) -> Option<(Vec<u8>, u32, u32)> {
    let w = usize::try_from(width).ok()?;
    let h = usize::try_from(height).ok()?;
    if w == 0 || h == 0 {
        return None;
    }
    let expected = w.checked_mul(h)?.checked_mul(4)?;
    if pixels.len() < expected {
        return None;
    }
    let mut out = vec![0_u8; expected];
    for y in 0..h {
        for x in 0..w {
            let src = (y * w + x) * 4;
            let nx = h - 1 - y;
            let ny = x;
            let dst = (ny * h + nx) * 4;
            out[dst..dst + 4].copy_from_slice(&pixels[src..src + 4]);
        }
    }
    Some((out, height, width))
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
                Ok(report) => EditSaveEvent::Saved {
                    source,
                    report,
                    backup: None,
                    reload: false,
                },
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
                Err(error) => EditSaveEvent::Failed {
                    source: Some(source),
                    message: error.to_string(),
                    reopen: false,
                },
            };
            let _ = sender.send(event);
        })
        .map(|_handle| ())
}

/// Sobrescribe el original creando primero un respaldo `.bak` único (tras liberar PDFium).
pub fn spawn_save_overwrite(
    source: PathBuf,
    operations: Vec<EditOperation>,
    sender: Sender<EditSaveEvent>,
) -> Result<(), std::io::Error> {
    std::thread::Builder::new()
        .name("woffices-pdf-overwrite".to_owned())
        .spawn(move || {
            let event =
                match woffices_pdf_edit::apply_edits_overwrite_with_backup(&source, &operations) {
                    Ok((report, backup)) => EditSaveEvent::Saved {
                        source,
                        report,
                        backup: Some(backup),
                        reload: true,
                    },
                    Err(error) => EditSaveEvent::Failed {
                        source: Some(source),
                        message: error.to_string(),
                        reopen: true,
                    },
                };
            let _ = sender.send(event);
        })
        .map(|_handle| ())
}

/// Ejecuta una operación estructural de página (copia nueva o sobrescritura con `.bak`).
pub fn spawn_page_operation(
    source: PathBuf,
    target: Option<PathBuf>,
    op: PageOperation,
    sender: Sender<EditSaveEvent>,
) -> Result<(), std::io::Error> {
    std::thread::Builder::new()
        .name("woffices-pdf-page-op".to_owned())
        .spawn(move || {
            let ops = [op];
            let event = match target {
                Some(out) => match woffices_pdf_edit::apply_page_operations(&source, &out, &ops) {
                    Ok(report) => EditSaveEvent::Saved {
                        source,
                        report,
                        backup: None,
                        reload: false,
                    },
                    Err(error) => EditSaveEvent::Failed {
                        source: Some(source),
                        message: error.to_string(),
                        reopen: false,
                    },
                },
                None => match woffices_pdf_edit::apply_page_operations_overwrite(&source, &ops) {
                    Ok((report, backup)) => EditSaveEvent::Saved {
                        source,
                        report,
                        backup: Some(backup),
                        reload: true,
                    },
                    Err(error) => EditSaveEvent::Failed {
                        source: Some(source),
                        message: error.to_string(),
                        reopen: true,
                    },
                },
            };
            let _ = sender.send(event);
        })
        .map(|_handle| ())
}

/// Ejecuta una operación sobre una anotación guardada (copia nueva o sobrescritura con `.bak`).
pub fn spawn_annotation_operation(
    source: PathBuf,
    target: Option<PathBuf>,
    op: AnnotationOperation,
    sender: Sender<EditSaveEvent>,
) -> Result<(), std::io::Error> {
    std::thread::Builder::new()
        .name("woffices-pdf-annot-op".to_owned())
        .spawn(move || {
            let event = match target {
                Some(out) => {
                    match woffices_pdf_edit::apply_annotation_operation(&source, &out, &op) {
                        Ok(report) => EditSaveEvent::Saved {
                            source,
                            report,
                            backup: None,
                            reload: false,
                        },
                        Err(error) => EditSaveEvent::Failed {
                            source: Some(source),
                            message: error.to_string(),
                            reopen: false,
                        },
                    }
                }
                None => match woffices_pdf_edit::apply_annotation_operation_overwrite(&source, &op)
                {
                    Ok((report, backup)) => EditSaveEvent::Saved {
                        source,
                        report,
                        backup: Some(backup),
                        reload: true,
                    },
                    Err(error) => EditSaveEvent::Failed {
                        source: Some(source),
                        message: error.to_string(),
                        reopen: true,
                    },
                },
            };
            let _ = sender.send(event);
        })
        .map(|_handle| ())
}

/// Extrae `pages` (base 0) de `source` a `target` en un hilo de fondo.
pub fn spawn_extract_pages(
    source: PathBuf,
    target: PathBuf,
    pages: Vec<usize>,
    sender: Sender<EditSaveEvent>,
) -> Result<(), std::io::Error> {
    std::thread::Builder::new()
        .name("woffices-pdf-extract".to_owned())
        .spawn(move || {
            let event = match woffices_pdf_edit::extract_pages(&source, &target, &pages) {
                Ok(report) => EditSaveEvent::Saved {
                    source,
                    report,
                    backup: None,
                    reload: false,
                },
                Err(error) => EditSaveEvent::Failed {
                    source: Some(source),
                    message: error.to_string(),
                    reopen: false,
                },
            };
            let _ = sender.send(event);
        })
        .map(|_handle| ())
}

/// Une `sources` en orden en `target` en un hilo de fondo.
pub fn spawn_merge_pdfs(
    sources: Vec<PathBuf>,
    target: PathBuf,
    sender: Sender<EditSaveEvent>,
) -> Result<(), std::io::Error> {
    std::thread::Builder::new()
        .name("woffices-pdf-merge".to_owned())
        .spawn(move || {
            let event = match woffices_pdf_edit::merge_pdfs(&sources, &target) {
                Ok(report) => EditSaveEvent::Saved {
                    source: sources.first().cloned().unwrap_or_default(),
                    report,
                    backup: None,
                    reload: false,
                },
                Err(error) => EditSaveEvent::Failed {
                    source: None,
                    message: error.to_string(),
                    reopen: false,
                },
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
    Editing,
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
            rotation_deg: 0.0,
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
    fn draft_store_reports_dirty_docs_and_counts() {
        let mut store = DraftStore::default();
        let a = PathBuf::from("a.pdf");
        let b = PathBuf::from("b.pdf");
        let c = PathBuf::from("c.pdf");

        let mut draft_a = EditDraft::new();
        draft_a.push(EditOperation::CoverRect {
            page: 0,
            rect: PdfRect::new(0.0, 0.0, 10.0, 10.0),
            color: PdfColor::white(),
            rotation_deg: 0.0,
        });
        let mut draft_b = EditDraft::new();
        draft_b.push(EditOperation::RedactRect {
            page: 0,
            rect: PdfRect::new(1.0, 1.0, 8.0, 8.0),
        });
        draft_b.push(EditOperation::RedactRect {
            page: 0,
            rect: PdfRect::new(2.0, 2.0, 8.0, 8.0),
        });
        store.store(&a, draft_a);
        store.store(&b, draft_b);
        store.store(&c, EditDraft::new());

        assert_eq!(store.dirty_count(), 2);
        assert_eq!(store.dirty_docs(), vec![(a, 1), (b, 2)]);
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
            rotation_deg: 0.0,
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

    #[test]
    fn transform_textbox_rect_moves_and_resizes_from_handles() {
        let base = PdfRect::new(50.0, 40.0, 200.0, 60.0);
        assert_eq!(
            transform_textbox_rect(base, egui::vec2(25.0, -10.0), Some(BoxHandle::Border)),
            PdfRect::new(75.0, 30.0, 200.0, 60.0)
        );
        assert_eq!(
            transform_textbox_rect(base, egui::vec2(-40.0, 0.0), Some(BoxHandle::Right)),
            PdfRect::new(50.0, 40.0, 160.0, 60.0)
        );
        assert_eq!(
            transform_textbox_rect(base, egui::vec2(20.0, 10.0), Some(BoxHandle::TopLeft)),
            PdfRect::new(70.0, 50.0, 180.0, 50.0)
        );
    }

    #[test]
    fn align_galley_rows_keeps_center_and_right_inside_box() {
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = 300.0;
            job.halign = egui::Align::LEFT;
            job.append(
                "Hola",
                0.0,
                egui::TextFormat {
                    font_id: egui::FontId::proportional(16.0),
                    ..Default::default()
                },
            );
            let mut centered = ctx.fonts(|f| f.layout_job(job.clone()));
            align_galley_rows(&mut centered, 300.0, PdfTextAlign::Center);
            assert!(centered.rect.min.x >= 0.0);
            assert!(centered.rows[0].rect.min.x > 80.0);
            assert!(centered.rows[0].rect.max.x < 220.0);

            let mut right = ctx.fonts(|f| f.layout_job(job));
            align_galley_rows(&mut right, 300.0, PdfTextAlign::Right);
            assert!(right.rect.min.x >= 0.0);
            assert!(right.rows[0].rect.max.x <= 301.0);
            assert!(right.rows[0].rect.min.x > 200.0);
        });
    }

    #[test]
    fn textbox_from_block_adds_clamped_width_margin_and_detects_height_only_diff() {
        let block = woffices_core::EditableTextBlock {
            page: 0,
            rect: PdfRect::new(50.0, 40.0, 200.0, 24.0),
            text: "Miguel de Cervanta".to_owned(),
            spans: Vec::new(),
            font_size: 20.0,
            line_height: 1.25,
            first_line_indent: 0.0,
            align: PdfTextAlign::Left,
            family: PdfFontFamily::Helvetica,
            bold: true,
            italic: false,
            color: PdfColor::black(),
            font_hint: None,
            source_font_name: None,
        };
        let op = textbox_from_detected_block(&block, Some(260.0), PdfColor::white());
        let EditOperation::TextBox(mut tb) = op.clone() else {
            panic!("esperaba TextBox");
        };
        assert_eq!(tb.rect.x, 50.0);
        assert_eq!(tb.rect.width, 202.0);
        let clamped = textbox_from_detected_block(&block, Some(251.0), PdfColor::white());
        if let EditOperation::TextBox(ctb) = clamped {
            assert_eq!(ctb.rect.width, 201.0);
        }
        tb.rect.height = 48.0;
        assert!(textbox_only_height_changed(
            &op,
            &EditOperation::TextBox(tb.clone())
        ));
        let mut with_span = tb.clone();
        with_span.spans.push(woffices_core::TextSpan {
            text: "Miguel".to_owned(),
            style: woffices_core::TextSpanStyle::new(
                PdfFontFamily::Helvetica,
                true,
                false,
                PdfColor::black(),
            ),
        });
        assert!(!textbox_only_height_changed(
            &op,
            &EditOperation::TextBox(with_span)
        ));
        let mut with_hint = tb.clone();
        with_hint.font_hint = Some(woffices_core::SystemFontHint::Calibri);
        assert!(!textbox_only_height_changed(
            &op,
            &EditOperation::TextBox(with_hint)
        ));
        let mut with_script = tb.clone();
        with_script.script = woffices_core::PdfTextScript::Superscript;
        assert!(!textbox_only_height_changed(
            &op,
            &EditOperation::TextBox(with_script)
        ));
        let mut with_tracking = tb.clone();
        with_tracking.letter_spacing = 1.5;
        assert!(!textbox_only_height_changed(
            &op,
            &EditOperation::TextBox(with_tracking)
        ));
        tb.text.push('s');
        assert!(!textbox_only_height_changed(
            &op,
            &EditOperation::TextBox(tb)
        ));
    }

    #[test]
    fn phase4_annotations_and_page_ops_round_trip_with_pdfium() {
        let dir = std::env::temp_dir().join(format!("woffices-phase4-rt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let source = dir.join("base.pdf");
        let annotated = dir.join("annotated.pdf");
        std::fs::write(&source, minimal_two_page_pdf()).expect("write source");

        woffices_pdf_edit::apply_edits(
            &source,
            &annotated,
            &[
                EditOperation::Highlight {
                    page: 0,
                    rects: vec![PdfRect::new(36.0, 36.0, 120.0, 18.0)],
                    color: PdfColor::rgba(1.0, 0.88, 0.28, 1.0),
                },
                EditOperation::StickyNote {
                    page: 0,
                    rect: PdfRect::new(180.0, 36.0, 22.0, 22.0),
                    contents: "Nota Fase 4: ñ á é".to_owned(),
                    color: PdfColor::rgba(0.45, 0.78, 1.0, 1.0),
                },
            ],
        )
        .expect("apply annotations");

        let (_report, backup) = woffices_pdf_edit::apply_page_operations_overwrite(
            &annotated,
            &[
                PageOperation::Rotate {
                    page: 0,
                    delta_degrees: 90,
                },
                PageOperation::InsertBlank {
                    after_page: Some(0),
                    width: 300.0,
                    height: 200.0,
                },
                PageOperation::Reorder {
                    order: vec![2, 1, 0],
                },
            ],
        )
        .expect("apply page ops overwrite");
        assert!(backup.is_file(), "debe existir respaldo .bak");

        let mut engine = woffices_pdf::PdfEngine::init().expect("init pdfium");
        let info = engine
            .open_file(&annotated)
            .expect("open result with pdfium");
        assert_eq!(info.total_pages, 3);
        let hits = engine.find_text("Pagina", || true).expect("find text");
        assert!(hits.len() >= 2, "hits: {hits:?}");
        // Tras Reorder [2, 1, 0], la antigua página 0 ("Pagina uno") ahora es página 2.
        let p0_text = engine.page_text(0).expect("page 0 text");
        let p2_text = engine.page_text(2).expect("page 2 text");
        let s0: String = p0_text.chars.iter().map(|c| c.ch).collect();
        let s2: String = p2_text.chars.iter().map(|c| c.ch).collect();
        assert!(s0.contains("dos"), "p0 debería ser dos: {s0:?}");
        assert!(s2.contains("uno"), "p2 debería ser uno: {s2:?}");
        let p2_objects = engine.page_objects(2).expect("page 2 objects");
        let saved_note = p2_objects
            .annotations
            .iter()
            .find(|a| {
                a.kind == woffices_core::AnnotationKind::Note && a.contents == "Nota Fase 4: ñ á é"
            })
            .cloned()
            .expect("debe leer la nota adhesiva guardada en UTF-16BE");
        let doc_annots = engine
            .document_annotations()
            .expect("list document annotations");
        assert!(
            doc_annots
                .iter()
                .any(|a| a.page == 2 && a.kind == woffices_core::AnnotationKind::Highlight),
            "debe listar el resaltado en página 2: {doc_annots:?}"
        );
        assert!(
            doc_annots.iter().any(|a| a.page == 2
                && a.annot_index == saved_note.annot_index
                && a.contents == "Nota Fase 4: ñ á é"),
            "debe listar la nota en página 2: {doc_annots:?}"
        );
        engine.close_document();

        let updated = dir.join("updated.pdf");
        woffices_pdf_edit::apply_annotation_operation(
            &annotated,
            &updated,
            &AnnotationOperation::UpdateContents {
                page: 2,
                annot_index: saved_note.annot_index,
                contents: "Nota editada: ó ú ü".to_owned(),
            },
        )
        .expect("update annotation contents");
        engine.open_file(&updated).expect("open updated");
        let after_update = engine.document_annotations().expect("annots after update");
        assert!(
            after_update
                .iter()
                .any(|a| a.page == 2 && a.contents == "Nota editada: ó ú ü"),
            "debe reflejar la nota editada: {after_update:?}"
        );
        engine.close_document();

        let deleted = dir.join("deleted.pdf");
        woffices_pdf_edit::apply_annotation_operation(
            &updated,
            &deleted,
            &AnnotationOperation::Delete {
                page: 2,
                annot_index: saved_note.annot_index,
            },
        )
        .expect("delete annotation");
        engine.open_file(&deleted).expect("open deleted");
        let after_delete = engine.document_annotations().expect("annots after delete");
        assert!(
            !after_delete
                .iter()
                .any(|a| a.kind == woffices_core::AnnotationKind::Note),
            "no debe quedar la nota eliminada: {after_delete:?}"
        );
        engine.close_document();

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn preview_single_page_renders_non_zero_page_in_pdfium() {
        let dir = std::env::temp_dir().join(format!("woffices-preview-p1-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let source = dir.join("two.pdf");
        std::fs::write(&source, minimal_two_page_pdf()).expect("write source");

        let mut cache = PreviewDocCache::new();
        let bytes = cache
            .render_page_to_bytes(
                &source,
                1,
                &[EditOperation::AddText {
                    page: 1,
                    x: 40.0,
                    y: 90.0,
                    text: "Solo pagina 2".to_owned(),
                    font_size: 12.0,
                    color: PdfColor::black(),
                    family: PdfFontFamily::Helvetica,
                    bold: false,
                    italic: false,
                    rotation_deg: 0.0,
                }],
            )
            .expect("render page 1 preview");

        let engine = woffices_pdf::PdfEngine::init().expect("init pdfium");
        let rendered = engine
            .render_page_from_bytes(
                bytes,
                1,
                1.0,
                1.0,
                woffices_core::ReaderTheme::Light,
                true,
                woffices_core::RenderQuality::Sharp,
            )
            .expect("render mini-pdf in pdfium");
        assert!(rendered.display_width > 0.0 && rendered.display_height > 0.0);
        assert!(rendered.image.width > 0 && rendered.image.height > 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn page_color_sample_detects_dark_banner_background() {
        let w = 120;
        let h = 160;
        let mut rgba = vec![255_u8; w * h * 4];
        // Banner azul marino (#0e1b33) en la banda superior y=10..50.
        for y in 10..50 {
            for x in 10..110 {
                let idx = (y * w + x) * 4;
                rgba[idx] = 0x0e;
                rgba[idx + 1] = 0x1b;
                rgba[idx + 2] = 0x33;
                rgba[idx + 3] = 255;
            }
        }
        let sample = PageColorSample::from_rgba(w, h, &rgba).expect("sample");
        let bg = sample.sample_border_color(PdfRect::new(20.0, 20.0, 80.0, 20.0), 120.0, 160.0);
        assert!(bg.r < 0.12 && bg.g < 0.16 && bg.b < 0.28, "bg: {bg:?}");
    }

    #[test]
    fn duplicate_edit_operation_clears_textbox_original_rect_and_offsets() {
        let tb = EditOperation::TextBox(TextBoxEdit {
            page: 1,
            original_rect: Some(PdfRect::new(10.0, 20.0, 100.0, 20.0)),
            bg_color: PdfColor::white(),
            rect: PdfRect::new(10.0, 20.0, 110.0, 24.0),
            text: "Hola".to_owned(),
            spans: Vec::new(),
            font_size: 12.0,
            line_height: 1.2,
            first_line_indent: 0.0,
            align: PdfTextAlign::Left,
            color: PdfColor::black(),
            family: PdfFontFamily::Helvetica,
            bold: false,
            italic: false,
            underline: false,
            strikethrough: false,
            script: woffices_core::PdfTextScript::Normal,
            letter_spacing: 0.0,
            font_hint: None,
            preserve_original_font: false,
            source_font_name: Some("BIIIXA+Supply-Light".to_owned()),
            rotation_deg: 0.0,
        });
        let dup = duplicate_edit_operation(&tb).expect("textbox duplicable");
        assert!(matches!(
            dup,
            EditOperation::TextBox(t)
                if t.original_rect.is_none()
                    && t.source_font_name.as_deref() == Some("BIIIXA+Supply-Light")
                    && (t.rect.x - 22.0).abs() < 0.01
                    && (t.rect.y - 32.0).abs() < 0.01
        ));

        let add_text = EditOperation::AddText {
            page: 0,
            x: 5.0,
            y: 10.0,
            text: "Extra".to_owned(),
            font_size: 11.0,
            color: PdfColor::black(),
            family: PdfFontFamily::Helvetica,
            bold: false,
            italic: false,
            rotation_deg: 0.0,
        };
        assert!(matches!(
            duplicate_edit_operation(&add_text),
            Some(EditOperation::AddText { x, y, .. })
                if (x - 17.0).abs() < 0.01 && (y - 22.0).abs() < 0.01
        ));

        let redact = EditOperation::RedactRect {
            page: 0,
            rect: PdfRect::new(0.0, 0.0, 20.0, 10.0),
        };
        assert!(duplicate_edit_operation(&redact).is_none());
        let highlight = EditOperation::Highlight {
            page: 0,
            rects: vec![PdfRect::new(0.0, 0.0, 20.0, 10.0)],
            color: HIGHLIGHT_PRESETS[0].0,
        };
        assert!(duplicate_edit_operation(&highlight).is_none());
    }

    #[test]
    fn edit_operation_summary_formats_and_truncates_utf8() {
        let note = EditOperation::StickyNote {
            page: 0,
            rect: PdfRect::new(10.0, 10.0, 22.0, 22.0),
            contents: "Revisión\n  de árbol y documentación rápida".to_owned(),
            color: HIGHLIGHT_PRESETS[0].0,
        };
        let summary = edit_operation_summary(&note);
        assert!(summary.contains("Revisión de árbol y do…"), "{summary}");

        let cover = EditOperation::CoverRect {
            page: 0,
            rect: PdfRect::new(0.0, 0.0, 10.0, 10.0),
            color: PdfColor::white(),
            rotation_deg: 0.0,
        };
        assert!(!edit_operation_summary(&cover).is_empty());
    }

    #[test]
    fn rotate_applies_to_images_cover_and_add_text() {
        let mut img = EditOperation::InsertImage {
            page: 0,
            rect: PdfRect::new(20.0, 30.0, 100.0, 50.0),
            pixels: vec![0; 4],
            pixel_width: 1,
            pixel_height: 1,
            rotation_deg: 0.0,
        };
        assert!(set_edit_op_rotation_deg(&mut img, 45.0));
        assert_eq!(edit_op_rotation_deg(&img), Some(45.0));
        // Redimensionar una imagen rotada 90° preserva su proporción y gira delta al eje local.
        let _ = set_edit_op_rotation_deg(&mut img, 90.0);
        let resized = transform_edit_operation_with_handle(
            &img,
            egui::vec2(0.0, 20.0),
            true,
            None,
            Some(2.0),
        );
        assert!(matches!(
            resized,
            EditOperation::InsertImage { rect, rotation_deg, .. }
                if (rect.width - 120.0).abs() < 0.01
                    && (rect.height - 60.0).abs() < 0.01
                    && (rotation_deg - 90.0).abs() < 0.01
        ));

        let mut cover = EditOperation::CoverRect {
            page: 0,
            rect: PdfRect::new(0.0, 0.0, 40.0, 20.0),
            color: PdfColor::white(),
            rotation_deg: 0.0,
        };
        assert!(set_edit_op_rotation_deg(&mut cover, 30.0));
        assert_eq!(edit_op_rotation_deg(&cover), Some(30.0));

        let mut add = EditOperation::AddText {
            page: 0,
            x: 10.0,
            y: 20.0,
            text: "Hola".to_owned(),
            font_size: 12.0,
            color: PdfColor::black(),
            family: PdfFontFamily::Helvetica,
            bold: false,
            italic: false,
            rotation_deg: 0.0,
        };
        assert!(set_edit_op_rotation_deg(&mut add, 15.0));
        assert_eq!(edit_op_rotation_deg(&add), Some(15.0));

        let redact = EditOperation::RedactRect {
            page: 0,
            rect: PdfRect::new(0.0, 0.0, 20.0, 10.0),
        };
        assert_eq!(edit_op_rotation_deg(&redact), None);
    }

    #[test]
    fn rotate_textbox_deg_maps_positions_snaps_cardinals_and_shift_15() {
        let center = egui::pos2(100.0, 100.0);
        // Arriba -> 0°
        assert!((rotate_textbox_deg(center, egui::pos2(100.0, 50.0), false)).abs() < 0.01);
        // Derecha -> 90°
        assert!((rotate_textbox_deg(center, egui::pos2(150.0, 100.0), false) - 90.0).abs() < 0.01);
        // Abajo -> 180°
        assert!((rotate_textbox_deg(center, egui::pos2(100.0, 150.0), false) - 180.0).abs() < 0.01);
        // Izquierda -> 270°
        assert!((rotate_textbox_deg(center, egui::pos2(50.0, 100.0), false) - 270.0).abs() < 0.01);
        // Imán suave cerca de 90° (91.5° -> 90°).
        let near_90 = egui::pos2(
            center.x + 50.0 * 1.5_f32.to_radians().cos(),
            center.y + 50.0 * 1.5_f32.to_radians().sin(),
        );
        assert!((rotate_textbox_deg(center, near_90, false) - 90.0).abs() < 0.01);
        // Shift encaja a múltiplos de 15° (diagonal derecha-abajo ~135°).
        assert!((rotate_textbox_deg(center, egui::pos2(140.0, 142.0), true) - 135.0).abs() < 0.01);
    }

    #[test]
    fn transform_textbox_rect_rotated_widens_along_local_axis() {
        let rect = PdfRect::new(100.0, 100.0, 80.0, 20.0);
        // Con rotación 90° CW, arrastrar Right hacia abajo (+y) ensancha el cuadro en vez de ignorarlo.
        let widened = transform_textbox_rect_rotated(
            rect,
            90.0,
            egui::vec2(0.0, 20.0),
            Some(BoxHandle::Right),
        );
        assert!((widened.width - 100.0).abs() < 0.01);
        assert!((widened.height - 20.0).abs() < 0.01);
    }

    fn minimal_two_page_pdf() -> Vec<u8> {
        let objects: Vec<&[u8]> = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>",
            b"<< /Type /Pages /Kids [5 0 R 6 0 R] /Count 2 >>",
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
            b"<< /Length 41 >>\nstream\nBT /F1 12 Tf 40 150 Td (Pagina uno) Tj ET\nendstream",
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] /Resources << /Font << /F1 3 0 R >> >> /Contents 4 0 R >>",
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] /Resources << /Font << /F1 3 0 R >> >> /Contents 7 0 R >>",
            b"<< /Length 41 >>\nstream\nBT /F1 12 Tf 40 150 Td (Pagina dos) Tj ET\nendstream",
        ];
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = vec![0_usize];
        for (i, body) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            out.extend_from_slice(body);
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
        out.extend_from_slice(b"0000000000 65535 f \n");
        for off in offsets.iter().skip(1) {
            out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        out
    }

    #[test]
    fn rect_overlap_and_rotate_rgba_work_accurately() {
        let img = PdfRect::new(100.0, 100.0, 80.0, 60.0);
        // Un carácter pegado fuera del borde no se considera solapado.
        let adjacent = PdfRect::new(180.0, 100.0, 10.0, 12.0);
        assert!(!rect_overlaps_any(img, &[adjacent], 1.5));
        // Un carácter dentro del área sí dispara aviso de solapamiento.
        let inside = PdfRect::new(120.0, 115.0, 8.0, 12.0);
        assert!(rect_overlaps_any(img, &[inside], 1.5));

        assert!(rects_match_approx(
            img,
            PdfRect::new(100.8, 100.5, 79.4, 60.2),
            1.0
        ));
        assert!(!rects_match_approx(
            img,
            PdfRect::new(110.0, 100.0, 80.0, 60.0),
            1.0
        ));

        // 2×1: [R, G] -> 1×2: [R; G] rotado 90° horario.
        let src = [255, 0, 0, 255, 0, 255, 0, 255];
        let (rot, nw, nh) = rotate_rgba_90_cw(&src, 2, 1).expect("rotación válida");
        assert_eq!((nw, nh), (1, 2));
        assert_eq!(&rot[0..4], &[255, 0, 0, 255]);
        assert_eq!(&rot[4..8], &[0, 255, 0, 255]);

        let fh = flip_rgba(&src, 2, 1, true).expect("volteo H válido");
        assert_eq!(&fh[0..4], &[0, 255, 0, 255]);
        assert_eq!(&fh[4..8], &[255, 0, 0, 255]);

        let fv = flip_rgba(&rot, 1, 2, false).expect("volteo V válido");
        assert_eq!(&fv[0..4], &[0, 255, 0, 255]);
        assert_eq!(&fv[4..8], &[255, 0, 0, 255]);
    }
}
