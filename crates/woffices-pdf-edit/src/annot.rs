//! Escritura de anotaciones estándar PDF (`/Annot`: `/Highlight`, `/Underline`, `/StrikeOut` y `/Text`).
//!
//! Genera diccionarios compatibles con ISO 32000-1 para que Adobe Acrobat,
//! Chrome, Edge y macOS Preview muestren los marcados y notas correctamente.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use lopdf::{
    Document, Object, ObjectId, Stream, StringFormat,
    content::{Content, Operation},
    dictionary,
};
use woffices_core::{PdfColor, PdfRect};

use crate::redact::UserRect;
use crate::{
    EditReport, PageBox, PdfEditError, append_content_to_page, backup_and_overwrite,
    ensure_resources_dict, ensure_subdict, same_path, save_atomically,
};

/// Operación sobre una anotación existente del arreglo `/Annots` de una página.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnnotationOperation {
    /// Actualiza el texto (`/Contents`) de la anotación en UTF-16BE.
    UpdateContents {
        page: usize,
        annot_index: usize,
        contents: String,
    },
    /// Elimina la anotación del arreglo `/Annots` de la página.
    Delete { page: usize, annot_index: usize },
}

/// Aplana anotaciones `/Highlight`, `/Underline`, `/StrikeOut` y `/Text` en el contenido de cada página
/// y guarda en una copia nueva (`source != target`), conservando `/Widget` y `/Link`.
///
/// # Errors
///
/// Devuelve [`PdfEditError::InvalidOperation`] si `source == target`,
/// [`PdfEditError::Read`] si no se puede abrir el PDF o [`PdfEditError::Save`] /
/// [`PdfEditError::Persist`] si falla la escritura atómica.
pub fn flatten_annotations(source: &Path, target: &Path) -> Result<EditReport, PdfEditError> {
    if same_path(source, target) {
        return Err(PdfEditError::InvalidOperation {
            detail: "el destino debe ser distinto al original; usa sobrescritura con respaldo"
                .to_owned(),
        });
    }
    let mut doc = Document::load(source).map_err(|detail| PdfEditError::Read {
        path: source.to_path_buf(),
        detail,
    })?;
    let count = flatten_annotations_in_doc(&mut doc, target)?;
    save_atomically(&mut doc, target)?;
    Ok(EditReport {
        output: target.to_path_buf(),
        operations_applied: count,
        redactions_applied: 0,
    })
}

/// Aplana anotaciones `/Highlight` y `/Text` creando un respaldo `.bak` antes
/// de sobrescribir `source`.
///
/// # Errors
///
/// Devuelve [`PdfEditError`] si falla la lectura, el aplanado o el respaldo.
pub fn flatten_annotations_overwrite(source: &Path) -> Result<(EditReport, PathBuf), PdfEditError> {
    let mut doc = Document::load(source).map_err(|detail| PdfEditError::Read {
        path: source.to_path_buf(),
        detail,
    })?;
    let count = flatten_annotations_in_doc(&mut doc, source)?;
    let backup = backup_and_overwrite(&mut doc, source)?;
    Ok((
        EditReport {
            output: source.to_path_buf(),
            operations_applied: count,
            redactions_applied: 0,
        },
        backup,
    ))
}

