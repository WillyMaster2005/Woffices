//! Adaptador de escritura/overlay de PDF.
//!
//! Aplica operaciones visuales sobre un PDF existente y guarda el resultado en
//! un archivo nuevo. No usa FFI ni red.

#![cfg_attr(test, allow(clippy::expect_used, clippy::unwrap_used, clippy::panic))]

mod annot;
mod encoding;
mod error;
mod pages;
mod redact;
mod risks;

pub use annot::{
    AnnotationOperation, apply_annotation_operation, apply_annotation_operation_overwrite,
};
pub use error::PdfEditError;
pub use pages::{
    PageOperation, apply_page_operations, apply_page_operations_overwrite, extract_pages,
    merge_pdfs, parse_page_range,
};
pub use risks::{EditRisks, page_edit_risks, page_edit_risks_in_doc};

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use lopdf::{
    Dictionary, Document, Object, ObjectId, Stream,
    content::{Content, Operation},
};
use woffices_core::{EditOperation, PdfColor, PdfRect};

use crate::redact::UserRect;

/// Resultado de una operación de guardado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditReport {
    /// Archivo final escrito.
    pub output: PathBuf,
    /// Número de operaciones aplicadas.
    pub operations_applied: usize,
    /// Número de áreas redactadas (contenido eliminado del PDF).
    pub redactions_applied: usize,
}

/// Caja de una página en el espacio de usuario del PDF.
#[derive(Clone, Copy)]
struct PageBox {
    llx: f32,
    lly: f32,
    width: f32,
    height: f32,
    rotation: i16,
}

impl PageBox {
    /// Lee `MediaBox` y `/Rotate` de la página o de alguno de sus ancestros.
    fn from_doc(doc: &Document, page_id: ObjectId) -> Option<Self> {
        let mut current = Some(page_id);
        while let Some(id) = current {
            let dict = doc.get_object(id).ok()?.as_dict().ok()?;
            if let Ok(media) = dict.get(b"MediaBox").and_then(Object::as_array)
                && media.len() == 4
            {
                let x0 = media[0].as_float().ok()?;
                let y0 = media[1].as_float().ok()?;
                let x1 = media[2].as_float().ok()?;
                let y1 = media[3].as_float().ok()?;
                let rotation = dict
                    .get(b"Rotate")
                    .and_then(Object::as_i64)
                    .unwrap_or(0)
                    .rem_euclid(360) as i16;
                return Some(Self {
                    llx: x0.min(x1),
                    lly: y0.min(y1),
                    width: (x1 - x0).abs(),
                    height: (y1 - y0).abs(),
                    rotation,
                });
            }
            current = dict.get(b"Parent").and_then(Object::as_reference).ok();
        }
        None
    }

    /// Convierte un punto con origen arriba-izquierda de la página mostrada.
    fn point_to_user(self, x: f32, top_y: f32) -> (f32, f32) {
        match self.rotation {
            90 => (self.llx + top_y, self.lly + x),
            180 => (self.llx + self.width - x, self.lly + top_y),
            270 => (self.llx + self.width - top_y, self.lly + self.height - x),
            _ => (self.llx + x, self.lly + self.height - top_y),
        }
    }

    fn rect_to_user(self, rect: PdfRect) -> UserRect {
        let (left, bottom) = self.point_to_user(rect.x, rect.y + rect.height);
        let (right, top) = self.point_to_user(rect.x + rect.width, rect.y);
        UserRect {
            x0: left.min(right),
            y0: bottom.min(top),
            x1: left.max(right),
            y1: bottom.max(top),
        }
    }

    /// Ejes `(derecha, arriba_en_pantalla)` en espacio de usuario del PDF.
    fn screen_axes(self) -> ((f32, f32), (f32, f32)) {
        match self.rotation {
            90 => ((0.0, 1.0), (-1.0, 0.0)),
            180 => ((-1.0, 0.0), (0.0, -1.0)),
            270 => ((0.0, -1.0), (1.0, 0.0)),
            _ => ((1.0, 0.0), (0.0, 1.0)),
        }
    }

    /// Matriz `Tm` para dibujar texto orientado igual que en el visor.
    fn text_matrix(self, x: f32, top_y: f32) -> [f32; 6] {
        let ((rx, ry), (ux, uy)) = self.screen_axes();
        let (tx, ty) = self.point_to_user(x, top_y);
        [rx, ry, ux, uy, tx, ty]
    }

    /// Matriz `cm` para dibujar una imagen orientada igual que en el visor.
    fn image_matrix(self, rect: PdfRect) -> [f32; 6] {
        let ((rx, ry), (ux, uy)) = self.screen_axes();
        let (tx, ty) = self.point_to_user(rect.x, rect.y + rect.height);
        [
            rx * rect.width,
            ry * rect.width,
            ux * rect.height,
            uy * rect.height,
            tx,
            ty,
        ]
    }
}

struct ImagePlacement {
    name: Vec<u8>,
    object_id: ObjectId,
}

/// Busca el primer nombre libre en una categoría de `Resources` con el prefijo dado.
fn pick_unique_resource_name(
    doc: &Document,
    page_id: ObjectId,
    category: &[u8],
    prefix: &str,
    reserved: &mut Vec<Vec<u8>>,
) -> Vec<u8> {
    let mut existing: Vec<Vec<u8>> = Vec::new();
    let mut current = Some(page_id);
    while let Some(id) = current {
        let Ok(page) = doc.get_object(id).and_then(Object::as_dict) else {
            break;
        };
        let resources_dict = match page.get(b"Resources") {
            Ok(Object::Dictionary(dict)) => Some(dict),
            Ok(Object::Reference(res_id)) => {
                doc.get_object(*res_id).ok().and_then(|o| o.as_dict().ok())
            }
            _ => None,
        };
        if let Some(res) = resources_dict {
            let subdict = match res.get(category) {
                Ok(Object::Dictionary(dict)) => Some(dict),
                Ok(Object::Reference(sub_id)) => {
                    doc.get_object(*sub_id).ok().and_then(|o| o.as_dict().ok())
                }
                _ => None,
            };
            if let Some(sub) = subdict {
                for (key, _) in sub.iter() {
                    existing.push(key.clone());
                }
            }
        }
        current = page.get(b"Parent").and_then(Object::as_reference).ok();
    }

    let mut index: usize = 0;
    loop {
        let candidate = format!("{prefix}{index}").into_bytes();
        if !existing.contains(&candidate) && !reserved.contains(&candidate) {
            reserved.push(candidate.clone());
            return candidate;
        }
        index += 1;
    }
}

/// Aplica operaciones de overlay y guarda una copia nueva.
///
/// El archivo origen no se modifica. El destino se escribe de forma atómica
/// (archivo temporal en la misma carpeta + renombre).
pub fn apply_edits(
    source: &Path,
    target: &Path,
    operations: &[EditOperation],
) -> Result<EditReport, PdfEditError> {
    if operations.is_empty() {
        return Err(PdfEditError::InvalidOperation {
            detail: "no hay operaciones para aplicar".to_owned(),
        });
    }
    if same_path(source, target) {
        return Err(PdfEditError::InvalidOperation {
            detail: "el archivo destino debe ser distinto al original; usa «Guardar como»"
                .to_owned(),
        });
    }

    let mut doc = Document::load(source).map_err(|detail| PdfEditError::Read {
        path: source.to_path_buf(),
        detail,
    })?;

    let redactions_applied = apply_operations_to_doc(&mut doc, operations, target)?;
    save_atomically(&mut doc, target)?;

    Ok(EditReport {
        output: target.to_path_buf(),
        operations_applied: operations.len(),
        redactions_applied,
    })
}

/// Aplica operaciones creando primero un respaldo `.bak` único y sobrescribiendo
/// el archivo original de forma atómica.
///
/// El llamante debe asegurarse de que el lector (PDFium) ya haya cerrado el
/// handle del archivo en Windows antes de invocar esta función.
pub fn apply_edits_overwrite_with_backup(
    source: &Path,
    operations: &[EditOperation],
) -> Result<(EditReport, PathBuf), PdfEditError> {
    if operations.is_empty() {
        return Err(PdfEditError::InvalidOperation {
            detail: "no hay operaciones para aplicar".to_owned(),
        });
    }

    let mut doc = Document::load(source).map_err(|detail| PdfEditError::Read {
        path: source.to_path_buf(),
        detail,
    })?;
    let redactions_applied = apply_operations_to_doc(&mut doc, operations, source)?;
    let backup = backup_and_overwrite(&mut doc, source)?;

    Ok((
        EditReport {
            output: source.to_path_buf(),
            operations_applied: operations.len(),
            redactions_applied,
        },
        backup,
    ))
}

/// Caché en memoria del `lopdf::Document` original para generar vistas previas
/// rápidas sin re-parsear el archivo en cada cambio del usuario.
#[derive(Default)]
pub struct PreviewDocCache {
    cached: Option<CachedDocument>,
}

struct CachedDocument {
    source: PathBuf,
    file_len: u64,
    modified: Option<std::time::SystemTime>,
    doc: Document,
    /// Mapa `page_number (base 1) -> ObjectId` precomputado al cargar el archivo.
    pages: BTreeMap<u32, ObjectId>,
    /// Mini-PDF base de 1 página cacheado para evitar re-extraer la misma página en cada cambio.
    base_page: Option<(usize, Document)>,
}

impl PreviewDocCache {
    /// Crea una caché vacía.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Libera el documento en caché (p. ej. al cerrar el documento activo).
    pub fn clear(&mut self) {
        self.cached = None;
    }

    /// Aplica únicamente las operaciones de `page` sobre un clon en memoria del
    /// PDF origen y devuelve los bytes resultantes para previsualización PDFium.
    pub fn render_page_to_bytes(
        &mut self,
        source: &Path,
        page: usize,
        operations: &[EditOperation],
    ) -> Result<Vec<u8>, PdfEditError> {
        let page_ops: Vec<EditOperation> = operations
            .iter()
            .filter(|op| operation_page(op) == page)
            .cloned()
            .collect();
        if page_ops.is_empty() {
            return Err(PdfEditError::InvalidOperation {
                detail: "no hay operaciones para previsualizar en esta página".to_owned(),
            });
        }

        let meta = std::fs::metadata(source).ok();
        let file_len = meta.as_ref().map_or(0, std::fs::Metadata::len);
        let modified = meta.as_ref().and_then(|m| m.modified().ok());
        let cache_hit = self.cached.as_ref().is_some_and(|entry| {
            entry.source == source && entry.file_len == file_len && entry.modified == modified
        });
        if !cache_hit {
            let doc = Document::load(source).map_err(|detail| PdfEditError::Read {
                path: source.to_path_buf(),
                detail,
            })?;
            let pages = doc.get_pages();
            self.cached = Some(CachedDocument {
                source: source.to_path_buf(),
                file_len,
                modified,
                doc,
                pages,
                base_page: None,
            });
        }

        let cached = self
            .cached
            .as_mut()
            .ok_or_else(|| PdfEditError::InvalidOperation {
                detail: "la caché de vista previa no está inicializada".to_owned(),
            })?;
        let mut working = match &cached.base_page {
            Some((cached_page, base)) if *cached_page == page => base.clone(),
            _ => {
                let extracted =
                    extract_single_page_doc_with_pages(&cached.doc, &cached.pages, page)?;
                cached.base_page = Some((page, extracted.clone()));
                extracted
            }
        };
        let remapped_ops: Vec<EditOperation> = page_ops
            .iter()
            .map(|op| remap_operation_page(op, 0))
            .collect();
        apply_operations_to_doc(&mut working, &remapped_ops, source)?;
        encode_document_bytes(&mut working, source)
    }
}

fn remap_operation_page(op: &EditOperation, new_page: usize) -> EditOperation {
    match op.clone() {
        EditOperation::CoverRect { rect, color, .. } => EditOperation::CoverRect {
            page: new_page,
            rect,
            color,
        },
        EditOperation::RedactRect { rect, .. } => EditOperation::RedactRect {
            page: new_page,
            rect,
        },
        EditOperation::ReplaceText {
            rect,
            original,
            replacement,
            ..
        } => EditOperation::ReplaceText {
            page: new_page,
            rect,
            original,
            replacement,
        },
        EditOperation::AddText {
            x,
            y,
            text,
            font_size,
            color,
            family,
            bold,
            italic,
            ..
        } => EditOperation::AddText {
            page: new_page,
            x,
            y,
            text,
            font_size,
            color,
            family,
            bold,
            italic,
        },
        EditOperation::TextBox(mut tb) => {
            tb.page = new_page;
            EditOperation::TextBox(tb)
        }
        EditOperation::InsertImage {
            rect,
            pixels,
            pixel_width,
            pixel_height,
            ..
        } => EditOperation::InsertImage {
            page: new_page,
            rect,
            pixels,
            pixel_width,
            pixel_height,
        },
        EditOperation::TransformImage {
            original_rect,
            rect,
            quarter_turns,
            flip_x,
            flip_y,
            replacement,
            ..
        } => EditOperation::TransformImage {
            page: new_page,
            original_rect,
            rect,
            quarter_turns,
            flip_x,
            flip_y,
            replacement,
        },
        EditOperation::Highlight { rects, color, .. } => EditOperation::Highlight {
            page: new_page,
            rects,
            color,
        },
        EditOperation::StickyNote {
            rect,
            contents,
            color,
            ..
        } => EditOperation::StickyNote {
            page: new_page,
            rect,
            contents,
            color,
        },
        other => other,
    }
}

/// Extrae únicamente `page_index` (base 0) y sus objetos alcanzables a un mini-PDF de 1 página.
///
/// Evita clonar documentos de cientos o miles de páginas en cada cambio durante la vista previa
/// y corta referencias de navegación (`/Annots`, `/Parent`, `/P`, `/Outlines`, etc.) para que
/// un enlace interno no arrastre el árbol `/Pages` completo.
#[cfg(test)]
fn extract_single_page_doc(
    source_doc: &Document,
    page_index: usize,
) -> Result<Document, PdfEditError> {
    let pages = source_doc.get_pages();
    extract_single_page_doc_with_pages(source_doc, &pages, page_index)
}

fn extract_single_page_doc_with_pages(
    source_doc: &Document,
    pages: &BTreeMap<u32, ObjectId>,
    page_index: usize,
) -> Result<Document, PdfEditError> {
    let page_number = u32::try_from(page_index.saturating_add(1))
        .map_err(|_| PdfEditError::MissingPage { page: page_index })?;
    let page_id = pages
        .get(&page_number)
        .copied()
        .ok_or(PdfEditError::MissingPage { page: page_index })?;

    let mut page_dict = source_doc
        .get_object(page_id)
        .and_then(Object::as_dict)
        .cloned()
        .map_err(|_| PdfEditError::MissingPage { page: page_index })?;

    // Propaga atributos heredables del árbol `/Pages` antes de desligar `/Parent`.
    let mut ancestor_ref = page_dict.get(b"Parent").and_then(Object::as_reference).ok();
    let mut visited_ancestors = std::collections::BTreeSet::new();
    while let Some(anc_id) = ancestor_ref {
        if !visited_ancestors.insert(anc_id) {
            break;
        }
        let Ok(anc_dict) = source_doc.get_object(anc_id).and_then(Object::as_dict) else {
            break;
        };
        for key in [b"MediaBox".as_slice(), b"CropBox", b"Resources", b"Rotate"] {
            if !page_dict.has(key)
                && let Ok(val) = anc_dict.get(key)
            {
                page_dict.set(key, val.clone());
            }
        }
        ancestor_ref = anc_dict.get(b"Parent").and_then(Object::as_reference).ok();
    }

    let _ = page_dict.remove(b"Parent");
    let _ = page_dict.remove(b"StructParents");
    let _ = page_dict.remove(b"B");
    // Un enlace `/Link` en `/Annots` suele apuntar a otra página cuyo `/Parent`
    // arrastra el árbol `/Pages` completo (cientos o miles de páginas).
    let _ = page_dict.remove(b"Annots");

    let mut mini = Document::with_version(source_doc.version.clone());
    let mut stack = Vec::new();
    collect_object_refs(&Object::Dictionary(page_dict.clone()), &mut stack);

    let mut copied = std::collections::BTreeSet::new();
    copied.insert(page_id);
    let mut max_num = page_id.0;

    while let Some(ref_id) = stack.pop() {
        if !copied.insert(ref_id) {
            continue;
        }
        max_num = max_num.max(ref_id.0);
        if let Ok(obj) = source_doc.get_object(ref_id) {
            collect_object_refs(obj, &mut stack);
            mini.objects.insert(ref_id, obj.clone());
        }
    }

    mini.max_id = max_num;
    let pages_id = (max_num.saturating_add(1), 0);
    let catalog_id = (max_num.saturating_add(2), 0);
    mini.max_id = catalog_id.0;

    page_dict.set("Parent", Object::Reference(pages_id));
    mini.objects.insert(page_id, Object::Dictionary(page_dict));

    let mut pages_dict = Dictionary::new();
    pages_dict.set("Type", Object::Name(b"Pages".to_vec()));
    pages_dict.set("Kids", Object::Array(vec![Object::Reference(page_id)]));
    pages_dict.set("Count", Object::Integer(1));
    mini.objects
        .insert(pages_id, Object::Dictionary(pages_dict));

    let mut catalog_dict = Dictionary::new();
    catalog_dict.set("Type", Object::Name(b"Catalog".to_vec()));
    catalog_dict.set("Pages", Object::Reference(pages_id));
    mini.objects
        .insert(catalog_id, Object::Dictionary(catalog_dict));

    mini.trailer.set("Root", Object::Reference(catalog_id));
    Ok(mini)
}

