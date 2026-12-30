//! Inspección de fuentes PDF, métricas de ancho y búsqueda de metadatos reutilizables.

use std::collections::{HashMap, HashSet};

use lopdf::{Dictionary, Document, Object, ObjectId};

use super::xobjects::{array_at, dict_at};
use crate::encoding::FontEncoding;

/// Número máximo de entradas `/W` de una fuente CID procesadas por seguridad.
const MAX_CID_WIDTH_ENTRIES: usize = 8_192;

#[derive(Clone, Debug)]
pub(super) enum FontKind {
    /// Fuente simple con anchos por código; permite redactar glifo a glifo.
    Simple { widths: Vec<f32> },
    /// Fuente compuesta CID/Type0: en redacción soporta glifos horizontales de 2 bytes
    /// usando `/W` y `/DW`; en reemplazo nativo requiere `/ToUnicode`.
    Type0 {
        default_width: f32,
        cid_widths: HashMap<u32, f32>,
        has_descendant: bool,
        is_vertical: bool,
    },
    /// Fuente simple sin métricas exactas: se elimina el operador completo en redacción.
    Approximate,
    /// Tipografía con procedimientos de glifo: en redacción estricta se rechaza;
    /// en eliminación para `TextBox` se usan sus `/Widths` y `/FontMatrix` reales.
    Type3 {
        widths: Option<Vec<f32>>,
        y_flipped: bool,
    },
}

#[derive(Clone, Debug)]
pub(super) struct FontInfo {
    pub(super) kind: FontKind,
    pub(super) encoding: FontEncoding,
    pub(super) is_subset: bool,
    pub(super) is_bold: bool,
    pub(super) is_italic: bool,
}

fn font_style_flags(doc: &Document, dict: &Dictionary) -> (bool, bool) {
    let base_font = dict
        .get(b"BaseFont")
        .and_then(Object::as_name)
        .map(|n| String::from_utf8_lossy(n).to_ascii_lowercase())
        .unwrap_or_default();
    let mut bold = base_font.contains("bold")
        || base_font.contains("black")
        || base_font.contains("heavy")
        || base_font.contains("semibold")
        || base_font.contains("demi")
        || base_font.contains("extrabold")
        || base_font.contains("ultrabold")
        || base_font.contains("-bd")
        || base_font.contains("_bd")
        || base_font.ends_with("-b")
        || base_font.ends_with("_b")
        || base_font.contains("-600")
        || base_font.contains("-700")
        || base_font.contains("-800")
        || base_font.contains("-900");
    let mut italic = base_font.contains("italic") || base_font.contains("oblique");

    let desc_opt = dict
        .get(b"FontDescriptor")
        .ok()
        .and_then(|o| dict_at(doc, o))
        .or_else(|| {
            array_at(doc, dict, b"DescendantFonts")
                .and_then(|arr| arr.first())
                .and_then(|obj| dict_at(doc, obj))
                .and_then(|desc_font| {
                    desc_font
                        .get(b"FontDescriptor")
                        .ok()
                        .and_then(|o| dict_at(doc, o))
                })
        });
    if let Some(desc) = desc_opt {
        if let Ok(weight) = desc.get(b"FontWeight").and_then(Object::as_float)
            && weight >= 600.0
        {
            bold = true;
        }
        if let Ok(flags) = desc.get(b"Flags").and_then(Object::as_i64) {
            if (flags & 0x40000) != 0 {
                bold = true;
            }
            if (flags & 0x40) != 0 {
                italic = true;
            }
        }
        if let Ok(angle) = desc.get(b"ItalicAngle").and_then(Object::as_float)
            && angle.abs() > 1.0
        {
            italic = true;
        }
    }
    (bold, italic)
}

impl FontInfo {
    pub(super) fn unknown() -> Self {
        Self {
            kind: FontKind::Approximate,
            encoding: FontEncoding::winansi(),
            is_subset: false,
            is_bold: false,
            is_italic: false,
        }
    }