fn flatten_annotations_in_doc(doc: &mut Document, target: &Path) -> Result<usize, PdfEditError> {
    let page_ids: Vec<ObjectId> = doc.get_pages().into_values().collect();
    let mut total_flattened = 0_usize;

    for page_id in page_ids {
        let annots_ref = doc
            .get_object(page_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| d.get(b"Annots").ok())
            .and_then(|o| match o {
                Object::Reference(id) => Some(*id),
                _ => None,
            });
        let entries: Vec<Object> = if let Some(arr_id) = annots_ref {
            doc.get_object(arr_id)
                .ok()
                .and_then(|o| o.as_array().ok())
                .cloned()
                .unwrap_or_default()
        } else {
            doc.get_object(page_id)
                .ok()
                .and_then(|o| o.as_dict().ok())
                .and_then(|d| d.get(b"Annots").ok())
                .and_then(|o| o.as_array().ok())
                .cloned()
                .unwrap_or_default()
        };
        if entries.is_empty() {
            continue;
        }

        let mut ops: Vec<Operation> = Vec::new();
        let mut kept: Vec<Object> = Vec::with_capacity(entries.len());
        let mut gs_entries: Vec<(Vec<u8>, f32)> = Vec::new();
        let mut used_gs_names: HashSet<Vec<u8>> = existing_ext_gstate_names(doc, page_id);
        let mut flattened_here = 0_usize;

        for entry in entries {
            let dict = match &entry {
                Object::Reference(id) => doc.get_object(*id).ok().and_then(|o| o.as_dict().ok()),
                Object::Dictionary(d) => Some(d),
                _ => None,
            };
            let Some(dict) = dict else {
                kept.push(entry);
                continue;
            };
            let subtype = dict
                .get(b"Subtype")
                .and_then(Object::as_name)
                .unwrap_or_default();
            match subtype {
                b"Highlight" => {
                    let color = annot_rgb(dict, [1.0, 0.90, 0.35]);
                    let alpha = dict
                        .get(b"CA")
                        .and_then(Object::as_float)
                        .unwrap_or(HIGHLIGHT_OPACITY)
                        .clamp(0.05, 1.0);
                    let gs_name = if let Some((existing, _)) =
                        gs_entries.iter().find(|(_, a)| (*a - alpha).abs() < 0.005)
                    {
                        existing.clone()
                    } else {
                        let name = next_gs_name(&mut used_gs_names);
                        gs_entries.push((name.clone(), alpha));
                        name
                    };
                    if append_highlight_ops(&mut ops, dict, color, &gs_name) {
                        flattened_here += 1;
                    } else {
                        kept.push(entry);
                    }
                }
                b"Underline" => {
                    let color = annot_rgb(dict, [0.15, 0.45, 0.90]);
                    if append_line_markup_ops(&mut ops, dict, color, false) {
                        flattened_here += 1;
                    } else {
                        kept.push(entry);
                    }
                }
                b"StrikeOut" => {
                    let color = annot_rgb(dict, [0.85, 0.22, 0.22]);
                    if append_line_markup_ops(&mut ops, dict, color, true) {
                        flattened_here += 1;
                    } else {
                        kept.push(entry);
                    }
                }
                b"Text" => {
                    let color = annot_rgb(dict, [0.98, 0.85, 0.32]);
                    if append_note_marker_ops(&mut ops, dict, color) {
                        flattened_here += 1;
                    } else {
                        kept.push(entry);
                    }
                }
                _ => kept.push(entry),
            }
        }

        if flattened_here == 0 {
            continue;
        }
        total_flattened += flattened_here;

        if !gs_entries.is_empty() {
            let resources_id = ensure_resources_dict(doc, page_id, target)?;
            let ext_id = ensure_subdict(doc, resources_id, b"ExtGState", target)?;
            let created: Vec<(Vec<u8>, ObjectId)> = gs_entries
                .into_iter()
                .map(|(name, alpha)| {
                    let mut gs = dictionary! {
                        "Type" => "ExtGState",
                        "ca" => Object::Real(alpha),
                        "CA" => Object::Real(alpha),
                        "BM" => "Multiply",
                    };
                    gs.set("Type", Object::Name(b"ExtGState".to_vec()));
                    (name, doc.add_object(Object::Dictionary(gs)))
                })
                .collect();
            if let Ok(ext) = doc.get_object_mut(ext_id).and_then(Object::as_dict_mut) {
                for (name, gs_id) in created {
                    ext.set(name, Object::Reference(gs_id));
                }
            }
        }

        let content = Content { operations: ops };
        let mut encoded = content.encode().map_err(|detail| PdfEditError::Save {
            path: target.to_path_buf(),
            detail,
        })?;
        encoded.insert(0, b'\n');
        let content_id = doc.add_object(Stream::new(lopdf::Dictionary::new(), encoded));
        append_content_to_page(doc, page_id, content_id, target)?;

        if let Some(arr_id) = annots_ref {
            let became_empty = kept.is_empty();
            if let Ok(Object::Array(arr)) = doc.get_object_mut(arr_id) {
                *arr = kept;
            }
            if became_empty && let Ok(Object::Dictionary(page_dict)) = doc.get_object_mut(page_id) {
                page_dict.remove(b"Annots");
            }
        } else if let Ok(Object::Dictionary(page_dict)) = doc.get_object_mut(page_id) {
            if kept.is_empty() {
                page_dict.remove(b"Annots");
            } else {
                page_dict.set("Annots", Object::Array(kept));
            }
        }
    }

    Ok(total_flattened)
}

fn existing_ext_gstate_names(doc: &Document, page_id: ObjectId) -> HashSet<Vec<u8>> {
    let mut names = HashSet::new();
    let Ok((res_opt, res_ids)) = doc.get_page_resources(page_id) else {
        return names;
    };
    let mut collect = |res: &lopdf::Dictionary| {
        let Ok(ext_obj) = res.get(b"ExtGState") else {
            return;
        };
        let ext = match ext_obj {
            Object::Dictionary(d) => Some(d),
            Object::Reference(id) => doc.get_dictionary(*id).ok(),
            _ => None,
        };
        if let Some(ext) = ext {
            for (k, _) in ext.iter() {
                names.insert(k.clone());
            }
        }
    };
    if let Some(res) = res_opt {
        collect(res);
    }
    for res_id in res_ids {
        if let Ok(res) = doc.get_dictionary(res_id) {
            collect(res);
        }
    }
    names
}