fn collect_object_refs(obj: &Object, stack: &mut Vec<ObjectId>) {
    match obj {
        Object::Reference(id) => stack.push(*id),
        Object::Array(items) => {
            for item in items {
                collect_object_refs(item, stack);
            }
        }
        Object::Dictionary(dict) => {
            for (key, val) in dict.iter() {
                if is_navigation_key(key) {
                    continue;
                }
                collect_object_refs(val, stack);
            }
        }
        Object::Stream(stream) => {
            for (key, val) in stream.dict.iter() {
                if is_navigation_key(key) {
                    continue;
                }
                collect_object_refs(val, stack);
            }
        }
        _ => {}
    }
}

fn is_navigation_key(key: &[u8]) -> bool {
    matches!(
        key,
        b"Parent"
            | b"P"
            | b"Prev"
            | b"Next"
            | b"First"
            | b"Last"
            | b"StructTreeRoot"
            | b"Outlines"
            | b"Names"
            | b"Metadata"
            | b"AA"
            | b"Dests"
            | b"Threads"
            | b"OpenAction"
    )
}

/// Aplica `operations` sobre `source` y devuelve el PDF resultante en memoria
/// sin modificar el disco.
pub fn apply_edits_to_bytes(
    source: &Path,
    operations: &[EditOperation],
) -> Result<Vec<u8>, PdfEditError> {
    if operations.is_empty() {
        return Err(PdfEditError::InvalidOperation {
            detail: "no hay operaciones para aplicar".to_owned(),
        });
    }
    let mut doc = Document::load(source).map_err(|detail| PdfEditError::Read {
        path: source.to_path_buf(),
        detail,
    })?;
    apply_operations_to_doc(&mut doc, operations, source)?;
    encode_document_bytes(&mut doc, source)
}

fn apply_operations_to_doc(
    doc: &mut Document,
    operations: &[EditOperation],
    target_label: &Path,
) -> Result<usize, PdfEditError> {
    let mut ops_by_page: BTreeMap<usize, Vec<&EditOperation>> = BTreeMap::new();
    for op in operations {
        ops_by_page.entry(operation_page(op)).or_default().push(op);
    }

    let redactions_applied = operations
        .iter()
        .filter(|op| matches!(op, EditOperation::RedactRect { .. }))
        .count();
    let pages = doc.get_pages();
    for (page_index, page_ops) in &ops_by_page {
        let page_number = u32::try_from(page_index.saturating_add(1))
            .map_err(|_| PdfEditError::MissingPage { page: *page_index })?;
        let page_id = pages
            .get(&page_number)
            .copied()
            .ok_or(PdfEditError::MissingPage { page: *page_index })?;
        let page_box = PageBox::from_doc(doc, page_id)
            .ok_or(PdfEditError::MissingPageSize { page: *page_index })?;

        apply_page_ops(doc, page_id, *page_index, page_box, page_ops, target_label)?;
    }

    Ok(redactions_applied)
}

fn encode_document_bytes(doc: &mut Document, target_label: &Path) -> Result<Vec<u8>, PdfEditError> {
    strip_stale_trailer_keys(&mut doc.trailer);
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(|detail| PdfEditError::Save {
        path: target_label.to_path_buf(),
        detail: lopdf::Error::IO(detail),
    })?;
    Ok(out)
}

fn operation_page(op: &EditOperation) -> usize {
    match op {
        EditOperation::CoverRect { page, .. }
        | EditOperation::RedactRect { page, .. }
        | EditOperation::ReplaceText { page, .. }
        | EditOperation::AddText { page, .. }
        | EditOperation::InsertImage { page, .. }
        | EditOperation::TransformImage { page, .. }
        | EditOperation::Highlight { page, .. }
        | EditOperation::StickyNote { page, .. } => *page,
        EditOperation::TextBox(tb) => tb.page,
        // EditOperation es #[non_exhaustive]: fallback defensivo.
        _ => usize::MAX,
    }
}

