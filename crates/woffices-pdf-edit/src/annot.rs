//! Escritura de anotaciones estándar PDF (`/Annot`: `/Highlight` y `/Text`).
//!
//! Genera diccionarios compatibles con ISO 32000-1 para que Adobe Acrobat,
//! Chrome, Edge y macOS Preview muestren los resaltados y notas correctamente.

use lopdf::{Document, Object, ObjectId, StringFormat, dictionary};
use woffices_core::{PdfColor, PdfRect};

use crate::PageBox;
use crate::redact::UserRect;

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