fn next_gs_name(used: &mut HashSet<Vec<u8>>) -> Vec<u8> {
    let mut idx = 0_usize;
    loop {
        let candidate = format!("WoffFl{idx}").into_bytes();
        if used.insert(candidate.clone()) {
            return candidate;
        }
        idx += 1;
    }
}

fn annot_rgb(dict: &lopdf::Dictionary, fallback: [f32; 3]) -> [f32; 3] {
    let Ok(arr) = dict.get(b"C").and_then(Object::as_array) else {
        return fallback;
    };
    if arr.len() >= 3
        && let (Ok(r), Ok(g), Ok(b)) = (arr[0].as_float(), arr[1].as_float(), arr[2].as_float())
    {
        return [r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0)];
    }
    fallback
}

fn annot_rect(dict: &lopdf::Dictionary) -> Option<[f32; 4]> {
    let arr = dict.get(b"Rect").and_then(Object::as_array).ok()?;
    if arr.len() < 4 {
        return None;
    }
    let x0 = arr[0].as_float().ok()?;
    let y0 = arr[1].as_float().ok()?;
    let x1 = arr[2].as_float().ok()?;
    let y1 = arr[3].as_float().ok()?;
    Some([x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)])
}

fn append_highlight_ops(
    ops: &mut Vec<Operation>,
    dict: &lopdf::Dictionary,
    color: [f32; 3],
    gs_name: &[u8],
) -> bool {
    let start_len = ops.len();
    ops.push(Operation::new("q", vec![]));
    ops.push(Operation::new("gs", vec![Object::Name(gs_name.to_vec())]));
    ops.push(Operation::new(
        "rg",
        vec![
            Object::Real(color[0]),
            Object::Real(color[1]),
            Object::Real(color[2]),
        ],
    ));

    let mut drew = false;
    if let Ok(quads) = dict.get(b"QuadPoints").and_then(Object::as_array)
        && quads.len() >= 8
    {
        for chunk in quads.as_chunks::<8>().0 {
            let vals: Option<Vec<f32>> = chunk.iter().map(|v| v.as_float().ok()).collect();
            if let Some(q) = vals {
                // Orden ISO 32000-1: UL(0,1), UR(2,3), LL(4,5), LR(6,7) -> trazar polígono cerrado.
                ops.push(Operation::new(
                    "m",
                    vec![Object::Real(q[0]), Object::Real(q[1])],
                ));
                ops.push(Operation::new(
                    "l",
                    vec![Object::Real(q[2]), Object::Real(q[3])],
                ));
                ops.push(Operation::new(
                    "l",
                    vec![Object::Real(q[6]), Object::Real(q[7])],
                ));
                ops.push(Operation::new(
                    "l",
                    vec![Object::Real(q[4]), Object::Real(q[5])],
                ));
                ops.push(Operation::new("h", vec![]));
                ops.push(Operation::new("f", vec![]));
                drew = true;
            }
        }
    }
    if !drew && let Some([x0, y0, x1, y1]) = annot_rect(dict) {
        ops.push(Operation::new(
            "re",
            vec![
                Object::Real(x0),
                Object::Real(y0),
                Object::Real(x1 - x0),
                Object::Real(y1 - y0),
            ],
        ));
        ops.push(Operation::new("f", vec![]));
        drew = true;
    }

    if drew {
        ops.push(Operation::new("Q", vec![]));
        true
    } else {
        ops.truncate(start_len);
        false
    }
}

