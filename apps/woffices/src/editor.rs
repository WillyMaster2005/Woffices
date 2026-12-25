//! Tipos y ejecución en segundo plano para la edición de PDFs (overlay y redacción).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex};

use eframe::egui;
use woffices_core::{
    EditDraft, EditOperation, PdfColor, PdfFontFamily, PdfRect, PdfTextAlign, TextBoxEdit,
};
use woffices_pdf_edit::{EditReport, PageOperation, PreviewDocCache};
use woffices_ui::reader::BoxHandle;

/// Herramienta activa dentro de la barra de edición del lector.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum EditorTool {
    /// Selección normal de texto o imagen.
    #[default]
    Select,
    /// Un clic sobre cualquier página abre el cuadro para añadir texto.
    AddText,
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
}

/// Estilo por defecto de la cinta de edición para nuevos cuadros de texto.
#[derive(Clone, Copy, Debug)]
pub struct TextBoxDefaults {
    pub family: PdfFontFamily,
    pub font_size: f32,
    pub bold: bool,
    pub italic: bool,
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
}

/// Confirmación pendiente para una operación estructural sobre páginas.
#[derive(Clone, Debug)]
pub struct PendingPageOpDialog {
    pub source: PathBuf,
    pub op: PageOperation,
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
        | EditOperation::Highlight { page, .. }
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
            tb.rect = transform_textbox_rect(tb.rect, delta_pdf, box_handle);
            EditOperation::TextBox(tb)
        }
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

/// Construye un [`EditOperation::TextBox`] listo para editar desde un bloque detectado.
///
/// Añade una ligera holgura horizontal (limitada al borde de la página) para que
/// diferencias métricas mínimas entre la fuente real del PDF y Arial/Times no
/// partan una línea única en dos al abrir el cuadro.
#[must_use]
pub fn textbox_from_detected_block(
    block: &woffices_core::EditableTextBlock,
    max_page_width: Option<f32>,
) -> EditOperation {
    let extra_w = (block.rect.width * 0.10).clamp(12.0, 48.0);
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
        bg_color: PdfColor::white(),
        rect,
        text: block.text.clone(),
        font_size: block.font_size.clamp(6.0, 72.0),
        line_height: block.line_height.clamp(1.05, 2.2),
        first_line_indent: block.first_line_indent.clamp(0.0, 48.0),
        align: PdfTextAlign::Left,
        color: block.color,
        family: block.family,
        bold: block.bold,
        italic: block.italic,
        preserve_original_font: true,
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
        && (a.font_size - b.font_size).abs() < 0.01
        && (a.line_height - b.line_height).abs() < 0.001
        && (a.first_line_indent - b.first_line_indent).abs() < 0.01
        && a.align == b.align
        && a.color == b.color
        && a.family == b.family
        && a.bold == b.bold
        && a.italic == b.italic
        && a.preserve_original_font == b.preserve_original_font
}

/// Alinea cada fila de un [`egui::Galley`] dentro de `[0, box_w]`.
///
/// Evita el comportamiento de `LayoutJob::halign` en `epaint`, que posiciona
/// `Center` en `[-w/2, +w/2]` y `RIGHT` en `[-w, 0]`, recortando el texto por
/// el borde izquierdo dentro de `egui::TextEdit`.
pub fn align_galley_rows(galley: &mut Arc<egui::Galley>, box_w: f32, align: PdfTextAlign) {
    if align == PdfTextAlign::Left || !box_w.is_finite() || box_w <= 0.0 {
        return;
    }
    let g = Arc::make_mut(galley);
    let mut union_rect = egui::Rect::NOTHING;
    let mut union_mesh = egui::Rect::NOTHING;
    for row in &mut g.rows {
        let row_w = row.rect.width().max(0.0);
        let dx = match align {
            PdfTextAlign::Left => 0.0,
            PdfTextAlign::Center => ((box_w - row_w) * 0.5).max(0.0),
            PdfTextAlign::Right => (box_w - row_w).max(0.0),
        };
        if dx.abs() > 0.01 {
            let delta = egui::vec2(dx, 0.0);
            row.rect = row.rect.translate(delta);
            for glyph in &mut row.glyphs {
                glyph.pos += delta;
            }
            row.visuals.mesh.translate(delta);
            if row.visuals.mesh_bounds.is_positive() {
                row.visuals.mesh_bounds = row.visuals.mesh_bounds.translate(delta);
            }
        }
        union_rect = union_rect.union(row.rect);
        if row.visuals.mesh_bounds.is_positive() {
            union_mesh = union_mesh.union(row.visuals.mesh_bounds);
        }
    }
    if union_rect.is_positive() {
        union_rect.min.x = 0.0;
        union_rect.max.x = union_rect.max.x.max(box_w);
        g.rect = union_rect;
    }
    if union_mesh.is_positive() {
        g.mesh_bounds = union_mesh;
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
            font_size: 20.0,
            line_height: 1.25,
            first_line_indent: 0.0,
            family: PdfFontFamily::Helvetica,
            bold: true,
            italic: false,
            color: PdfColor::black(),
        };
        let op = textbox_from_detected_block(&block, Some(260.0));
        let EditOperation::TextBox(mut tb) = op.clone() else {
            panic!("esperaba TextBox");
        };
        assert_eq!(tb.rect.x, 50.0);
        assert_eq!(tb.rect.width, 210.0);
        tb.rect.height = 48.0;
        assert!(textbox_only_height_changed(
            &op,
            &EditOperation::TextBox(tb.clone())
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
                woffices_core::RenderQuality::Sharp,
            )
            .expect("render mini-pdf in pdfium");
        assert!(rendered.display_width > 0.0 && rendered.display_height > 0.0);
        assert!(rendered.image.width > 0 && rendered.image.height > 0);

        let _ = std::fs::remove_dir_all(&dir);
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
}
