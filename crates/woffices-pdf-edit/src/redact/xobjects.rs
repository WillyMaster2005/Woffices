//! Utilidades de objetos PDF, recursos, `Form XObjects` e imágenes compartidas.

use std::path::Path;

use lopdf::{Dictionary, Document, Object, ObjectId};

use super::{Matrix, UserRect};
use crate::PdfEditError;

#[derive(Clone, Copy)]
pub(super) enum XObjectInfo {
    Image {
        id: ObjectId,
    },
    Form {
        id: Option<ObjectId>,
        bbox: UserRect,
        matrix: Matrix,
    },
    Other(UserRect),
}

impl XObjectInfo {
    pub(super) fn other() -> Self {
        Self::Other(unit_rect())
    }

    pub(super) fn from_dict(dict: &Dictionary, id: Option<ObjectId>) -> Self {
        let subtype = dict
            .get(b"Subtype")
            .and_then(Object::as_name)
            .unwrap_or_default();
        match (subtype, id) {
            (b"Image", Some(id)) => Self::Image { id },
            (b"Form", id) => Self::Form {
                id,
                bbox: xobject_bbox(dict),
                matrix: xobject_matrix(dict),
            },
            _ => Self::Other(xobject_bbox(dict)),
        }
    }
}

fn unit_rect() -> UserRect {
    UserRect {
        x0: 0.0,
        y0: 0.0,
        x1: 1.0,
        y1: 1.0,
    }
}

/// Caja de dibujo de un XObject; si falta, se asume la unidad.
fn xobject_bbox(dict: &Dictionary) -> UserRect {
    let Some(values) = dict.get(b"BBox").and_then(Object::as_array).ok() else {
        return unit_rect();
    };
    let value = |index: usize| values.get(index).and_then(|object| object.as_float().ok());
    let (Some(x0), Some(y0), Some(x1), Some(y1)) = (value(0), value(1), value(2), value(3)) else {
        return unit_rect();
    };
    UserRect {
        x0: x0.min(x1),
        y0: y0.min(y1),
        x1: x0.max(x1),
        y1: y0.max(y1),
    }
}

fn xobject_matrix(dict: &Dictionary) -> Matrix {
    let Some(values) = dict.get(b"Matrix").and_then(Object::as_array).ok() else {
        return Matrix::IDENTITY;
    };
    matrix_operands(values, 6).unwrap_or(Matrix::IDENTITY)
}

pub(super) fn read_form_stream_bytes(doc: &Document, form_id: ObjectId) -> Option<Vec<u8>> {
    let stream = doc.get_object(form_id).ok()?.as_stream().ok()?;
    stream
        .decompressed_content()
        .ok()
        .or_else(|| Some(stream.content.clone()))
}

pub(super) fn write_form_stream_bytes(
    doc: &mut Document,
    form_id: ObjectId,
    encoded: Vec<u8>,
    target: &Path,
) -> Result<(), PdfEditError> {
    let stream = doc
        .get_object_mut(form_id)
        .and_then(Object::as_stream_mut)
        .map_err(|detail| PdfEditError::Save {
            path: target.to_path_buf(),
            detail,
        })?;
    let _ = stream.dict.remove(b"Filter");
    let _ = stream.dict.remove(b"DecodeParms");
    stream.set_content(encoded);
    Ok(())
}

/// Si un `Form XObject` está referenciado más de una vez en el documento,
/// lo clona y reasigna la entrada en el propietario actual para no alterar otras páginas.
pub(super) fn clone_form_if_shared(
    doc: &mut Document,
    owners: &[ObjectId],
    xobj_name: &[u8],
    form_id: ObjectId,
) -> ObjectId {
    if count_object_refs(doc, form_id) <= 1 {
        return form_id;
    }
    let Some(cloned_stream) = doc
        .get_object(form_id)
        .ok()
        .and_then(|obj| obj.as_stream().ok())
        .cloned()
    else {
        return form_id;
    };
    let new_id = doc.add_object(Object::Stream(cloned_stream));
    let Some(&owner_id) = owners
        .iter()
        .find(|&&id| owner_has_resource(doc, id, b"XObject", xobj_name))
    else {
        return new_id;
    };
    rebind_xobject_ref(doc, owner_id, xobj_name, new_id);
    new_id
}

