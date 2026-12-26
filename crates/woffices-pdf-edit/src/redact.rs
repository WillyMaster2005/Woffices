//! Redacción y reemplazo nativo acotado de contenido PDF.
//!
//! Reescribe los streams de una página (y, de forma acotada, de sus `Form XObjects`
//! clonando los compartidos) para eliminar texto e imágenes bajo un rectángulo o
//! reemplazar texto conservando posición, tipografía, arrays `TJ` y *kerning*.
//! La redacción sigue siendo conservadora: ante fuentes `Type0/CID` verticales
//! o sin `DescendantFonts`, `Type3`, imágenes parcialmente cubiertas o imágenes
//! en línea (`BI`) se aborta sin guardar.

use std::collections::HashMap;
use std::path::Path;

use lopdf::{
    Dictionary, Document, Object, ObjectId, Stream, StringFormat,
    content::{Content, Operation},
};

use crate::PdfEditError;
use crate::encoding::FontEncoding;

/// Profundidad máxima de recursión al descender en `Form XObjects` anidados.
const MAX_FORM_DEPTH: usize = 4;
/// Número máximo de entradas `/W` de una fuente CID procesadas por seguridad.
const MAX_CID_WIDTH_ENTRIES: usize = 8_192;

/// Rectángulo ya convertido al espacio de usuario del PDF (origen abajo-izquierda).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct UserRect {
    pub(crate) x0: f32,
    pub(crate) y0: f32,
    pub(crate) x1: f32,
    pub(crate) y1: f32,
}

impl UserRect {
    /// Indica si dos rectángulos se solapan con área positiva.
    pub(crate) fn intersects(self, other: Self) -> bool {
        self.x0 < other.x1 && other.x0 < self.x1 && self.y0 < other.y1 && other.y0 < self.y1
    }

    /// Indica si `other` queda completamente dentro de `self`.
    #[cfg(test)]
    pub(crate) fn contains(self, other: Self) -> bool {
        self.contains_with_tolerance(other, 0.0)
    }

    /// Indica si `self` contiene a `other` con un margen de redondeo flotante entre visores.
    pub(crate) fn contains_with_tolerance(self, other: Self, tol: f32) -> bool {
        self.x0 - tol <= other.x0
            && self.y0 - tol <= other.y0
            && self.x1 + tol >= other.x1
            && self.y1 + tol >= other.y1
    }

    /// Indica si `(x, y)` cae dentro del rectángulo con márgenes independientes `(mx, my)`.
    fn contains_point_with_margin(self, x: f32, y: f32, mx: f32, my: f32) -> bool {
        x >= self.x0 - mx && x <= self.x1 + mx && y >= self.y0 - my && y <= self.y1 + my
    }

    fn union(self, other: Self) -> Self {
        Self {
            x0: self.x0.min(other.x0),
            y0: self.y0.min(other.y0),
            x1: self.x1.max(other.x1),
            y1: self.y1.max(other.y1),
        }
    }
}

/// Matriz afín PDF `[a b c d e f]`: `x' = a x + c y + e`, `y' = b x + d y + f`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Matrix {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    e: f32,
    f: f32,
}

impl Matrix {
    const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };

    const fn new(a: f32, b: f32, c: f32, d: f32, e: f32, f: f32) -> Self {
        Self { a, b, c, d, e, f }
    }

    /// Compone `self ∘ other`: se aplica primero `other` y después `self`.
    const fn mul(self, other: Self) -> Self {
        Self {
            a: self.a * other.a + self.c * other.b,
            b: self.b * other.a + self.d * other.b,
            c: self.a * other.c + self.c * other.d,
            d: self.b * other.c + self.d * other.d,
            e: self.a * other.e + self.c * other.f + self.e,
            f: self.b * other.e + self.d * other.f + self.f,
        }
    }

    const fn translate(tx: f32, ty: f32) -> Self {
        Self::new(1.0, 0.0, 0.0, 1.0, tx, ty)
    }

    fn inverse(self) -> Option<Self> {
        let det = self.a * self.d - self.b * self.c;
        if !det.is_finite() || det.abs() < 1e-9 {
            return None;
        }
        let inv = 1.0 / det;
        Some(Self {
            a: self.d * inv,
            b: -self.b * inv,
            c: -self.c * inv,
            d: self.a * inv,
            e: (self.c * self.f - self.d * self.e) * inv,
            f: (self.b * self.e - self.a * self.f) * inv,
        })
    }

    fn apply(self, x: f32, y: f32) -> (f32, f32) {
        (
            self.a * x + self.c * y + self.e,
            self.b * x + self.d * y + self.f,
        )
    }

    /// Caja envolvente de un rectángulo transformado.
    fn bounds(self, x0: f32, y0: f32, x1: f32, y1: f32) -> UserRect {
        let corners = [
            self.apply(x0, y0),
            self.apply(x1, y0),
            self.apply(x0, y1),
            self.apply(x1, y1),
        ];
        let mut xs = corners.map(|corner| corner.0);
        let mut ys = corners.map(|corner| corner.1);
        xs.sort_by(f32::total_cmp);
        ys.sort_by(f32::total_cmp);
        UserRect {
            x0: xs[0],
            y0: ys[0],
            x1: xs[3],
            y1: ys[3],
        }
    }
}

#[derive(Clone, Debug)]
enum FontKind {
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
struct FontInfo {
    kind: FontKind,
    encoding: FontEncoding,
    is_subset: bool,
    is_bold: bool,
    is_italic: bool,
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
    fn unknown() -> Self {
        Self {
            kind: FontKind::Approximate,
            encoding: FontEncoding::winansi(),
            is_subset: false,
            is_bold: false,
            is_italic: false,
        }
    }

    fn from_dict(doc: &Document, dict: &Dictionary) -> Self {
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

    fn is_type3(&self) -> bool {
        matches!(self.kind, FontKind::Type3 { .. })
    }

    fn is_y_flipped(&self) -> bool {
        matches!(
            self.kind,
            FontKind::Type3 {
                y_flipped: true,
                ..
            }
        )
    }

    fn is_type0(&self) -> bool {
        matches!(self.kind, FontKind::Type0 { .. })
    }

    fn is_precise(&self) -> bool {
        matches!(self.kind, FontKind::Simple { .. })
    }

    fn can_replace_natively(&self) -> Result<(), &'static str> {
        if self.is_type3() {
            return Err("la fuente Type3 no admite reemplazo nativo");
        }
        if self.is_type0() && !self.encoding.is_tounicode() {
            return Err("la fuente Type0/CID sin /ToUnicode no admite reemplazo nativo");
        }
        Ok(())
    }

    /// Avance de un código de 1 byte en unidades de em (para fuentes simples).
    fn simple_widths(&self) -> Option<Vec<f32>> {
        match &self.kind {
            FontKind::Simple { widths } => Some(widths.clone()),
            FontKind::Type3 { widths, .. } => widths.clone(),
            FontKind::Type0 { .. } | FontKind::Approximate => None,
        }
    }

    fn advance(&self, code: u8) -> Option<f32> {
        match &self.kind {
            FontKind::Simple { widths } => widths.get(usize::from(code)).copied(),
            _ => None,
        }
    }