fn apply_page_ops(
    doc: &mut Document,
    page_id: ObjectId,
    page: usize,
    page_box: PageBox,
    operations: &[&EditOperation],
    target: &Path,
) -> Result<(), PdfEditError> {
    let replacements: Vec<redact::TextReplacement> = operations
        .iter()
        .filter_map(|op| match op {
            EditOperation::ReplaceText {
                rect,
                original,
                replacement,
                ..
            } => {
                let user = page_box.rect_to_user(*rect);
                (user.x1 > user.x0 && user.y1 > user.y0).then(|| redact::TextReplacement {
                    rect: user,
                    original: original.clone(),
                    replacement: replacement.clone(),
                })
            }
            _ => None,
        })
        .collect();
    if !replacements.is_empty() {
        redact::replace_page_text(doc, page_id, page, &replacements, target)?;
    }

    let redactions: Vec<UserRect> = operations
        .iter()
        .filter_map(|op| match op {
            EditOperation::RedactRect { rect, .. } => {
                let user = page_box.rect_to_user(*rect);
                (user.x1 > user.x0 && user.y1 > user.y0).then_some(user)
            }
            _ => None,
        })
        .collect();
    if !redactions.is_empty() {
        redact::redact_page(doc, page_id, page, &redactions, target)?;
    }

    let mut image_transforms: Vec<redact::ImageTransform<'_>> = operations
        .iter()
        .filter_map(|op| match op {
            EditOperation::TransformImage {
                original_rect,
                rect,
                quarter_turns,
                flip_x,
                flip_y,
                replacement,
                ..
            } => {
                let original = page_box.rect_to_user(*original_rect);
                let target_rect = page_box.rect_to_user(*rect);
                (original.x1 > original.x0
                    && original.y1 > original.y0
                    && target_rect.x1 > target_rect.x0
                    && target_rect.y1 > target_rect.y0)
                    .then_some(redact::ImageTransform {
                        original,
                        target: target_rect,
                        quarter_turns: *quarter_turns,
                        flip_x: *flip_x,
                        flip_y: *flip_y,
                        replacement: replacement.as_deref(),
                        matched: false,
                    })
            }
            _ => None,
        })
        .collect();
    if !image_transforms.is_empty() {
        redact::transform_page_images(doc, page_id, page, &mut image_transforms, target)?;
    }

    // Elimina realmente los glifos originales bajo cada `TextBox` (incluyendo Type3/Type0 de Chrome/Skia).
    // Si una caja no logró borrar glifos (p. ej. texto escaneado), cae a cubierta visual opaca.
    let textbox_orig_rects: Vec<UserRect> = operations
        .iter()
        .filter_map(|op| match op {
            EditOperation::TextBox(tb) => tb.original_rect.map(|r| page_box.rect_to_user(r)),
            _ => None,
        })
        .filter(|user| user.x1 > user.x0 && user.y1 > user.y0)
        .collect();
    let textbox_removed_meta = if !textbox_orig_rects.is_empty() {
        redact::remove_text_for_textbox(doc, page_id, page, &textbox_orig_rects, target)?
    } else {
        Vec::new()
    };
    let mut tb_removal_cursor = 0_usize;

    let mut content = Content {
        operations: Vec::new(),
    };
    let mut reserved_fonts = Vec::new();
    let mut reserved_gs = Vec::new();
    let mut reserved_images = Vec::new();
    let mut font_map: BTreeMap<&'static str, Vec<u8>> = BTreeMap::new();
    let mut alpha_gs: Option<(Vec<u8>, f32)> = None;
    let mut image_placements: Vec<ImagePlacement> = Vec::new();

    content.operations.push(Operation::new("q", vec![]));

    for op in operations {
        match op {
            EditOperation::RedactRect { .. } | EditOperation::ReplaceText { .. } => {
                // Ya se aplicó reescribiendo el contenido original de la hoja.
            }
            EditOperation::CoverRect { rect, color, .. } => {
                if !rect.is_visible() {
                    continue;
                }
                let gs_name = if color.a < 1.0 {
                    let a = color.a.clamp(0.0, 1.0);
                    Some(match &alpha_gs {
                        Some((name, _)) => name.clone(),
                        None => {
                            let name = pick_unique_resource_name(
                                doc,
                                page_id,
                                b"ExtGState",
                                "WoffGs",
                                &mut reserved_gs,
                            );
                            alpha_gs = Some((name.clone(), a));
                            name
                        }
                    })
                } else {
                    None
                };
                push_fill_rect(&mut content, *rect, *color, page_box, gs_name.as_deref());
            }
            EditOperation::AddText {
                x,
                y,
                text,
                font_size,
                color,
                family,
                bold,
                italic,
                ..
            } => {
                if text.is_empty() || *font_size <= 0.0 {
                    continue;
                }
                let base_font = family.base_font_name(*bold, *italic);
                let fname = match font_map.get(base_font) {
                    Some(name) => name.clone(),
                    None => {
                        let name = pick_unique_resource_name(
                            doc,
                            page_id,
                            b"Font",
                            "WoffF",
                            &mut reserved_fonts,
                        );
                        font_map.insert(base_font, name.clone());
                        name
                    }
                };
                let gs_name = if color.a < 1.0 {
                    let a = color.a.clamp(0.0, 1.0);
                    Some(match &alpha_gs {
                        Some((name, _)) => name.clone(),
                        None => {
                            let name = pick_unique_resource_name(
                                doc,
                                page_id,
                                b"ExtGState",
                                "WoffGs",
                                &mut reserved_gs,
                            );
                            alpha_gs = Some((name.clone(), a));
                            name
                        }
                    })
                } else {
                    None
                };
                push_text(
                    &mut content,
                    TextOp {
                        x: *x,
                        top_y: *y,
                        text,
                        font_size: *font_size,
                        color: *color,
                        font_name: &fname,
                        word_space: 0.0,
                        letter_spacing: 0.0,
                    },
                    page_box,
                    gs_name.as_deref(),
                );
            }
            EditOperation::TextBox(tb) => {
                let removed_meta = if let Some(orig) = tb.original_rect
                    && orig.is_visible()
                {
                    let user = page_box.rect_to_user(orig);
                    if user.x1 > user.x0 && user.y1 > user.y0 {
                        let meta = textbox_removed_meta
                            .get(tb_removal_cursor)
                            .cloned()
                            .flatten();
                        tb_removal_cursor += 1;
                        meta
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some(orig) = tb.original_rect
                    && orig.is_visible()
                    && removed_meta.is_none()
                {
                    let gs_name = if tb.bg_color.a < 1.0 {
                        let a = tb.bg_color.a.clamp(0.0, 1.0);
                        Some(match &alpha_gs {
                            Some((name, _)) => name.clone(),
                            None => {
                                let name = pick_unique_resource_name(
                                    doc,
                                    page_id,
                                    b"ExtGState",
                                    "WoffGs",
                                    &mut reserved_gs,
                                );
                                alpha_gs = Some((name.clone(), a));
                                name
                            }
                        })
                    } else {
                        None
                    };
                    push_fill_rect(
                        &mut content,
                        orig,
                        tb.bg_color,
                        page_box,
                        gs_name.as_deref(),
                    );
                }
                if tb.text.is_empty() || tb.font_size <= 0.0 || !tb.rect.is_visible() {
                    continue;
                }
                let default_style =
                    woffices_core::TextSpanStyle::new(tb.family, tb.bold, tb.italic, tb.color);
                let has_mixed_spans = !tb.spans.is_empty()
                    && tb.spans.iter().map(|s| s.text.len()).sum::<usize>() == tb.text.len();
                if has_mixed_spans {
                    let gs_name = if tb.spans.iter().any(|s| s.style.color.a < 1.0) {
                        let a = tb
                            .spans
                            .iter()
                            .map(|s| s.style.color.a.clamp(0.0, 1.0))
                            .fold(1.0_f32, f32::min);
                        Some(match &alpha_gs {
                            Some((name, _)) => name.clone(),
                            None => {
                                let name = pick_unique_resource_name(
                                    doc,
                                    page_id,
                                    b"ExtGState",
                                    "WoffGs",
                                    &mut reserved_gs,
                                );
                                alpha_gs = Some((name.clone(), a));
                                name
                            }
                        })
                    } else {
                        None
                    };
                    let step = tb.font_size * tb.line_height.clamp(1.0, 2.5);
                    let paragraphs = if tb.align == woffices_core::PdfTextAlign::Justify {
                        split_styled_paragraphs(&tb.text, &tb.spans)
                    } else {
                        vec![(tb.text.clone(), tb.spans.clone())]
                    };
                    let tracking = if tb.letter_spacing.is_finite() {
                        tb.letter_spacing.clamp(-1.0, 10.0)
                    } else {
                        0.0
                    };
                    let mut line_idx = 0_usize;
                    for (para_idx, (para_text, para_spans)) in paragraphs.iter().enumerate() {
                        let para_indent = if para_idx == 0 {
                            tb.first_line_indent
                        } else {
                            0.0
                        };
                        let styled_lines = woffices_core::wrap_styled_lines_with_tracking(
                            para_text,
                            para_spans,
                            tb.rect.width,
                            tb.font_size,
                            default_style,
                            para_indent,
                            tracking,
                        );
                        let para_len = styled_lines.len();
                        for (local_idx, line_spans) in styled_lines.iter().enumerate() {
                            if line_spans.is_empty() {
                                line_idx += 1;
                                continue;
                            }
                            let is_last_in_para = local_idx + 1 == para_len;
                            let line_w: f32 = line_spans
                                .iter()
                                .map(|s| {
                                    woffices_core::estimate_text_width_with_tracking(
                                        &s.text,
                                        tb.font_size * s.style.script.size_scale(),
                                        s.style.family,
                                        s.style.bold,
                                        tracking,
                                    )
                                })
                                .sum();
                            let indent_here = if line_idx == 0 {
                                tb.first_line_indent.max(0.0)
                            } else {
                                0.0
                            };
                            let spaces: usize = line_spans
                                .iter()
                                .map(|s| s.text.bytes().filter(|&b| b == b' ').count())
                                .sum();
                            let extra_w = (tb.rect.width - indent_here - line_w).max(0.0);
                            let word_space = if tb.align == woffices_core::PdfTextAlign::Justify
                                && !is_last_in_para
                                && spaces > 0
                                && extra_w > 0.01
                                && extra_w <= tb.rect.width * 0.65
                            {
                                extra_w / spaces as f32
                            } else {
                                0.0
                            };
                            let mut x = match tb.align {
                                woffices_core::PdfTextAlign::Left
                                | woffices_core::PdfTextAlign::Justify => tb.rect.x + indent_here,
                                woffices_core::PdfTextAlign::Center => {
                                    tb.rect.x + ((tb.rect.width - line_w) * 0.5).max(0.0)
                                }
                                woffices_core::PdfTextAlign::Right => {
                                    tb.rect.x + (tb.rect.width - line_w).max(0.0)
                                }
                            };
                            let base_top_y = tb.rect.y + tb.font_size + (line_idx as f32) * step;
                            for span in line_spans {
                                let span_font_size = tb.font_size * span.style.script.size_scale();
                                let top_y = base_top_y
                                    + tb.font_size * span.style.script.baseline_offset_em();
                                let base_font = span
                                    .style
                                    .family
                                    .base_font_name(span.style.bold, span.style.italic);
                                let fname = match font_map.get(base_font) {
                                    Some(name) => name.clone(),
                                    None => {
                                        let name = pick_unique_resource_name(
                                            doc,
                                            page_id,
                                            b"Font",
                                            "WoffF",
                                            &mut reserved_fonts,
                                        );
                                        font_map.insert(base_font, name.clone());
                                        name
                                    }
                                };
                                push_text(
                                    &mut content,
                                    TextOp {
                                        x,
                                        top_y,
                                        text: &span.text,
                                        font_size: span_font_size,
                                        color: span.style.color,
                                        font_name: &fname,
                                        word_space,
                                        letter_spacing: tracking,
                                    },
                                    page_box,
                                    gs_name.as_deref(),
                                );
                                let span_spaces =
                                    span.text.bytes().filter(|&b| b == b' ').count() as f32;
                                let drawn_w = woffices_core::estimate_text_width_with_tracking(
                                    &span.text,
                                    span_font_size,
                                    span.style.family,
                                    span.style.bold,
                                    tracking,
                                ) + span_spaces * word_space;
                                if span.style.underline || span.style.strikethrough {
                                    push_text_decoration(
                                        &mut content,
                                        TextDecorationOp {
                                            x,
                                            top_y,
                                            width: drawn_w,
                                            font_size: span_font_size,
                                            color: span.style.color,
                                            underline: span.style.underline,
                                            strikethrough: span.style.strikethrough,
                                        },
                                        page_box,
                                        gs_name.as_deref(),
                                    );
                                }
                                x += drawn_w;
                            }
                            line_idx += 1;
                        }
                    }
                    continue;
                }
                let eff_bold = tb.bold
                    || (tb.preserve_original_font
                        && removed_meta.as_ref().is_some_and(|m| m.is_bold));
                let eff_italic = tb.italic
                    || (tb.preserve_original_font
                        && removed_meta.as_ref().is_some_and(|m| m.is_italic));
                let tracking = if tb.letter_spacing.is_finite() {
                    tb.letter_spacing.clamp(-1.0, 10.0)
                } else {
                    0.0
                };
                let eff_font_size = tb.font_size * tb.script.size_scale();
                let (lines, is_last_flags): (Vec<String>, Vec<bool>) =
                    if tb.align == woffices_core::PdfTextAlign::Justify {
                        let mut out_lines = Vec::new();
                        let mut out_last = Vec::new();
                        for (para_idx, raw_para) in tb.text.split('\n').enumerate() {
                            let indent = if para_idx == 0 {
                                tb.first_line_indent
                            } else {
                                0.0
                            };
                            let wrapped = woffices_core::wrap_text_lines_with_tracking(
                                raw_para,
                                tb.rect.width,
                                eff_font_size,
                                tb.family,
                                eff_bold,
                                indent,
                                tracking,
                            );
                            let len = wrapped.len();
                            for (i, line) in wrapped.into_iter().enumerate() {
                                out_lines.push(line);
                                out_last.push(i + 1 == len);
                            }
                        }
                        (out_lines, out_last)
                    } else {
                        let wrapped = woffices_core::wrap_text_lines_with_tracking(
                            &tb.text,
                            tb.rect.width,
                            eff_font_size,
                            tb.family,
                            eff_bold,
                            tb.first_line_indent,
                            tracking,
                        );
                        let flags = vec![true; wrapped.len()];
                        (wrapped, flags)
                    };
                // Reutiliza la fuente original exacta del PDF cuando el usuario no
                // cambió familia/peso y todos los glifos existen en su codificación.
                let reuse_original = tb
                    .preserve_original_font
                    .then_some(removed_meta.as_ref())
                    .flatten()
                    .and_then(|meta| {
                        let orig_name = meta.font_name.as_ref()?;
                        let all_glyphs_valid = lines.iter().all(|line| {
                            line.chars().all(|ch| {
                                if ch.is_whitespace() {
                                    return true;
                                }
                                if meta.is_type0_or_subset && !meta.original_chars.contains(&ch) {
                                    return false;
                                }
                                if let Some(widths) = &meta.widths {
                                    let mut buf = [0_u8; 4];
                                    let s = ch.encode_utf8(&mut buf);
                                    let Ok(bytes) = meta.encoding.encode_str(s) else {
                                        return false;
                                    };
                                    if bytes.len() == 1
                                        && !widths
                                            .get(usize::from(bytes[0]))
                                            .is_some_and(|&adv| adv > 0.01)
                                    {
                                        return false;
                                    }
                                }
                                true
                            })
                        });
                        if !all_glyphs_valid {
                            return None;
                        }
                        let encoded_lines: Result<Vec<Vec<u8>>, String> = lines
                            .iter()
                            .map(|line| meta.encoding.encode_str(line))
                            .collect();
                        let use_hex = meta.encoding.is_tounicode() || meta.encoding.code_len() > 1;
                        let encoded_words =
                            if use_hex && tb.align == woffices_core::PdfTextAlign::Justify {
                                lines
                                    .iter()
                                    .map(|line| {
                                        line.split(' ')
                                            .map(|w| meta.encoding.encode_str(w))
                                            .collect::<Result<Vec<_>, _>>()
                                    })
                                    .collect::<Result<Vec<_>, _>>()
                                    .ok()
                            } else {
                                None
                            };
                        encoded_lines.ok().map(|encoded| {
                            (
                                orig_name.clone(),
                                meta.font_y_flipped,
                                use_hex,
                                encoded,
                                meta.widths.clone(),
                                encoded_words,
                            )
                        })
                    });

                let fallback_fname = if reuse_original.is_none() {
                    let base_font = tb.family.base_font_name(eff_bold, eff_italic);
                    Some(match font_map.get(base_font) {
                        Some(name) => name.clone(),
                        None => {
                            let name = pick_unique_resource_name(
                                doc,
                                page_id,
                                b"Font",
                                "WoffF",
                                &mut reserved_fonts,
                            );
                            font_map.insert(base_font, name.clone());
                            name
                        }
                    })
                } else {
                    None
                };
                let gs_name = if tb.color.a < 1.0 {
                    let a = tb.color.a.clamp(0.0, 1.0);
                    Some(match &alpha_gs {
                        Some((name, _)) => name.clone(),
                        None => {
                            let name = pick_unique_resource_name(
                                doc,
                                page_id,
                                b"ExtGState",
                                "WoffGs",
                                &mut reserved_gs,
                            );
                            alpha_gs = Some((name.clone(), a));
                            name
                        }
                    })
                } else {
                    None
                };
                let step = tb.font_size * tb.line_height.clamp(1.0, 2.5);
                for (line_idx, line) in lines.iter().enumerate() {
                    if line.is_empty() {
                        continue;
                    }
                    let is_last_in_para = is_last_flags.get(line_idx).copied().unwrap_or(true);
                    let line_w = match &reuse_original {
                        Some((_, _, use_hex, encoded_lines, Some(widths), _)) if !*use_hex => {
                            let base_w = encoded_lines[line_idx]
                                .iter()
                                .map(|&b| widths.get(usize::from(b)).copied().unwrap_or(0.5))
                                .sum::<f32>()
                                * eff_font_size;
                            (base_w + (encoded_lines[line_idx].len() as f32) * tracking).max(0.0)
                        }
                        _ => woffices_core::estimate_text_width_with_tracking(
                            line,
                            eff_font_size,
                            tb.family,
                            eff_bold,
                            tracking,
                        ),
                    };
                    let indent_here = if line_idx == 0 {
                        tb.first_line_indent.max(0.0)
                    } else {
                        0.0
                    };
                    let can_justify = match &reuse_original {
                        Some((_, _, use_hex, _, _, encoded_words)) => {
                            !*use_hex || encoded_words.is_some()
                        }
                        None => true,
                    };
                    let spaces = line.bytes().filter(|&b| b == b' ').count();
                    let extra_w = (tb.rect.width - indent_here - line_w).max(0.0);
                    let word_space = if tb.align == woffices_core::PdfTextAlign::Justify
                        && !is_last_in_para
                        && can_justify
                        && spaces > 0
                        && extra_w > 0.01
                        && extra_w <= tb.rect.width * 0.65
                    {
                        extra_w / spaces as f32
                    } else {
                        0.0
                    };
                    let x = match tb.align {
                        woffices_core::PdfTextAlign::Left
                        | woffices_core::PdfTextAlign::Justify => tb.rect.x + indent_here,
                        woffices_core::PdfTextAlign::Center => {
                            tb.rect.x + ((tb.rect.width - line_w) * 0.5).max(0.0)
                        }
                        woffices_core::PdfTextAlign::Right => {
                            tb.rect.x + (tb.rect.width - line_w).max(0.0)
                        }
                    };
                    let top_y = tb.rect.y
                        + tb.font_size
                        + (line_idx as f32) * step
                        + tb.font_size * tb.script.baseline_offset_em();
                    if let Some((
                        ref orig_name,
                        y_flipped,
                        use_hex,
                        ref encoded_lines,
                        _,
                        ref encoded_words,
                    )) = reuse_original
                    {
                        if use_hex
                            && word_space > 0.001
                            && let Some(words_per_line) = encoded_words
                            && let Some(word_bytes_list) = words_per_line.get(line_idx)
                        {
                            // Fuentes Type0/CID: `Tw` solo afecta a `0x20`, así que
                            // colocamos cada palabra con su avance justificado exacto.
                            let space_w = woffices_core::estimate_text_width_with_tracking(
                                " ",
                                eff_font_size,
                                tb.family,
                                eff_bold,
                                tracking,
                            );
                            let mut cur_x = x;
                            for (word_str, word_bytes) in
                                line.split(' ').zip(word_bytes_list.iter())
                            {
                                if !word_str.is_empty() {
                                    push_raw_text_line(
                                        &mut content,
                                        RawTextLine {
                                            x: cur_x,
                                            top_y,
                                            encoded_bytes: word_bytes.clone(),
                                            format: lopdf::StringFormat::Hexadecimal,
                                            font_size: eff_font_size,
                                            color: tb.color,
                                            font_name: orig_name,
                                            y_flipped,
                                            page_box,
                                            gs_name: gs_name.as_deref(),
                                            word_space: 0.0,
                                            letter_spacing: 0.0,
                                        },
                                    );
                                }
                                let word_w = woffices_core::estimate_text_width_with_tracking(
                                    word_str,
                                    eff_font_size,
                                    tb.family,
                                    eff_bold,
                                    tracking,
                                );
                                cur_x += word_w + space_w + word_space;
                            }
                        } else {
                            let raw_bytes = encoded_lines[line_idx].clone();
                            let fmt = if use_hex {
                                lopdf::StringFormat::Hexadecimal
                            } else {
                                lopdf::StringFormat::Literal
                            };
                            push_raw_text_line(
                                &mut content,
                                RawTextLine {
                                    x,
                                    top_y,
                                    encoded_bytes: raw_bytes,
                                    format: fmt,
                                    font_size: eff_font_size,
                                    color: tb.color,
                                    font_name: orig_name,
                                    y_flipped,
                                    page_box,
                                    gs_name: gs_name.as_deref(),
                                    word_space: if use_hex { 0.0 } else { word_space },
                                    letter_spacing: if use_hex { 0.0 } else { tracking },
                                },
                            );
                        }
                    } else if let Some(ref fname) = fallback_fname {
                        push_text(
                            &mut content,
                            TextOp {
                                x,
                                top_y,
                                text: line,
                                font_size: eff_font_size,
                                color: tb.color,
                                font_name: fname,
                                word_space,
                                letter_spacing: tracking,
                            },
                            page_box,
                            gs_name.as_deref(),
                        );
                    }
                    if tb.underline || tb.strikethrough {
                        let drawn_w = line_w + (spaces as f32) * word_space;
                        push_text_decoration(
                            &mut content,
                            TextDecorationOp {
                                x,
                                top_y,
                                width: drawn_w,
                                font_size: eff_font_size,
                                color: tb.color,
                                underline: tb.underline,
                                strikethrough: tb.strikethrough,
                            },
                            page_box,
                            gs_name.as_deref(),
                        );
                    }
                }
            }
            EditOperation::InsertImage {
                rect,
                pixels,
                pixel_width,
                pixel_height,
                ..
            } => {
                if !rect.is_visible() || *pixel_width == 0 || *pixel_height == 0 {
                    continue;
                }
                let name = pick_unique_resource_name(
                    doc,
                    page_id,
                    b"XObject",
                    "WoffIm",
                    &mut reserved_images,
                );
                let object_id = add_image_xobject(doc, pixels, *pixel_width, *pixel_height)?;
                push_image(&mut content, &name, *rect, page_box);
                image_placements.push(ImagePlacement { name, object_id });
            }
            EditOperation::TransformImage { .. } => {
                // Aplicado sin pérdida sobre el operador `Do` antes de añadir overlays.
            }
            EditOperation::Highlight { rects, color, .. } => {
                annot::add_highlight_annot(doc, page_id, page_box, rects, *color);
            }
            EditOperation::StickyNote {
                rect,
                contents,
                color,
                ..
            } => {
                annot::add_sticky_note_annot(doc, page_id, page_box, *rect, contents, *color);
            }
            _ => {
                return Err(PdfEditError::InvalidOperation {
                    detail: "operación de edición no soportada por este motor".to_owned(),
                });
            }
        }
    }

    if content.operations.len() > 1 {
        content.operations.push(Operation::new("Q", vec![]));

        let mut encoded = content.encode().map_err(|detail| PdfEditError::Save {
            path: target.to_path_buf(),
            detail,
        })?;
        // Separa el stream añadido del anterior para evitar que tokens como `ET` y `q` se fusionen.
        encoded.insert(0, b'\n');
        let content_id = doc.add_object(Stream::new(Dictionary::new(), encoded));

        let fonts: Vec<(&'static str, Vec<u8>)> = font_map.into_iter().collect();
        ensure_page_resources(
            doc,
            page_id,
            &fonts,
            alpha_gs.as_ref().map(|(n, a)| (n.as_slice(), *a)),
            &image_placements,
            target,
        )?;
        append_content_to_page(doc, page_id, content_id, target)?;
    }
    Ok(())
}

fn push_fill_rect(
    content: &mut Content,
    rect: PdfRect,
    color: PdfColor,
    page_box: PageBox,
    gs_name: Option<&[u8]>,
) {
    let user = page_box.rect_to_user(rect);
    if let Some(name) = gs_name {
        content
            .operations
            .push(Operation::new("gs", vec![Object::Name(name.to_vec())]));
    }
    content.operations.push(Operation::new(
        "rg",
        vec![color.r.into(), color.g.into(), color.b.into()],
    ));
    content.operations.push(Operation::new(
        "re",
        vec![
            user.x0.into(),
            user.y0.into(),
            (user.x1 - user.x0).into(),
            (user.y1 - user.y0).into(),
        ],
    ));
    content.operations.push(Operation::new("f", vec![]));
}

struct TextOp<'a> {
    x: f32,
    top_y: f32,
    text: &'a str,
    font_size: f32,
    color: PdfColor,
    font_name: &'a [u8],
    word_space: f32,
    letter_spacing: f32,
}

struct TextDecorationOp {
    x: f32,
    top_y: f32,
    width: f32,
    font_size: f32,
    color: PdfColor,
    underline: bool,
    strikethrough: bool,
}

fn split_styled_paragraphs(
    text: &str,
    spans: &[woffices_core::TextSpan],
) -> Vec<(String, Vec<woffices_core::TextSpan>)> {
    let mut paragraphs = Vec::new();
    let mut cur_text = String::new();
    let mut cur_spans: Vec<woffices_core::TextSpan> = Vec::new();
    let mut char_styles = Vec::with_capacity(text.chars().count());
    for span in spans {
        for _ in span.text.chars() {
            char_styles.push(span.style);
        }
    }
    for (ch, style) in text.chars().zip(char_styles) {
        if ch == '\n' {
            paragraphs.push((
                std::mem::take(&mut cur_text),
                std::mem::take(&mut cur_spans),
            ));
            continue;
        }
        cur_text.push(ch);
        if let Some(last) = cur_spans.last_mut()
            && last.style == style
        {
            last.text.push(ch);
        } else {
            cur_spans.push(woffices_core::TextSpan {
                text: ch.to_string(),
                style,
            });
        }
    }
    paragraphs.push((cur_text, cur_spans));
    paragraphs
}

fn push_text_decoration(
    content: &mut Content,
    op: TextDecorationOp,
    page_box: PageBox,
    gs_name: Option<&[u8]>,
) {
    if op.width <= 0.0 || op.font_size <= 0.0 || (!op.underline && !op.strikethrough) {
        return;
    }
    let stroke_w = (op.font_size * 0.065).max(0.5);
    content.operations.push(Operation::new("q", vec![]));
    if let Some(name) = gs_name {
        content
            .operations
            .push(Operation::new("gs", vec![Object::Name(name.to_vec())]));
    }
    content.operations.push(Operation::new(
        "RG",
        vec![op.color.r.into(), op.color.g.into(), op.color.b.into()],
    ));
    content
        .operations
        .push(Operation::new("w", vec![stroke_w.into()]));
    let mut draw_line = |y_screen: f32| {
        let (x0, y0) = page_box.point_to_user(op.x, y_screen);
        let (x1, y1) = page_box.point_to_user(op.x + op.width, y_screen);
        content
            .operations
            .push(Operation::new("m", vec![x0.into(), y0.into()]));
        content
            .operations
            .push(Operation::new("l", vec![x1.into(), y1.into()]));
        content.operations.push(Operation::new("S", vec![]));
    };
    if op.underline {
        draw_line(op.top_y + op.font_size * 0.14);
    }
    if op.strikethrough {
        draw_line(op.top_y - op.font_size * 0.30);
    }
    content.operations.push(Operation::new("Q", vec![]));
}

struct RawTextLine<'a> {
    x: f32,
    top_y: f32,
    encoded_bytes: Vec<u8>,
    format: lopdf::StringFormat,
    font_size: f32,
    color: PdfColor,
    font_name: &'a [u8],
    y_flipped: bool,
    page_box: PageBox,
    gs_name: Option<&'a [u8]>,
    word_space: f32,
    letter_spacing: f32,
}

fn push_raw_text_line(content: &mut Content, spec: RawTextLine<'_>) {
    let RawTextLine {
        x,
        top_y,
        encoded_bytes,
        format,
        font_size,
        color,
        font_name,
        y_flipped,
        page_box,
        gs_name,
        word_space,
        letter_spacing,
    } = spec;
    if let Some(name) = gs_name {
        content
            .operations
            .push(Operation::new("gs", vec![Object::Name(name.to_vec())]));
    }
    let [a, b, c, d, tx, ty] = page_box.text_matrix(x, top_y);
    let y_sign = if y_flipped { -1.0 } else { 1.0 };
    content.operations.push(Operation::new("BT", vec![]));
    content.operations.push(Operation::new(
        "rg",
        vec![color.r.into(), color.g.into(), color.b.into()],
    ));
    content.operations.push(Operation::new(
        "Tf",
        vec![Object::Name(font_name.to_vec()), font_size.into()],
    ));
    content.operations.push(Operation::new(
        "Tm",
        vec![
            a.into(),
            b.into(),
            (c * y_sign).into(),
            (d * y_sign).into(),
            tx.into(),
            ty.into(),
        ],
    ));
    if word_space > 0.001 {
        content
            .operations
            .push(Operation::new("Tw", vec![word_space.into()]));
    }
    if letter_spacing.abs() > 0.001 {
        content
            .operations
            .push(Operation::new("Tc", vec![letter_spacing.into()]));
    }
    content.operations.push(Operation::new(
        "Tj",
        vec![Object::String(encoded_bytes, format)],
    ));
    if letter_spacing.abs() > 0.001 {
        content
            .operations
            .push(Operation::new("Tc", vec![0_f32.into()]));
    }
    if word_space > 0.001 {
        content
            .operations
            .push(Operation::new("Tw", vec![0_f32.into()]));
    }
    content.operations.push(Operation::new("ET", vec![]));
}

fn push_text(content: &mut Content, op: TextOp<'_>, page_box: PageBox, gs_name: Option<&[u8]>) {
    if let Some(name) = gs_name {
        content
            .operations
            .push(Operation::new("gs", vec![Object::Name(name.to_vec())]));
    }
    let line_height = op.font_size * 1.2;
    for (line_idx, line) in op.text.split('\n').enumerate() {
        if line.is_empty() {
            continue;
        }
        let y = op.top_y + (line_idx as f32) * line_height;
        let [a, b, c, d, tx, ty] = page_box.text_matrix(op.x, y);
        content.operations.push(Operation::new("BT", vec![]));
        content.operations.push(Operation::new(
            "rg",
            vec![op.color.r.into(), op.color.g.into(), op.color.b.into()],
        ));
        content.operations.push(Operation::new(
            "Tf",
            vec![Object::Name(op.font_name.to_vec()), op.font_size.into()],
        ));
        content.operations.push(Operation::new(
            "Tm",
            vec![a.into(), b.into(), c.into(), d.into(), tx.into(), ty.into()],
        ));
        if op.word_space > 0.001 {
            content
                .operations
                .push(Operation::new("Tw", vec![op.word_space.into()]));
        }
        if op.letter_spacing.abs() > 0.001 {
            content
                .operations
                .push(Operation::new("Tc", vec![op.letter_spacing.into()]));
        }
        content.operations.push(Operation::new(
            "Tj",
            vec![Object::string_literal(encode_pdf_text(line))],
        ));
        if op.letter_spacing.abs() > 0.001 {
            content
                .operations
                .push(Operation::new("Tc", vec![0_f32.into()]));
        }
        if op.word_space > 0.001 {
            content
                .operations
                .push(Operation::new("Tw", vec![0_f32.into()]));
        }
        content.operations.push(Operation::new("ET", vec![]));
    }
}

fn push_image(content: &mut Content, name: &[u8], rect: PdfRect, page_box: PageBox) {
    let [a, b, c, d, tx, ty] = page_box.image_matrix(rect);
    content.operations.push(Operation::new("q", vec![]));
    content.operations.push(Operation::new(
        "cm",
        vec![a.into(), b.into(), c.into(), d.into(), tx.into(), ty.into()],
    ));
    content
        .operations
        .push(Operation::new("Do", vec![Object::Name(name.to_vec())]));
    content.operations.push(Operation::new("Q", vec![]));
}

/// Codifica texto para una fuente Type1 estándar con `WinAnsiEncoding`.
fn encode_pdf_text(text: &str) -> Vec<u8> {
    encoding::encode_winansi_lossy(text)
}

pub(crate) fn add_image_xobject(
    doc: &mut Document,
    pixels: &[u8],
    width: u32,
    height: u32,
) -> Result<ObjectId, PdfEditError> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| PdfEditError::InvalidOperation {
            detail: "tamaño de imagen inválido".to_owned(),
        })?;
    if pixels.len() != expected {
        return Err(PdfEditError::InvalidOperation {
            detail: format!(
                "los píxeles de imagen no coinciden (esperado {expected}, recibido {})",
                pixels.len()
            ),
        });
    }

    let mut rgb = Vec::with_capacity((width as usize) * (height as usize) * 3);
    let mut alpha = Vec::with_capacity((width as usize) * (height as usize));
    let mut has_alpha = false;
    for px in pixels.as_chunks::<4>().0 {
        rgb.extend_from_slice(&[px[0], px[1], px[2]]);
        alpha.push(px[3]);
        if px[3] != 255 {
            has_alpha = true;
        }
    }

    let smask_id = if has_alpha {
        let mut smask = Dictionary::new();
        smask.set("Type", Object::Name(b"XObject".to_vec()));
        smask.set("Subtype", Object::Name(b"Image".to_vec()));
        smask.set("Width", i64::from(width));
        smask.set("Height", i64::from(height));
        smask.set("ColorSpace", Object::Name(b"DeviceGray".to_vec()));
        smask.set("BitsPerComponent", 8_i64);
        let mut stream = Stream::new(smask, alpha);
        let _ = stream.compress();
        Some(doc.add_object(stream))
    } else {
        None
    };

    let mut dict = Dictionary::new();
    dict.set("Type", Object::Name(b"XObject".to_vec()));
    dict.set("Subtype", Object::Name(b"Image".to_vec()));
    dict.set("Width", i64::from(width));
    dict.set("Height", i64::from(height));
    dict.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
    dict.set("BitsPerComponent", 8_i64);
    if let Some(smask_id) = smask_id {
        dict.set("SMask", Object::Reference(smask_id));
    }
    let mut stream = Stream::new(dict, rgb);
    let _ = stream.compress();
    Ok(doc.add_object(stream))
}