fn append_line_markup_ops(
    ops: &mut Vec<Operation>,
    dict: &lopdf::Dictionary,
    color: [f32; 3],
    strikeout: bool,
) -> bool {
    let start_len = ops.len();
    ops.push(Operation::new("q", vec![]));
    ops.push(Operation::new(
        "RG",
        vec![
            Object::Real(color[0]),
            Object::Real(color[1]),
            Object::Real(color[2]),
        ],
    ));

    let mut drew = false;
    if let Ok(quads) = dict.get(b"QuadPoints").and_then(Object::as_array)
        && quads.len() >= 8
    {
        for chunk in quads.as_chunks::<8>().0 {
            let vals: Option<Vec<f32>> = chunk.iter().map(|v| v.as_float().ok()).collect();
            if let Some(q) = vals {
                // Orden ISO 32000-1: UL(0,1), UR(2,3), LL(4,5), LR(6,7).
                let h = ((q[1] - q[5]).abs()).max(1.0);
                let stroke_w = (h * 0.08).clamp(0.8, 2.5);
                let t = if strikeout { 0.45 } else { 0.08 };
                let x_left = q[4] + (q[0] - q[4]) * t;
                let y_left = q[5] + (q[1] - q[5]) * t;
                let x_right = q[6] + (q[2] - q[6]) * t;
                let y_right = q[7] + (q[3] - q[7]) * t;
                ops.push(Operation::new("w", vec![Object::Real(stroke_w)]));
                ops.push(Operation::new(
                    "m",
                    vec![Object::Real(x_left), Object::Real(y_left)],
                ));
                ops.push(Operation::new(
                    "l",
                    vec![Object::Real(x_right), Object::Real(y_right)],
                ));
                ops.push(Operation::new("S", vec![]));
                drew = true;
            }
        }
    }
    if !drew && let Some([x0, y0, x1, y1]) = annot_rect(dict) {
        let h = (y1 - y0).max(1.0);
        let stroke_w = (h * 0.08).clamp(0.8, 2.5);
        let y = if strikeout {
            y0 + h * 0.45
        } else {
            y0 + h * 0.08
        };
        ops.push(Operation::new("w", vec![Object::Real(stroke_w)]));
        ops.push(Operation::new("m", vec![Object::Real(x0), Object::Real(y)]));
        ops.push(Operation::new("l", vec![Object::Real(x1), Object::Real(y)]));
        ops.push(Operation::new("S", vec![]));
        drew = true;
    }

    if drew {
        ops.push(Operation::new("Q", vec![]));
        true
    } else {
        ops.truncate(start_len);
        false
    }
}

fn append_note_marker_ops(
    ops: &mut Vec<Operation>,
    dict: &lopdf::Dictionary,
    color: [f32; 3],
) -> bool {
    let Some([x0, y0, x1, y1]) = annot_rect(dict) else {
        return false;
    };
    let w = (x1 - x0).max(12.0);
    let h = (y1 - y0).max(12.0);
    ops.push(Operation::new("q", vec![]));
    ops.push(Operation::new(
        "rg",
        vec![
            Object::Real(color[0]),
            Object::Real(color[1]),
            Object::Real(color[2]),
        ],
    ));
    ops.push(Operation::new(
        "RG",
        vec![Object::Real(0.23), Object::Real(0.20), Object::Real(0.17)],
    ));
    ops.push(Operation::new("w", vec![Object::Real(0.8)]));
    ops.push(Operation::new(
        "re",
        vec![
            Object::Real(x0),
            Object::Real(y0),
            Object::Real(w),
            Object::Real(h),
        ],
    ));
    ops.push(Operation::new("B", vec![]));
    let line_y = y0 + h * 0.66;
    let pad_x = (w * 0.22).max(2.0);
    if w > pad_x * 2.0 + 1.0 {
        ops.push(Operation::new(
            "m",
            vec![Object::Real(x0 + pad_x), Object::Real(line_y)],
        ));
        ops.push(Operation::new(
            "l",
            vec![Object::Real(x0 + w - pad_x), Object::Real(line_y)],
        ));
        ops.push(Operation::new("S", vec![]));
    }
    ops.push(Operation::new("Q", vec![]));
    true
}

/// Aplica una operación sobre una anotación guardando en una copia nueva (`source != target`).
pub fn apply_annotation_operation(
    source: &Path,
    target: &Path,
    op: &AnnotationOperation,
) -> Result<EditReport, PdfEditError> {
    if same_path(source, target) {
        return Err(PdfEditError::InvalidOperation {
            detail: "el destino debe ser distinto al original; usa sobrescritura con respaldo"
                .to_owned(),
        });
    }
    let mut doc = Document::load(source).map_err(|detail| PdfEditError::Read {
        path: source.to_path_buf(),
        detail,
    })?;
    apply_annotation_operation_to_doc(&mut doc, op)?;
    save_atomically(&mut doc, target)?;
    Ok(EditReport {
        output: target.to_path_buf(),
        operations_applied: 1,
        redactions_applied: 0,
    })
}

/// Aplica una operación sobre una anotación creando respaldo `.bak` y sobrescribiendo `source`.
pub fn apply_annotation_operation_overwrite(
    source: &Path,
    op: &AnnotationOperation,
) -> Result<(EditReport, PathBuf), PdfEditError> {
    let mut doc = Document::load(source).map_err(|detail| PdfEditError::Read {
        path: source.to_path_buf(),
        detail,
    })?;
    apply_annotation_operation_to_doc(&mut doc, op)?;
    let backup = backup_and_overwrite(&mut doc, source)?;
    Ok((
        EditReport {
            output: source.to_path_buf(),
            operations_applied: 1,
            redactions_applied: 0,
        },
        backup,
    ))
}

