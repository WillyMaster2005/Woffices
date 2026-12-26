//! Escritura de anotaciones estándar PDF (`/Annot`: `/Highlight` y `/Text`).
//!
//! Genera diccionarios compatibles con ISO 32000-1 para que Adobe Acrobat,
//! Chrome, Edge y macOS Preview muestren los resaltados y notas correctamente.

use std::path::{Path, PathBuf};

use lopdf::{Document, Object, ObjectId, StringFormat, dictionary};
use woffices_core::{PdfColor, PdfRect};

use crate::redact::UserRect;
use crate::{EditReport, PageBox, PdfEditError, backup_and_overwrite, same_path, save_atomically};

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

    let annot = dictionary! {
        "Type" => "Annot",
        "Subtype" => "Highlight",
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
        "CA" => Object::Real(HIGHLIGHT_OPACITY),
        "F" => ANNOT_FLAG_PRINT,
        "T" => encode_pdf_text_utf16be("Woffices"),
    };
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
}