    pub(super) fn from_dict(doc: &Document, dict: &Dictionary) -> Self {
        let subtype = dict
            .get(b"Subtype")
            .and_then(Object::as_name)
            .unwrap_or_default();
        let encoding = FontEncoding::from_font_dict(doc, dict);
        let is_subset = dict
            .get(b"BaseFont")
            .and_then(Object::as_name)
            .is_ok_and(|bf| bf.get(6) == Some(&b'+'));
        let (is_bold, is_italic) = font_style_flags(doc, dict);

        if subtype == b"Type3" {
            let (widths, y_flipped) = parse_type3_widths_and_flip(doc, dict);
            return Self {
                kind: FontKind::Type3 { widths, y_flipped },
                encoding,
                is_subset,
                is_bold,
                is_italic,
            };
        }
        if subtype != b"Type1"
            && subtype != b"TrueType"
            && subtype != b"MMType1"
            && subtype != b"Type0"
        {
            return Self {
                kind: FontKind::Approximate,
                encoding,
                is_subset,
                is_bold,
                is_italic,
            };
        }
        if subtype == b"Type0" {
            let (default_width, cid_widths, has_descendant) = parse_cid_widths(doc, dict);
            let is_vertical = dict
                .get(b"Encoding")
                .and_then(Object::as_name)
                .is_ok_and(|name| name.ends_with(b"-V"));
            let encoding = if encoding.is_tounicode() {
                encoding
            } else {
                FontEncoding::raw_two_byte()
            };
            return Self {
                kind: FontKind::Type0 {
                    default_width,
                    cid_widths,
                    has_descendant,
                    is_vertical,
                },
                encoding,
                is_subset: true,
                is_bold,
                is_italic,
            };
        }

        if let Some(widths) = array_at(doc, dict, b"Widths") {
            let first = dict.get(b"FirstChar").and_then(Object::as_i64).unwrap_or(0);
            let mut table = vec![0.5_f32; 256];
            for (index, value) in widths.iter().enumerate() {
                let code = first.saturating_add(index as i64);
                if (0..256).contains(&code) {
                    table[code as usize] = (value.as_float().unwrap_or(500.0) / 1000.0).max(0.0);
                }
            }
            return Self {
                kind: FontKind::Simple { widths: table },
                encoding,
                is_subset,
                is_bold,
                is_italic,
            };
        }

        let base_font = dict
            .get(b"BaseFont")
            .and_then(Object::as_name)
            .unwrap_or_default();
        let name = base_font
            .iter()
            .position(|byte| *byte == b'+')
            .map_or(base_font, |pos| &base_font[pos + 1..]);
        if name.starts_with(b"Helvetica") || name.starts_with(b"Arial") {
            return Self {
                kind: FontKind::Simple {
                    widths: helvetica_widths(),
                },
                encoding,
                is_subset,
                is_bold,
                is_italic,
            };
        }
        if name.starts_with(b"Courier") {
            return Self {
                kind: FontKind::Simple {
                    widths: vec![0.6_f32; 256],
                },
                encoding,
                is_subset,
                is_bold,
                is_italic,
            };
        }
        if name.starts_with(b"Times") {
            let scaled = helvetica_widths().into_iter().map(|w| w * 0.90).collect();
            return Self {
                kind: FontKind::Simple { widths: scaled },
                encoding,
                is_subset,
                is_bold,
                is_italic,
            };
        }

        Self {
            kind: FontKind::Approximate,
            encoding,
            is_subset,
            is_bold,
            is_italic,
        }
    }

    pub(super) fn is_type3(&self) -> bool {
        matches!(self.kind, FontKind::Type3 { .. })
    }

    pub(super) fn is_y_flipped(&self) -> bool {
        matches!(
            self.kind,
            FontKind::Type3 {
                y_flipped: true,
                ..
            }
        )
    }

    pub(super) fn is_type0(&self) -> bool {
        matches!(self.kind, FontKind::Type0 { .. })
    }

    pub(super) fn is_precise(&self) -> bool {
        matches!(self.kind, FontKind::Simple { .. })
    }

    pub(super) fn can_replace_natively(&self) -> Result<(), &'static str> {
        if self.is_type3() {
            return Err("la fuente Type3 no admite reemplazo nativo");
        }
        if self.is_type0() && !self.encoding.is_tounicode() {
            return Err("la fuente Type0/CID sin /ToUnicode no admite reemplazo nativo");
        }
        Ok(())
    }

    /// Avance de un código de 1 byte en unidades de em (para fuentes simples).
    pub(super) fn simple_widths(&self) -> Option<Vec<f32>> {
        match &self.kind {
            FontKind::Simple { widths } => Some(widths.clone()),
            FontKind::Type3 { widths, .. } => widths.clone(),
            FontKind::Type0 { .. } | FontKind::Approximate => None,
        }
    }

    pub(super) fn advance(&self, code: u8) -> Option<f32> {
        match &self.kind {
            FontKind::Simple { widths } => widths.get(usize::from(code)).copied(),
            _ => None,
        }
    }

    /// Avance de un código crudo (1 o 2 bytes) para calcular cajas en `operator_bounds`.
    pub(super) fn glyph_advance(&self, code_bytes: &[u8]) -> f32 {
        match &self.kind {
            FontKind::Simple { widths } => code_bytes
                .first()
                .and_then(|&b| widths.get(usize::from(b)).copied())
                .unwrap_or(0.6),
            FontKind::Type0 {
                default_width,
                cid_widths,
                ..
            } => {
                let cid = code_bytes
                    .iter()
                    .fold(0_u32, |acc, &b| (acc << 8) | u32::from(b));
                cid_widths.get(&cid).copied().unwrap_or(*default_width)
            }
            FontKind::Type3 {
                widths: Some(w), ..
            } => code_bytes
                .first()
                .and_then(|&b| w.get(usize::from(b)).copied())
                .unwrap_or(0.6),
            FontKind::Approximate | FontKind::Type3 { widths: None, .. } => 0.6,
        }
    }
}