    /// Avance de un código crudo (1 o 2 bytes) para calcular cajas en `operator_bounds`.
    fn glyph_advance(&self, code_bytes: &[u8]) -> f32 {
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
fn helvetica_widths() -> Vec<f32> {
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

#[derive(Clone, Debug)]
struct TextState {
    font: Option<Vec<u8>>,
    size: f32,
    char_spacing: f32,
    word_spacing: f32,
    h_scale: f32,
    leading: f32,
    rise: f32,
    matrix: Matrix,
    line_matrix: Matrix,
}

impl Default for TextState {
    fn default() -> Self {
        Self {
            font: None,
            size: 0.0,
            char_spacing: 0.0,
            word_spacing: 0.0,
            h_scale: 1.0,
            leading: 0.0,
            rise: 0.0,
            matrix: Matrix::IDENTITY,
            line_matrix: Matrix::IDENTITY,
        }
    }
}

/// Token de un operador de texto. `Skip` guarda el número PDF original de `TJ`.
#[derive(Clone, Debug)]
enum Token {
    Text(Vec<u8>),
    Skip(f32),
}

#[derive(Clone, Debug)]
pub(crate) struct TextReplacement {
    pub(crate) rect: UserRect,
    pub(crate) original: String,
    pub(crate) replacement: String,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct RedactionStats {
    pub(crate) text_operators_removed: usize,
    pub(crate) images_removed: usize,
    pub(crate) annotations_removed: usize,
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
    pub(crate) original_chars: std::collections::HashSet<char>,
}

/// Elimina realmente del contenido PDF los glifos cuyo centro cae dentro de cada
/// rectángulo de `rects`, soportando `Type1`, `TrueType`, `Type0/CID` y `Type3`
/// (p. ej. Chrome/Skia) además de `Form XObjects`.
///
/// Devuelve un vector paralelo a `rects` con `(removed, meta)` para cada área.
type TextBoxFontCandidates = Vec<Vec<(Option<Vec<u8>>, usize, RemovedTextMeta)>>;

pub(crate) fn remove_text_for_textbox(
    doc: &mut Document,
    page_id: ObjectId,
    page: usize,
    rects: &[UserRect],
    target: &Path,
) -> Result<Vec<Option<RemovedTextMeta>>, PdfEditError> {
    let mut candidates: TextBoxFontCandidates = vec![Vec::new(); rects.len()];
    if rects.is_empty() {
        return Ok(vec![None; rects.len()]);
    }
    let Ok(raw) = doc.get_page_content(page_id) else {
        return Ok(vec![None; rects.len()]);
    };
    let mut visited = vec![page_id];
    let owners = vec![page_id];
    let (encoded, changed) = strip_text_from_stream(
        doc,
        &raw,
        StreamPass {
            owners: &owners,
            initial_ctm: Matrix::IDENTITY,
            page,
            target,
            depth: 0,
            visited: &mut visited,
        },
        rects,
        &mut candidates,
    )?;
    if changed {
        let content_id = doc.add_object(Stream::new(Dictionary::new(), encoded));
        replace_page_contents(doc, page_id, content_id, target)?;
    }
    let removed_meta: Vec<Option<RemovedTextMeta>> = candidates
        .into_iter()
        .map(|entries| {
            entries
                .into_iter()
                .max_by_key(|(name, count, _)| (name.is_some(), *count))
                .map(|(_, _, meta)| meta)
        })
        .collect();
    if removed_meta.iter().any(Option::is_some) {
        doc.prune_objects();
    }
    Ok(removed_meta)
}

struct StreamPass<'a> {
    owners: &'a [ObjectId],
    initial_ctm: Matrix,
    page: usize,
    target: &'a Path,
    depth: usize,
    visited: &'a mut Vec<ObjectId>,
}

struct GlyphStripCtx<'a> {
    text: &'a TextState,
    ctm: Matrix,
    font: &'a FontInfo,
    rects: &'a [UserRect],
    on_page_level: bool,
    candidates: &'a mut TextBoxFontCandidates,
}

fn strip_text_from_stream(
    doc: &mut Document,
    raw: &[u8],
    pass: StreamPass<'_>,
    rects: &[UserRect],
    candidates: &mut TextBoxFontCandidates,
) -> Result<(Vec<u8>, bool), PdfEditError> {
    let StreamPass {
        owners,
        initial_ctm,
        page,
        target,
        depth,
        visited,
    } = pass;
    let Ok(mut content) = Content::decode(raw) else {
        return Ok((raw.to_vec(), false));
    };
    let unknown_font = FontInfo::unknown();
    let mut output = Vec::with_capacity(content.operations.len());
    let mut fonts: HashMap<Vec<u8>, FontInfo> = HashMap::new();
    let mut xobjects: HashMap<Vec<u8>, XObjectInfo> = HashMap::new();
    let mut graphics_stack: Vec<Matrix> = Vec::new();
    let mut ctm = initial_ctm;
    let mut text = TextState::default();
    let mut changed = false;

    for mut operation in std::mem::take(&mut content.operations) {
        match operation.operator.as_str() {
            "q" => {
                graphics_stack.push(ctm);
                output.push(operation);
            }
            "Q" => {
                if let Some(previous) = graphics_stack.pop() {
                    ctm = previous;
                }
                output.push(operation);
            }
            "cm" => {
                if let Some(matrix) = matrix_operands(&operation.operands, 6) {
                    ctm = ctm.mul(matrix);
                }
                output.push(operation);
            }
            "BT" => {
                // Según PDF 1.7 §9.3.1, BT solo reinicia Tm y Tlm; conserva fuente y espaciado.
                text.matrix = Matrix::IDENTITY;
                text.line_matrix = Matrix::IDENTITY;
                output.push(operation);
            }
            "Tf" => {
                if let Some(name) = operation
                    .operands
                    .first()
                    .and_then(|object| object.as_name().ok())
                {
                    let key = name.to_vec();
                    if !fonts.contains_key(&key) {
                        let info = resolve_resource_stack(doc, owners, b"Font", name)
                            .map_or_else(FontInfo::unknown, |(dict, _)| {
                                FontInfo::from_dict(doc, &dict)
                            });
                        fonts.insert(key.clone(), info);
                    }
                    text.font = Some(key);
                }
                if let Some(size) = operation
                    .operands
                    .get(1)
                    .and_then(|object| object.as_float().ok())
                {
                    text.size = size;
                }
                output.push(operation);
            }
            "Td" => {
                let tx = operand_or(&operation.operands, 0, 0.0);
                let ty = operand_or(&operation.operands, 1, 0.0);
                text.line_matrix = text.line_matrix.mul(Matrix::translate(tx, ty));
                text.matrix = text.line_matrix;
                output.push(operation);
            }
            "TD" => {
                let tx = operand_or(&operation.operands, 0, 0.0);
                let ty = operand_or(&operation.operands, 1, 0.0);
                text.leading = -ty;
                text.line_matrix = text.line_matrix.mul(Matrix::translate(tx, ty));
                text.matrix = text.line_matrix;
                output.push(operation);
            }
            "Tm" => {
                if let Some(matrix) = matrix_operands(&operation.operands, 6) {
                    text.matrix = matrix;
                    text.line_matrix = matrix;
                }
                output.push(operation);
            }
            "T*" => {
                text.line_matrix = text.line_matrix.mul(Matrix::translate(0.0, -text.leading));
                text.matrix = text.line_matrix;
                output.push(operation);
            }
            "Tc" => {
                text.char_spacing = operand_or(&operation.operands, 0, text.char_spacing);
                output.push(operation);
            }
            "Tw" => {
                text.word_spacing = operand_or(&operation.operands, 0, text.word_spacing);
                output.push(operation);
            }
            "Tz" => {
                text.h_scale = operand_or(&operation.operands, 0, text.h_scale * 100.0) / 100.0;
                output.push(operation);
            }
            "TL" => {
                text.leading = operand_or(&operation.operands, 0, text.leading);
                output.push(operation);
            }
            "Ts" => {
                text.rise = operand_or(&operation.operands, 0, text.rise);
                output.push(operation);
            }
            "Tj" | "TJ" | "'" | "\"" => {
                let token_operands = match operation.operator.as_str() {
                    "'" => {
                        text.line_matrix =
                            text.line_matrix.mul(Matrix::translate(0.0, -text.leading));
                        text.matrix = text.line_matrix;
                        operation.operands.as_slice()
                    }
                    "\"" => {
                        text.word_spacing = operand_or(&operation.operands, 0, text.word_spacing);
                        text.char_spacing = operand_or(&operation.operands, 1, text.char_spacing);
                        text.line_matrix =
                            text.line_matrix.mul(Matrix::translate(0.0, -text.leading));
                        text.matrix = text.line_matrix;
                        operation.operands.get(2..).unwrap_or(&[])
                    }
                    _ => operation.operands.as_slice(),
                };
                let Ok(tokens) = text_tokens(token_operands, page) else {
                    output.push(operation);
                    continue;
                };
                let font = text
                    .font
                    .as_deref()
                    .and_then(|name| fonts.get(name))
                    .unwrap_or(&unknown_font);
                let (kept_op, op_changed, total_em) = strip_glyphs_by_center(
                    &operation,
                    &tokens,
                    GlyphStripCtx {
                        text: &text,
                        ctm,
                        font,
                        rects,
                        on_page_level: depth == 0,
                        candidates,
                    },
                );
                // Avanza `text.matrix` según PDF 1.7 §9.4.4 para el siguiente Tj/TJ en la misma línea.
                let advance_x = total_em * text.size.abs() * text.h_scale;
                if advance_x.is_finite() {
                    text.matrix = text.matrix.mul(Matrix::translate(advance_x, 0.0));
                }
                changed |= op_changed;
                if let Some(kept_op) = kept_op {
                    output.push(kept_op);
                }
            }
            "Do" => {
                let Some(name) = operation
                    .operands
                    .first()
                    .and_then(|object| object.as_name().ok())
                    .map(<[u8]>::to_vec)
                else {
                    output.push(operation);
                    continue;
                };
                if !xobjects.contains_key(&name) {
                    let info = resolve_resource_stack(doc, owners, b"XObject", &name)
                        .map_or_else(XObjectInfo::other, |(dict, id)| {
                            XObjectInfo::from_dict(&dict, id)
                        });
                    xobjects.insert(name.clone(), info);
                }
                if let XObjectInfo::Form {
                    id: Some(form_id),
                    bbox,
                    matrix,
                } = &xobjects[&name]
                {
                    let form_ctm = ctm.mul(*matrix);
                    let drawn = form_ctm.bounds(bbox.x0, bbox.y0, bbox.x1, bbox.y1);
                    if rects.iter().any(|rect| rect.intersects(drawn))
                        && depth < MAX_FORM_DEPTH
                        && !visited.contains(form_id)
                        && let Some(form_bytes) = read_form_stream_bytes(doc, *form_id)
                    {
                        let active_form_id = clone_form_if_shared(doc, owners, &name, *form_id);
                        visited.push(*form_id);
                        let mut child_owners = Vec::with_capacity(owners.len() + 1);
                        child_owners.push(active_form_id);
                        child_owners.extend_from_slice(owners);
                        let (updated, child_changed) = strip_text_from_stream(
                            doc,
                            &form_bytes,
                            StreamPass {
                                owners: &child_owners,
                                initial_ctm: form_ctm,
                                page,
                                target,
                                depth: depth + 1,
                                visited,
                            },
                            rects,
                            candidates,
                        )?;
                        visited.pop();
                        if child_changed {
                            write_form_stream_bytes(doc, active_form_id, updated, target)?;
                        }
                        operation.operands = vec![Object::Name(name)];
                    }
                }
                output.push(operation);
            }
            _ => output.push(operation),
        }
    }

    if !changed {
        return Ok((raw.to_vec(), false));
    }
    content.operations = output;
    let encoded = content.encode().map_err(|detail| PdfEditError::Save {
        path: target.to_path_buf(),
        detail,
    })?;
    Ok((encoded, true))
}

fn strip_glyphs_by_center(
    original: &Operation,
    tokens: &[Token],
    ctx: GlyphStripCtx<'_>,
) -> (Option<Operation>, bool, f32) {
    let GlyphStripCtx {
        text,
        ctm,
        font,
        rects,
        on_page_level,
        candidates,
    } = ctx;
    let size = text.size.abs();
    let scale = Matrix::new(size * text.h_scale, 0.0, 0.0, size, 0.0, text.rise);
    let render = ctm.mul(text.matrix.mul(scale));
    let (char_units, word_units) = if size > 0.0 {
        (text.char_spacing / size, text.word_spacing / size)
    } else {
        (0.0, 0.0)
    };
    let step = font.encoding.code_len().max(1);
    let format = font.encoding.string_format();

    let mut output: Vec<Token> = Vec::new();
    let mut run: Vec<u8> = Vec::new();
    let mut skipped = 0.0_f32;
    let mut removed = 0_usize;
    let mut kept = 0_usize;
    let mut pen = 0.0_f32;

    for token in tokens {
        match token {
            Token::Text(data) => {
                let mut offset = 0_usize;
                while offset + step <= data.len() {
                    let code = &data[offset..offset + step];
                    let width = font.glyph_advance(code);
                    let is_space = step == 1 && code[0] == b' ';
                    let advance = width + char_units + if is_space { word_units } else { 0.0 };
                    let bounds = render.bounds(pen, -0.2, pen + advance, 0.8);
                    let cx = (bounds.x0 + bounds.x1) * 0.5;
                    let cy = (bounds.y0 + bounds.y1) * 0.5;
                    let mut hit_any = false;
                    for (idx, rect) in rects.iter().enumerate() {
                        if rect.contains_point_with_margin(cx, cy, 2.5, 1.5) {
                            let font_key = on_page_level.then(|| text.font.clone()).flatten();
                            let bucket = &mut candidates[idx];
                            let entry = if let Some(pos) =
                                bucket.iter().position(|(k, _, _)| k == &font_key)
                            {
                                &mut bucket[pos]
                            } else {
                                bucket.push((
                                    font_key.clone(),
                                    0,
                                    RemovedTextMeta {
                                        font_name: font_key,
                                        font_y_flipped: font.is_y_flipped(),
                                        encoding: font.encoding.clone(),
                                        widths: font.simple_widths(),
                                        is_type0_or_subset: font.is_type0()
                                            || font.is_subset
                                            || font.is_type3(),
                                        is_bold: font.is_bold,
                                        is_italic: font.is_italic,
                                        original_chars: std::collections::HashSet::new(),
                                    },
                                ));
                                let last = bucket.len() - 1;
                                &mut bucket[last]
                            };
                            entry.1 = entry.1.saturating_add(1);
                            for ch in font.encoding.decode_bytes(code).0.chars() {
                                if !ch.is_whitespace() {
                                    entry.2.original_chars.insert(ch);
                                }
                            }
                            hit_any = true;
                        }
                    }
                    if hit_any {
                        removed += 1;
                        skipped += advance;
                        if !run.is_empty() {
                            output.push(Token::Text(std::mem::take(&mut run)));
                        }
                    } else {
                        if skipped != 0.0 {
                            output.push(Token::Skip(-skipped * 1000.0));
                            skipped = 0.0;
                        }
                        run.extend_from_slice(code);
                        kept += 1;
                    }
                    pen += advance;
                    offset += step;
                }
            }
            Token::Skip(value) => {
                pen += -*value / 1000.0;
                output.push(Token::Skip(*value));
            }
        }
    }
    if !run.is_empty() {
        output.push(Token::Text(run));
    }
    if removed == 0 {
        return (Some(original.clone()), false, pen);
    }
    if kept == 0 {
        return (None, true, pen);
    }

    let operands = output
        .into_iter()
        .map(|token| match token {
            Token::Text(bytes) => Object::String(bytes, format),
            Token::Skip(value) => Object::Real(value),
        })
        .collect();
    (
        Some(Operation::new("TJ", vec![Object::Array(operands)])),
        true,
        pen,
    )
}

/// Transformación geométrica (y reemplazo opcional) sin pérdida para una imagen `XObject`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ImageTransform<'a> {
    pub(crate) original: UserRect,
    pub(crate) target: UserRect,
    /// Giros de 90° en sentido horario (`0..=3`) respecto a pantalla.
    pub(crate) quarter_turns: u8,
    /// Espejo horizontal en pantalla (aplicado tras rotar).
    pub(crate) flip_x: bool,
    /// Espejo vertical en pantalla (aplicado tras rotar).
    pub(crate) flip_y: bool,
    /// Imagen RGBA8 opcional que sustituye al `XObject` original sin borrar texto solapado.
    pub(crate) replacement: Option<&'a woffices_core::ReplacementImage>,
    pub(crate) matched: bool,
}

impl ImageTransform<'_> {
    fn user_matrix(self) -> Option<Matrix> {
        let orig_w = self.original.x1 - self.original.x0;
        let orig_h = self.original.y1 - self.original.y0;
        let new_w = self.target.x1 - self.target.x0;
        let new_h = self.target.y1 - self.target.y0;
        if orig_w <= 0.01 || orig_h <= 0.01 || new_w <= 0.01 || new_h <= 0.01 {
            return None;
        }
        let orig_cx = (self.original.x0 + self.original.x1) * 0.5;
        let orig_cy = (self.original.y0 + self.original.y1) * 0.5;
        let new_cx = (self.target.x0 + self.target.x1) * 0.5;
        let new_cy = (self.target.y0 + self.target.y1) * 0.5;
        let turns = self.quarter_turns % 4;
        let (pre_w, pre_h, rot) = match turns {
            0 => (new_w, new_h, Matrix::IDENTITY),
            1 => (new_h, new_w, Matrix::new(0.0, -1.0, 1.0, 0.0, 0.0, 0.0)),
            2 => (new_w, new_h, Matrix::new(-1.0, 0.0, 0.0, -1.0, 0.0, 0.0)),
            _ => (new_h, new_w, Matrix::new(0.0, 1.0, -1.0, 0.0, 0.0, 0.0)),
        };
        let flip = Matrix::new(
            if self.flip_x { -1.0 } else { 1.0 },
            0.0,
            0.0,
            if self.flip_y { -1.0 } else { 1.0 },
            0.0,
            0.0,
        );
        let scale = Matrix::new(pre_w / orig_w, 0.0, 0.0, pre_h / orig_h, 0.0, 0.0);
        Some(
            Matrix::translate(new_cx, new_cy)
                .mul(flip)
                .mul(rot)
                .mul(scale)
                .mul(Matrix::translate(-orig_cx, -orig_cy)),
        )
    }

