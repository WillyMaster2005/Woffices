//! Detección de solo lectura de contenido de riesgo para edición en una página.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use lopdf::{Dictionary, Document, Object, ObjectId, content::Content};

use crate::error::PdfEditError;

const MAX_FORM_DEPTH: u8 = 16;

/// Riesgos de fidelidad detectados en una página antes de editarla.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EditRisks {
    /// La página referencia fuentes `/Subtype /Type3` (vectores personalizados).
    pub type3_fonts: bool,
    /// El flujo de contenido incluye imágenes inline (`BI` / `ID` / `EI`).
    pub inline_images: bool,
    /// La página referencia fuentes `/Subtype /Type0` sin tabla `/ToUnicode`.
    pub fonts_without_tounicode: bool,
}

impl EditRisks {
    /// Devuelve `true` si se detectó al menos un factor de riesgo.
    #[must_use]
    pub const fn any(self) -> bool {
        self.type3_fonts || self.inline_images || self.fonts_without_tounicode
    }
}

/// Analiza una página de un archivo PDF en disco sin modificarlo.
///
/// # Errors
///
/// Devuelve [`PdfEditError`] si no se puede abrir o parsear el PDF, o si
/// `page_index` está fuera de rango.
pub fn page_edit_risks(path: &Path, page_index: usize) -> Result<EditRisks, PdfEditError> {
    let doc = Document::load(path).map_err(|detail| PdfEditError::Read {
        path: path.to_path_buf(),
        detail,
    })?;
    page_edit_risks_in_doc(&doc, page_index)
}

/// Analiza una página de un [`Document`] ya cargado sin modificarlo.
///
/// # Errors
///
/// Devuelve [`PdfEditError::MissingPage`] si `page_index` está fuera de rango.
pub fn page_edit_risks_in_doc(
    doc: &Document,
    page_index: usize,
) -> Result<EditRisks, PdfEditError> {
    let pages: BTreeMap<u32, ObjectId> = doc.get_pages();
    let page_num = u32::try_from(page_index + 1).map_err(|_| PdfEditError::MissingPage {
        page: page_index + 1,
    })?;
    let page_id = *pages.get(&page_num).ok_or(PdfEditError::MissingPage {
        page: page_index + 1,
    })?;

    let mut risks = EditRisks::default();
    let mut visited = HashSet::new();
    inspect_page_fonts(doc, page_id, &mut risks);
    if let Ok(raw) = doc.get_page_content(page_id) {
        inspect_stream_bytes(&raw, &mut risks);
    }
    let (res_opt, res_ids) = doc
        .get_page_resources(page_id)
        .unwrap_or((None, Vec::new()));
    if let Some(res) = res_opt {
        inspect_form_xobjects(doc, res, &mut visited, 0, &mut risks);
    }
    for res_id in res_ids {
        if let Ok(res) = doc.get_dictionary(res_id) {
            inspect_form_xobjects(doc, res, &mut visited, 0, &mut risks);
        }
    }
    Ok(risks)
}

fn inspect_page_fonts(doc: &Document, page_id: ObjectId, risks: &mut EditRisks) {
    let Ok(fonts) = doc.get_page_fonts(page_id) else {
        return;
    };
    for font_dict in fonts.into_values() {
        inspect_font_dict(font_dict, risks);
    }
}

fn inspect_font_dict(font_dict: &Dictionary, risks: &mut EditRisks) {
    let Ok(subtype) = font_dict.get(b"Subtype").and_then(Object::as_name) else {
        return;
    };
    if subtype == b"Type3" {
        risks.type3_fonts = true;
    } else if subtype == b"Type0" && font_dict.get(b"ToUnicode").is_err() {
        risks.fonts_without_tounicode = true;
    }
}

fn inspect_resources_fonts(doc: &Document, resources: &Dictionary, risks: &mut EditRisks) {
    let Ok(fonts_obj) = resources.get(b"Font") else {
        return;
    };
    let Ok(fonts_dict) = resolve_dict(doc, fonts_obj) else {
        return;
    };
    for (_, font_obj) in fonts_dict.iter() {
        if let Ok(font_dict) = resolve_dict(doc, font_obj) {
            inspect_font_dict(font_dict, risks);
        }
    }
}

fn inspect_form_xobjects(
    doc: &Document,
    resources: &Dictionary,
    visited: &mut HashSet<ObjectId>,
    depth: u8,
    risks: &mut EditRisks,
) {
    if depth >= MAX_FORM_DEPTH {
        return;
    }
    let Ok(xobj_obj) = resources.get(b"XObject") else {
        return;
    };
    let Ok(xobjs) = resolve_dict(doc, xobj_obj) else {
        return;
    };
    for (_, obj) in xobjs.iter() {
        let Ok(id) = obj.as_reference() else {
            continue;
        };
        if !visited.insert(id) {
            continue;
        }
        let Ok(stream) = doc.get_object(id).and_then(Object::as_stream) else {
            continue;
        };
        let is_form = stream
            .dict
            .get(b"Subtype")
            .and_then(Object::as_name)
            .is_ok_and(|name| name == b"Form");
        if !is_form {
            continue;
        }
        if let Ok(content) = stream.decompressed_content() {
            inspect_stream_bytes(&content, risks);
        } else {
            inspect_stream_bytes(&stream.content, risks);
        }
        if let Ok(form_res_obj) = stream.dict.get(b"Resources")
            && let Ok(form_res) = resolve_dict(doc, form_res_obj)
        {
            inspect_resources_fonts(doc, form_res, risks);
            inspect_form_xobjects(doc, form_res, visited, depth + 1, risks);
        }
    }
}