fn count_object_refs(doc: &Document, target: ObjectId) -> usize {
    fn walk(obj: &Object, target: ObjectId, count: &mut usize) {
        match obj {
            Object::Reference(id) => {
                if *id == target {
                    *count += 1;
                }
            }
            Object::Array(items) => {
                for item in items {
                    walk(item, target, count);
                }
            }
            Object::Dictionary(dict) => {
                for (_, val) in dict.iter() {
                    walk(val, target, count);
                }
            }
            Object::Stream(stream) => {
                for (_, val) in stream.dict.iter() {
                    walk(val, target, count);
                }
            }
            _ => {}
        }
    }

    let mut count = 0_usize;
    for obj in doc.objects.values() {
        walk(obj, target, &mut count);
    }
    count
}

fn owner_has_resource(doc: &Document, owner_id: ObjectId, category: &[u8], name: &[u8]) -> bool {
    let Some(owner_dict) = object_dict(doc, owner_id) else {
        return false;
    };
    owner_dict
        .get(b"Resources")
        .ok()
        .and_then(|res| dict_at(doc, res))
        .and_then(|res| res.get(category).ok())
        .and_then(|cat| dict_at(doc, cat))
        .is_some_and(|cat| cat.has(name))
}

fn rebind_xobject_ref(doc: &mut Document, owner_id: ObjectId, xobj_name: &[u8], new_id: ObjectId) {
    let res_ref = object_dict(doc, owner_id)
        .and_then(|dict| dict.get(b"Resources").ok())
        .and_then(|obj| obj.as_reference().ok());
    let active_res_id = if let Some(res_id) = res_ref {
        if count_object_refs(doc, res_id) > 1 {
            if let Some(cloned) = doc
                .get_object(res_id)
                .ok()
                .and_then(|o| o.as_dict().ok())
                .cloned()
            {
                let fresh = doc.add_object(Object::Dictionary(cloned));
                if let Some(dict) = object_dict_mut(doc, owner_id) {
                    dict.set("Resources", Object::Reference(fresh));
                }
                Some(fresh)
            } else {
                Some(res_id)
            }
        } else {
            Some(res_id)
        }
    } else {
        None
    };

    let xobj_ref = active_res_id
        .and_then(|id| doc.get_object(id).ok().and_then(|o| o.as_dict().ok()))
        .or_else(|| {
            object_dict(doc, owner_id)
                .and_then(|d| d.get(b"Resources").ok())
                .and_then(|o| o.as_dict().ok())
        })
        .and_then(|res| res.get(b"XObject").ok())
        .and_then(|o| o.as_reference().ok());

    if let Some(sub_id) = xobj_ref {
        let target_sub_id = if count_object_refs(doc, sub_id) > 1 {
            if let Some(cloned) = doc
                .get_object(sub_id)
                .ok()
                .and_then(|o| o.as_dict().ok())
                .cloned()
            {
                let fresh = doc.add_object(Object::Dictionary(cloned));
                if let Some(res_id) = active_res_id {
                    if let Ok(res_dict) = doc.get_object_mut(res_id).and_then(Object::as_dict_mut) {
                        res_dict.set("XObject", Object::Reference(fresh));
                    }
                } else if let Some(owner_dict) = object_dict_mut(doc, owner_id)
                    && let Ok(res_dict) = owner_dict
                        .get_mut(b"Resources")
                        .and_then(Object::as_dict_mut)
                {
                    res_dict.set("XObject", Object::Reference(fresh));
                }
                fresh
            } else {
                sub_id
            }
        } else {
            sub_id
        };
        if let Ok(sub_dict) = doc
            .get_object_mut(target_sub_id)
            .and_then(Object::as_dict_mut)
        {
            sub_dict.set(xobj_name.to_vec(), Object::Reference(new_id));
        }
        return;
    }

    if let Some(res_id) = active_res_id {
        if let Ok(res_dict) = doc.get_object_mut(res_id).and_then(Object::as_dict_mut)
            && let Ok(sub_dict) = res_dict.get_mut(b"XObject").and_then(Object::as_dict_mut)
        {
            sub_dict.set(xobj_name.to_vec(), Object::Reference(new_id));
        }
    } else if let Some(owner_dict) = object_dict_mut(doc, owner_id)
        && let Ok(res_dict) = owner_dict
            .get_mut(b"Resources")
            .and_then(Object::as_dict_mut)
        && let Ok(sub_dict) = res_dict.get_mut(b"XObject").and_then(Object::as_dict_mut)
    {
        sub_dict.set(xobj_name.to_vec(), Object::Reference(new_id));
    }
}