    fn matches(self, drawn: UserRect) -> bool {
        let tol = 3.5_f32;
        (drawn.x0 - self.original.x0).abs() <= tol
            && (drawn.y0 - self.original.y0).abs() <= tol
            && (drawn.x1 - self.original.x1).abs() <= tol
            && (drawn.y1 - self.original.y1).abs() <= tol
    }
}

/// Mueve, redimensiona o rota sin pérdida imágenes `XObject` envolviendo su `Do` en `q [L] cm Do Q`.
/// No borra texto ni vectores solapados y conserva los bytes JPEG/SMask originales.
pub(crate) fn transform_page_images(
    doc: &mut Document,
    page_id: ObjectId,
    page: usize,
    transforms: &mut [ImageTransform<'_>],
    target: &Path,
) -> Result<usize, PdfEditError> {
    if transforms.is_empty() {
        return Ok(0);
    }
    let raw = doc
        .get_page_content(page_id)
        .map_err(|detail| PdfEditError::ContentDecode { page, detail })?;
    let mut visited = vec![page_id];
    let owners = vec![page_id];
    let (encoded, changed) = transform_images_stream(
        doc,
        &raw,
        StreamPass {
            owners: &owners,
            initial_ctm: Matrix::IDENTITY,
            page,
            target,
            depth: 0,
            visited: &mut visited,
        },
        transforms,
    )?;
    if changed {
        let content_id = doc.add_object(Stream::new(Dictionary::new(), encoded));
        replace_page_contents(doc, page_id, content_id, target)?;
    }
    Ok(transforms.iter().filter(|t| t.matched).count())
}

fn transform_images_stream(
    doc: &mut Document,
    raw: &[u8],
    pass: StreamPass<'_>,
    transforms: &mut [ImageTransform<'_>],
) -> Result<(Vec<u8>, bool), PdfEditError> {
    let StreamPass {
        owners,
        initial_ctm,
        page,
        target,
        depth,
        visited,
    } = pass;
    let mut content =
        Content::decode(raw).map_err(|detail| PdfEditError::ContentDecode { page, detail })?;
    let mut output = Vec::with_capacity(content.operations.len());
    let mut xobjects: HashMap<Vec<u8>, XObjectInfo> = HashMap::new();
    let mut graphics_stack: Vec<Matrix> = Vec::new();
    let mut ctm = initial_ctm;
    let mut changed = false;

    for operation in std::mem::take(&mut content.operations) {
        match operation.operator.as_str() {
            "q" => {
                graphics_stack.push(ctm);
                output.push(operation);
            }
            "Q" => {
                if let Some(prev) = graphics_stack.pop() {
                    ctm = prev;
                }
                output.push(operation);
            }
            "cm" => {
                if let Some(matrix) = matrix_operands(&operation.operands, 6) {
                    ctm = ctm.mul(matrix);
                }
                output.push(operation);
            }
            "Do" => {
                let Some(name) = operation
                    .operands
                    .first()
                    .and_then(|object| object.as_name().ok())
                    .map(<[u8]>::to_vec)
                else {
                    output.push(operation);
                    continue;
                };
                if !xobjects.contains_key(&name) {
                    let info = resolve_resource_stack(doc, owners, b"XObject", &name)
                        .map_or_else(XObjectInfo::other, |(dict, id)| {
                            XObjectInfo::from_dict(&dict, id)
                        });
                    xobjects.insert(name.clone(), info);
                }
                match &xobjects[&name] {
                    XObjectInfo::Image { .. } => {
                        let drawn = ctm.bounds(0.0, 0.0, 1.0, 1.0);
                        let hit = transforms
                            .iter_mut()
                            .find(|t| !t.matched && t.matches(drawn));
                        if let Some(transform) = hit
                            && let Some(user_m) = transform.user_matrix()
                            && let Some(ctm_inv) = ctm.inverse()
                        {
                            let local = ctm_inv.mul(user_m).mul(ctm);
                            let draw_op = if let Some(repl) = transform.replacement {
                                let new_obj = super::add_image_xobject(
                                    doc,
                                    &repl.pixels,
                                    repl.pixel_width,
                                    repl.pixel_height,
                                )?;
                                let owner_id = owners.last().copied().unwrap_or((0, 0));
                                let new_name = register_xobject_on_owner(doc, owner_id, new_obj)?;
                                Operation::new("Do", vec![Object::Name(new_name)])
                            } else {
                                operation
                            };
                            transform.matched = true;
                            changed = true;
                            output.push(Operation::new("q", vec![]));
                            output.push(Operation::new(
                                "cm",
                                vec![
                                    local.a.into(),
                                    local.b.into(),
                                    local.c.into(),
                                    local.d.into(),
                                    local.e.into(),
                                    local.f.into(),
                                ],
                            ));
                            output.push(draw_op);
                            output.push(Operation::new("Q", vec![]));
                        } else {
                            output.push(operation);
                        }
                    }
                    XObjectInfo::Form { id, bbox, matrix } => {
                        let form_ctm = ctm.mul(*matrix);
                        let drawn = form_ctm.bounds(bbox.x0, bbox.y0, bbox.x1, bbox.y1);
                        let relevant = transforms
                            .iter()
                            .any(|t| !t.matched && t.original.intersects(drawn));
                        if relevant
                            && depth < MAX_FORM_DEPTH
                            && let Some(form_id) = *id
                            && !visited.contains(&form_id)
                            && let Ok(stream) = doc.get_object(form_id).and_then(Object::as_stream)
                            && let Ok(form_raw) = stream.decompressed_content()
                        {
                            let mut child_owners = owners.to_vec();
                            child_owners.push(form_id);
                            visited.push(form_id);
                            let (next_raw, form_changed) = transform_images_stream(
                                doc,
                                &form_raw,
                                StreamPass {
                                    owners: &child_owners,
                                    initial_ctm: form_ctm,
                                    page,
                                    target,
                                    depth: depth + 1,
                                    visited,
                                },
                                transforms,
                            )?;
                            visited.pop();
                            if form_changed
                                && let Ok(stream_mut) =
                                    doc.get_object_mut(form_id).and_then(Object::as_stream_mut)
                            {
                                stream_mut.set_plain_content(next_raw);
                                let _ = stream_mut.compress();
                            }
                        }
                        output.push(operation);
                    }
                    XObjectInfo::Other(_) => output.push(operation),
                }
            }
            _ => output.push(operation),
        }
    }

    let encoded = Content { operations: output }
        .encode()
        .map_err(|detail| PdfEditError::Save {
            path: target.to_path_buf(),
            detail,
        })?;
    Ok((encoded, changed))
}

/// Registra un `XObject` recién creado bajo un nombre único en `/Resources /XObject` de `owner_id`.
fn register_xobject_on_owner(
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

/// Reescribe el contenido de `page_id` (y de sus `Form XObjects` afectados)
/// eliminando todo lo que toque `rects`.
pub(crate) fn redact_page(
    doc: &mut Document,
    page_id: ObjectId,
    page: usize,
    rects: &[UserRect],
    target: &Path,
) -> Result<RedactionStats, PdfEditError> {
    if rects.is_empty() {
        return Ok(RedactionStats::default());
    }

    let raw = doc
        .get_page_content(page_id)
        .map_err(|detail| PdfEditError::ContentDecode { page, detail })?;
    let mut visited = vec![page_id];
    let owners = vec![page_id];
    let mut stats = RedactionStats::default();
    let mut images_to_blank = Vec::new();
    let encoded = redact_stream(
        doc,
        &raw,
        StreamPass {
            owners: &owners,
            initial_ctm: Matrix::IDENTITY,
            page,
            target,
            depth: 0,
            visited: &mut visited,
        },
        rects,
        &mut stats,
        &mut images_to_blank,
    )?;

    let content_id = doc.add_object(Stream::new(Dictionary::new(), encoded));
    replace_page_contents(doc, page_id, content_id, target)?;
    stats.annotations_removed = remove_annotations(doc, page_id, rects, page)?;
    for id in images_to_blank {
        blank_image(doc, id, target)?;
    }
    // El guardado es completo: quitar los objetos huérfanos elimina revisiones
    // incrementales y streams antiguos que ya no deben quedar en la copia.
    doc.prune_objects();
    Ok(stats)
}

fn redact_stream(
    doc: &mut Document,
    raw: &[u8],
    pass: StreamPass<'_>,
    rects: &[UserRect],
    stats: &mut RedactionStats,
    images_to_blank: &mut Vec<ObjectId>,
) -> Result<Vec<u8>, PdfEditError> {
    let StreamPass {
        owners,
        initial_ctm,
        page,
        target,
        depth,
        visited,
    } = pass;
    let mut content =
        Content::decode(raw).map_err(|detail| PdfEditError::ContentDecode { page, detail })?;
    let unknown_font = FontInfo::unknown();
    let mut output = Vec::with_capacity(content.operations.len());
    let mut fonts: HashMap<Vec<u8>, FontInfo> = HashMap::new();
    let mut xobjects: HashMap<Vec<u8>, XObjectInfo> = HashMap::new();
    let mut graphics_stack: Vec<Matrix> = Vec::new();
    let mut ctm = initial_ctm;
    let mut text = TextState::default();

    for mut operation in std::mem::take(&mut content.operations) {
        let page_error = |detail: String| PdfEditError::UnsupportedRedaction { page, detail };
        match operation.operator.as_str() {
            "q" => {
                graphics_stack.push(ctm);
                output.push(operation);
            }
            "Q" => {
                if let Some(previous) = graphics_stack.pop() {
                    ctm = previous;
                }
                output.push(operation);
            }
            "cm" => {
                if let Some(matrix) = matrix_operands(&operation.operands, 6) {
                    ctm = ctm.mul(matrix);
                }
                output.push(operation);
            }
            "BT" => {
                // Según PDF 1.7 §9.3.1, BT solo reinicia Tm y Tlm; conserva fuente y espaciado.
                text.matrix = Matrix::IDENTITY;
                text.line_matrix = Matrix::IDENTITY;
                output.push(operation);
            }
            "Tf" => {
                if let Some(name) = operation
                    .operands
                    .first()
                    .and_then(|object| object.as_name().ok())
                {
                    let key = name.to_vec();
                    if !fonts.contains_key(&key) {
                        let info = resolve_resource_stack(doc, owners, b"Font", name)
                            .map_or_else(FontInfo::unknown, |(dict, _)| {
                                FontInfo::from_dict(doc, &dict)
                            });
                        fonts.insert(key.clone(), info);
                    }
                    if fonts.get(&key).is_some_and(FontInfo::is_type3) {
                        return Err(page_error(
                            "la fuente Type3 tiene procedimientos de glifo; usa una fuente normal"
                                .to_owned(),
                        ));
                    }
                    text.font = Some(key);
                }
                if let Some(size) = operation
                    .operands
                    .get(1)
                    .and_then(|object| object.as_float().ok())
                {
                    text.size = size;
                }
                output.push(operation);
            }
            "Td" => {
                let tx = operand_or(&operation.operands, 0, 0.0);
                let ty = operand_or(&operation.operands, 1, 0.0);
                text.line_matrix = text.line_matrix.mul(Matrix::translate(tx, ty));
                text.matrix = text.line_matrix;
                output.push(operation);
            }
            "TD" => {
                let tx = operand_or(&operation.operands, 0, 0.0);
                let ty = operand_or(&operation.operands, 1, 0.0);
                text.leading = -ty;
                text.line_matrix = text.line_matrix.mul(Matrix::translate(tx, ty));
                text.matrix = text.line_matrix;
                output.push(operation);
            }
            "Tm" => {
                if let Some(matrix) = matrix_operands(&operation.operands, 6) {
                    text.matrix = matrix;
                    text.line_matrix = matrix;
                }
                output.push(operation);
            }
            "T*" => {
                text.line_matrix = text.line_matrix.mul(Matrix::translate(0.0, -text.leading));
                text.matrix = text.line_matrix;
                output.push(operation);
            }
            "Tc" => {
                text.char_spacing = operand_or(&operation.operands, 0, text.char_spacing);
                output.push(operation);
            }
            "Tw" => {
                text.word_spacing = operand_or(&operation.operands, 0, text.word_spacing);
                output.push(operation);
            }
            "Tz" => {
                text.h_scale = operand_or(&operation.operands, 0, text.h_scale * 100.0) / 100.0;
                output.push(operation);
            }
            "TL" => {
                text.leading = operand_or(&operation.operands, 0, text.leading);
                output.push(operation);
            }
            "Ts" => {
                text.rise = operand_or(&operation.operands, 0, text.rise);
                output.push(operation);
            }
            "Tj" | "TJ" | "'" | "\"" => {
                let tokens = text_tokens(&operation.operands, page)?;
                let font = text
                    .font
                    .as_deref()
                    .and_then(|name| fonts.get(name))
                    .unwrap_or(&unknown_font);
                match rewrite_text(&operation, &tokens, &text, ctm, font, rects) {
                    Ok(Some(rewritten)) => output.push(rewritten),
                    Ok(None) => stats.text_operators_removed += 1,
                    Err(detail) => return Err(page_error(detail)),
                }
            }
            "Do" => {
                let Some(name) = operation
                    .operands
                    .first()
                    .and_then(|object| object.as_name().ok())
                    .map(<[u8]>::to_vec)
                else {
                    output.push(operation);
                    continue;
                };
                if !xobjects.contains_key(&name) {
                    let info = resolve_resource_stack(doc, owners, b"XObject", &name)
                        .map_or_else(XObjectInfo::other, |(dict, id)| {
                            XObjectInfo::from_dict(&dict, id)
                        });
                    xobjects.insert(name.clone(), info);
                }
                match &xobjects[&name] {
                    XObjectInfo::Image { id } => {
                        let drawn = ctm.bounds(0.0, 0.0, 1.0, 1.0);
                        if rects.iter().any(|rect| rect.intersects(drawn)) {
                            if rects
                                .iter()
                                .any(|rect| rect.contains_with_tolerance(drawn, 0.75))
                            {
                                images_to_blank.push(*id);
                                stats.images_removed += 1;
                            } else {
                                return Err(page_error(
                                    "hay una imagen parcialmente cubierta; amplía el área de redacción"
                                        .to_owned(),
                                ));
                            }
                        } else {
                            output.push(operation);
                        }
                    }
                    XObjectInfo::Form { id, bbox, matrix } => {
                        let form_ctm = ctm.mul(*matrix);
                        let drawn = form_ctm.bounds(bbox.x0, bbox.y0, bbox.x1, bbox.y1);
                        if !rects.iter().any(|rect| rect.intersects(drawn)) {
                            output.push(operation);
                            continue;
                        }
                        let Some(form_id) = *id else {
                            return Err(page_error(
                                "hay un Form XObject en línea no editable bajo el área".to_owned(),
                            ));
                        };
                        if depth >= MAX_FORM_DEPTH || visited.contains(&form_id) {
                            return Err(page_error(
                                "hay un Form XObject anidado o cíclico bajo el área".to_owned(),
                            ));
                        }
                        let Some(form_bytes) = read_form_stream_bytes(doc, form_id) else {
                            return Err(page_error(
                                "no se pudo leer el contenido del Form XObject".to_owned(),
                            ));
                        };
                        let active_form_id = clone_form_if_shared(doc, owners, &name, form_id);
                        visited.push(form_id);
                        let mut child_owners = Vec::with_capacity(owners.len() + 1);
                        child_owners.push(active_form_id);
                        child_owners.extend_from_slice(owners);
                        let updated = redact_stream(
                            doc,
                            &form_bytes,
                            StreamPass {
                                owners: &child_owners,
                                initial_ctm: form_ctm,
                                page,
                                target,
                                depth: depth + 1,
                                visited,
                            },
                            rects,
                            stats,
                            images_to_blank,
                        )?;
                        visited.pop();
                        write_form_stream_bytes(doc, active_form_id, updated, target)?;
                        operation.operands = vec![Object::Name(name)];
                        output.push(operation);
                    }
                    XObjectInfo::Other(bbox) => {
                        let drawn = ctm.bounds(bbox.x0, bbox.y0, bbox.x1, bbox.y1);
                        if rects.iter().any(|rect| rect.intersects(drawn)) {
                            return Err(page_error(
                                "hay un XObject no editable bajo el área; no se puede redactar con seguridad"
                                    .to_owned(),
                            ));
                        }
                        output.push(operation);
                    }
                }
            }
            "BI" => {
                return Err(page_error(
                    "la página usa imágenes en línea (BI); no se pueden redactar con seguridad"
                        .to_owned(),
                ));
            }
            _ => output.push(operation),
        }
    }

    content.operations = output;
    content.encode().map_err(|detail| PdfEditError::Save {
        path: target.to_path_buf(),
        detail,
    })
}

/// Reescribe operadores `Tj`/`TJ` de `page_id` (y de sus `Form XObjects` afectados)
/// reemplazando texto nativo sin añadir capas, preservando `TJ`/*kerning* y
/// soportando coincidencias multi-operador y fuentes con `/Differences` o `/ToUnicode`.
pub(crate) fn replace_page_text(
    doc: &mut Document,
    page_id: ObjectId,
    page: usize,
    replacements: &[TextReplacement],
    target: &Path,
) -> Result<usize, PdfEditError> {
    if replacements.is_empty() {
        return Ok(0);
    }

    let raw = doc
        .get_page_content(page_id)
        .map_err(|detail| PdfEditError::ContentDecode { page, detail })?;
    let mut applied = vec![false; replacements.len()];
    let mut visited = vec![page_id];
    let owners = vec![page_id];
    let (encoded, changed) = replace_stream_text(
        doc,
        &raw,
        StreamPass {
            owners: &owners,
            initial_ctm: Matrix::IDENTITY,
            page,
            target,
            depth: 0,
            visited: &mut visited,
        },
        replacements,
        &mut applied,
    )?;

    let applied_count = applied.iter().filter(|&&done| done).count();
    if applied_count < replacements.len() {
        return Err(PdfEditError::UnsupportedTextEdit {
            page,
            detail: "no se encontró un tramo de texto compatible (puede cruzar cambios de estado complejos o usar una codificación no editable)".to_owned(),
        });
    }

    if changed {
        let content_id = doc.add_object(Stream::new(Dictionary::new(), encoded));
        replace_page_contents(doc, page_id, content_id, target)?;
    }
    // Elimina streams huérfanos para no dejar restos del texto reemplazado ni clones sin usar.
    doc.prune_objects();
    Ok(applied_count)
}

/// Información precomputada de un operador de texto dentro de un stream.
struct TextOpRecord {
    op_index: usize,
    operator: String,
    tokens: Vec<Token>,
    bounds: UserRect,
    font_key: Option<Vec<u8>>,
    font_size: f32,
    baseline_y: f32,
    group_id: usize,
    modified: bool,
}

fn replace_stream_text(
    doc: &mut Document,
    raw: &[u8],
    pass: StreamPass<'_>,
    replacements: &[TextReplacement],
    applied: &mut [bool],
) -> Result<(Vec<u8>, bool), PdfEditError> {
    let StreamPass {
        owners,
        initial_ctm,
        page,
        target,
        depth,
        visited,
    } = pass;
    let mut content =
        Content::decode(raw).map_err(|detail| PdfEditError::ContentDecode { page, detail })?;
    let unknown_font = FontInfo::unknown();
    let mut fonts: HashMap<Vec<u8>, FontInfo> = HashMap::new();
    let mut xobjects: HashMap<Vec<u8>, XObjectInfo> = HashMap::new();
    let mut graphics_stack: Vec<Matrix> = Vec::new();
    let mut ctm = initial_ctm;
    let mut text = TextState::default();
    let mut group_id = 0_usize;
    let mut records: Vec<TextOpRecord> = Vec::new();
    let mut stream_changed = false;
    let edit_error = |detail: String| PdfEditError::UnsupportedTextEdit { page, detail };

    for (op_index, operation) in content.operations.iter().enumerate() {
        let operator = operation.operator.clone();
        match operator.as_str() {
            "q" => {
                graphics_stack.push(ctm);
                group_id += 1;
            }
            "Q" => {
                if let Some(previous) = graphics_stack.pop() {
                    ctm = previous;
                }
                group_id += 1;
            }
            "cm" => {
                if let Some(matrix) = matrix_operands(&operation.operands, 6) {
                    ctm = ctm.mul(matrix);
                }
                group_id += 1;
            }
            "BT" => {
                text = TextState::default();
                group_id += 1;
            }
            "ET" => {
                group_id += 1;
            }
            "Tf" => {
                if let Some(name) = operation
                    .operands
                    .first()
                    .and_then(|object| object.as_name().ok())
                {
                    let key = name.to_vec();
                    if !fonts.contains_key(&key) {
                        let info = resolve_resource_stack(doc, owners, b"Font", name)
                            .map_or_else(FontInfo::unknown, |(dict, _)| {
                                FontInfo::from_dict(doc, &dict)
                            });
                        fonts.insert(key.clone(), info);
                    }
                    text.font = Some(key);
                }
                if let Some(size) = operation
                    .operands
                    .get(1)
                    .and_then(|object| object.as_float().ok())
                {
                    text.size = size;
                }
            }
            "Td" => {
                let tx = operand_or(&operation.operands, 0, 0.0);
                let ty = operand_or(&operation.operands, 1, 0.0);
                text.matrix = text.matrix.mul(Matrix::translate(tx, ty));
            }
            "TD" => {
                let tx = operand_or(&operation.operands, 0, 0.0);
                let ty = operand_or(&operation.operands, 1, 0.0);
                text.leading = -ty;
                text.matrix = text.matrix.mul(Matrix::translate(tx, ty));
            }
            "Tm" => {
                if let Some(matrix) = matrix_operands(&operation.operands, 6) {
                    text.matrix = matrix;
                }
            }
            "T*" => {
                text.matrix = text.matrix.mul(Matrix::translate(0.0, -text.leading));
            }
            "Tc" => {
                text.char_spacing = operand_or(&operation.operands, 0, text.char_spacing);
            }
            "Tw" => {
                text.word_spacing = operand_or(&operation.operands, 0, text.word_spacing);
            }
            "Tz" => {
                text.h_scale = operand_or(&operation.operands, 0, text.h_scale * 100.0) / 100.0;
            }
            "TL" => {
                text.leading = operand_or(&operation.operands, 0, text.leading);
            }
            "Ts" => {
                text.rise = operand_or(&operation.operands, 0, text.rise);
            }
            "Tj" | "TJ" | "'" | "\"" => {
                let tokens = text_tokens(&operation.operands, page)?;
                let font = text
                    .font
                    .as_deref()
                    .and_then(|name| fonts.get(name))
                    .unwrap_or(&unknown_font);
                if let Some(bounds) = operator_bounds(&tokens, &text, ctm, font) {
                    let (_, baseline_y) = ctm.mul(text.matrix).apply(0.0, text.rise);
                    records.push(TextOpRecord {
                        op_index,
                        operator,
                        tokens,
                        bounds,
                        font_key: text.font.clone(),
                        font_size: text.size.abs().max(1.0),
                        baseline_y,
                        group_id,
                        modified: false,
                    });
                }
            }
            "Do" => {
                group_id += 1;
                let Some(name) = operation
                    .operands
                    .first()
                    .and_then(|object| object.as_name().ok())
                    .map(<[u8]>::to_vec)
                else {
                    continue;
                };
                if !xobjects.contains_key(&name) {
                    let info = resolve_resource_stack(doc, owners, b"XObject", &name)
                        .map_or_else(XObjectInfo::other, |(dict, id)| {
                            XObjectInfo::from_dict(&dict, id)
                        });
                    xobjects.insert(name.clone(), info);
                }
                if let XObjectInfo::Form { id, bbox, matrix } = &xobjects[&name] {
                    let form_ctm = ctm.mul(*matrix);
                    let drawn = form_ctm.bounds(bbox.x0, bbox.y0, bbox.x1, bbox.y1);
                    let has_pending = replacements
                        .iter()
                        .enumerate()
                        .any(|(idx, rep)| !applied[idx] && rep.rect.intersects(drawn));
                    if !has_pending {
                        continue;
                    }
                    let Some(form_id) = *id else {
                        continue;
                    };
                    if depth >= MAX_FORM_DEPTH || visited.contains(&form_id) {
                        return Err(edit_error(
                            "el Form XObject está demasiado anidado o es cíclico".to_owned(),
                        ));
                    }
                    let Some(form_bytes) = read_form_stream_bytes(doc, form_id) else {
                        return Err(edit_error(
                            "no se pudo decodificar el stream del Form XObject".to_owned(),
                        ));
                    };
                    let before_applied: Vec<bool> = applied.to_vec();
                    let active_form_id = clone_form_if_shared(doc, owners, &name, form_id);
                    visited.push(form_id);
                    let mut child_owners = Vec::with_capacity(owners.len() + 1);
                    child_owners.push(active_form_id);
                    child_owners.extend_from_slice(owners);
                    let (updated, child_changed) = replace_stream_text(
                        doc,
                        &form_bytes,
                        StreamPass {
                            owners: &child_owners,
                            initial_ctm: form_ctm,
                            page,
                            target,
                            depth: depth + 1,
                            visited,
                        },
                        replacements,
                        applied,
                    )?;
                    visited.pop();
                    if child_changed && *applied != before_applied {
                        write_form_stream_bytes(doc, active_form_id, updated, target)?;
                    }
                }
            }
            _ => {}
        }
    }

    // Pasada 1: coincidencias dentro de un solo operador (permite múltiples ediciones en el mismo Tj/TJ).
    let mut deferred_error: Option<String> = None;
    for rec in &mut records {
        let font = rec
            .font_key
            .as_deref()
            .and_then(|name| fonts.get(name))
            .unwrap_or(&unknown_font);

        for (idx, rep) in replacements.iter().enumerate() {
            if applied[idx] || !rep.rect.intersects(rec.bounds) {
                continue;
            }
            if let Err(reason) = font.can_replace_natively() {
                deferred_error = Some(reason.to_owned());
                continue;
            }
            let needle = rep.original.trim();
            if needle.is_empty() {
                continue;
            }
            match replace_in_tokens(&mut rec.tokens, needle, &rep.replacement, &font.encoding) {
                Ok(true) => {
                    applied[idx] = true;
                    rec.modified = true;
                    stream_changed = true;
                }
                Ok(false) => {}
                Err(reason) => {
                    deferred_error = Some(reason);
                }
            }
        }
    }

    // Pasada 2: coincidencias que cruzan varios operadores consecutivos en la misma línea lógica.
    for (idx, rep) in replacements.iter().enumerate() {
        if applied[idx] {
            continue;
        }
        let needle = rep.original.trim();
        if needle.is_empty() {
            continue;
        }
        let mut run_start = 0_usize;
        while run_start < records.len() && !applied[idx] {
            let mut run_end = run_start;
            let base_group = records[run_start].group_id;
            let base_y = records[run_start].baseline_y;
            let base_size = records[run_start].font_size;
            let mut run_bounds = records[run_start].bounds;

            while run_end + 1 < records.len() {
                let next = &records[run_end + 1];
                let same_line = (next.baseline_y - base_y).abs() <= base_size * 0.5;
                if next.group_id != base_group || !same_line {
                    break;
                }
                run_bounds = run_bounds.union(next.bounds);
                run_end += 1;
            }

            if rep.rect.intersects(run_bounds) && run_end > run_start {
                match replace_across_records(
                    &mut records[run_start..=run_end],
                    needle,
                    &rep.replacement,
                    &fonts,
                    &unknown_font,
                ) {
                    Ok(true) => {
                        applied[idx] = true;
                        stream_changed = true;
                    }
                    Ok(false) => {}
                    Err(reason) => {
                        deferred_error = Some(reason);
                    }
                }
            }
            run_start = run_end + 1;
        }
    }

    // Si algún reemplazo pendiente encontró un error explícito de fuente/codificación, devolverlo.
    if replacements
        .iter()
        .enumerate()
        .any(|(idx, _)| !applied[idx])
        && let Some(reason) = deferred_error
    {
        return Err(edit_error(reason));
    }

    if stream_changed {
        for rec in records {
            if !rec.modified {
                continue;
            }
            let font = rec
                .font_key
                .as_deref()
                .and_then(|name| fonts.get(name))
                .unwrap_or(&unknown_font);
            let format = font.encoding.string_format();
            let op = &mut content.operations[rec.op_index];
            *op = rebuild_text_operation(&rec.operator, op, rec.tokens, format);
        }
    }

    let encoded = content.encode().map_err(|detail| PdfEditError::Save {
        path: target.to_path_buf(),
        detail,
    })?;
    Ok((encoded, stream_changed))
}

#[derive(Clone, Copy)]
struct TokenCharSpan {
    token_idx: usize,
    raw_start: usize,
    raw_end: usize,
    utf8_start: usize,
    utf8_end: usize,
}

fn build_decoded_view(tokens: &[Token], encoding: &FontEncoding) -> (String, Vec<TokenCharSpan>) {
    let mut text = String::new();
    let mut spans = Vec::new();
    for (token_idx, token) in tokens.iter().enumerate() {
        let Token::Text(bytes) = token else {
            continue;
        };
        let (chunk, raw_spans) = encoding.decode_bytes(bytes);
        for (ch, (raw_start, raw_end)) in chunk.chars().zip(raw_spans) {
            let utf8_start = text.len();
            text.push(ch);
            let utf8_end = text.len();
            spans.push(TokenCharSpan {
                token_idx,
                raw_start,
                raw_end,
                utf8_start,
                utf8_end,
            });
        }
    }
    (text, spans)
}

/// Reemplaza `needle` dentro de `tokens` preservando los ajustes numéricos (`kerning`)
/// de `TJ` que queden fuera del tramo modificado.
fn replace_in_tokens(
    tokens: &mut Vec<Token>,
    needle: &str,
    replacement: &str,
    encoding: &FontEncoding,
) -> Result<bool, String> {
    let (decoded, spans) = build_decoded_view(tokens, encoding);
    let Some(match_start) = decoded.find(needle) else {
        return Ok(false);
    };
    let match_end = match_start + needle.len();
    let matching_spans: Vec<TokenCharSpan> = spans
        .into_iter()
        .filter(|span| span.utf8_start >= match_start && span.utf8_end <= match_end)
        .collect();
    let (Some(first), Some(last)) = (matching_spans.first(), matching_spans.last()) else {
        return Ok(false);
    };

    let encoded_repl = encoding.encode_str(replacement)?;

    if first.token_idx == last.token_idx {
        if let Some(Token::Text(bytes)) = tokens.get_mut(first.token_idx) {
            bytes.splice(first.raw_start..last.raw_end, encoded_repl);
        }
        return Ok(true);
    }

    let first_idx = first.token_idx;
    let last_idx = last.token_idx;
    let prefix = match &tokens[first_idx] {
        Token::Text(bytes) => bytes[..first.raw_start].to_vec(),
        Token::Skip(_) => Vec::new(),
    };
    let suffix = match &tokens[last_idx] {
        Token::Text(bytes) => bytes[last.raw_end..].to_vec(),
        Token::Skip(_) => Vec::new(),
    };

    let mut merged = prefix;
    merged.extend_from_slice(&encoded_repl);
    merged.extend_from_slice(&suffix);
    let replacement_tokens = if merged.is_empty() {
        Vec::new()
    } else {
        vec![Token::Text(merged)]
    };

    // Conserva todos los tokens/kerning anteriores a `first_idx` y posteriores a `last_idx`.
    tokens.splice(first_idx..=last_idx, replacement_tokens);
    Ok(true)
}

#[derive(Clone, Copy)]
struct RunCharSpan {
    rec_idx: usize,
    token_idx: usize,
    raw_start: usize,
    raw_end: usize,
    utf8_start: usize,
    utf8_end: usize,
}

fn replace_across_records(
    records: &mut [TextOpRecord],
    needle: &str,
    replacement: &str,
    fonts: &HashMap<Vec<u8>, FontInfo>,
    unknown_font: &FontInfo,
) -> Result<bool, String> {
    let mut combined = String::new();
    let mut spans: Vec<RunCharSpan> = Vec::new();
    let mut prev_x1: Option<f32> = None;

    for (rec_idx, rec) in records.iter().enumerate() {
        let font = rec
            .font_key
            .as_deref()
            .and_then(|name| fonts.get(name))
            .unwrap_or(unknown_font);
        let (chunk, chunk_spans) = build_decoded_view(&rec.tokens, &font.encoding);

        // Si hay separación horizontal apreciable entre dos operadores sin espacio
        // explícito, insertamos un espacio lógico para poder casar frases enteras.
        if let Some(x1) = prev_x1 {
            let gap = rec.bounds.x0 - x1;
            let has_space = combined.ends_with(' ') || chunk.starts_with(' ') || chunk.is_empty();
            if !has_space && gap >= rec.font_size * 0.15 {
                combined.push(' ');
            }
        }
        prev_x1 = Some(rec.bounds.x1);

        let base_utf8 = combined.len();
        combined.push_str(&chunk);
        for span in chunk_spans {
            spans.push(RunCharSpan {
                rec_idx,
                token_idx: span.token_idx,
                raw_start: span.raw_start,
                raw_end: span.raw_end,
                utf8_start: base_utf8 + span.utf8_start,
                utf8_end: base_utf8 + span.utf8_end,
            });
        }
    }

    let Some(match_start) = combined.find(needle) else {
        return Ok(false);
    };
    let match_end = match_start + needle.len();
    let matched: Vec<RunCharSpan> = spans
        .into_iter()
        .filter(|span| span.utf8_start >= match_start && span.utf8_end <= match_end)
        .collect();
    let (Some(first), Some(last)) = (matched.first(), matched.last()) else {
        return Ok(false);
    };
    if first.rec_idx == last.rec_idx {
        return Ok(false);
    }

    let first_font = records[first.rec_idx]
        .font_key
        .as_deref()
        .and_then(|name| fonts.get(name))
        .unwrap_or(unknown_font);
    first_font.can_replace_natively()?;
    let encoded_repl = first_font.encoding.encode_str(replacement)?;

    // Operador inicial: conservar prefijo antes del match y añadir el reemplazo.
    {
        let rec = &mut records[first.rec_idx];
        let prefix = match &rec.tokens[first.token_idx] {
            Token::Text(bytes) => bytes[..first.raw_start].to_vec(),
            Token::Skip(_) => Vec::new(),
        };
        let mut head = prefix;
        head.extend_from_slice(&encoded_repl);
        rec.tokens
            .splice(first.token_idx.., std::iter::once(Token::Text(head)));
        rec.modified = true;
    }

    // Operadores intermedios: vaciar sus cadenas manteniendo la posición del stream.
    for rec in &mut records[first.rec_idx + 1..last.rec_idx] {
        rec.tokens = vec![Token::Text(Vec::new())];
        rec.modified = true;
    }

    // Operador final: conservar todo lo que sigue después del match (y su kerning).
    {
        let rec = &mut records[last.rec_idx];
        let suffix = match &rec.tokens[last.token_idx] {
            Token::Text(bytes) => bytes[last.raw_end..].to_vec(),
            Token::Skip(_) => Vec::new(),
        };
        let mut tail = Vec::new();
        if !suffix.is_empty() {
            tail.push(Token::Text(suffix));
        }
        rec.tokens.splice(..=last.token_idx, tail);
        rec.modified = true;
    }

    Ok(true)
}

fn rebuild_text_operation(
    operator: &str,
    original: &Operation,
    tokens: Vec<Token>,
    format: StringFormat,
) -> Operation {
    let collapse_bytes = |items: &[Token]| -> Vec<u8> {
        let mut out = Vec::new();
        for item in items {
            if let Token::Text(bytes) = item {
                out.extend_from_slice(bytes);
            }
        }
        out
    };

    match operator {
        "TJ" => {
            if tokens.is_empty() {
                return Operation::new(
                    "TJ",
                    vec![Object::Array(vec![Object::String(Vec::new(), format)])],
                );
            }
            let operands = tokens
                .into_iter()
                .map(|token| match token {
                    Token::Text(bytes) => Object::String(bytes, format),
                    Token::Skip(value) => Object::Real(value),
                })
                .collect();
            Operation::new("TJ", vec![Object::Array(operands)])
        }
        "'" => Operation::new("'", vec![Object::String(collapse_bytes(&tokens), format)]),
        "\"" => {
            let mut operands = original.operands.clone();
            if operands.len() >= 3 {
                operands[2] = Object::String(collapse_bytes(&tokens), format);
            }
            Operation::new("\"", operands)
        }
        _ => Operation::new("Tj", vec![Object::String(collapse_bytes(&tokens), format)]),
    }
}

fn operator_bounds(
    tokens: &[Token],
    text: &TextState,
    ctm: Matrix,
    font: &FontInfo,
) -> Option<UserRect> {
    let size = text.size.abs();
    let scale = Matrix::new(size * text.h_scale, 0.0, 0.0, size, 0.0, text.rise);
    let render = ctm.mul(text.matrix.mul(scale));
    let (char_units, word_units) = if size > 0.0 {
        (text.char_spacing / size, text.word_spacing / size)
    } else {
        (0.0, 0.0)
    };
    let step = font.encoding.code_len().max(1);

    let mut pen = 0.0_f32;
    let mut bounds: Option<UserRect> = None;
    for token in tokens {
        match token {
            Token::Text(data) => {
                let mut offset = 0_usize;
                while offset + step <= data.len() {
                    let code = &data[offset..offset + step];
                    let width = font.glyph_advance(code);
                    let is_space = step == 1 && code[0] == b' ';
                    let advance = width + char_units + if is_space { word_units } else { 0.0 };
                    let glyph = render.bounds(pen, -0.2, pen + advance, 0.8);
                    bounds = Some(match bounds {
                        Some(acc) => acc.union(glyph),
                        None => glyph,
                    });
                    pen += advance;
                    offset += step;
                }
            }
            Token::Skip(value) => pen += -*value / 1000.0,
        }
    }
    bounds
}

#[derive(Clone, Copy)]
enum XObjectInfo {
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
    fn other() -> Self {
        Self::Other(unit_rect())
    }

    fn from_dict(dict: &Dictionary, id: Option<ObjectId>) -> Self {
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

fn read_form_stream_bytes(doc: &Document, form_id: ObjectId) -> Option<Vec<u8>> {
    let stream = doc.get_object(form_id).ok()?.as_stream().ok()?;
    stream
        .decompressed_content()
        .ok()
        .or_else(|| Some(stream.content.clone()))
}

fn write_form_stream_bytes(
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
fn clone_form_if_shared(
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

fn operand_or(operands: &[Object], index: usize, fallback: f32) -> f32 {
    operands
        .get(index)
        .and_then(|object| object.as_float().ok())
        .unwrap_or(fallback)
}

fn matrix_operands(operands: &[Object], expected: usize) -> Option<Matrix> {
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

fn array_at<'a>(doc: &'a Document, dict: &'a Dictionary, key: &[u8]) -> Option<&'a [Object]> {
    match dict.get(key).ok()? {
        Object::Array(items) => Some(items.as_slice()),
        Object::Reference(id) => doc.get_object(*id).ok()?.as_array().ok().map(Vec::as_slice),
        _ => None,
    }
}

fn dict_at<'a>(doc: &'a Document, object: &'a Object) -> Option<&'a Dictionary> {
    match object {
        Object::Dictionary(dict) => Some(dict),
        Object::Reference(id) => doc.get_object(*id).ok()?.as_dict().ok(),
        _ => None,
    }
}

/// Busca un recurso recorriendo la pila de propietarios (Form -> ... -> Página) y ancestros `/Parent`.
fn resolve_resource_stack(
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
fn resolve_resource(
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

fn text_tokens(operands: &[Object], page: usize) -> Result<Vec<Token>, PdfEditError> {
    let Some(first) = operands.first() else {
        return Ok(Vec::new());
    };
    match first {
        Object::String(bytes, _) => Ok(vec![Token::Text(bytes.clone())]),
        Object::Array(items) => items
            .iter()
            .map(|item| match item {
                Object::String(bytes, _) => Ok(Token::Text(bytes.clone())),
                number => number
                    .as_float()
                    .map(Token::Skip)
                    .map_err(|detail| PdfEditError::ContentDecode { page, detail }),
            })
            .collect(),
        _ => Err(PdfEditError::UnsupportedRedaction {
            page,
            detail: "operador de texto con operandos no reconocidos".to_owned(),
        }),
    }
}

/// Devuelve `None` cuando el operador debe desaparecer por completo.
fn rewrite_text(
    original: &Operation,
    tokens: &[Token],
    text: &TextState,
    ctm: Matrix,
    font: &FontInfo,
    rects: &[UserRect],
) -> Result<Option<Operation>, String> {
    let size = text.size.abs();
    let scale = Matrix::new(size * text.h_scale, 0.0, 0.0, size, 0.0, text.rise);
    let render = ctm.mul(text.matrix.mul(scale));
    let (char_units, word_units) = if size > 0.0 {
        (text.char_spacing / size, text.word_spacing / size)
    } else {
        (0.0, 0.0)
    };

    if let FontKind::Type0 {
        has_descendant,
        is_vertical,
        ..
    } = &font.kind
    {
        if *is_vertical {
            return Err(
                "la fuente Type0/CID vertical no puede redactarse con seguridad".to_owned(),
            );
        }
        if !*has_descendant {
            return Err(
                "la fuente Type0/CID sin DescendantFonts no puede redactarse con seguridad"
                    .to_owned(),
            );
        }
        if font.encoding.code_len() != 2 {
            return Err(
                "la fuente Type0/CID con longitud de código distinta de 2 no puede redactarse con seguridad"
                    .to_owned(),
            );
        }
    }
    let mut pen = 0.0_f32;
    if !font.is_precise() && !font.is_type0() {
        // Sin métricas fiables se elimina el operador si su caja estimada toca el área.
        for token in tokens {
            match token {
                Token::Text(data) => {
                    for code in data {
                        let advance =
                            0.6 + char_units + if *code == b' ' { word_units } else { 0.0 };
                        let bounds = render.bounds(pen, -0.2, pen + advance * 1.25, 0.8);
                        if rects.iter().any(|rect| rect.intersects(bounds)) {
                            return Ok(None);
                        }
                        pen += advance;
                    }
                }
                Token::Skip(value) => pen += -*value / 1000.0,
            }
        }
        return Ok(Some(original.clone()));
    }

    let step = if font.is_type0() { 2 } else { 1 };
    let string_format = font.encoding.string_format();
    let mut output: Vec<Token> = Vec::new();
    let mut run: Vec<u8> = Vec::new();
    let mut skipped = 0.0_f32;
    let mut removed = 0_usize;
    let mut kept = 0_usize;

    for token in tokens {
        match token {
            Token::Text(data) => {
                if step == 2 && !data.len().is_multiple_of(2) {
                    return Err(
                        "cadena Type0/CID con número impar de bytes; se aborta la redacción"
                            .to_owned(),
                    );
                }
                let mut offset = 0_usize;
                while offset + step <= data.len() {
                    let code = &data[offset..offset + step];
                    let width = if step == 1 {
                        font.advance(code[0])
                            .ok_or_else(|| "ancho de glifo no disponible".to_owned())?
                    } else {
                        font.glyph_advance(code)
                    };
                    let is_space = step == 1 && code[0] == b' ';
                    let advance = width + char_units + if is_space { word_units } else { 0.0 };
                    let bounds = render.bounds(pen, -0.2, pen + advance, 0.8);
                    if rects.iter().any(|rect| rect.intersects(bounds)) {
                        removed += 1;
                        skipped += advance;
                        if !run.is_empty() {
                            output.push(Token::Text(std::mem::take(&mut run)));
                        }
                    } else {
                        if skipped != 0.0 {
                            output.push(Token::Skip(-skipped * 1000.0));
                            skipped = 0.0;
                        }
                        run.extend_from_slice(code);
                        kept += 1;
                    }
                    pen += advance;
                    offset += step;
                }
            }
            Token::Skip(value) => {
                pen += -*value / 1000.0;
                output.push(Token::Skip(*value));
            }
        }
    }
    if !run.is_empty() {
        output.push(Token::Text(run));
    }

    if removed == 0 {
        return Ok(Some(original.clone()));
    }
    if kept == 0 {
        return Ok(None);
    }

    let operands = output
        .into_iter()
        .map(|token| match token {
            Token::Text(bytes) => Object::String(bytes, string_format),
            Token::Skip(value) => Object::Real(value),
        })
        .collect();
    Ok(Some(Operation::new("TJ", vec![Object::Array(operands)])))
}

fn replace_page_contents(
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

fn remove_annotations(
    doc: &mut Document,
    page_id: ObjectId,
    rects: &[UserRect],
    page: usize,
) -> Result<usize, PdfEditError> {
    let annotations = {
        let page_dict = doc
            .get_object(page_id)
            .and_then(Object::as_dict)
            .map_err(|detail| PdfEditError::ContentDecode { page, detail })?;
        match page_dict.get(b"Annots") {
            Ok(Object::Array(items)) => items.clone(),
            Ok(Object::Reference(id)) => doc
                .get_object(*id)
                .and_then(Object::as_array)
                .map_err(|detail| PdfEditError::ContentDecode { page, detail })?
                .clone(),
            _ => return Ok(0),
        }
    };

    let mut kept = Vec::with_capacity(annotations.len());
    let mut removed = 0_usize;
    for annotation in annotations {
        let object = match &annotation {
            Object::Reference(id) => doc.get_object(*id).ok().and_then(|o| o.as_dict().ok()),
            Object::Dictionary(dict) => Some(dict),
            _ => None,
        };
        let Some(dict) = object else {
            kept.push(annotation);
            continue;
        };
        let Some(bounds) = annotation_bounds(dict) else {
            kept.push(annotation);
            continue;
        };
        if rects.iter().any(|rect| rect.intersects(bounds)) {
            let subtype = dict
                .get(b"Subtype")
                .and_then(Object::as_name)
                .unwrap_or_default();
            if subtype == b"Widget" {
                return Err(PdfEditError::UnsupportedRedaction {
                    page,
                    detail:
                        "el área toca un campo de formulario; no se puede redactar con seguridad"
                            .to_owned(),
                });
            }
            removed += 1;
        } else {
            kept.push(annotation);
        }
    }

    let page_dict = doc
        .get_object_mut(page_id)
        .and_then(Object::as_dict_mut)
        .map_err(|detail| PdfEditError::ContentDecode { page, detail })?;
    if kept.is_empty() {
        let _ = page_dict.remove(b"Annots");
    } else {
        page_dict.set("Annots", Object::Array(kept));
    }
    Ok(removed)
}

fn annotation_bounds(dict: &Dictionary) -> Option<UserRect> {
    let rect = dict.get(b"Rect").and_then(Object::as_array).ok()?;
    let value = |index: usize| rect.get(index).and_then(|object| object.as_float().ok());
    let (x0, y0, x1, y1) = (value(0)?, value(1)?, value(2)?, value(3)?);
    Some(UserRect {
        x0: x0.min(x1),
        y0: y0.min(y1),
        x1: x0.max(x1),
        y1: y0.max(y1),
    })
}

/// Sustituye una imagen por un píxel blanco en el mismo objeto.
///
/// Así desaparecen los datos originales aunque otras páginas compartan el XObject.
fn blank_image(doc: &mut Document, id: ObjectId, target: &Path) -> Result<(), PdfEditError> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matrix_composition_applies_rightmost_first() {
        let translate = Matrix::translate(10.0, 20.0);
        let scale = Matrix::new(2.0, 0.0, 0.0, 2.0, 0.0, 0.0);
        let combined = translate.mul(scale);
        assert_eq!(combined.apply(3.0, 4.0), (16.0, 28.0));
    }

    #[test]
    fn user_rect_containment_and_overlap() {
        let area = UserRect {
            x0: 10.0,
            y0: 10.0,
            x1: 30.0,
            y1: 20.0,
        };
        let inside = UserRect {
            x0: 12.0,
            y0: 12.0,
            x1: 18.0,
            y1: 16.0,
        };
        let outside = UserRect {
            x0: 31.0,
            y0: 12.0,
            x1: 40.0,
            y1: 16.0,
        };
        assert!(area.contains(inside));
        assert!(area.intersects(inside));
        assert!(!area.intersects(outside));
    }

    #[test]
    fn helvetica_advances_match_afm() {
        let font = FontInfo {
            kind: FontKind::Simple {
                widths: helvetica_widths(),
            },
            encoding: FontEncoding::winansi(),
            is_subset: false,
            is_bold: false,
            is_italic: false,
        };
        assert_eq!(font.advance(b'S'), Some(0.667));
        assert_eq!(font.advance(b'i'), Some(0.222));
        assert_eq!(font.advance(b' '), Some(0.278));
    }

    #[test]
    fn replace_in_tokens_preserves_tj_kerning_outside_match() {
        let mut tokens = vec![
            Token::Text(b"Hola".to_vec()),
            Token::Skip(-20.0),
            Token::Text(b" mun".to_vec()),
            Token::Skip(15.0),
            Token::Text(b"do!".to_vec()),
        ];
        let enc = FontEncoding::winansi();
        let changed = replace_in_tokens(&mut tokens, "mundo", "Woffices", &enc).expect("replace");
        assert!(changed);
        assert!(matches!(&tokens[0], Token::Text(b) if b == b"Hola"));
        assert!(matches!(&tokens[1], Token::Skip(v) if (*v + 20.0).abs() < 0.001));
        assert!(matches!(&tokens[2], Token::Text(b) if b == b" Woffices!"));
    }

    #[test]
    fn remove_text_for_textbox_handles_sequential_tj_indirect_widths_and_dominant_font() {
        let mut doc = Document::with_version("1.5");
        let widths_ref = doc.add_object(Object::Array(
            helvetica_widths()[32..127]
                .iter()
                .map(|w| Object::Real((*w * 1000.0).round()))
                .collect(),
        ));
        let bold_font = doc.add_object(Dictionary::from_iter([
            ("Type", Object::Name(b"Font".to_vec())),
            ("Subtype", Object::Name(b"Type1".to_vec())),
            ("BaseFont", Object::Name(b"Arial-BoldMT".to_vec())),
            ("FirstChar", Object::Integer(32)),
            ("LastChar", Object::Integer(126)),
            ("Widths", Object::Reference(widths_ref)),
        ]));
        let reg_font = doc.add_object(Dictionary::from_iter([
            ("Type", Object::Name(b"Font".to_vec())),
            ("Subtype", Object::Name(b"Type1".to_vec())),
            ("BaseFont", Object::Name(b"ArialMT".to_vec())),
            ("FirstChar", Object::Integer(32)),
            ("LastChar", Object::Integer(126)),
            ("Widths", Object::Reference(widths_ref)),
        ]));
        let resources = Dictionary::from_iter([(
            "Font",
            Object::Dictionary(Dictionary::from_iter([
                ("FB", Object::Reference(bold_font)),
                ("FR", Object::Reference(reg_font)),
            ])),
        )]);
        // Línea mixta: "Label: " (FB, 7 glifos) + "Cuerpo largo de texto real" (FR, 26 glifos)
        // emitidos como dos Tj consecutivos sin Td intermedio.
        let content_id = doc.add_object(Stream::new(
            Dictionary::new(),
            b"BT /FB 10 Tf 40 100 Td (Label: ) Tj /FR 10 Tf (Cuerpo largo de texto real) Tj ET"
                .to_vec(),
        ));
        let page_id = doc.add_object(Dictionary::from_iter([
            ("Type", Object::Name(b"Page".to_vec())),
            (
                "MediaBox",
                Object::Array(vec![0.into(), 0.into(), 400.into(), 200.into()]),
            ),
            ("Resources", Object::Dictionary(resources)),
            ("Contents", Object::Reference(content_id)),
        ]));
        let pages_id = doc.add_object(Dictionary::from_iter([
            ("Type", Object::Name(b"Pages".to_vec())),
            ("Kids", Object::Array(vec![Object::Reference(page_id)])),
            ("Count", Object::Integer(1)),
        ]));
        let catalog_id = doc.add_object(Dictionary::from_iter([
            ("Type", Object::Name(b"Catalog".to_vec())),
            ("Pages", Object::Reference(pages_id)),
        ]));
        doc.trailer.set("Root", Object::Reference(catalog_id));

        let line_rect = UserRect {
            x0: 40.0,
            y0: 96.0,
            x1: 215.0,
            y1: 112.0,
        };
        let meta = remove_text_for_textbox(&mut doc, page_id, 0, &[line_rect], Path::new("t.pdf"))
            .expect("remove text");
        let picked = meta[0].as_ref().expect("meta");
        assert_eq!(
            picked.font_name.as_deref(),
            Some(b"FR".as_slice()),
            "debe preferir la fuente mayoritaria del párrafo (FR) sobre la etiqueta inicial (FB)"
        );
        let raw = doc.get_page_content(page_id).expect("content");
        let text = String::from_utf8_lossy(&raw);
        assert!(
            !text.contains("texto real"),
            "no deben quedar glifos residuales: {text}"
        );
    }

    fn build_type0_font(
        doc: &mut Document,
        encoding_name: &[u8],
        indirect_w_subarray: bool,
    ) -> ObjectId {
        let w_entry = if indirect_w_subarray {
            let sub = doc.add_object(Object::Array(vec![500.into(), 700.into(), 600.into()]));
            Object::Array(vec![
                1.into(),
                Object::Reference(sub),
                10.into(),
                700.into(),
                400.into(),
            ])
        } else {
            Object::Array(vec![
                1.into(),
                Object::Array(vec![500.into(), 700.into(), 600.into()]),
                10.into(),
                700.into(),
                400.into(),
            ])
        };
        let desc = doc.add_object(Dictionary::from_iter([
            ("Type", Object::Name(b"Font".to_vec())),
            ("Subtype", Object::Name(b"CIDFontType2".to_vec())),
            ("BaseFont", Object::Name(b"ABCDEF+Roboto".to_vec())),
            ("DW", Object::Integer(1000)),
            ("W", w_entry),
        ]));
        doc.add_object(Dictionary::from_iter([
            ("Type", Object::Name(b"Font".to_vec())),
            ("Subtype", Object::Name(b"Type0".to_vec())),
            ("BaseFont", Object::Name(b"ABCDEF+Roboto".to_vec())),
            ("Encoding", Object::Name(encoding_name.to_vec())),
            (
                "DescendantFonts",
                Object::Array(vec![Object::Reference(desc)]),
            ),
        ]))
    }

    #[test]
    fn parse_cid_widths_resolves_indirect_subarrays_and_large_ranges() {
        let mut doc = Document::with_version("1.5");
        let font_id = build_type0_font(&mut doc, b"Identity-H", true);
        let dict = doc.get_object(font_id).unwrap().as_dict().unwrap();
        let info = FontInfo::from_dict(&doc, dict);
        assert!(info.is_type0());
        assert_eq!(info.encoding.code_len(), 2);
        assert!((info.glyph_advance(&[0x00, 0x01]) - 0.5).abs() < f32::EPSILON);
        assert!((info.glyph_advance(&[0x00, 0x02]) - 0.7).abs() < f32::EPSILON);
        assert!((info.glyph_advance(&[0x02, 0xBC]) - 0.4).abs() < f32::EPSILON);
        assert!((info.glyph_advance(&[0x03, 0x00]) - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn redacts_type0_identity_h_glyph_by_glyph_preserving_hex_and_kerning() {
        let mut doc = Document::with_version("1.5");
        let font_id = build_type0_font(&mut doc, b"Identity-H", true);
        let info = FontInfo::from_dict(&doc, doc.get_object(font_id).unwrap().as_dict().unwrap());
        let text = TextState {
            font: Some(b"F1".to_vec()),
            size: 10.0,
            matrix: Matrix::translate(10.0, 50.0),
            ..TextState::default()
        };
        let original = Operation::new(
            "Tj",
            vec![Object::String(
                vec![0x00, 0x01, 0x00, 0x02, 0x00, 0x03],
                StringFormat::Hexadecimal,
            )],
        );
        // Glifo 1: x=[10..15], glifo 2: x=[15..22], glifo 3: x=[22..28]
        let middle = UserRect {
            x0: 16.0,
            y0: 48.0,
            x1: 21.0,
            y1: 58.0,
        };
        let tokens = text_tokens(&original.operands, 0).expect("tokens");
        let rewritten = rewrite_text(
            &original,
            &tokens,
            &text,
            Matrix::IDENTITY,
            &info,
            &[middle],
        )
        .expect("type0 horizontal redact")
        .expect("keeps outer glyphs");
        assert_eq!(rewritten.operator, "TJ");
        let Object::Array(items) = &rewritten.operands[0] else {
            panic!("esperaba array TJ");
        };
        assert_eq!(items.len(), 3);
        assert!(matches!(
            &items[0],
            Object::String(b, StringFormat::Hexadecimal) if b == &[0x00, 0x01]
        ));
        assert!(matches!(&items[1], Object::Real(v) if (*v + 700.0).abs() < 0.1));
        assert!(matches!(
            &items[2],
            Object::String(b, StringFormat::Hexadecimal) if b == &[0x00, 0x03]
        ));
    }

    #[test]
    fn rejects_vertical_type0_redaction_and_strips_without_tounicode_in_pairs() {
        let mut doc = Document::with_version("1.5");
        let v_font_id = build_type0_font(&mut doc, b"Identity-V", false);
        let v_info =
            FontInfo::from_dict(&doc, doc.get_object(v_font_id).unwrap().as_dict().unwrap());
        let text = TextState {
            font: Some(b"F1".to_vec()),
            size: 10.0,
            matrix: Matrix::translate(10.0, 50.0),
            ..TextState::default()
        };
        let op = Operation::new(
            "Tj",
            vec![Object::String(
                vec![0x00, 0x01, 0x00, 0x02],
                StringFormat::Hexadecimal,
            )],
        );
        let tokens = text_tokens(&op.operands, 0).expect("tokens");
        assert!(
            rewrite_text(
                &op,
                &tokens,
                &text,
                Matrix::IDENTITY,
                &v_info,
                &[UserRect {
                    x0: 0.0,
                    y0: 0.0,
                    x1: 100.0,
                    y1: 100.0,
                }],
            )
            .is_err()
        );

        let h_font_id = build_type0_font(&mut doc, b"Identity-H", false);
        let h_info =
            FontInfo::from_dict(&doc, doc.get_object(h_font_id).unwrap().as_dict().unwrap());
        let mut candidates = vec![Vec::new()];
        let test_rects = [UserRect {
            x0: 10.0,
            y0: 45.0,
            x1: 15.0,
            y1: 60.0,
        }];
        let (stripped, changed, _) = strip_glyphs_by_center(
            &op,
            &tokens,
            GlyphStripCtx {
                text: &text,
                ctm: Matrix::IDENTITY,
                font: &h_info,
                rects: &test_rects,
                on_page_level: true,
                candidates: &mut candidates,
            },
        );
        assert!(changed);
        let stripped = stripped.expect("conserva segundo glifo de 2 bytes");
        let Object::Array(items) = &stripped.operands[0] else {
            panic!("esperaba TJ");
        };
        assert!(matches!(
            items.last(),
            Some(Object::String(b, StringFormat::Hexadecimal)) if b == &[0x00, 0x02]
        ));
    }

    #[test]
    fn transform_page_images_moves_and_rotates_without_touching_overlapping_text() {
        let mut doc = Document::with_version("1.5");
        let img_id = doc.add_object(Stream::new(
            Dictionary::from_iter([
                ("Type", Object::Name(b"XObject".to_vec())),
                ("Subtype", Object::Name(b"Image".to_vec())),
                ("Width", Object::Integer(2)),
                ("Height", Object::Integer(2)),
                ("ColorSpace", Object::Name(b"DeviceRGB".to_vec())),
                ("BitsPerComponent", Object::Integer(8)),
            ]),
            vec![255; 12],
        ));
        let xobj = Dictionary::from_iter([("Im0", Object::Reference(img_id))]);
        let res = Dictionary::from_iter([("XObject", Object::Dictionary(xobj))]);
        let raw = b"q 100 0 0 50 40 600 cm /Im0 Do Q BT /F1 12 Tf 50 620 Td (Texto) Tj ET";
        let content_id = doc.add_object(Stream::new(Dictionary::new(), raw.to_vec()));
        let page_id = doc.add_object(Dictionary::from_iter([
            ("Type", Object::Name(b"Page".to_vec())),
            ("Resources", Object::Dictionary(res)),
            ("Contents", Object::Reference(content_id)),
        ]));
        let mut transforms = [ImageTransform {
            original: UserRect {
                x0: 40.0,
                y0: 600.0,
                x1: 140.0,
                y1: 650.0,
            },
            target: UserRect {
                x0: 200.0,
                y0: 500.0,
                x1: 300.0,
                y1: 700.0,
            },
            quarter_turns: 1,
            flip_x: false,
            flip_y: false,
            replacement: None,
            matched: false,
        }];
        let count =
            transform_page_images(&mut doc, page_id, 0, &mut transforms, Path::new("out.pdf"))
                .expect("transform ok");
        assert_eq!(count, 1);
        assert!(transforms[0].matched);

        let decoded =
            Content::decode(&doc.get_page_content(page_id).expect("content")).expect("decode");
        assert!(
            decoded.operations.iter().any(|op| op.operator == "Tj"),
            "el texto superpuesto debe permanecer intacto"
        );
        // Comprueba que la matriz efectiva mueve el centro de (90,625) a (250,600).
        let mut stack = Vec::new();
        let mut ctm = Matrix::IDENTITY;
        let mut image_ctm = None;
        for op in &decoded.operations {
            match op.operator.as_str() {
                "q" => stack.push(ctm),
                "Q" => {
                    if let Some(prev) = stack.pop() {
                        ctm = prev;
                    }
                }
                "cm" => {
                    if let Some(m) = matrix_operands(&op.operands, 6) {
                        ctm = ctm.mul(m);
                    }
                }
                "Do" => image_ctm = Some(ctm),
                _ => {}
            }
        }
        let b = image_ctm
            .expect("imagen presente")
            .bounds(0.0, 0.0, 1.0, 1.0);
        assert!((b.x0 - 200.0).abs() < 0.1 && (b.x1 - 300.0).abs() < 0.1);
        assert!((b.y0 - 500.0).abs() < 0.1 && (b.y1 - 700.0).abs() < 0.1);
    }

    #[test]
    fn transform_page_images_flips_and_replaces_in_place_without_touching_text() {
        let mut doc = Document::with_version("1.5");
        let img_id = doc.add_object(Stream::new(
            Dictionary::from_iter([
                ("Type", Object::Name(b"XObject".to_vec())),
                ("Subtype", Object::Name(b"Image".to_vec())),
                ("Width", Object::Integer(1)),
                ("Height", Object::Integer(1)),
                ("ColorSpace", Object::Name(b"DeviceRGB".to_vec())),
                ("BitsPerComponent", Object::Integer(8)),
            ]),
            vec![255, 255, 255],
        ));
        let xobj = Dictionary::from_iter([("Im0", Object::Reference(img_id))]);
        let res = Dictionary::from_iter([("XObject", Object::Dictionary(xobj))]);
        let raw = b"q 80 0 0 40 20 500 cm /Im0 Do Q BT /F1 12 Tf 30 515 Td (Super) Tj ET";
        let content_id = doc.add_object(Stream::new(Dictionary::new(), raw.to_vec()));
        let page_id = doc.add_object(Dictionary::from_iter([
            ("Type", Object::Name(b"Page".to_vec())),
            ("Resources", Object::Dictionary(res)),
            ("Contents", Object::Reference(content_id)),
        ]));
        let repl = woffices_core::ReplacementImage {
            pixels: vec![255, 0, 0, 255, 0, 0, 255, 255],
            pixel_width: 2,
            pixel_height: 1,
        };
        let mut transforms = [ImageTransform {
            original: UserRect {
                x0: 20.0,
                y0: 500.0,
                x1: 100.0,
                y1: 540.0,
            },
            target: UserRect {
                x0: 20.0,
                y0: 500.0,
                x1: 100.0,
                y1: 540.0,
            },
            quarter_turns: 0,
            flip_x: true,
            flip_y: true,
            replacement: Some(&repl),
            matched: false,
        }];
        let count =
            transform_page_images(&mut doc, page_id, 0, &mut transforms, Path::new("out.pdf"))
                .expect("transform ok");
        assert_eq!(count, 1);

        let decoded =
            Content::decode(&doc.get_page_content(page_id).expect("content")).expect("decode");
        assert!(decoded.operations.iter().any(|op| op.operator == "Tj"));
        let do_name = decoded
            .operations
            .iter()
            .find(|op| op.operator == "Do")
            .and_then(|op| op.operands.first())
            .and_then(|obj| obj.as_name().ok())
            .expect("Do presente");
        assert_eq!(do_name, b"WofImg0");
        assert!(
            resolve_resource(&doc, page_id, b"XObject", b"WofImg0").is_some(),
            "el XObject de reemplazo debe estar registrado en /Resources /XObject"
        );
        // Con flip_x + flip_y, ambos ejes de la CTM efectiva deben quedar invertidos.
        let mut stack = Vec::new();
        let mut ctm = Matrix::IDENTITY;
        let mut image_ctm = None;
        for op in &decoded.operations {
            match op.operator.as_str() {
                "q" => stack.push(ctm),
                "Q" => {
                    if let Some(prev) = stack.pop() {
                        ctm = prev;
                    }
                }
                "cm" => {
                    if let Some(m) = matrix_operands(&op.operands, 6) {
                        ctm = ctm.mul(m);
                    }
                }
                "Do" => image_ctm = Some(ctm),
                _ => {}
            }
        }
        let m = image_ctm.expect("matriz efectiva presente");
        assert!(
            m.a < 0.0 && m.d < 0.0,
            "flip H/V debe invertir a y d: {m:?}"
        );
    }
}
