//! Detección de solo lectura de contenido de riesgo para edición en una página.

use std::collections::BTreeMap;
use std::path::Path;

use lopdf::{Document, Object, ObjectId, content::Content};

use crate::error::PdfEditError;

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
    inspect_page_fonts(doc, page_id, &mut risks);
    inspect_inline_images(doc, page_id, &mut risks);
    Ok(risks)
}

fn inspect_page_fonts(doc: &Document, page_id: ObjectId, risks: &mut EditRisks) {
    let Ok(fonts) = doc.get_page_fonts(page_id) else {
        return;
    };
    for font_dict in fonts.into_values() {
        let Ok(subtype) = font_dict.get(b"Subtype").and_then(Object::as_name) else {
            continue;
        };
        if subtype == b"Type3" {
            risks.type3_fonts = true;
        } else if subtype == b"Type0" && font_dict.get(b"ToUnicode").is_err() {
            risks.fonts_without_tounicode = true;
        }
    }
}

fn inspect_inline_images(doc: &Document, page_id: ObjectId, risks: &mut EditRisks) {
    let Ok(raw) = doc.get_page_content(page_id) else {
        return;
    };
    let Ok(content) = Content::decode(&raw) else {
        return;
    };
    for op in &content.operations {
        if matches!(op.operator.as_str(), "BI" | "ID" | "EI") {
            risks.inline_images = true;
            break;
        }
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
}