fn apply_annotation_operation_to_doc(
    doc: &mut Document,
    op: &AnnotationOperation,
) -> Result<(), PdfEditError> {
    let (page, annot_index) = match op {
        AnnotationOperation::UpdateContents {
            page, annot_index, ..
        }
        | AnnotationOperation::Delete { page, annot_index } => (*page, *annot_index),
    };
    let pages = doc.get_pages();
    let page_num = u32::try_from(page + 1).map_err(|_| PdfEditError::MissingPage { page })?;
    let &page_id = pages
        .get(&page_num)
        .ok_or(PdfEditError::MissingPage { page })?;

    let annots_ref = doc
        .get_object(page_id)
        .ok()
        .and_then(|obj| obj.as_dict().ok())
        .and_then(|dict| dict.get(b"Annots").ok())
        .and_then(|obj| match obj {
            Object::Reference(id) => Some(*id),
            _ => None,
        });

    match op {
        AnnotationOperation::UpdateContents { contents, .. } => {
            let trimmed = contents.trim();
            if trimmed.is_empty() {
                return Err(PdfEditError::InvalidOperation {
                    detail: "el contenido de la nota no puede estar vacío".to_owned(),
                });
            }
            let target_entry = {
                let arr = if let Some(arr_id) = annots_ref {
                    doc.get_object(arr_id).ok().and_then(|o| o.as_array().ok())
                } else {
                    doc.get_object(page_id)
                        .ok()
                        .and_then(|o| o.as_dict().ok())
                        .and_then(|d| d.get(b"Annots").ok())
                        .and_then(|o| o.as_array().ok())
                }
                .ok_or_else(|| PdfEditError::InvalidOperation {
                    detail: "la página no contiene anotaciones".to_owned(),
                })?;
                arr.get(annot_index)
                    .cloned()
                    .ok_or_else(|| PdfEditError::InvalidOperation {
                        detail: "la anotación indicada ya no existe".to_owned(),
                    })?
            };
            let encoded = encode_pdf_text_utf16be(trimmed);
            match target_entry {
                Object::Reference(annot_id) => {
                    let Object::Dictionary(dict) =
                        doc.get_object_mut(annot_id).map_err(|detail| {
                            PdfEditError::InvalidOperation {
                                detail: format!("no se pudo leer la anotación: {detail}"),
                            }
                        })?
                    else {
                        return Err(PdfEditError::InvalidOperation {
                            detail: "la anotación no es un diccionario válido".to_owned(),
                        });
                    };
                    dict.set("Contents", encoded);
                }
                Object::Dictionary(_) => {
                    let arr = if let Some(arr_id) = annots_ref {
                        doc.get_object_mut(arr_id)
                            .ok()
                            .and_then(|o| o.as_array_mut().ok())
                    } else {
                        doc.get_object_mut(page_id)
                            .ok()
                            .and_then(|o| o.as_dict_mut().ok())
                            .and_then(|d| d.get_mut(b"Annots").ok())
                            .and_then(|o| o.as_array_mut().ok())
                    }
                    .ok_or_else(|| PdfEditError::InvalidOperation {
                        detail: "la página no contiene anotaciones editables".to_owned(),
                    })?;
                    let Some(Object::Dictionary(dict)) = arr.get_mut(annot_index) else {
                        return Err(PdfEditError::InvalidOperation {
                            detail: "la anotación indicada no es editable".to_owned(),
                        });
                    };
                    dict.set("Contents", encoded);
                }
                _ => {
                    return Err(PdfEditError::InvalidOperation {
                        detail: "la entrada de anotación no es válida".to_owned(),
                    });
                }
            }
        }
        AnnotationOperation::Delete { .. } => {
            let became_empty = if let Some(arr_id) = annots_ref {
                let arr = doc
                    .get_object_mut(arr_id)
                    .ok()
                    .and_then(|o| o.as_array_mut().ok())
                    .ok_or_else(|| PdfEditError::InvalidOperation {
                        detail: "la página no contiene anotaciones".to_owned(),
                    })?;
                if annot_index >= arr.len() {
                    return Err(PdfEditError::InvalidOperation {
                        detail: "la anotación indicada ya no existe".to_owned(),
                    });
                }
                arr.remove(annot_index);
                arr.is_empty()
            } else {
                let page_dict = doc
                    .get_object_mut(page_id)
                    .ok()
                    .and_then(|o| o.as_dict_mut().ok())
                    .ok_or_else(|| PdfEditError::InvalidOperation {
                        detail: "no se pudo acceder al diccionario de página".to_owned(),
                    })?;
                let arr = page_dict
                    .get_mut(b"Annots")
                    .ok()
                    .and_then(|o| o.as_array_mut().ok())
                    .ok_or_else(|| PdfEditError::InvalidOperation {
                        detail: "la página no contiene anotaciones".to_owned(),
                    })?;
                if annot_index >= arr.len() {
                    return Err(PdfEditError::InvalidOperation {
                        detail: "la anotación indicada ya no existe".to_owned(),
                    });
                }
                arr.remove(annot_index);
                arr.is_empty()
            };
            if became_empty && let Ok(Object::Dictionary(page_dict)) = doc.get_object_mut(page_id) {
                page_dict.remove(b"Annots");
            }
        }
    }
    Ok(())
}