fn ensure_page_resources(
    doc: &mut Document,
    page_id: ObjectId,
    fonts: &[(&'static str, Vec<u8>)],
    alpha_gs: Option<(&[u8], f32)>,
    images: &[ImagePlacement],
    target: &Path,
) -> Result<(), PdfEditError> {
    let resources_id = ensure_resources_dict(doc, page_id, target)?;

    if !fonts.is_empty() {
        let font_ids: Vec<(Vec<u8>, ObjectId)> = fonts
            .iter()
            .map(|(base_font, name)| (name.clone(), find_or_create_standard_font(doc, base_font)))
            .collect();
        let font_dict_id = ensure_subdict(doc, resources_id, b"Font", target)?;
        if let Ok(font_dict) = doc
            .get_object_mut(font_dict_id)
            .and_then(Object::as_dict_mut)
        {
            for (name, font_id) in font_ids {
                font_dict.set(name, Object::Reference(font_id));
            }
        }
    }

    if let Some((name, alpha)) = alpha_gs {
        let gs_id = find_or_create_alpha_gs(doc, alpha);
        let ext_id = ensure_subdict(doc, resources_id, b"ExtGState", target)?;
        if let Ok(ext) = doc.get_object_mut(ext_id).and_then(Object::as_dict_mut) {
            ext.set(name.to_vec(), Object::Reference(gs_id));
        }
    }

    if !images.is_empty() {
        let xobj_id = ensure_subdict(doc, resources_id, b"XObject", target)?;
        if let Ok(xobj) = doc.get_object_mut(xobj_id).and_then(Object::as_dict_mut) {
            for img in images {
                xobj.set(img.name.clone(), Object::Reference(img.object_id));
            }
        }
    }

    Ok(())
}

fn ensure_resources_dict(
    doc: &mut Document,
    page_id: ObjectId,
    target: &Path,
) -> Result<ObjectId, PdfEditError> {
    let page = doc
        .get_object(page_id)
        .and_then(Object::as_dict)
        .map_err(|detail| PdfEditError::Save {
            path: target.to_path_buf(),
            detail,
        })?
        .clone();

    match page.get(b"Resources") {
        Ok(Object::Reference(id)) => Ok(*id),
        Ok(Object::Dictionary(dict)) => {
            let id = doc.add_object(Object::Dictionary(dict.clone()));
            if let Ok(page_mut) = doc.get_object_mut(page_id).and_then(Object::as_dict_mut) {
                page_mut.set("Resources", Object::Reference(id));
            }
            Ok(id)
        }
        _ => {
            let id = doc.add_object(Object::Dictionary(Dictionary::new()));
            if let Ok(page_mut) = doc.get_object_mut(page_id).and_then(Object::as_dict_mut) {
                page_mut.set("Resources", Object::Reference(id));
            }
            Ok(id)
        }
    }
}

fn ensure_subdict(
    doc: &mut Document,
    resources_id: ObjectId,
    key: &[u8],
    target: &Path,
) -> Result<ObjectId, PdfEditError> {
    let resources = doc
        .get_object(resources_id)
        .and_then(Object::as_dict)
        .map_err(|detail| PdfEditError::Save {
            path: target.to_path_buf(),
            detail,
        })?
        .clone();

    match resources.get(key) {
        Ok(Object::Reference(id)) => Ok(*id),
        Ok(Object::Dictionary(dict)) => {
            let id = doc.add_object(Object::Dictionary(dict.clone()));
            if let Ok(res_mut) = doc
                .get_object_mut(resources_id)
                .and_then(Object::as_dict_mut)
            {
                res_mut.set(key.to_vec(), Object::Reference(id));
            }
            Ok(id)
        }
        _ => {
            let id = doc.add_object(Object::Dictionary(Dictionary::new()));
            if let Ok(res_mut) = doc
                .get_object_mut(resources_id)
                .and_then(Object::as_dict_mut)
            {
                res_mut.set(key.to_vec(), Object::Reference(id));
            }
            Ok(id)
        }
    }
}

fn find_or_create_standard_font(doc: &mut Document, base_font: &str) -> ObjectId {
    if let Some(embedded) = woffices_core::embedded_font_by_postscript_name(base_font) {
        return find_or_create_embedded_truetype_font(doc, embedded);
    }
    let target_name = base_font.as_bytes();
    for (id, obj) in &doc.objects {
        if let Ok(dict) = obj.as_dict() {
            let is_font = dict
                .get(b"Type")
                .and_then(Object::as_name)
                .is_ok_and(|n| n == b"Font");
            let is_type1 = dict
                .get(b"Subtype")
                .and_then(Object::as_name)
                .is_ok_and(|n| n == b"Type1");
            let matches_name = dict
                .get(b"BaseFont")
                .and_then(Object::as_name)
                .is_ok_and(|n| n == target_name);
            if is_font && is_type1 && matches_name {
                return *id;
            }
        }
    }

    let mut font = Dictionary::new();
    font.set("Type", Object::Name(b"Font".to_vec()));
    font.set("Subtype", Object::Name(b"Type1".to_vec()));
    font.set("BaseFont", Object::Name(target_name.to_vec()));
    font.set("Encoding", Object::Name(b"WinAnsiEncoding".to_vec()));
    doc.add_object(Object::Dictionary(font))
}

fn find_or_create_embedded_truetype_font(
    doc: &mut Document,
    embedded: woffices_core::EmbeddedFontRef,
) -> ObjectId {
    let target_name = embedded.postscript_name.as_bytes();
    for (id, obj) in &doc.objects {
        if let Ok(dict) = obj.as_dict() {
            let is_font = dict
                .get(b"Type")
                .and_then(Object::as_name)
                .is_ok_and(|n| n == b"Font");
            let is_truetype = dict
                .get(b"Subtype")
                .and_then(Object::as_name)
                .is_ok_and(|n| n == b"TrueType");
            let matches_name = dict
                .get(b"BaseFont")
                .and_then(Object::as_name)
                .is_ok_and(|n| n == target_name);
            if is_font && is_truetype && matches_name {
                return *id;
            }
        }
    }

    let Some(metrics) =
        woffices_core::embedded_font_metrics(embedded.family, embedded.bold, embedded.italic)
    else {
        return find_or_create_standard_font(
            doc,
            if embedded.family.is_serif() {
                woffices_core::PdfFontFamily::Times.base_font_name(embedded.bold, embedded.italic)
            } else {
                woffices_core::PdfFontFamily::Helvetica
                    .base_font_name(embedded.bold, embedded.italic)
            },
        );
    };

    let mut font_file_dict = Dictionary::new();
    font_file_dict.set("Length1", Object::Integer(embedded.ttf_bytes.len() as i64));
    let mut font_file = Stream::new(font_file_dict, embedded.ttf_bytes.to_vec());
    let _ = font_file.compress();
    let font_file_id = doc.add_object(font_file);

    let mut flags: i64 = 32; // Nonsymbolic
    if embedded.family.is_serif() {
        flags |= 2;
    }
    if embedded.italic {
        flags |= 64;
    }
    if embedded.bold {
        flags |= 262_144; // ForceBold
    }
    let bbox = metrics
        .bbox
        .map(|v| Object::Integer(metrics.to_pdf_units(v)));
    let mut desc = Dictionary::new();
    desc.set("Type", Object::Name(b"FontDescriptor".to_vec()));
    desc.set("FontName", Object::Name(target_name.to_vec()));
    desc.set("Flags", Object::Integer(flags));
    desc.set("FontBBox", Object::Array(bbox.to_vec()));
    desc.set("ItalicAngle", Object::Real(metrics.italic_angle));
    desc.set(
        "Ascent",
        Object::Integer(metrics.to_pdf_units(metrics.ascender)),
    );
    desc.set(
        "Descent",
        Object::Integer(metrics.to_pdf_units(metrics.descender)),
    );
    desc.set(
        "CapHeight",
        Object::Integer(metrics.to_pdf_units(metrics.cap_height)),
    );
    desc.set(
        "StemV",
        Object::Integer(if embedded.bold { 120 } else { 80 }),
    );
    desc.set("FontFile2", Object::Reference(font_file_id));
    let desc_id = doc.add_object(Object::Dictionary(desc));

    let widths: Vec<Object> = metrics
        .pdf_widths_256(embedded.ttf_bytes, encoding::decode_winansi_byte)
        .into_iter()
        .map(Object::Integer)
        .collect();
    let mut font = Dictionary::new();
    font.set("Type", Object::Name(b"Font".to_vec()));
    font.set("Subtype", Object::Name(b"TrueType".to_vec()));
    font.set("BaseFont", Object::Name(target_name.to_vec()));
    font.set("Encoding", Object::Name(b"WinAnsiEncoding".to_vec()));
    font.set("FirstChar", Object::Integer(0));
    font.set("LastChar", Object::Integer(255));
    font.set("Widths", Object::Array(widths));
    font.set("FontDescriptor", Object::Reference(desc_id));
    doc.add_object(Object::Dictionary(font))
}

fn find_or_create_alpha_gs(doc: &mut Document, alpha: f32) -> ObjectId {
    let alpha = f64::from(alpha.clamp(0.0, 1.0));
    for (id, obj) in &doc.objects {
        if let Ok(dict) = obj.as_dict() {
            let is_gs = dict
                .get(b"Type")
                .and_then(Object::as_name)
                .is_ok_and(|n| n == b"ExtGState");
            let ca = dict.get(b"ca").and_then(Object::as_float).ok();
            let ca_upper = dict.get(b"CA").and_then(Object::as_float).ok();
            if is_gs && ca == Some(alpha as f32) && ca_upper == Some(alpha as f32) {
                return *id;
            }
        }
    }
    let mut gs = Dictionary::new();
    gs.set("Type", Object::Name(b"ExtGState".to_vec()));
    gs.set("ca", Object::Real(alpha as f32));
    gs.set("CA", Object::Real(alpha as f32));
    doc.add_object(Object::Dictionary(gs))
}

fn append_content_to_page(
    doc: &mut Document,
    page_id: ObjectId,
    content_id: ObjectId,
    target: &Path,
) -> Result<(), PdfEditError> {
    let existing = doc
        .get_object(page_id)
        .and_then(Object::as_dict)
        .map_err(|detail| PdfEditError::Save {
            path: target.to_path_buf(),
            detail,
        })?
        .get(b"Contents")
        .ok()
        .cloned();

    let new_contents = match existing {
        Some(obj) => {
            // Aísla la CTM y el recorte del contenido original en `q ... Q`:
            // PDFs de Chrome/Skia/WeasyPrint suelen aplicar `.24 0 0 -.24 0 842 cm`
            // fuera de `q ... Q`, lo que invierte, encoge y desplaza cualquier overlay.
            let (pre_q, post_q) = q_isolation_counts(doc, page_id);
            let mut arr = Vec::new();
            let pre_bytes = b"q\n".repeat(pre_q);
            arr.push(Object::Reference(
                doc.add_object(Stream::new(Dictionary::new(), pre_bytes)),
            ));
            match obj {
                Object::Reference(id) => arr.push(Object::Reference(id)),
                Object::Array(items) => arr.extend(items),
                _ => {}
            }
            let mut post_bytes = Vec::with_capacity(post_q * 2 + 1);
            post_bytes.push(b'\n');
            for _ in 0..post_q {
                post_bytes.extend_from_slice(b"Q\n");
            }
            arr.push(Object::Reference(
                doc.add_object(Stream::new(Dictionary::new(), post_bytes)),
            ));
            arr.push(Object::Reference(content_id));
            Object::Array(arr)
        }
        None => Object::Reference(content_id),
    };

    if let Ok(page_mut) = doc.get_object_mut(page_id).and_then(Object::as_dict_mut) {
        page_mut.set("Contents", new_contents);
    }
    Ok(())
}

fn q_isolation_counts(doc: &Document, page_id: ObjectId) -> (usize, usize) {
    let Ok(raw) = doc.get_page_content(page_id) else {
        return (1, 1);
    };
    let Ok(content) = Content::decode(&raw) else {
        return (1, 1);
    };
    let mut depth: i32 = 0;
    let mut min_depth: i32 = 0;
    for op in &content.operations {
        match op.operator.as_str() {
            "q" => depth = depth.saturating_add(1),
            "Q" => {
                depth = depth.saturating_sub(1);
                min_depth = min_depth.min(depth);
            }
            _ => {}
        }
    }
    let pre = (1_i32 - min_depth).clamp(1, 64) as usize;
    let post = (pre as i32 + depth).clamp(0, 128) as usize;
    (pre, post)
}

/// Calcula una ruta de respaldo `.bak` que no sobrescriba respaldos previos.
#[must_use]
pub fn backup_path_for(source: &Path) -> PathBuf {
    let parent = source.parent().unwrap_or_else(|| Path::new("."));
    let file_name = source
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("documento.pdf");
    let first = parent.join(format!("{file_name}.bak"));
    if !first.exists() {
        return first;
    }
    for n in 1..1000_u32 {
        let candidate = parent.join(format!("{file_name}.bak.{n}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    parent.join(format!("{file_name}.bak.{}", std::process::id()))
}

pub(crate) fn backup_and_overwrite(
    doc: &mut Document,
    source: &Path,
) -> Result<PathBuf, PdfEditError> {
    let backup = backup_path_for(source);
    std::fs::copy(source, &backup).map_err(|detail| PdfEditError::TempWrite {
        path: backup.clone(),
        detail,
    })?;
    save_atomically(doc, source)?;
    Ok(backup)
}

fn save_atomically(doc: &mut Document, target: &Path) -> Result<(), PdfEditError> {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent).map_err(|detail| PdfEditError::TempWrite {
        path: parent.to_path_buf(),
        detail,
    })?;

    let temp = temp_path(target);
    strip_stale_trailer_keys(&mut doc.trailer);
    doc.save(&temp)
        .map_err(|detail: std::io::Error| PdfEditError::Save {
            path: temp.clone(),
            detail: lopdf::Error::IO(detail),
        })?;

    if target.exists() {
        std::fs::remove_file(target).map_err(|detail| PdfEditError::Persist {
            path: target.to_path_buf(),
            detail,
        })?;
    }
    std::fs::rename(&temp, target).map_err(|detail| PdfEditError::Persist {
        path: target.to_path_buf(),
        detail,
    })?;
    Ok(())
}

fn strip_stale_trailer_keys(trailer: &mut Dictionary) {
    // `Document::save` realiza un guardado completo (no incremental), pero lopdf 0.34
    // conserva `/Prev` y metadatos de stream XRef del archivo original. Si permanecen,
    // `/Prev` apunta a bytes arbitrarios del nuevo PDF y falla al releerlo.
    for key in [
        b"Prev".as_slice(),
        b"XRefStm".as_slice(),
        b"Type".as_slice(),
        b"W".as_slice(),
        b"Index".as_slice(),
        b"Filter".as_slice(),
        b"DecodeParms".as_slice(),
        b"Length".as_slice(),
    ] {
        let _ = trailer.remove(key);
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

fn temp_path(target: &Path) -> PathBuf {
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("edit.pdf");
    target.with_file_name(format!(".{name}.tmp-{}", std::process::id()))
}
#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{Dictionary, Document, Object, Stream};
    use woffices_core::{EditOperation, PdfColor, PdfRect};

    fn make_test_pdf_with_content(path: &Path, content: &[u8]) {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Font".to_vec())),
            ("Subtype", Object::Name(b"Type1".to_vec())),
            ("BaseFont", Object::Name(b"Helvetica".to_vec())),
        ]));
        let resources_id = doc.add_object(Dictionary::from_iter(vec![(
            "Font",
            Object::Dictionary(Dictionary::from_iter(vec![(
                "F1",
                Object::Reference(font_id),
            )])),
        )]));
        let content = Stream::new(Dictionary::new(), content.to_vec());
        let content_id = doc.add_object(content);
        let page_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Page".to_vec())),
            ("Parent", Object::Reference(pages_id)),
            (
                "MediaBox",
                Object::Array(vec![0.into(), 0.into(), 300.into(), 200.into()]),
            ),
            ("Contents", Object::Reference(content_id)),
            ("Resources", Object::Reference(resources_id)),
        ]));
        let pages = Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Pages".to_vec())),
            ("Kids", Object::Array(vec![Object::Reference(page_id)])),
            ("Count", Object::Integer(1)),
        ]);
        doc.objects.insert(pages_id, Object::Dictionary(pages));
        let catalog_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Catalog".to_vec())),
            ("Pages", Object::Reference(pages_id)),
        ]));
        doc.trailer.set("Root", Object::Reference(catalog_id));
        doc.save(path).expect("guardar pdf de prueba");
    }

    fn make_test_pdf(path: &Path) {
        make_test_pdf_with_content(path, b"BT /F1 12 Tf 50 150 Td (Hola) Tj ET");
    }

    fn output_text(path: &Path) -> String {
        let doc = Document::load(path).expect("cargar salida");
        let page_id = *doc.get_pages().get(&1).expect("página 1");
        let content = doc.get_page_content(page_id).expect("leer contenido");
        String::from_utf8_lossy(&content).into_owned()
    }

    #[test]
    fn applies_overlay_and_writes_new_file() {
        let dir = std::env::temp_dir().join(format!("woffices_edit_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let source = dir.join("source.pdf");
        let out = dir.join("overlay.pdf");
        make_test_pdf(&source);

        let ops = vec![
            EditOperation::CoverRect {
                page: 0,
                rect: PdfRect::new(50.0, 50.0, 120.0, 20.0),
                color: PdfColor::white(),
            },
            EditOperation::AddText {
                page: 0,
                x: 52.0,
                y: 65.0,
                text: "Hola Woffices".to_owned(),
                font_size: 12.0,
                color: PdfColor::black(),
                family: woffices_core::PdfFontFamily::Helvetica,
                bold: false,
                italic: false,
            },
        ];

        let report = apply_edits(&source, &out, &ops).expect("debe guardar overlay");
        assert_eq!(report.operations_applied, 2);
        assert!(out.exists());
        let out_bytes = std::fs::read(&out).expect("leer salida");
        assert!(out_bytes.starts_with(b"%PDF"));
        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn rejects_empty_operations() {
        let dir = std::env::temp_dir().join(format!("woffices_edit_empty_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let source = dir.join("source.pdf");
        let out = dir.join("out.pdf");
        make_test_pdf(&source);
        let err = apply_edits(&source, &out, &[]).expect_err("debe fallar");
        assert!(err.to_string().contains("no hay operaciones"));
        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn inserts_image_overlay() {
        let dir = std::env::temp_dir().join(format!("woffices_edit_img_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let source = dir.join("source.pdf");
        let out = dir.join("img.pdf");
        make_test_pdf(&source);

        let pixels = vec![
            255_u8, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 128,
        ];
        let ops = vec![EditOperation::InsertImage {
            page: 0,
            rect: PdfRect::new(10.0, 10.0, 40.0, 40.0),
            pixels,
            pixel_width: 2,
            pixel_height: 2,
        }];

        let report = apply_edits(&source, &out, &ops).expect("debe insertar imagen");
        assert_eq!(report.operations_applied, 1);
        let out_bytes = std::fs::read(&out).expect("leer salida");
        assert!(out_bytes.starts_with(b"%PDF"));
        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn redaction_removes_text_and_leaves_original_untouched() {
        let dir = std::env::temp_dir().join(format!("woffices_redact_text_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let source = dir.join("source.pdf");
        let out = dir.join("redacted.pdf");
        make_test_pdf_with_content(&source, b"BT /F1 12 Tf 50 150 Td (SECRETO) Tj ET");
        let before = std::fs::read(&source).expect("leer origen");

        let report = apply_edits(
            &source,
            &out,
            &[EditOperation::RedactRect {
                page: 0,
                rect: PdfRect::new(45.0, 38.0, 70.0, 18.0),
            }],
        )
        .expect("debe redactar");

        assert_eq!(report.redactions_applied, 1);
        assert_eq!(std::fs::read(&source).expect("releer origen"), before);
        let content = output_text(&out);
        assert!(
            !content.contains("SECRETO"),
            "contenido filtrado: {content}"
        );

        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn redaction_removes_only_covered_glyphs() {
        let dir =
            std::env::temp_dir().join(format!("woffices_redact_partial_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let source = dir.join("source.pdf");
        let out = dir.join("partial.pdf");
        make_test_pdf_with_content(&source, b"BT /F1 12 Tf 50 150 Td (SECRETO) Tj ET");

        apply_edits(
            &source,
            &out,
            &[EditOperation::RedactRect {
                page: 0,
                rect: PdfRect::new(50.0, 38.0, 23.3, 18.0),
            }],
        )
        .expect("debe redactar parte del texto");

        let content = output_text(&out);
        assert!(
            !content.contains("SECRETO"),
            "contenido filtrado: {content}"
        );
        assert!(content.contains("RETO"), "texto visible perdido: {content}");

        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn redaction_rejects_partially_covered_image() {
        let dir = std::env::temp_dir().join(format!(
            "woffices_redact_partial_img_{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let source = dir.join("source.pdf");
        let out = dir.join("partial.pdf");

        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let image_id = doc.add_object(Stream::new(
            Dictionary::from_iter(vec![
                ("Type", Object::Name(b"XObject".to_vec())),
                ("Subtype", Object::Name(b"Image".to_vec())),
                ("Width", Object::Integer(1)),
                ("Height", Object::Integer(1)),
                ("ColorSpace", Object::Name(b"DeviceRGB".to_vec())),
                ("BitsPerComponent", Object::Integer(8)),
            ]),
            vec![0, 0, 0],
        ));
        let resources_id = doc.add_object(Dictionary::from_iter(vec![(
            "XObject",
            Object::Dictionary(Dictionary::from_iter(vec![(
                "Im1",
                Object::Reference(image_id),
            )])),
        )]));
        let content_id = doc.add_object(Stream::new(
            Dictionary::new(),
            b"q 10 0 0 10 20 30 cm /Im1 Do Q".to_vec(),
        ));
        let page_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Page".to_vec())),
            ("Parent", Object::Reference(pages_id)),
            (
                "MediaBox",
                Object::Array(vec![0.into(), 0.into(), 300.into(), 200.into()]),
            ),
            ("Contents", Object::Reference(content_id)),
            ("Resources", Object::Reference(resources_id)),
        ]));
        let pages = Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Pages".to_vec())),
            ("Kids", Object::Array(vec![Object::Reference(page_id)])),
            ("Count", Object::Integer(1)),
        ]);
        doc.objects.insert(pages_id, Object::Dictionary(pages));
        let catalog_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Catalog".to_vec())),
            ("Pages", Object::Reference(pages_id)),
        ]));
        doc.trailer.set("Root", Object::Reference(catalog_id));
        doc.save(&source).expect("guardar pdf con imagen");

        let err = apply_edits(
            &source,
            &out,
            &[EditOperation::RedactRect {
                page: 0,
                // Cubre solo una parte de la imagen: debe fallar, no guardar.
                rect: PdfRect::new(20.0, 158.0, 4.0, 12.0),
            }],
        )
        .expect_err("debe rechazar imagen parcial");

        assert!(
            err.to_string().contains("imagen parcialmente cubierta"),
            "error inesperado: {err}"
        );
        assert!(!out.exists(), "no debe escribir copia insegura");

        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn redaction_removes_image_and_blanked_xobject() {
        let dir = std::env::temp_dir().join(format!("woffices_redact_img_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let source = dir.join("source.pdf");
        let out = dir.join("img.pdf");

        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let image_id = doc.add_object(Stream::new(
            Dictionary::from_iter(vec![
                ("Type", Object::Name(b"XObject".to_vec())),
                ("Subtype", Object::Name(b"Image".to_vec())),
                ("Width", Object::Integer(1)),
                ("Height", Object::Integer(1)),
                ("ColorSpace", Object::Name(b"DeviceRGB".to_vec())),
                ("BitsPerComponent", Object::Integer(8)),
            ]),
            vec![0, 0, 0],
        ));
        let resources_id = doc.add_object(Dictionary::from_iter(vec![(
            "XObject",
            Object::Dictionary(Dictionary::from_iter(vec![(
                "Im1",
                Object::Reference(image_id),
            )])),
        )]));
        let content_id = doc.add_object(Stream::new(
            Dictionary::new(),
            b"q 10 0 0 10 20 30 cm /Im1 Do Q".to_vec(),
        ));
        let page_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Page".to_vec())),
            ("Parent", Object::Reference(pages_id)),
            (
                "MediaBox",
                Object::Array(vec![0.into(), 0.into(), 300.into(), 200.into()]),
            ),
            ("Contents", Object::Reference(content_id)),
            ("Resources", Object::Reference(resources_id)),
        ]));
        let pages = Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Pages".to_vec())),
            ("Kids", Object::Array(vec![Object::Reference(page_id)])),
            ("Count", Object::Integer(1)),
        ]);
        doc.objects.insert(pages_id, Object::Dictionary(pages));
        let catalog_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Catalog".to_vec())),
            ("Pages", Object::Reference(pages_id)),
        ]));
        doc.trailer.set("Root", Object::Reference(catalog_id));
        doc.save(&source).expect("guardar pdf con imagen");

        apply_edits(
            &source,
            &out,
            &[EditOperation::RedactRect {
                page: 0,
                rect: PdfRect::new(20.0, 158.0, 10.0, 12.0),
            }],
        )
        .expect("debe redactar imagen");

        let content = output_text(&out);
        assert!(!content.contains("/Im1"), "imagen no eliminada: {content}");
        let result = Document::load(&out).expect("cargar salida");
        let blank = result
            .get_object(image_id)
            .and_then(Object::as_stream)
            .expect("XObject conservado");
        assert_eq!(blank.content, vec![255, 255, 255]);

        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn unique_resource_names_do_not_collide_with_existing_f1_or_im1() {
        let dir = std::env::temp_dir().join(format!("woffices_edit_uniq_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let source = dir.join("source.pdf");
        let out = dir.join("out.pdf");

        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let orig_font_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Font".to_vec())),
            ("Subtype", Object::Name(b"Type0".to_vec())),
            ("BaseFont", Object::Name(b"CustomSubset".to_vec())),
        ]));
        let orig_img_id = doc.add_object(Stream::new(
            Dictionary::from_iter(vec![
                ("Type", Object::Name(b"XObject".to_vec())),
                ("Subtype", Object::Name(b"Image".to_vec())),
                ("Width", Object::Integer(1)),
                ("Height", Object::Integer(1)),
                ("ColorSpace", Object::Name(b"DeviceRGB".to_vec())),
                ("BitsPerComponent", Object::Integer(8)),
            ]),
            vec![1, 2, 3],
        ));
        let resources_id = doc.add_object(Dictionary::from_iter(vec![
            (
                "Font",
                Object::Dictionary(Dictionary::from_iter(vec![(
                    "F1",
                    Object::Reference(orig_font_id),
                )])),
            ),
            (
                "XObject",
                Object::Dictionary(Dictionary::from_iter(vec![(
                    "Im1",
                    Object::Reference(orig_img_id),
                )])),
            ),
        ]));
        let content_id = doc.add_object(Stream::new(Dictionary::new(), Vec::new()));
        let page_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Page".to_vec())),
            ("Parent", Object::Reference(pages_id)),
            (
                "MediaBox",
                Object::Array(vec![0.into(), 0.into(), 300.into(), 200.into()]),
            ),
            ("Contents", Object::Reference(content_id)),
            ("Resources", Object::Reference(resources_id)),
        ]));
        doc.objects.insert(
            pages_id,
            Object::Dictionary(Dictionary::from_iter(vec![
                ("Type", Object::Name(b"Pages".to_vec())),
                ("Kids", Object::Array(vec![Object::Reference(page_id)])),
                ("Count", Object::Integer(1)),
            ])),
        );
        let catalog_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Catalog".to_vec())),
            ("Pages", Object::Reference(pages_id)),
        ]));
        doc.trailer.set("Root", Object::Reference(catalog_id));
        doc.save(&source).expect("guardar origen");

        let ops = vec![
            EditOperation::AddText {
                page: 0,
                x: 20.0,
                y: 40.0,
                text: "Nuevo".to_owned(),
                font_size: 12.0,
                color: PdfColor::black(),
                family: woffices_core::PdfFontFamily::Helvetica,
                bold: false,
                italic: false,
            },
            EditOperation::InsertImage {
                page: 0,
                rect: PdfRect::new(10.0, 10.0, 20.0, 20.0),
                pixels: vec![255, 0, 0, 255],
                pixel_width: 1,
                pixel_height: 1,
            },
        ];
        apply_edits(&source, &out, &ops).expect("debe aplicar sin colisión");

        let result = Document::load(&out).expect("cargar salida");
        let p_id = *result.get_pages().get(&1).expect("página 1");
        let res_id = result
            .get_object(p_id)
            .and_then(Object::as_dict)
            .and_then(|d| d.get(b"Resources"))
            .and_then(Object::as_reference)
            .expect("Resources ref");
        let res = result
            .get_object(res_id)
            .and_then(Object::as_dict)
            .expect("Resources dict");
        let font_ref = res
            .get(b"Font")
            .and_then(Object::as_reference)
            .expect("Font ref");
        let fonts = result
            .get_object(font_ref)
            .and_then(Object::as_dict)
            .expect("Font dict");
        assert_eq!(
            fonts.get(b"F1").and_then(Object::as_reference).ok(),
            Some(orig_font_id)
        );
        assert!(fonts.has(b"WoffF0"));

        let xobj_ref = res
            .get(b"XObject")
            .and_then(Object::as_reference)
            .expect("XObject ref");
        let xobjs = result
            .get_object(xobj_ref)
            .and_then(Object::as_dict)
            .expect("XObject dict");
        assert_eq!(
            xobjs.get(b"Im1").and_then(Object::as_reference).ok(),
            Some(orig_img_id)
        );
        assert!(xobjs.has(b"WoffIm0"));

        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn rotated_page_and_shifted_mediabox_apply_to_overlays() {
        let box_90 = PageBox {
            llx: 10.0,
            lly: 20.0,
            width: 200.0,
            height: 300.0,
            rotation: 90,
        };
        let tm = box_90.text_matrix(30.0, 40.0);
        assert_eq!(tm, [0.0, 1.0, -1.0, 0.0, 50.0, 50.0]);
    }

    #[test]
    fn winansi_encoding_preserves_spanish_punctuation_and_euro() {
        let encoded = encode_pdf_text("€ “hola” — 100%");
        assert_eq!(encoded[0], 0x80);
        assert_eq!(encoded[2], 0x93);
        assert_eq!(encoded[7], 0x94);
        assert_eq!(encoded[9], 0x97);
    }

    #[test]
    fn redaction_rejects_type0_cid_fonts_explicitly() {
        let dir =
            std::env::temp_dir().join(format!("woffices_redact_type0_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let source = dir.join("source.pdf");
        let out = dir.join("out.pdf");

        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Font".to_vec())),
            ("Subtype", Object::Name(b"Type0".to_vec())),
            ("BaseFont", Object::Name(b"CIDFont".to_vec())),
        ]));
        let resources_id = doc.add_object(Dictionary::from_iter(vec![(
            "Font",
            Object::Dictionary(Dictionary::from_iter(vec![(
                "F1",
                Object::Reference(font_id),
            )])),
        )]));
        let content_id = doc.add_object(Stream::new(
            Dictionary::new(),
            b"BT /F1 12 Tf 50 150 Td <0041> Tj ET".to_vec(),
        ));
        let page_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Page".to_vec())),
            ("Parent", Object::Reference(pages_id)),
            (
                "MediaBox",
                Object::Array(vec![0.into(), 0.into(), 300.into(), 200.into()]),
            ),
            ("Contents", Object::Reference(content_id)),
            ("Resources", Object::Reference(resources_id)),
        ]));
        doc.objects.insert(
            pages_id,
            Object::Dictionary(Dictionary::from_iter(vec![
                ("Type", Object::Name(b"Pages".to_vec())),
                ("Kids", Object::Array(vec![Object::Reference(page_id)])),
                ("Count", Object::Integer(1)),
            ])),
        );
        let catalog_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Catalog".to_vec())),
            ("Pages", Object::Reference(pages_id)),
        ]));
        doc.trailer.set("Root", Object::Reference(catalog_id));
        doc.save(&source).expect("guardar origen");

        let err = apply_edits(
            &source,
            &out,
            &[EditOperation::RedactRect {
                page: 0,
                rect: PdfRect::new(40.0, 30.0, 60.0, 30.0),
            }],
        )
        .expect_err("debe rechazar Type0");
        assert!(err.to_string().contains("Type0/CID"), "error: {err}");
        assert!(!out.exists());

        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn replace_text_rewrites_tj_and_preserves_font() {
        let dir =
            std::env::temp_dir().join(format!("woffices_replace_text_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let source = dir.join("source.pdf");
        let out = dir.join("out.pdf");

        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Font".to_vec())),
            ("Subtype", Object::Name(b"Type1".to_vec())),
            ("BaseFont", Object::Name(b"Helvetica".to_vec())),
        ]));
        let resources_id = doc.add_object(Dictionary::from_iter(vec![(
            "Font",
            Object::Dictionary(Dictionary::from_iter(vec![(
                "F1",
                Object::Reference(font_id),
            )])),
        )]));
        let content_id = doc.add_object(Stream::new(
            Dictionary::new(),
            b"BT /F1 12 Tf 50 150 Td (Hola mundo) Tj ET".to_vec(),
        ));
        let page_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Page".to_vec())),
            ("Parent", Object::Reference(pages_id)),
            (
                "MediaBox",
                Object::Array(vec![
                    Object::Integer(0),
                    Object::Integer(0),
                    Object::Integer(200),
                    Object::Integer(200),
                ]),
            ),
            ("Resources", Object::Reference(resources_id)),
            ("Contents", Object::Reference(content_id)),
        ]));
        doc.objects.insert(
            pages_id,
            Object::Dictionary(Dictionary::from_iter(vec![
                ("Type", Object::Name(b"Pages".to_vec())),
                ("Kids", Object::Array(vec![Object::Reference(page_id)])),
                ("Count", Object::Integer(1)),
            ])),
        );
        let catalog_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Catalog".to_vec())),
            ("Pages", Object::Reference(pages_id)),
        ]));
        doc.trailer.set("Root", Object::Reference(catalog_id));
        doc.save(&source).expect("guardar origen");

        let report = apply_edits(
            &source,
            &out,
            &[EditOperation::ReplaceText {
                page: 0,
                rect: PdfRect::new(45.0, 38.0, 90.0, 18.0),
                original: "mundo".to_owned(),
                replacement: "Woffices".to_owned(),
            }],
        )
        .expect("debe reemplazar el texto nativo");

        assert_eq!(report.operations_applied, 1);
        let edited = Document::load(&out).expect("leer pdf editado");
        let page_id = *edited.get_pages().values().next().expect("primera página");
        let content = edited
            .get_page_content(page_id)
            .expect("leer contenido editado");
        let text = String::from_utf8_lossy(&content);
        assert!(text.contains("(Hola Woffices) Tj"), "content: {text}");
        assert!(text.contains("/F1 12 Tf"), "content: {text}");

        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn applies_styled_multiline_add_text_with_standard_fonts() {
        let dir = std::env::temp_dir().join(format!("woffices_styled_text_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let source = dir.join("source.pdf");
        let out = dir.join("out.pdf");
        make_test_pdf(&source);

        let ops = vec![
            EditOperation::AddText {
                page: 0,
                x: 40.0,
                y: 50.0,
                text: "Linea 1\n\nLinea 3".to_owned(),
                font_size: 10.0,
                color: PdfColor::black(),
                family: woffices_core::PdfFontFamily::Times,
                bold: true,
                italic: false,
            },
            EditOperation::AddText {
                page: 0,
                x: 40.0,
                y: 120.0,
                text: "Codigo".to_owned(),
                font_size: 11.0,
                color: PdfColor::black(),
                family: woffices_core::PdfFontFamily::Courier,
                bold: false,
                italic: true,
            },
        ];

        let report = apply_edits(&source, &out, &ops).expect("guardar texto con estilo");
        assert_eq!(report.operations_applied, 2);

        let edited = Document::load(&out).expect("leer pdf editado");
        let page_id = *edited.get_pages().values().next().expect("primera página");
        let content = edited
            .get_page_content(page_id)
            .expect("leer contenido editado");
        let text = String::from_utf8_lossy(&content);
        assert!(text.contains("(Linea 1) Tj"), "content: {text}");
        assert!(text.contains("(Linea 3) Tj"), "content: {text}");
        assert!(text.contains("(Codigo) Tj"), "content: {text}");
        let decoded = Content::decode(&content).expect("decodificar contenido");
        let bt_count = decoded
            .operations
            .iter()
            .filter(|op| op.operator == "BT")
            .count();
        // 1 bloque original (`Hola`) + 3 líneas añadidas (`Linea 1`, `Linea 3`, `Codigo`).
        assert_eq!(bt_count, 4, "content: {text}");
        let tm_ys: Vec<f32> = decoded
            .operations
            .iter()
            .filter(|op| op.operator == "Tm")
            .filter_map(|op| op.operands.get(5)?.as_float().ok())
            .collect();
        assert_eq!(tm_ys.len(), 3, "tm_ys: {tm_ys:?}");
        assert!(
            ((tm_ys[0] - tm_ys[1]) - 24.0).abs() < 0.01,
            "salto de línea doble esperado (24 pt): {tm_ys:?}"
        );
        assert!(
            (tm_ys[2] - 80.0).abs() < 0.01,
            "posición Y esperada para tercera línea: {tm_ys:?}"
        );

        let res_obj = edited
            .get_dictionary(page_id)
            .expect("diccionario de página")
            .get(b"Resources")
            .expect("entrada Resources");
        let res = edited
            .dereference(res_obj)
            .expect("deref Resources")
            .1
            .as_dict()
            .expect("diccionario de recursos");
        let font_obj = res.get(b"Font").expect("subdiccionario Font");
        let fonts = edited
            .dereference(font_obj)
            .expect("deref Font")
            .1
            .as_dict()
            .expect("Font dict");
        let base_fonts: Vec<String> = fonts
            .iter()
            .filter_map(|(_, obj)| edited.dereference(obj).ok())
            .filter_map(|(_, obj)| obj.as_dict().ok())
            .filter_map(|d| d.get(b"BaseFont").ok())
            .filter_map(|bf| bf.as_name().ok())
            .map(|n| String::from_utf8_lossy(n).into_owned())
            .collect();
        assert!(
            base_fonts.iter().any(|f| f == "Times-Bold"),
            "fonts: {base_fonts:?}"
        );
        assert!(
            base_fonts.iter().any(|f| f == "Courier-Oblique"),
            "fonts: {base_fonts:?}"
        );

        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn save_strips_stale_prev_and_xrefstm_so_output_reloads() {
        let dir = std::env::temp_dir().join(format!("woffices_stale_prev_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let source = dir.join("source.pdf");
        let out1 = dir.join("edit1.pdf");
        let out2 = dir.join("edit2.pdf");
        make_test_pdf(&source);

        // Verifica el helper directamente con claves obsoletas de trailer/XRef.
        let mut trailer = Dictionary::from_iter(vec![
            ("Size", Object::Integer(10)),
            ("Root", Object::Reference((1, 0))),
            ("Prev", Object::Integer(12345)),
            ("XRefStm", Object::Integer(6789)),
            ("Type", Object::Name(b"XRef".to_vec())),
            ("W", Object::Array(vec![1.into(), 4.into(), 2.into()])),
            ("Index", Object::Array(vec![0.into(), 10.into()])),
            ("Length", Object::Integer(42)),
        ]);
        strip_stale_trailer_keys(&mut trailer);
        assert!(!trailer.has(b"Prev"));
        assert!(!trailer.has(b"XRefStm"));
        assert!(!trailer.has(b"Type"));
        assert!(!trailer.has(b"W"));
        assert!(!trailer.has(b"Index"));
        assert!(!trailer.has(b"Length"));
        assert!(trailer.has(b"Root"));

        // Comprobación real: carga un PDF incremental con `/Prev`, guarda `edit1.pdf`
        // y vuelve a editarlo en `edit2.pdf` sin `Invalid file trailer`.
        let op = EditOperation::AddText {
            page: 0,
            x: 20.0,
            y: 30.0,
            text: "Primera".to_owned(),
            font_size: 10.0,
            color: PdfColor::black(),
            family: woffices_core::PdfFontFamily::Helvetica,
            bold: false,
            italic: false,
        };
        let mut clean_src = Document::with_version("1.5");
        let pages_id = clean_src.new_object_id();
        let content_id = clean_src.add_object(Stream::new(
            Dictionary::new(),
            b"BT /F1 12 Tf 50 150 Td (Hola) Tj ET".to_vec(),
        ));
        let font_id = clean_src.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Font".to_vec())),
            ("Subtype", Object::Name(b"Type1".to_vec())),
            ("BaseFont", Object::Name(b"Helvetica".to_vec())),
        ]));
        let resources_id = clean_src.add_object(Dictionary::from_iter(vec![(
            "Font",
            Object::Dictionary(Dictionary::from_iter(vec![(
                "F1",
                Object::Reference(font_id),
            )])),
        )]));
        let page_id = clean_src.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Page".to_vec())),
            ("Parent", Object::Reference(pages_id)),
            (
                "MediaBox",
                Object::Array(vec![0.into(), 0.into(), 200.into(), 200.into()]),
            ),
            ("Resources", Object::Reference(resources_id)),
            ("Contents", Object::Reference(content_id)),
        ]));
        clean_src.objects.insert(
            pages_id,
            Object::Dictionary(Dictionary::from_iter(vec![
                ("Type", Object::Name(b"Pages".to_vec())),
                ("Kids", Object::Array(vec![Object::Reference(page_id)])),
                ("Count", Object::Integer(1)),
            ])),
        );
        let catalog_id = clean_src.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Catalog".to_vec())),
            ("Pages", Object::Reference(pages_id)),
        ]));
        clean_src.trailer.set("Root", Object::Reference(catalog_id));
        clean_src.save(&source).expect("guardar fuente");

        // Añade una actualización incremental válida (offset exacto del primer xref).
        let mut inc = std::fs::read(&source).expect("leer fuente");
        let first_xref = String::from_utf8_lossy(&inc)
            .lines()
            .skip_while(|l| *l != "startxref")
            .nth(1)
            .expect("startxref")
            .trim()
            .parse::<usize>()
            .expect("offset");
        let trailer_block = format!(
            "\nxref\n0 0\ntrailer\n<</Size {} /Root {} 0 R /Prev {}>>\nstartxref\n{}\n%%EOF\n",
            clean_src.max_id + 1,
            catalog_id.0,
            first_xref,
            inc.len() + 1
        );
        inc.extend_from_slice(trailer_block.as_bytes());
        std::fs::write(&source, &inc).expect("escribir fuente incremental");

        apply_edits(&source, &out1, std::slice::from_ref(&op)).expect("primera edición");
        let saved = Document::load(&out1).expect("releer primera edición");
        assert!(!saved.trailer.has(b"Prev"), "no debe conservar /Prev");

        apply_edits(&out1, &out2, &[op]).expect("segunda edición encadenada");
        assert!(Document::load(&out2).is_ok());

        let _ = std::fs::remove_file(&out2);
        let _ = std::fs::remove_file(&out1);
        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn preview_doc_cache_renders_bytes_in_memory_without_touching_source() {
        let dir =
            std::env::temp_dir().join(format!("woffices_preview_cache_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let source = dir.join("source.pdf");
        make_test_pdf(&source);
        let orig_bytes = std::fs::read(&source).expect("orig");

        let mut cache = PreviewDocCache::new();
        let ops = vec![EditOperation::AddText {
            page: 0,
            x: 30.0,
            y: 40.0,
            text: "Vista previa".to_owned(),
            font_size: 12.0,
            color: PdfColor::black(),
            family: woffices_core::PdfFontFamily::Helvetica,
            bold: false,
            italic: false,
        }];
        let first = cache
            .render_page_to_bytes(&source, 0, &ops)
            .expect("primera vista previa");
        assert!(first.starts_with(b"%PDF"));
        assert!(
            String::from_utf8_lossy(&first).contains("Vista previa"),
            "debe contener texto de vista previa"
        );
        let second = cache
            .render_page_to_bytes(&source, 0, &ops)
            .expect("segunda vista previa desde caché");
        assert_eq!(first, second);
        assert_eq!(std::fs::read(&source).expect("orig intacto"), orig_bytes);

        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn applies_textbox_with_origin_cover_reflow_and_alignment() {
        let dir = std::env::temp_dir().join(format!("woffices_textbox_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let source = dir.join("source.pdf");
        let out = dir.join("out.pdf");
        make_test_pdf(&source);

        let op = EditOperation::TextBox(woffices_core::TextBoxEdit {
            page: 0,
            original_rect: Some(PdfRect::new(20.0, 20.0, 120.0, 24.0)),
            bg_color: PdfColor::white(),
            rect: PdfRect::new(60.0, 40.0, 100.0, 60.0),
            text: "Una prueba de texto que se ajusta dentro del cuadro.".to_owned(),
            spans: Vec::new(),
            font_size: 10.0,
            line_height: 1.5,
            first_line_indent: 8.0,
            align: woffices_core::PdfTextAlign::Center,
            color: PdfColor::black(),
            family: woffices_core::PdfFontFamily::Helvetica,
            bold: false,
            italic: false,
            underline: false,
            strikethrough: false,
            script: woffices_core::PdfTextScript::Normal,
            letter_spacing: 0.0,
            font_hint: None,
            preserve_original_font: false,
        });
        let report = apply_edits(&source, &out, &[op]).expect("guardar textbox");
        assert_eq!(report.operations_applied, 1);

        let edited = Document::load(&out).expect("cargar salida");
        let page_id = *edited.get_pages().values().next().expect("página");
        let content = edited.get_page_content(page_id).expect("contenido");
        let decoded = Content::decode(&content).expect("decode");
        let fill_count = decoded
            .operations
            .iter()
            .filter(|op| op.operator == "f")
            .count();
        assert_eq!(fill_count, 1, "debe cubrir el área original sin borde");
        let tm_count = decoded
            .operations
            .iter()
            .filter(|op| op.operator == "Tm")
            .count();
        assert!(tm_count >= 2, "debe partir el texto en varias líneas");

        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn overlay_isolates_unwrapped_negative_scale_ctm_from_chrome_pdf() {
        let dir = std::env::temp_dir().join(format!("woffices_chrome_ctm_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let source = dir.join("source.pdf");
        let out = dir.join("out.pdf");
        // Reproduce el patrón real de Chrome/Skia: CTM escalada y con Y invertida fuera de `q/Q`.
        make_test_pdf_with_content(
            &source,
            b".24 0 0 -.24 0 841.92 cm q BT /F1 40 Tf 200 400 Td (Caso) Tj ET Q",
        );

        let op = EditOperation::TextBox(woffices_core::TextBoxEdit {
            page: 0,
            original_rect: Some(PdfRect::new(50.0, 90.0, 60.0, 14.0)),
            bg_color: PdfColor::white(),
            rect: PdfRect::new(50.0, 90.0, 80.0, 16.0),
            text: "MIKASA".to_owned(),
            spans: Vec::new(),
            font_size: 11.0,
            line_height: 1.25,
            first_line_indent: 0.0,
            align: woffices_core::PdfTextAlign::Left,
            color: PdfColor::black(),
            family: woffices_core::PdfFontFamily::Helvetica,
            bold: false,
            italic: false,
            underline: false,
            strikethrough: false,
            script: woffices_core::PdfTextScript::Normal,
            letter_spacing: 0.0,
            font_hint: None,
            preserve_original_font: false,
        });
        apply_edits(&source, &out, &[op]).expect("aplicar overlay");

        let edited = Document::load(&out).expect("cargar salida");
        let page_id = *edited.get_pages().values().next().expect("página");
        let content = edited.get_page_content(page_id).expect("contenido");
        let decoded = Content::decode(&content).expect("decodificar");
        let mut depth = 0_i32;
        let mut mikasa_depth = None;
        for (idx, op) in decoded.operations.iter().enumerate() {
            match op.operator.as_str() {
                "q" => depth += 1,
                "Q" => depth -= 1,
                "Tj" => {
                    if let Some(Object::String(bytes, _)) = op.operands.first()
                        && bytes == b"MIKASA"
                    {
                        mikasa_depth = Some((idx, depth));
                    }
                }
                _ => {}
            }
        }
        // `MIKASA` debe dibujarse en profundidad 1 (solo nuestro propio `q`, fuera del `cm` original).
        assert_eq!(
            mikasa_depth.map(|(_, d)| d),
            Some(1),
            "ops: {:?}",
            decoded.operations
        );
        assert_eq!(depth, 0, "el balance final q/Q debe ser 0");

        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn textbox_truly_removes_type3_chrome_glyphs_without_white_cover() {
        let dir = std::env::temp_dir().join(format!("woffices_type3_tb_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let source = dir.join("source.pdf");
        let out = dir.join("out.pdf");

        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let mut widths = vec![Object::Integer(1024); 128];
        widths[b' ' as usize] = Object::Integer(569);
        let font_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Font".to_vec())),
            ("Subtype", Object::Name(b"Type3".to_vec())),
            (
                "FontMatrix",
                Object::Array(vec![
                    Object::Real(0.000_488_281_25),
                    0.into(),
                    0.into(),
                    Object::Real(-0.000_488_281_25),
                    0.into(),
                    0.into(),
                ]),
            ),
            ("FirstChar", 0.into()),
            ("LastChar", 127.into()),
            ("Widths", Object::Array(widths)),
        ]));
        let resources_id = doc.add_object(Dictionary::from_iter(vec![(
            "Font",
            Object::Dictionary(Dictionary::from_iter(vec![(
                "F7",
                Object::Reference(font_id),
            )])),
        )]));
        // Replica exactamente la jerarquía de `cm` + `1 0 0 -1` de Chrome/Skia (`Clase 5`).
        let stream = b".24 0 0 -.24 0 841.92 cm q 3.125 0 0 3.125 0 0 cm BT /F7 14.66 Tf 1 0 0 -1 68 200 Tm (Planificacion) Tj 120 0 Td (Operativa) Tj ET Q";
        let content_id = doc.add_object(Stream::new(Dictionary::new(), stream.to_vec()));
        let page_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Page".to_vec())),
            ("Parent", Object::Reference(pages_id)),
            (
                "MediaBox",
                Object::Array(vec![0.into(), 0.into(), 595.into(), Object::Real(841.92)]),
            ),
            ("Resources", Object::Reference(resources_id)),
            ("Contents", Object::Reference(content_id)),
        ]));
        doc.objects.insert(
            pages_id,
            Object::Dictionary(Dictionary::from_iter(vec![
                ("Type", Object::Name(b"Pages".to_vec())),
                ("Kids", Object::Array(vec![Object::Reference(page_id)])),
                ("Count", Object::Integer(1)),
            ])),
        );
        let catalog_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Catalog".to_vec())),
            ("Pages", Object::Reference(pages_id)),
        ]));
        doc.trailer.set("Root", Object::Reference(catalog_id));
        doc.save(&source).expect("guardar fuente type3");

        // En espacio de usuario: x = 0.75 * 68 = 51, y_user = 841.92 - 0.75 * 200 = 691.92
        // => top_y = 841.92 - 691.92 = 150.
        let op = EditOperation::TextBox(woffices_core::TextBoxEdit {
            page: 0,
            original_rect: Some(PdfRect::new(49.0, 138.0, 75.0, 18.0)),
            bg_color: PdfColor::white(),
            rect: PdfRect::new(49.0, 138.0, 90.0, 18.0),
            text: "EDICION SI".to_owned(),
            spans: Vec::new(),
            font_size: 11.0,
            line_height: 1.25,
            first_line_indent: 0.0,
            align: woffices_core::PdfTextAlign::Left,
            color: PdfColor::black(),
            family: woffices_core::PdfFontFamily::Helvetica,
            bold: false,
            italic: false,
            underline: false,
            strikethrough: false,
            script: woffices_core::PdfTextScript::Normal,
            letter_spacing: 0.0,
            font_hint: None,
            preserve_original_font: false,
        });
        apply_edits(&source, &out, &[op]).expect("reemplazar glifos Type3");

        let raw = std::fs::read(&out).expect("leer salida");
        let text = String::from_utf8_lossy(&raw);
        assert!(
            !text.contains("Planificacion"),
            "el texto original debe desaparecer del PDF: {text}"
        );
        assert!(
            text.contains("Operativa"),
            "el texto vecino debe conservarse intacto: {text}"
        );
        assert!(text.contains("(EDICION SI) Tj"), "falta EDICION SI: {text}");
        let edited = Document::load(&out).expect("cargar salida");
        let p_id = *edited.get_pages().values().next().expect("página");
        let decoded =
            Content::decode(&edited.get_page_content(p_id).expect("content")).expect("decode");
        let fills = decoded
            .operations
            .iter()
            .filter(|op| op.operator == "f")
            .count();
        assert_eq!(
            fills, 0,
            "no debe tapar con rectángulo blanco si ya borró los glifos"
        );

        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn preview_doc_cache_extracts_single_page_from_multipage_pdf() {
        let dir =
            std::env::temp_dir().join(format!("woffices-preview-single-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let source = dir.join("many.pdf");

        let mut doc = Document::with_version("1.4");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(Dictionary::from_iter([
            ("Type", Object::Name(b"Font".to_vec())),
            ("Subtype", Object::Name(b"Type1".to_vec())),
            ("BaseFont", Object::Name(b"Helvetica".to_vec())),
        ]));
        let mut kids = Vec::new();
        for idx in 0..20 {
            let stream = format!("BT /F1 12 Tf 40 150 Td (Pagina {idx}) Tj ET").into_bytes();
            let content_id = doc.add_object(Stream::new(Dictionary::new(), stream));
            let resources = Dictionary::from_iter([(
                "Font",
                Object::Dictionary(Dictionary::from_iter([("F1", Object::Reference(font_id))])),
            )]);
            let page_id = doc.add_object(Dictionary::from_iter([
                ("Type", Object::Name(b"Page".to_vec())),
                ("Parent", Object::Reference(pages_id)),
                (
                    "MediaBox",
                    Object::Array(vec![0.into(), 0.into(), 300.into(), 200.into()]),
                ),
                ("Resources", Object::Dictionary(resources)),
                ("Contents", Object::Reference(content_id)),
            ]));
            kids.push(Object::Reference(page_id));
        }
        doc.objects.insert(
            pages_id,
            Object::Dictionary(Dictionary::from_iter([
                ("Type", Object::Name(b"Pages".to_vec())),
                ("Kids", Object::Array(kids)),
                ("Count", Object::Integer(20)),
            ])),
        );
        let catalog_id = doc.add_object(Dictionary::from_iter([
            ("Type", Object::Name(b"Catalog".to_vec())),
            ("Pages", Object::Reference(pages_id)),
        ]));
        doc.trailer.set("Root", Object::Reference(catalog_id));
        doc.save(&source).expect("save 20p pdf");
        let full_len = std::fs::metadata(&source).expect("meta").len() as usize;

        let mut cache = PreviewDocCache::new();
        let preview_bytes = cache
            .render_page_to_bytes(
                &source,
                15,
                &[EditOperation::AddText {
                    page: 15,
                    x: 40.0,
                    y: 80.0,
                    text: "Vista previa".to_owned(),
                    font_size: 12.0,
                    color: PdfColor::black(),
                    family: woffices_core::PdfFontFamily::Helvetica,
                    bold: false,
                    italic: false,
                }],
            )
            .expect("render single page preview");

        assert!(
            preview_bytes.len() < full_len / 2,
            "el mini-PDF ({}) debe ser mucho menor que el original ({full_len})",
            preview_bytes.len()
        );
        let reloaded = Document::load_mem(&preview_bytes).expect("reload mini-pdf");
        assert_eq!(reloaded.get_pages().len(), 1);
        let text = String::from_utf8_lossy(&preview_bytes);
        assert!(text.contains("(Vista previa) Tj"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn textbox_falls_back_to_base14_when_original_font_lacks_glyph_width() {
        let dir = std::env::temp_dir().join(format!("woffices-tb-fallback-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let source = dir.join("subset.pdf");
        let out = dir.join("subset_out.pdf");

        let mut doc = Document::with_version("1.4");
        let pages_id = doc.new_object_id();
        // Fuente con FirstChar=65 ('A') y ancho 0 para el código 80 ('P' = index 15).
        let mut widths = vec![Object::Integer(600); 26];
        widths[15] = Object::Integer(0);
        let font_id = doc.add_object(Dictionary::from_iter([
            ("Type", Object::Name(b"Font".to_vec())),
            ("Subtype", Object::Name(b"TrueType".to_vec())),
            ("BaseFont", Object::Name(b"ABCDEF+Subset".to_vec())),
            ("Encoding", Object::Name(b"WinAnsiEncoding".to_vec())),
            ("FirstChar", Object::Integer(65)),
            ("LastChar", Object::Integer(90)),
            ("Widths", Object::Array(widths)),
        ]));
        let stream = b"BT /F1 12 Tf 40 150 Td (HOLA) Tj ET".to_vec();
        let content_id = doc.add_object(Stream::new(Dictionary::new(), stream));
        let resources = Dictionary::from_iter([(
            "Font",
            Object::Dictionary(Dictionary::from_iter([("F1", Object::Reference(font_id))])),
        )]);
        let page_id = doc.add_object(Dictionary::from_iter([
            ("Type", Object::Name(b"Page".to_vec())),
            ("Parent", Object::Reference(pages_id)),
            (
                "MediaBox",
                Object::Array(vec![0.into(), 0.into(), 300.into(), 200.into()]),
            ),
            ("Resources", Object::Dictionary(resources)),
            ("Contents", Object::Reference(content_id)),
        ]));
        doc.objects.insert(
            pages_id,
            Object::Dictionary(Dictionary::from_iter([
                ("Type", Object::Name(b"Pages".to_vec())),
                ("Kids", Object::Array(vec![Object::Reference(page_id)])),
                ("Count", Object::Integer(1)),
            ])),
        );
        let catalog_id = doc.add_object(Dictionary::from_iter([
            ("Type", Object::Name(b"Catalog".to_vec())),
            ("Pages", Object::Reference(pages_id)),
        ]));
        doc.trailer.set("Root", Object::Reference(catalog_id));
        doc.save(&source).expect("save source");

        apply_edits(
            &source,
            &out,
            &[EditOperation::TextBox(woffices_core::TextBoxEdit {
                page: 0,
                original_rect: Some(PdfRect::new(35.0, 35.0, 80.0, 22.0)),
                bg_color: PdfColor::white(),
                rect: PdfRect::new(35.0, 35.0, 120.0, 22.0),
                text: "PRUEBA".to_owned(),
                spans: Vec::new(),
                font_size: 12.0,
                line_height: 1.25,
                first_line_indent: 0.0,
                align: woffices_core::PdfTextAlign::Left,
                color: PdfColor::black(),
                family: woffices_core::PdfFontFamily::Helvetica,
                bold: true,
                italic: false,
                underline: false,
                strikethrough: false,
                script: woffices_core::PdfTextScript::Normal,
                letter_spacing: 0.0,
                font_hint: None,
                preserve_original_font: true,
            })],
        )
        .expect("apply textbox with fallback");

        let raw = std::fs::read(&out).expect("read out");
        let text = String::from_utf8_lossy(&raw);
        assert!(
            text.contains("/WoffF"),
            "debe usar fuente Base-14 WoffF* cuando la original tiene ancho 0: {text}"
        );
        assert!(text.contains("(PRUEBA) Tj"), "falta PRUEBA: {text}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn textbox_falls_back_to_base14_when_truetype_subset_lacks_new_glyph() {
        let dir = std::env::temp_dir().join(format!("woffices-tt-subset-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let source = dir.join("infolibros.pdf");
        let out = dir.join("infolibros_out.pdf");

        let mut doc = Document::with_version("1.4");
        let pages_id = doc.new_object_id();
        // TrueType subset con /Widths positivos en todo WinAnsi, pero prefijo ABCDEF+.
        let widths = vec![Object::Integer(550); 256];
        let font_id = doc.add_object(Dictionary::from_iter([
            ("Type", Object::Name(b"Font".to_vec())),
            ("Subtype", Object::Name(b"TrueType".to_vec())),
            ("BaseFont", Object::Name(b"ABCDEF+CanvaSans-Bold".to_vec())),
            ("Encoding", Object::Name(b"WinAnsiEncoding".to_vec())),
            ("FirstChar", Object::Integer(0)),
            ("LastChar", Object::Integer(255)),
            ("Widths", Object::Array(widths)),
        ]));
        let stream = b"BT /F1 18 Tf 40 150 Td (InfoLibros.org) Tj ET".to_vec();
        let content_id = doc.add_object(Stream::new(Dictionary::new(), stream));
        let resources = Dictionary::from_iter([(
            "Font",
            Object::Dictionary(Dictionary::from_iter([("F1", Object::Reference(font_id))])),
        )]);
        let page_id = doc.add_object(Dictionary::from_iter([
            ("Type", Object::Name(b"Page".to_vec())),
            ("Parent", Object::Reference(pages_id)),
            (
                "MediaBox",
                Object::Array(vec![0.into(), 0.into(), 300.into(), 200.into()]),
            ),
            ("Resources", Object::Dictionary(resources)),
            ("Contents", Object::Reference(content_id)),
        ]));
        doc.objects.insert(
            pages_id,
            Object::Dictionary(Dictionary::from_iter([
                ("Type", Object::Name(b"Pages".to_vec())),
                ("Kids", Object::Array(vec![Object::Reference(page_id)])),
                ("Count", Object::Integer(1)),
            ])),
        );
        let catalog_id = doc.add_object(Dictionary::from_iter([
            ("Type", Object::Name(b"Catalog".to_vec())),
            ("Pages", Object::Reference(pages_id)),
        ]));
        doc.trailer.set("Root", Object::Reference(catalog_id));
        doc.save(&source).expect("save source");

        apply_edits(
            &source,
            &out,
            &[EditOperation::TextBox(woffices_core::TextBoxEdit {
                page: 0,
                original_rect: Some(PdfRect::new(35.0, 30.0, 160.0, 28.0)),
                bg_color: PdfColor::white(),
                rect: PdfRect::new(35.0, 30.0, 160.0, 28.0),
                text: "InfoLibros.xd".to_owned(),
                spans: Vec::new(),
                font_size: 18.0,
                line_height: 1.25,
                first_line_indent: 0.0,
                align: woffices_core::PdfTextAlign::Left,
                color: PdfColor::black(),
                family: woffices_core::PdfFontFamily::Helvetica,
                bold: true,
                italic: false,
                underline: false,
                strikethrough: false,
                script: woffices_core::PdfTextScript::Normal,
                letter_spacing: 0.0,
                font_hint: None,
                preserve_original_font: true,
            })],
        )
        .expect("apply textbox with subset fallback");

        let raw = std::fs::read(&out).expect("read out");
        let text = String::from_utf8_lossy(&raw);
        assert!(
            text.contains("/WoffF"),
            "debe usar fuente Base-14 WoffF* cuando un TrueType subset no tenía 'x'/'d': {text}"
        );
        assert!(
            text.contains("(InfoLibros.xd) Tj"),
            "falta InfoLibros.xd: {text}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn extract_single_page_doc_ignores_cross_page_annot_links() {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let page1_id = doc.new_object_id();
        let page2_id = doc.new_object_id();
        let page3_id = doc.new_object_id();
        let page3_heavy_stream = doc.add_object(lopdf::Stream::new(
            Dictionary::new(),
            b"PESADO-PAGINA-3".to_vec(),
        ));
        let link_annot = doc.add_object(Dictionary::from_iter([
            ("Type", Object::Name(b"Annot".to_vec())),
            ("Subtype", Object::Name(b"Link".to_vec())),
            ("P", Object::Reference(page1_id)),
            (
                "Dest",
                Object::Array(vec![
                    Object::Reference(page2_id),
                    Object::Name(b"Fit".to_vec()),
                ]),
            ),
        ]));
        let c1 = doc.add_object(lopdf::Stream::new(
            Dictionary::new(),
            b"BT (Uno) Tj ET".to_vec(),
        ));
        doc.objects.insert(
            page1_id,
            Object::Dictionary(Dictionary::from_iter([
                ("Type", Object::Name(b"Page".to_vec())),
                ("Parent", Object::Reference(pages_id)),
                (
                    "MediaBox",
                    Object::Array(vec![0.into(), 0.into(), 300.into(), 200.into()]),
                ),
                ("Contents", Object::Reference(c1)),
                ("Annots", Object::Array(vec![Object::Reference(link_annot)])),
            ])),
        );
        doc.objects.insert(
            page2_id,
            Object::Dictionary(Dictionary::from_iter([
                ("Type", Object::Name(b"Page".to_vec())),
                ("Parent", Object::Reference(pages_id)),
                (
                    "MediaBox",
                    Object::Array(vec![0.into(), 0.into(), 300.into(), 200.into()]),
                ),
            ])),
        );
        doc.objects.insert(
            page3_id,
            Object::Dictionary(Dictionary::from_iter([
                ("Type", Object::Name(b"Page".to_vec())),
                ("Parent", Object::Reference(pages_id)),
                (
                    "MediaBox",
                    Object::Array(vec![0.into(), 0.into(), 300.into(), 200.into()]),
                ),
                ("Contents", Object::Reference(page3_heavy_stream)),
            ])),
        );
        doc.objects.insert(
            pages_id,
            Object::Dictionary(Dictionary::from_iter([
                ("Type", Object::Name(b"Pages".to_vec())),
                (
                    "Kids",
                    Object::Array(vec![
                        Object::Reference(page1_id),
                        Object::Reference(page2_id),
                        Object::Reference(page3_id),
                    ]),
                ),
                ("Count", Object::Integer(3)),
            ])),
        );
        let catalog_id = doc.add_object(Dictionary::from_iter([
            ("Type", Object::Name(b"Catalog".to_vec())),
            ("Pages", Object::Reference(pages_id)),
        ]));
        doc.trailer.set("Root", Object::Reference(catalog_id));

        let mini = extract_single_page_doc(&doc, 0).expect("extract page 0");
        assert_eq!(mini.get_pages().len(), 1);
        assert!(
            !mini.objects.contains_key(&page2_id),
            "no debe arrastrar page2"
        );
        assert!(
            !mini.objects.contains_key(&page3_id),
            "no debe arrastrar page3"
        );
        assert!(
            !mini.objects.contains_key(&page3_heavy_stream),
            "no debe arrastrar streams de page3"
        );
        assert!(
            !mini.objects.contains_key(&link_annot),
            "debe omitir /Annots en vista previa"
        );
    }

    #[test]
    fn mixed_spans_emit_distinct_base_fonts_in_pdf() {
        let dir = std::env::temp_dir().join(format!("woffices_mixed_spans_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let source = dir.join("source.pdf");
        let out = dir.join("out.pdf");
        make_test_pdf(&source);

        let regular = woffices_core::TextSpanStyle::new(
            woffices_core::PdfFontFamily::Helvetica,
            false,
            false,
            PdfColor::black(),
        );
        let bold = woffices_core::TextSpanStyle::new(
            woffices_core::PdfFontFamily::Helvetica,
            true,
            false,
            PdfColor::black(),
        );
        let bold_italic = woffices_core::TextSpanStyle::new(
            woffices_core::PdfFontFamily::Helvetica,
            true,
            true,
            PdfColor::black(),
        );
        let spans = vec![
            woffices_core::TextSpan {
                text: "La ".to_owned(),
                style: regular,
            },
            woffices_core::TextSpan {
                text: "Carta ".to_owned(),
                style: bold,
            },
            woffices_core::TextSpan {
                text: "(Letter)".to_owned(),
                style: bold_italic,
            },
            woffices_core::TextSpan {
                text: " texto de edicion".to_owned(),
                style: regular,
            },
        ];

        apply_edits(
            &source,
            &out,
            &[EditOperation::TextBox(woffices_core::TextBoxEdit {
                page: 0,
                original_rect: None,
                bg_color: PdfColor::white(),
                rect: PdfRect::new(40.0, 40.0, 420.0, 30.0),
                text: "La Carta (Letter) texto de edicion".to_owned(),
                spans,
                font_size: 11.0,
                line_height: 1.25,
                first_line_indent: 0.0,
                align: woffices_core::PdfTextAlign::Left,
                color: PdfColor::black(),
                family: woffices_core::PdfFontFamily::Helvetica,
                bold: false,
                italic: false,
                underline: false,
                strikethrough: false,
                script: woffices_core::PdfTextScript::Normal,
                letter_spacing: 0.0,
                font_hint: None,
                preserve_original_font: false,
            })],
        )
        .expect("apply mixed spans textbox");

        let saved = Document::load(&out).expect("load out");
        let page_id = *saved.get_pages().get(&1).expect("page 1");
        let res_obj = saved
            .get_dictionary(page_id)
            .expect("page dict")
            .get(b"Resources")
            .expect("Resources");
        let res = saved
            .dereference(res_obj)
            .expect("deref Resources")
            .1
            .as_dict()
            .expect("Resources dict");
        let font_obj = res.get(b"Font").expect("Font");
        let fonts = saved
            .dereference(font_obj)
            .expect("deref Font")
            .1
            .as_dict()
            .expect("Font dict");
        let base_fonts: Vec<String> = fonts
            .iter()
            .filter_map(|(_, obj)| saved.dereference(obj).ok())
            .filter_map(|(_, obj)| obj.as_dict().ok())
            .filter_map(|d| d.get(b"BaseFont").ok())
            .filter_map(|bf| bf.as_name().ok())
            .map(|n| String::from_utf8_lossy(n).into_owned())
            .collect();
        assert!(
            base_fonts.iter().any(|f| f == "Helvetica"),
            "falta Helvetica: {base_fonts:?}"
        );
        assert!(
            base_fonts.iter().any(|f| f == "Helvetica-Bold"),
            "falta Helvetica-Bold: {base_fonts:?}"
        );
        assert!(
            base_fonts.iter().any(|f| f == "Helvetica-BoldOblique"),
            "falta Helvetica-BoldOblique: {base_fonts:?}"
        );
        let decoded = saved.get_page_content(page_id).expect("page content");
        let content = Content::decode(&decoded).expect("decode content");
        let tj_runs: Vec<String> = content
            .operations
            .iter()
            .filter(|op| op.operator == "Tj")
            .filter_map(|op| op.operands.first()?.as_str().ok())
            .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
            .collect();
        assert!(
            tj_runs.iter().any(|t| t.contains("Carta")),
            "falta Carta en Tj: {tj_runs:?}"
        );
        assert!(
            tj_runs.iter().any(|t| t.trim() == "(Letter)"),
            "falta (Letter) en Tj: {tj_runs:?}"
        );
        assert!(
            tj_runs.iter().any(|t| t.contains("texto de edicion")),
            "falta texto de edicion en Tj: {tj_runs:?}"
        );

        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn embedded_ofl_fonts_write_truetype_fontfile2_and_deduplicate() {
        let dir = std::env::temp_dir().join(format!("woffices_ofl_embed_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let source = dir.join("source.pdf");
        let out = dir.join("out.pdf");
        make_test_pdf(&source);

        let ops = vec![
            EditOperation::AddText {
                page: 0,
                x: 30.0,
                y: 40.0,
                text: "Open Sans Español €".to_owned(),
                font_size: 12.0,
                color: PdfColor::black(),
                family: woffices_core::PdfFontFamily::OpenSans,
                bold: false,
                italic: false,
            },
            EditOperation::AddText {
                page: 0,
                x: 30.0,
                y: 60.0,
                text: "Segunda línea Open Sans".to_owned(),
                font_size: 12.0,
                color: PdfColor::black(),
                family: woffices_core::PdfFontFamily::OpenSans,
                bold: false,
                italic: false,
            },
            EditOperation::AddText {
                page: 0,
                x: 30.0,
                y: 80.0,
                text: "TÍTULO MONTSERRAT".to_owned(),
                font_size: 14.0,
                color: PdfColor::black(),
                family: woffices_core::PdfFontFamily::Montserrat,
                bold: true,
                italic: true,
            },
            EditOperation::AddText {
                page: 0,
                x: 30.0,
                y: 100.0,
                text: "Cuerpo editorial Lora — prueba".to_owned(),
                font_size: 12.0,
                color: PdfColor::black(),
                family: woffices_core::PdfFontFamily::Lora,
                bold: false,
                italic: false,
            },
            EditOperation::AddText {
                page: 0,
                x: 30.0,
                y: 120.0,
                text: "Roboto Español €".to_owned(),
                font_size: 12.0,
                color: PdfColor::black(),
                family: woffices_core::PdfFontFamily::Roboto,
                bold: false,
                italic: false,
            },
            EditOperation::AddText {
                page: 0,
                x: 30.0,
                y: 140.0,
                text: "Poppins Título".to_owned(),
                font_size: 12.0,
                color: PdfColor::black(),
                family: woffices_core::PdfFontFamily::Poppins,
                bold: true,
                italic: false,
            },
            EditOperation::AddText {
                page: 0,
                x: 30.0,
                y: 160.0,
                text: "Merriweather libro".to_owned(),
                font_size: 12.0,
                color: PdfColor::black(),
                family: woffices_core::PdfFontFamily::Merriweather,
                bold: false,
                italic: true,
            },
            EditOperation::AddText {
                page: 0,
                x: 30.0,
                y: 180.0,
                text: "let x = 42; // JetBrains".to_owned(),
                font_size: 10.0,
                color: PdfColor::black(),
                family: woffices_core::PdfFontFamily::JetBrainsMono,
                bold: false,
                italic: false,
            },
        ];

        apply_edits(&source, &out, &ops).expect("apply embedded OFL edits");
        let saved = Document::load(&out).expect("load saved");

        let mut found_fonts: Vec<String> = Vec::new();
        for obj in saved.objects.values() {
            let Ok(dict) = obj.as_dict() else { continue };
            if dict.get(b"Subtype").and_then(Object::as_name).ok() != Some(b"TrueType") {
                continue;
            }
            let base = dict
                .get(b"BaseFont")
                .and_then(Object::as_name)
                .map(|n| String::from_utf8_lossy(n).into_owned())
                .unwrap_or_default();
            let widths = dict
                .get(b"Widths")
                .and_then(Object::as_array)
                .expect("Widths array");
            assert_eq!(widths.len(), 256, "Widths de {base}");
            let desc_id = dict
                .get(b"FontDescriptor")
                .and_then(Object::as_reference)
                .expect("FontDescriptor ref");
            let desc = saved.get_dictionary(desc_id).expect("FontDescriptor dict");
            let ff2_id = desc
                .get(b"FontFile2")
                .and_then(Object::as_reference)
                .expect("FontFile2 ref");
            let ff2 = saved
                .get_object(ff2_id)
                .and_then(Object::as_stream)
                .expect("FontFile2 stream");
            assert!(!ff2.content.is_empty(), "FontFile2 vacío para {base}");
            found_fonts.push(base);
        }

        // OpenSans-Regular debe aparecer una sola vez (deduplicada).
        assert_eq!(
            found_fonts
                .iter()
                .filter(|n| n.as_str() == "OpenSans-Regular")
                .count(),
            1,
            "deduplicación falló: {found_fonts:?}"
        );
        assert!(
            found_fonts.iter().any(|n| n == "Montserrat-BoldItalic"),
            "falta Montserrat-BoldItalic: {found_fonts:?}"
        );
        assert!(
            found_fonts.iter().any(|n| n == "Lora-Regular"),
            "falta Lora-Regular: {found_fonts:?}"
        );
        assert!(
            found_fonts.iter().any(|n| n == "Roboto-Regular"),
            "falta Roboto-Regular: {found_fonts:?}"
        );
        assert!(
            found_fonts.iter().any(|n| n == "Poppins-Bold"),
            "falta Poppins-Bold: {found_fonts:?}"
        );
        assert!(
            found_fonts.iter().any(|n| n == "Merriweather-Italic"),
            "falta Merriweather-Italic: {found_fonts:?}"
        );
        assert!(
            found_fonts.iter().any(|n| n == "JetBrainsMono-Regular"),
            "falta JetBrainsMono-Regular: {found_fonts:?}"
        );

        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn underline_strikethrough_and_justify_emit_vector_and_tw_ops() {
        let dir =
            std::env::temp_dir().join(format!("woffices-deco-justify-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let source = dir.join("base.pdf");
        let out = dir.join("out.pdf");
        make_test_pdf(&source);

        let ops = [EditOperation::TextBox(woffices_core::TextBoxEdit {
            page: 0,
            original_rect: None,
            bg_color: PdfColor::white(),
            rect: PdfRect::new(40.0, 60.0, 140.0, 80.0),
            text: "Esta frase larga debe justificarse en varias lineas limpiamente.".to_owned(),
            spans: Vec::new(),
            font_size: 11.0,
            line_height: 1.25,
            first_line_indent: 0.0,
            align: woffices_core::PdfTextAlign::Justify,
            color: PdfColor::black(),
            family: woffices_core::PdfFontFamily::Helvetica,
            bold: false,
            italic: false,
            underline: true,
            strikethrough: true,
            script: woffices_core::PdfTextScript::Normal,
            letter_spacing: 0.0,
            font_hint: None,
            preserve_original_font: false,
        })];
        apply_edits(&source, &out, &ops).expect("apply edits");
        let saved = Document::load(&out).expect("load saved");
        let page_id = *saved.get_pages().get(&1).expect("page 1");
        let content_bytes = saved.get_page_content(page_id).expect("page content");
        let content = Content::decode(&content_bytes).expect("decode content");
        let has_tw = content.operations.iter().any(|op| op.operator == "Tw");
        let stroke_count = content
            .operations
            .iter()
            .filter(|op| op.operator == "S")
            .count();
        assert!(has_tw, "falta operador Tw para texto justificado");
        assert!(
            stroke_count >= 2,
            "esperaba trazos vectoriales de subrayado y tachado, obtuve {stroke_count}"
        );

        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn script_and_letter_spacing_emit_tc_and_scaled_font_size() {
        let dir = std::env::temp_dir().join(format!("woffices-script-tc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let source = dir.join("base.pdf");
        let out = dir.join("out.pdf");
        make_test_pdf(&source);

        let base = woffices_core::TextSpanStyle::new(
            woffices_core::PdfFontFamily::Helvetica,
            false,
            false,
            PdfColor::black(),
        );
        let sup = base.with_script(woffices_core::PdfTextScript::Superscript);
        let ops = [EditOperation::TextBox(woffices_core::TextBoxEdit {
            page: 0,
            original_rect: None,
            bg_color: PdfColor::white(),
            rect: PdfRect::new(40.0, 60.0, 180.0, 40.0),
            text: "m2".to_owned(),
            spans: vec![
                woffices_core::TextSpan {
                    text: "m".to_owned(),
                    style: base,
                },
                woffices_core::TextSpan {
                    text: "2".to_owned(),
                    style: sup,
                },
            ],
            font_size: 20.0,
            line_height: 1.25,
            first_line_indent: 0.0,
            align: woffices_core::PdfTextAlign::Left,
            color: PdfColor::black(),
            family: woffices_core::PdfFontFamily::Helvetica,
            bold: false,
            italic: false,
            underline: false,
            strikethrough: false,
            script: woffices_core::PdfTextScript::Normal,
            letter_spacing: 1.5,
            font_hint: None,
            preserve_original_font: false,
        })];
        apply_edits(&source, &out, &ops).expect("apply edits");
        let saved = Document::load(&out).expect("load saved");
        let page_id = *saved.get_pages().get(&1).expect("page 1");
        let content_bytes = saved.get_page_content(page_id).expect("page content");
        let content = Content::decode(&content_bytes).expect("decode content");
        assert!(
            content.operations.iter().any(|op| op.operator == "Tc"),
            "falta operador Tc para tracking"
        );
        let has_scaled_tf = content.operations.iter().any(|op| {
            op.operator == "Tf"
                && op.operands.get(1).is_some_and(|o| match o {
                    Object::Real(v) => (*v - 12.4).abs() < 0.2,
                    _ => false,
                })
        });
        assert!(has_scaled_tf, "falta Tf escalado para superíndice");

        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_dir(&dir);
    }
}