fn inspect_stream_bytes(raw: &[u8], risks: &mut EditRisks) {
    if risks.inline_images {
        return;
    }
    let Ok(content) = Content::decode(raw) else {
        return;
    };
    for op in &content.operations {
        if matches!(op.operator.as_str(), "BI" | "ID" | "EI") {
            risks.inline_images = true;
            break;
        }
    }
}

fn resolve_dict<'a>(doc: &'a Document, obj: &'a Object) -> Result<&'a Dictionary, lopdf::Error> {
    match obj {
        Object::Reference(id) => doc.get_dictionary(*id),
        Object::Dictionary(dict) => Ok(dict),
        _ => Err(lopdf::Error::Type),
    }
}

#[cfg(test)]
mod tests {
    use lopdf::{Dictionary, Stream, dictionary};

    use super::*;

    fn minimal_doc(font_dict: Dictionary, content_bytes: &[u8]) -> Document {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(font_dict);
        let resources_id = doc.add_object(dictionary! {
            "Font" => dictionary! {
                "F1" => font_id,
            },
        });
        let content_id = doc.add_object(Stream::new(dictionary! {}, content_bytes.to_vec()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "Resources" => resources_id,
            "Contents" => content_id,
        });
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
    fn clean_type1_page_has_no_risks() {
        let doc = minimal_doc(
            dictionary! {
                "Type" => "Font",
                "Subtype" => "Type1",
                "BaseFont" => "Helvetica",
            },
            b"BT /F1 12 Tf 72 720 Td (Hola) Tj ET",
        );
        let risks = page_edit_risks_in_doc(&doc, 0).expect("scan should succeed");
        assert_eq!(risks, EditRisks::default());
        assert!(!risks.any());
    }

    #[test]
    fn detects_type3_font_risk() {
        let doc = minimal_doc(
            dictionary! {
                "Type" => "Font",
                "Subtype" => "Type3",
            },
            b"BT /F1 12 Tf 72 720 Td (A) Tj ET",
        );
        let risks = page_edit_risks_in_doc(&doc, 0).expect("scan should succeed");
        assert!(risks.type3_fonts);
        assert!(!risks.inline_images);
        assert!(!risks.fonts_without_tounicode);
    }

    #[test]
    fn detects_type0_without_tounicode_and_accepts_with_tounicode() {
        let doc_missing = minimal_doc(
            dictionary! {
                "Type" => "Font",
                "Subtype" => "Type0",
                "BaseFont" => "NotoSans",
            },
            b"BT /F1 12 Tf 72 720 Td <0001> Tj ET",
        );
        let risks = page_edit_risks_in_doc(&doc_missing, 0).expect("scan should succeed");
        assert!(risks.fonts_without_tounicode);

        let doc_ok = minimal_doc(
            dictionary! {
                "Type" => "Font",
                "Subtype" => "Type0",
                "BaseFont" => "NotoSans",
                "ToUnicode" => Object::Name(b"Identity-H".to_vec()),
            },
            b"BT /F1 12 Tf 72 720 Td <0001> Tj ET",
        );
        let risks_ok = page_edit_risks_in_doc(&doc_ok, 0).expect("scan should succeed");
        assert!(!risks_ok.fonts_without_tounicode);
    }

    #[test]
    fn detects_inline_images_in_content_stream() {
        let doc = minimal_doc(
            dictionary! {
                "Type" => "Font",
                "Subtype" => "Type1",
                "BaseFont" => "Helvetica",
            },
            b"q 10 0 0 10 72 700 cm BI /W 1 /H 1 /CS /G /BPC 8 ID \xFF EI Q",
        );
        let risks = page_edit_risks_in_doc(&doc, 0).expect("scan should succeed");
        assert!(risks.inline_images);
        assert!(!risks.type3_fonts);
    }

    #[test]
    fn detects_risks_inside_nested_form_xobjects_and_handles_cycles() {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let type3_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type3",
        });
        let form_id = doc.new_object_id();
        let form_stream = Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Form",
                "BBox" => vec![0.into(), 0.into(), 100.into(), 100.into()],
                "Resources" => dictionary! {
                    "Font" => dictionary! { "F3" => type3_id },
                    "XObject" => dictionary! { "SelfLoop" => form_id },
                },
            },
            b"q 10 0 0 10 0 0 cm BI /W 1 /H 1 /CS /G /BPC 8 ID \xFF EI Q".to_vec(),
        );
        doc.objects.insert(form_id, Object::Stream(form_stream));
        let resources_id = doc.add_object(dictionary! {
            "XObject" => dictionary! { "Fm1" => form_id },
        });
        let content_id = doc.add_object(Stream::new(dictionary! {}, b"/Fm1 Do".to_vec()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "Resources" => resources_id,
            "Contents" => content_id,
        });
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![page_id.into()],
                "Count" => 1,
            }),
        );
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);

        let risks = page_edit_risks_in_doc(&doc, 0).expect("scan should succeed");
        assert!(risks.type3_fonts);
        assert!(risks.inline_images);
        assert!(!risks.fonts_without_tounicode);
    }
}