pub(super) fn register_xobject_on_owner(
    doc: &mut Document,
    owner_id: ObjectId,
    xobj_id: ObjectId,
) -> Result<Vec<u8>, PdfEditError> {
    let resources_ref = doc.get_object(owner_id).ok().and_then(|obj| {
        let dict = match obj {
            Object::Dictionary(d) => d,
            Object::Stream(s) => &s.dict,
            _ => return None,
        };
        dict.get(b"Resources").and_then(Object::as_reference).ok()
    });
    let resources_owner = resources_ref.unwrap_or(owner_id);
    let mut xobj_dict = doc
        .get_object(resources_owner)
        .ok()
        .and_then(|obj| match obj {
            Object::Dictionary(d) => Some(d),
            Object::Stream(s) => Some(&s.dict),
            _ => None,
        })
        .and_then(|dict| {
            let res = if resources_ref.is_some() {
                dict
            } else {
                dict.get(b"Resources").ok().and_then(|r| dict_at(doc, r))?
            };
            res.get(b"XObject").ok().and_then(|x| dict_at(doc, x))
        })
        .cloned()
        .unwrap_or_default();

    let mut idx = 0_usize;
    let name = loop {
        let candidate = format!("WofImg{idx}").into_bytes();
        if !xobj_dict.has(&candidate) {
            break candidate;
        }
        idx += 1;
    };
    xobj_dict.set(name.clone(), Object::Reference(xobj_id));
    let xobj_ref = doc.add_object(Object::Dictionary(xobj_dict));

    if let Some(res_id) = resources_ref {
        if let Ok(Object::Dictionary(res_dict)) = doc.get_object_mut(res_id) {
            res_dict.set(b"XObject".to_vec(), Object::Reference(xobj_ref));
        }
    } else {
        let mut res_dict = doc
            .get_object(owner_id)
            .ok()
            .and_then(|obj| match obj {
                Object::Dictionary(d) => d.get(b"Resources").ok().and_then(|r| dict_at(doc, r)),
                Object::Stream(s) => s.dict.get(b"Resources").ok().and_then(|r| dict_at(doc, r)),
                _ => None,
            })
            .cloned()
            .unwrap_or_default();
        res_dict.set(b"XObject".to_vec(), Object::Reference(xobj_ref));
        let owner_obj =
            doc.get_object_mut(owner_id)
                .map_err(|detail| PdfEditError::InvalidOperation {
                    detail: format!("no se pudo registrar XObject de imagen: {detail}"),
                })?;
        match owner_obj {
            Object::Dictionary(d) => d.set(b"Resources".to_vec(), Object::Dictionary(res_dict)),
            Object::Stream(s) => s
                .dict
                .set(b"Resources".to_vec(), Object::Dictionary(res_dict)),
            _ => {}
        }
    }
    Ok(name)
}

fn object_dict(doc: &Document, id: ObjectId) -> Option<&Dictionary> {
    match doc.get_object(id).ok()? {
        Object::Dictionary(dict) => Some(dict),
        Object::Stream(stream) => Some(&stream.dict),
        _ => None,
    }
}

fn object_dict_mut(doc: &mut Document, id: ObjectId) -> Option<&mut Dictionary> {
    match doc.get_object_mut(id).ok()? {
        Object::Dictionary(dict) => Some(dict),
        Object::Stream(stream) => Some(&mut stream.dict),
        _ => None,
    }
}

pub(super) fn operand_or(operands: &[Object], index: usize, fallback: f32) -> f32 {
    operands
        .get(index)
        .and_then(|object| object.as_float().ok())
        .unwrap_or(fallback)
}