fn parse_type3_widths_and_flip(doc: &Document, dict: &Dictionary) -> (Option<Vec<f32>>, bool) {
    let matrix = array_at(doc, dict, b"FontMatrix");
    let sx = matrix
        .and_then(|m| m.first())
        .and_then(|v| v.as_float().ok())
        .map_or(0.001_f32, f32::abs);
    let y_flipped = matrix
        .and_then(|m| m.get(3))
        .and_then(|v| v.as_float().ok())
        .is_some_and(|d| d < 0.0);
    let Some(widths) = array_at(doc, dict, b"Widths") else {
        return (None, y_flipped);
    };
    let first = dict.get(b"FirstChar").and_then(Object::as_i64).unwrap_or(0);
    let mut table = vec![0.5_f32; 256];
    for (index, value) in widths.iter().enumerate() {
        let code = first.saturating_add(index as i64);
        if (0..256).contains(&code) {
            table[code as usize] = (value.as_float().unwrap_or(500.0) * sx).max(0.0);
        }
    }
    (Some(table), y_flipped)
}

fn parse_cid_widths(doc: &Document, font_dict: &Dictionary) -> (f32, HashMap<u32, f32>, bool) {
    let mut widths = HashMap::new();
    let Some(descendants) = font_dict
        .get(b"DescendantFonts")
        .ok()
        .and_then(|obj| match obj {
            Object::Array(items) => Some(items),
            Object::Reference(id) => doc.get_object(*id).ok()?.as_array().ok(),
            _ => None,
        })
    else {
        return (1.0, widths, false);
    };
    let Some(first_desc) = descendants.first().and_then(|obj| dict_at(doc, obj)) else {
        return (1.0, widths, false);
    };
    let default_width = first_desc
        .get(b"DW")
        .and_then(Object::as_float)
        .map_or(1.0, |dw| (dw / 1000.0).max(0.0));

    let Ok(w_obj) = first_desc.get(b"W") else {
        return (default_width, widths, true);
    };
    let w_arr = match w_obj {
        Object::Array(arr) => arr,
        Object::Reference(id) => match doc.get_object(*id).ok().and_then(|o| o.as_array().ok()) {
            Some(arr) => arr,
            None => return (default_width, widths, true),
        },
        _ => return (default_width, widths, true),
    };

    let mut i = 0_usize;
    while i + 1 < w_arr.len() && widths.len() < MAX_CID_WIDTH_ENTRIES {
        let Ok(start_cid) = w_arr[i].as_i64() else {
            break;
        };
        if start_cid < 0 {
            break;
        }
        let next_arr = match &w_arr[i + 1] {
            Object::Array(list) => Some(list),
            Object::Reference(id) => doc.get_object(*id).ok().and_then(|o| o.as_array().ok()),
            _ => None,
        };
        if let Some(list) = next_arr {
            for (offset, val) in list.iter().enumerate() {
                if widths.len() >= MAX_CID_WIDTH_ENTRIES {
                    break;
                }
                if let Ok(w) = val.as_float() {
                    let cid = (start_cid as u32).saturating_add(offset as u32);
                    widths.insert(cid, (w / 1000.0).max(0.0));
                }
            }
            i += 2;
        } else {
            if i + 2 >= w_arr.len() {
                break;
            }
            if let (Ok(end_cid), Ok(w)) = (w_arr[i + 1].as_i64(), w_arr[i + 2].as_float())
                && end_cid >= start_cid
            {
                let remaining = MAX_CID_WIDTH_ENTRIES.saturating_sub(widths.len()) as i64;
                if remaining == 0 {
                    break;
                }
                let capped_end = end_cid.min(start_cid.saturating_add(remaining - 1));
                for cid in start_cid..=capped_end {
                    widths.insert(cid as u32, (w / 1000.0).max(0.0));
                }
            }
            i += 3;
        }
    }
    (default_width, widths, true)
}