const HIGHLIGHT_OPACITY: f32 = 0.38;
const ANNOT_FLAG_PRINT: i64 = 4;
const MIN_NOTE_SIZE: f32 = 20.0;

/// Añade una anotación `/Highlight` cubriendo `rects` en la página indicada.
pub(crate) fn add_highlight_annot(
    doc: &mut Document,
    page_id: ObjectId,
    page_box: PageBox,
    rects: &[PdfRect],
    color: PdfColor,
) {
    add_markup_annot(doc, page_id, page_box, rects, color, b"Highlight");
}

/// Añade una anotación de marcado (`/Highlight`, `/Underline` o `/StrikeOut`) con `QuadPoints`.
pub(crate) fn add_markup_annot(
    doc: &mut Document,
    page_id: ObjectId,
    page_box: PageBox,
    rects: &[PdfRect],
    color: PdfColor,
    subtype: &[u8],
) {
    let user_rects: Vec<UserRect> = rects
        .iter()
        .copied()
        .filter(PdfRect::is_visible)
        .map(|r| page_box.rect_to_user(r))
        .filter(|u| u.x1 > u.x0 && u.y1 > u.y0)
        .collect();
    if user_rects.is_empty() {
        return;
    }

    let mut union = user_rects[0];
    let mut quad_points = Vec::with_capacity(user_rects.len() * 8);
    for u in &user_rects {
        union.x0 = union.x0.min(u.x0);
        union.y0 = union.y0.min(u.y0);
        union.x1 = union.x1.max(u.x1);
        union.y1 = union.y1.max(u.y1);
        // Orden ISO 32000-1 para QuadPoints: UL, UR, LL, LR.
        quad_points.push(Object::Real(u.x0));
        quad_points.push(Object::Real(u.y1));
        quad_points.push(Object::Real(u.x1));
        quad_points.push(Object::Real(u.y1));
        quad_points.push(Object::Real(u.x0));
        quad_points.push(Object::Real(u.y0));
        quad_points.push(Object::Real(u.x1));
        quad_points.push(Object::Real(u.y0));
    }

    let opacity = if subtype == b"Highlight" {
        HIGHLIGHT_OPACITY
    } else {
        1.0
    };
    let mut annot = dictionary! {
        "Type" => "Annot",
        "Rect" => vec![
            Object::Real(union.x0),
            Object::Real(union.y0),
            Object::Real(union.x1),
            Object::Real(union.y1),
        ],
        "QuadPoints" => quad_points,
        "C" => vec![
            Object::Real(color.r.clamp(0.0, 1.0)),
            Object::Real(color.g.clamp(0.0, 1.0)),
            Object::Real(color.b.clamp(0.0, 1.0)),
        ],
        "CA" => Object::Real(opacity),
        "F" => ANNOT_FLAG_PRINT,
        "T" => encode_pdf_text_utf16be("Woffices"),
    };
    annot.set("Subtype", Object::Name(subtype.to_vec()));
    let annot_id = doc.add_object(Object::Dictionary(annot));
    push_page_annot(doc, page_id, annot_id);
}

/// Añade una nota adhesiva (`/Text` `/Comment`) en `rect` con texto Unicode.
pub(crate) fn add_sticky_note_annot(
    doc: &mut Document,
    page_id: ObjectId,
    page_box: PageBox,
    rect: PdfRect,
    contents: &str,
    color: PdfColor,
) {
    let mut u = page_box.rect_to_user(PdfRect::new(
        rect.x,
        rect.y,
        rect.width.max(MIN_NOTE_SIZE),
        rect.height.max(MIN_NOTE_SIZE),
    ));
    if u.x1 - u.x0 < MIN_NOTE_SIZE {
        u.x1 = u.x0 + MIN_NOTE_SIZE;
    }
    if u.y1 - u.y0 < MIN_NOTE_SIZE {
        u.y0 = u.y1 - MIN_NOTE_SIZE;
    }

    let annot = dictionary! {
        "Type" => "Annot",
        "Subtype" => "Text",
        "Name" => "Comment",
        "Rect" => vec![
            Object::Real(u.x0),
            Object::Real(u.y0),
            Object::Real(u.x1),
            Object::Real(u.y1),
        ],
        "C" => vec![
            Object::Real(color.r.clamp(0.0, 1.0)),
            Object::Real(color.g.clamp(0.0, 1.0)),
            Object::Real(color.b.clamp(0.0, 1.0)),
        ],
        "F" => ANNOT_FLAG_PRINT,
        "Open" => false,
        "T" => encode_pdf_text_utf16be("Woffices"),
        "Contents" => encode_pdf_text_utf16be(contents),
    };
    let annot_id = doc.add_object(Object::Dictionary(annot));
    push_page_annot(doc, page_id, annot_id);
}