pub(super) fn matrix_operands(operands: &[Object], expected: usize) -> Option<Matrix> {
    if operands.len() < expected {
        return None;
    }
    let value = |index: usize| {
        operands
            .get(index)
            .and_then(|object| object.as_float().ok())
    };
    Some(Matrix::new(
        value(0)?,
        value(1)?,
        value(2)?,
        value(3)?,
        value(4)?,
        value(5)?,
    ))
}

pub(super) fn array_at<'a>(
    doc: &'a Document,
    dict: &'a Dictionary,
    key: &[u8],
) -> Option<&'a [Object]> {
    match dict.get(key).ok()? {
        Object::Array(items) => Some(items.as_slice()),
        Object::Reference(id) => doc.get_object(*id).ok()?.as_array().ok().map(Vec::as_slice),
        _ => None,
    }
}

pub(super) fn dict_at<'a>(doc: &'a Document, object: &'a Object) -> Option<&'a Dictionary> {
    match object {
        Object::Dictionary(dict) => Some(dict),
        Object::Reference(id) => doc.get_object(*id).ok()?.as_dict().ok(),
        _ => None,
    }
}

/// Busca un recurso recorriendo la pila de propietarios (Form -> ... -> Página) y ancestros `/Parent`.
pub(super) fn resolve_resource_stack(
    doc: &Document,
    owners: &[ObjectId],
    category: &[u8],
    name: &[u8],
) -> Option<(Dictionary, Option<ObjectId>)> {
    for &owner in owners {
        if let Some(found) = resolve_resource(doc, owner, category, name) {
            return Some(found);
        }
    }
    None
}

/// Busca un recurso en la página/Form o en sus páginas padre, con su identificador.
pub(super) fn resolve_resource(
    doc: &Document,
    owner_id: ObjectId,
    category: &[u8],
    name: &[u8],
) -> Option<(Dictionary, Option<ObjectId>)> {
    let mut current = Some(owner_id);
    while let Some(id) = current {
        let dict = object_dict(doc, id)?;
        if let Ok(resources) = dict.get(b"Resources")
            && let Some(resources) = dict_at(doc, resources)
            && let Ok(entry) = resources.get(category)
            && let Some(entry) = dict_at(doc, entry)
            && let Ok(target) = entry.get(name)
        {
            return match target {
                Object::Reference(target_id) => match doc.get_object(*target_id).ok()? {
                    Object::Dictionary(dict) => Some((dict.clone(), Some(*target_id))),
                    Object::Stream(stream) => Some((stream.dict.clone(), Some(*target_id))),
                    _ => None,
                },
                Object::Dictionary(dict) => Some((dict.clone(), None)),
                Object::Stream(stream) => Some((stream.dict.clone(), None)),
                _ => None,
            };
        }
        current = dict.get(b"Parent").and_then(Object::as_reference).ok();
    }
    None
}

pub(super) fn replace_page_contents(
    doc: &mut Document,
    page_id: ObjectId,
    content_id: ObjectId,
    target: &Path,
) -> Result<(), PdfEditError> {
    let page = doc
        .get_object_mut(page_id)
        .and_then(Object::as_dict_mut)
        .map_err(|detail| PdfEditError::Save {
            path: target.to_path_buf(),
            detail,
        })?;
    page.set("Contents", Object::Reference(content_id));
    Ok(())
}

/// Sustituye una imagen por un píxel blanco en el mismo objeto.
///
/// Así desaparecen los datos originales aunque otras páginas compartan el XObject.
pub(super) fn blank_image(
    doc: &mut Document,
    id: ObjectId,
    target: &Path,
) -> Result<(), PdfEditError> {
    let stream = doc
        .get_object_mut(id)
        .and_then(Object::as_stream_mut)
        .map_err(|detail| PdfEditError::Save {
            path: target.to_path_buf(),
            detail,
        })?;
    stream.dict = Dictionary::new();
    stream.dict.set("Type", Object::Name(b"XObject".to_vec()));
    stream.dict.set("Subtype", Object::Name(b"Image".to_vec()));
    stream.dict.set("Width", Object::Integer(1));
    stream.dict.set("Height", Object::Integer(1));
    stream
        .dict
        .set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
    stream.dict.set("BitsPerComponent", Object::Integer(8));
    stream.set_content(vec![255, 255, 255]);
    Ok(())
}