/// Anchos AFM de Helvetica para los códigos ASCII imprimibles, en unidades de em.
pub(super) fn helvetica_widths() -> Vec<f32> {
    const WIDTHS: [i32; 95] = [
        278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556,
        556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722,
        722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722,
        667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556,
        556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500,
        500, 334, 260, 334, 584,
    ];
    let mut table = vec![0.5_f32; 256];
    for (index, width) in WIDTHS.iter().enumerate() {
        table[index + 32] = (*width as f32) / 1000.0;
    }
    table
}

/// Metadatos de la fuente original eliminada bajo un `TextBox` para reutilizarla
/// cuando el texto nuevo cabe dentro de su codificación/subconjunto.
#[derive(Clone, Debug)]
pub(crate) struct RemovedTextMeta {
    pub(crate) font_name: Option<Vec<u8>>,
    pub(crate) font_y_flipped: bool,
    pub(crate) encoding: FontEncoding,
    pub(crate) widths: Option<Vec<f32>>,
    pub(crate) is_type0_or_subset: bool,
    pub(crate) is_bold: bool,
    pub(crate) is_italic: bool,
    pub(crate) original_chars: HashSet<char>,
}

/// Busca la metadata de una fuente en los recursos de la página por `/BaseFont`
/// (exacto o sin prefijo `ABCDEF+`), permitiendo que cajas duplicadas
/// (`original_rect = None`) reutilicen la fuente original del PDF al guardar.
///
/// Si coexisten varias entradas con el mismo `/BaseFont` (p. ej. un subconjunto
/// `Type0` pequeño junto a una `TrueType` amplia con el mismo nombre), elige la
/// que cubra todos los caracteres de `required_text` (y a igualdad, la más completa).
pub(crate) fn find_font_meta_by_base_name(
    doc: &Document,
    page_id: ObjectId,
    target_name: &str,
    required_text: &str,
) -> Option<RemovedTextMeta> {
    let target_trimmed = target_name.trim().trim_start_matches('/');
    if target_trimmed.is_empty() {
        return None;
    }
    let target_clean = woffices_core::clean_pdf_font_name(target_trimmed).to_ascii_lowercase();
    let target_lower = target_trimmed.to_ascii_lowercase();

    let mut candidates: Vec<(bool, usize, RemovedTextMeta)> = Vec::new();
    let mut current = Some(page_id);
    while let Some(id) = current {
        let Ok(page_dict) = doc.get_dictionary(id) else {
            break;
        };
        if let Some(fonts_dict) = page_dict
            .get(b"Resources")
            .ok()
            .and_then(|o| dict_at(doc, o))
            .and_then(|res| res.get(b"Font").ok())
            .and_then(|o| dict_at(doc, o))
        {
            for (res_name, val) in fonts_dict.iter() {
                let Some(font_dict) = dict_at(doc, val) else {
                    continue;
                };
                let Ok(bf_bytes) = font_dict.get(b"BaseFont").and_then(Object::as_name) else {
                    continue;
                };
                let bf = String::from_utf8_lossy(bf_bytes);
                let bf_trimmed = bf.trim_start_matches('/');
                let is_exact = bf_trimmed.to_ascii_lowercase() == target_lower;
                let is_clean = woffices_core::clean_pdf_font_name(bf_trimmed).to_ascii_lowercase()
                    == target_clean;
                if !is_exact && !is_clean {
                    continue;
                }
                let font = FontInfo::from_dict(doc, font_dict);
                let original_chars: HashSet<char> = font
                    .encoding
                    .code_to_char_pairs()
                    .into_iter()
                    .map(|(_, ch)| ch)
                    .filter(|ch| !ch.is_whitespace())
                    .collect();
                let covered_count = required_text
                    .chars()
                    .filter(|ch| !ch.is_whitespace() && original_chars.contains(ch))
                    .count();
                let meta = RemovedTextMeta {
                    font_name: Some(res_name.clone()),
                    font_y_flipped: font.is_y_flipped(),
                    encoding: font.encoding.clone(),
                    widths: font.simple_widths(),
                    is_type0_or_subset: font.is_type0() || font.is_subset || font.is_type3(),
                    is_bold: font.is_bold,
                    is_italic: font.is_italic,
                    original_chars,
                };
                candidates.push((is_exact, covered_count, meta));
            }
        }
        current = page_dict.get(b"Parent").and_then(Object::as_reference).ok();
    }

    let req_total = required_text
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .count();
    candidates
        .into_iter()
        .max_by_key(|(is_exact, covered_count, meta)| {
            (
                *covered_count == req_total,
                *is_exact,
                *covered_count,
                meta.original_chars.len(),
            )
        })
        .map(|(_, _, meta)| meta)
}