/// Codifica una cadena Unicode como texto PDF UTF-16BE con BOM (`FE FF`).
pub(crate) fn encode_pdf_text_utf16be(text: &str) -> Object {
    let mut bytes = Vec::with_capacity(2 + text.len() * 2);
    bytes.extend_from_slice(&[0xFE, 0xFF]);
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_be_bytes());
    }
    Object::String(bytes, StringFormat::Hexadecimal)
}

fn push_page_annot(doc: &mut Document, page_id: ObjectId, annot_id: ObjectId) {
    let existing_ref = doc
        .get_object(page_id)
        .ok()
        .and_then(|o| o.as_dict().ok())
        .and_then(|d| d.get(b"Annots").ok())
        .and_then(|o| match o {
            Object::Reference(id) => Some(*id),
            _ => None,
        });

    if let Some(arr_id) = existing_ref
        && let Ok(Object::Array(arr)) = doc.get_object_mut(arr_id)
    {
        arr.push(Object::Reference(annot_id));
        return;
    }

    if let Ok(Object::Dictionary(page_dict)) = doc.get_object_mut(page_id) {
        if let Ok(Object::Array(arr)) = page_dict.get_mut(b"Annots") {
            arr.push(Object::Reference(annot_id));
        } else {
            page_dict.set("Annots", Object::Array(vec![Object::Reference(annot_id)]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::dictionary;

    fn sample_doc_with_inline_and_ref_annots(indirect_arr: bool) -> Document {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let page_id = doc.new_object_id();
        let note_id = doc.add_object(Object::Dictionary(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Text",
            "Rect" => vec![10.into(), 10.into(), 30.into(), 30.into()],
            "Contents" => encode_pdf_text_utf16be("Original"),
        }));
        let inline_hl = Object::Dictionary(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Highlight",
            "Rect" => vec![40.into(), 40.into(), 120.into(), 55.into()],
        });
        let annots = vec![Object::Reference(note_id), inline_hl];
        let annots_obj = if indirect_arr {
            Object::Reference(doc.add_object(Object::Array(annots)))
        } else {
            Object::Array(annots)
        };
        let page = dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 300.into(), 400.into()],
            "Annots" => annots_obj,
        };
        doc.objects.insert(page_id, Object::Dictionary(page));
        let pages = dictionary! {
            "Type" => "Pages",
            "Kids" => vec![page_id.into()],
            "Count" => 1,
        };
        doc.objects.insert(pages_id, Object::Dictionary(pages));
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);
        doc
    }

    #[test]
    fn update_and_delete_annotations_work_for_inline_and_indirect_arrays() {
        for indirect in [false, true] {
            let mut doc = sample_doc_with_inline_and_ref_annots(indirect);
            apply_annotation_operation_to_doc(
                &mut doc,
                &AnnotationOperation::UpdateContents {
                    page: 0,
                    annot_index: 0,
                    contents: "Editada: ñ á é".to_owned(),
                },
            )
            .expect("update note");
            apply_annotation_operation_to_doc(
                &mut doc,
                &AnnotationOperation::UpdateContents {
                    page: 0,
                    annot_index: 1,
                    contents: "Comentario resaltado".to_owned(),
                },
            )
            .expect("update inline highlight");
            assert!(
                apply_annotation_operation_to_doc(
                    &mut doc,
                    &AnnotationOperation::UpdateContents {
                        page: 0,
                        annot_index: 0,
                        contents: "   ".to_owned(),
                    },
                )
                .is_err()
            );

            apply_annotation_operation_to_doc(
                &mut doc,
                &AnnotationOperation::Delete {
                    page: 0,
                    annot_index: 1,
                },
            )
            .expect("delete second annot");
            apply_annotation_operation_to_doc(
                &mut doc,
                &AnnotationOperation::Delete {
                    page: 0,
                    annot_index: 0,
                },
            )
            .expect("delete last annot");
            let page_id = *doc.get_pages().get(&1).expect("page 1");
            let page_dict = doc.get_object(page_id).unwrap().as_dict().unwrap();
            assert!(
                page_dict.get(b"Annots").is_err(),
                "Annots debe limpiarse al quedar vacío"
            );
        }
    }

    #[test]
    fn flatten_annotations_renders_highlight_and_note_and_preserves_widget_and_link() {
        let mut doc = Document::with_version("1.5");
        let hl_id = doc.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Highlight",
            "Rect" => vec![10.into(), 20.into(), 80.into(), 34.into()],
            "QuadPoints" => vec![
                10.into(), 34.into(), 80.into(), 34.into(),
                10.into(), 20.into(), 80.into(), 20.into(),
            ],
            "C" => vec![Object::Real(1.0), Object::Real(0.9), Object::Real(0.2)],
            "CA" => Object::Real(0.4),
        });
        let note_id = doc.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Text",
            "Rect" => vec![100.into(), 100.into(), 120.into(), 120.into()],
            "Contents" => encode_pdf_text_utf16be("Revisar cifra"),
        });
        let widget_id = doc.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Widget",
            "Rect" => vec![10.into(), 50.into(), 90.into(), 70.into()],
        });
        let link_id = doc.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "Rect" => vec![10.into(), 80.into(), 90.into(), 94.into()],
        });
        let content_id = doc.add_object(Stream::new(dictionary! {}, b"q Q".to_vec()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "MediaBox" => vec![0.into(), 0.into(), 200.into(), 200.into()],
            "Contents" => content_id,
            "Annots" => vec![hl_id.into(), note_id.into(), widget_id.into(), link_id.into()],
        });
        let pages_id = doc.add_object(dictionary! {
            "Type" => "Pages",
            "Kids" => vec![page_id.into()],
            "Count" => 1,
        });
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);

        let dir = std::env::temp_dir().join(format!("woffices_flatten_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let src = dir.join("in.pdf");
        let dst = dir.join("out.pdf");
        doc.save(&src).expect("save src");

        let report = flatten_annotations(&src, &dst).expect("flatten annotations");
        assert_eq!(report.operations_applied, 2);

        let reloaded = Document::load(&dst).expect("reload flattened");
        let p_id = *reloaded.get_pages().get(&1).expect("page 1");
        let p_dict = reloaded.get_dictionary(p_id).expect("page dict");
        let remaining = p_dict
            .get(b"Annots")
            .and_then(Object::as_array)
            .expect("Widget and Link kept");
        assert_eq!(remaining.len(), 2);
        let raw_content = reloaded.get_page_content(p_id).expect("page content");
        let decoded = Content::decode(&raw_content).expect("decode content");
        assert!(decoded.operations.iter().any(|op| op.operator == "gs"));
        assert!(decoded.operations.iter().any(|op| op.operator == "f"));
        assert!(decoded.operations.iter().any(|op| op.operator == "B"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn adds_and_flattens_underline_and_strikeout_annotations() {
        let mut doc = Document::with_version("1.5");
        let content_id = doc.add_object(Stream::new(dictionary! {}, b"q Q".to_vec()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "MediaBox" => vec![0.into(), 0.into(), 200.into(), 200.into()],
            "Contents" => content_id,
        });
        let pages_id = doc.add_object(dictionary! {
            "Type" => "Pages",
            "Kids" => vec![page_id.into()],
            "Count" => 1,
        });
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);
        let page_box = PageBox {
            llx: 0.0,
            lly: 0.0,
            width: 200.0,
            height: 200.0,
            rotation: 0,
        };
        add_markup_annot(
            &mut doc,
            page_id,
            page_box,
            &[PdfRect::new(20.0, 40.0, 100.0, 12.0)],
            PdfColor::rgba(0.1, 0.4, 0.9, 1.0),
            b"Underline",
        );
        add_markup_annot(
            &mut doc,
            page_id,
            page_box,
            &[PdfRect::new(20.0, 70.0, 80.0, 12.0)],
            PdfColor::rgba(0.85, 0.2, 0.2, 1.0),
            b"StrikeOut",
        );

        let p_dict = doc.get_dictionary(page_id).expect("page dict");
        let annots = p_dict
            .get(b"Annots")
            .and_then(Object::as_array)
            .expect("annots array");
        assert_eq!(annots.len(), 2);
        let subtypes: Vec<&[u8]> = annots
            .iter()
            .map(|entry| {
                let id = entry.as_reference().expect("ref");
                doc.get_dictionary(id)
                    .expect("dict")
                    .get(b"Subtype")
                    .and_then(Object::as_name)
                    .expect("subtype")
            })
            .collect();
        assert_eq!(
            subtypes,
            vec![b"Underline".as_slice(), b"StrikeOut".as_slice()]
        );
        for entry in annots {
            let id = entry.as_reference().expect("ref");
            let d = doc.get_dictionary(id).expect("dict");
            let qp = d
                .get(b"QuadPoints")
                .and_then(Object::as_array)
                .expect("QuadPoints");
            assert_eq!(qp.len(), 8);
        }

        let count = flatten_annotations_in_doc(&mut doc, Path::new("dummy.pdf")).expect("flatten");
        assert_eq!(count, 2);
        assert!(
            doc.get_dictionary(page_id)
                .expect("dict")
                .get(b"Annots")
                .is_err()
        );
        let raw_content = doc.get_page_content(page_id).expect("content");
        let decoded = Content::decode(&raw_content).expect("decode");
        assert_eq!(
            decoded
                .operations
                .iter()
                .filter(|op| op.operator == "S")
                .count(),
            2
        );
    }
}
