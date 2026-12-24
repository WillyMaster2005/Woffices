//! Redacción acotada de contenido PDF.
//!
//! Reescribe los streams de una página para eliminar texto e imágenes bajo un
//! rectángulo. Es una implementación deliberadamente conservadora: cuando no se
//! puede garantizar qué glifos están cubiertos se elimina el operador completo;
//! cuando ni eso es seguro (imágenes parcialmente cubiertas, formularios,
//! imágenes en línea o fuentes Type3) se devuelve un error y no se guarda nada.

use std::collections::HashMap;
use std::path::Path;

use lopdf::{
    Dictionary, Document, Object, ObjectId, Stream, StringFormat,
    content::{Content, Operation},
};

use crate::PdfEditError;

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
    pub(crate) fn contains(self, other: Self) -> bool {
        self.x0 <= other.x0 && self.y0 <= other.y0 && self.x1 >= other.x1 && self.y1 >= other.y1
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
    /// Fuente compuesta CID/Type0: sin métricas CMap fiables no se redacta.
    Type0,
    /// Fuente simple sin métricas: se elimina el operador completo.
    Approximate,
    /// Tipografía con procedimientos de glifo: no se puede garantizar la redacción.
    Type3,
}

#[derive(Clone, Debug)]
struct FontInfo {
    kind: FontKind,
}

static UNKNOWN_FONT: FontInfo = FontInfo {
    kind: FontKind::Approximate,
};

impl FontInfo {
    fn from_dict(dict: &Dictionary) -> Self {
        let subtype = dict
            .get(b"Subtype")
            .and_then(Object::as_name)
            .unwrap_or_default();
        if subtype == b"Type3" {
            return Self {
                kind: FontKind::Type3,
            };
        }
        if subtype != b"Type1"
            && subtype != b"TrueType"
            && subtype != b"MMType1"
            && subtype != b"Type0"
        {
            return Self {
                kind: FontKind::Approximate,
            };
        }
        if subtype == b"Type0" {
            return Self {
                kind: FontKind::Type0,
            };
        }

        if let Ok(widths) = dict.get(b"Widths").and_then(Object::as_array) {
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
        if name == b"Helvetica" {
            return Self {
                kind: FontKind::Simple {
                    widths: helvetica_widths(),
                },
            };
        }

        Self {
            kind: FontKind::Approximate,
        }
    }

    fn is_type3(&self) -> bool {
        matches!(self.kind, FontKind::Type3)
    }

    fn is_type0(&self) -> bool {
        matches!(self.kind, FontKind::Type0)
    }

    fn is_precise(&self) -> bool {
        matches!(self.kind, FontKind::Simple { .. })
    }

    /// Avance de un carácter en unidades de em (1.0 = tamaño de fuente).
    fn advance(&self, code: u8) -> Option<f32> {
        match &self.kind {
            FontKind::Simple { widths } => widths.get(usize::from(code)).copied(),
            _ => None,
        }
    }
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

/// Reescribe el contenido de `page_id` eliminando todo lo que toque `rects`.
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
    let mut content =
        Content::decode(&raw).map_err(|detail| PdfEditError::ContentDecode { page, detail })?;

    let mut stats = RedactionStats::default();
    let mut output = Vec::with_capacity(content.operations.len());
    let mut fonts: HashMap<Vec<u8>, FontInfo> = HashMap::new();
    let mut xobjects: HashMap<Vec<u8>, XObjectInfo> = HashMap::new();
    let mut images_to_blank: Vec<ObjectId> = Vec::new();
    let mut graphics_stack: Vec<Matrix> = Vec::new();
    let mut ctm = Matrix::IDENTITY;
    let mut text = TextState::default();

    for operation in std::mem::take(&mut content.operations) {
        let page_error = |detail: String| PdfEditError::UnsupportedRedaction { page, detail };
        match operation.operator.as_str() {
            "q" => graphics_stack.push(ctm),
            "Q" => {
                if let Some(previous) = graphics_stack.pop() {
                    ctm = previous;
                }
            }
            "cm" => {
                if let Some(matrix) = matrix_operands(&operation.operands, 6) {
                    ctm = matrix.mul(ctm);
                }
            }
            "BT" => text = TextState::default(),
            "Tf" => {
                if let Some(name) = operation
                    .operands
                    .first()
                    .and_then(|object| object.as_name().ok())
                {
                    let key = name.to_vec();
                    if !fonts.contains_key(&key) {
                        let info = resolve_resource(doc, page_id, b"Font", name).map_or_else(
                            || UNKNOWN_FONT.clone(),
                            |(dict, _)| FontInfo::from_dict(&dict),
                        );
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
            }
            "Td" => {
                let tx = operand_or(&operation.operands, 0, 0.0);
                let ty = operand_or(&operation.operands, 1, 0.0);
                text.matrix = Matrix::translate(tx, ty).mul(text.matrix);
            }
            "TD" => {
                let tx = operand_or(&operation.operands, 0, 0.0);
                let ty = operand_or(&operation.operands, 1, 0.0);
                text.leading = -ty;
                text.matrix = Matrix::translate(tx, ty).mul(text.matrix);
            }
            "Tm" => {
                if let Some(matrix) = matrix_operands(&operation.operands, 6) {
                    text.matrix = matrix;
                }
            }
            "T*" => text.matrix = Matrix::translate(0.0, -text.leading).mul(text.matrix),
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
                    .unwrap_or(&UNKNOWN_FONT);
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
                else {
                    output.push(operation);
                    continue;
                };
                let key = name.to_vec();
                if !xobjects.contains_key(&key) {
                    let info = resolve_resource(doc, page_id, b"XObject", name)
                        .map_or_else(XObjectInfo::other, |(dict, id)| {
                            XObjectInfo::from_dict(&dict, id)
                        });
                    xobjects.insert(key.clone(), info);
                }
                match &xobjects[&key] {
                    XObjectInfo::Image { id } => {
                        let drawn = ctm.bounds(0.0, 0.0, 1.0, 1.0);
                        if rects.iter().any(|rect| rect.intersects(drawn)) {
                            if rects.iter().any(|rect| rect.contains(drawn)) {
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
                    XObjectInfo::Form(bbox) | XObjectInfo::Other(bbox) => {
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
    let encoded = content.encode().map_err(|detail| PdfEditError::Save {
        path: target.to_path_buf(),
        detail,
    })?;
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

/// Reescribe operadores `Tj`/`TJ` de `page_id` reemplazando texto nativo sin
/// añadir capas ni cambiar la fuente original cuando es compatible.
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
    let mut content =
        Content::decode(&raw).map_err(|detail| PdfEditError::ContentDecode { page, detail })?;

    let mut applied = vec![false; replacements.len()];
    let mut output = Vec::with_capacity(content.operations.len());
    let mut fonts: HashMap<Vec<u8>, FontInfo> = HashMap::new();
    let mut graphics_stack: Vec<Matrix> = Vec::new();
    let mut ctm = Matrix::IDENTITY;
    let mut text = TextState::default();

    for operation in std::mem::take(&mut content.operations) {
        let edit_error = |detail: String| PdfEditError::UnsupportedTextEdit { page, detail };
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
                    ctm = matrix.mul(ctm);
                }
                output.push(operation);
            }
            "BT" => {
                text = TextState::default();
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
                        let info = resolve_resource(doc, page_id, b"Font", name).map_or_else(
                            || UNKNOWN_FONT.clone(),
                            |(dict, _)| FontInfo::from_dict(&dict),
                        );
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
                text.matrix = Matrix::translate(tx, ty).mul(text.matrix);
                output.push(operation);
            }
            "TD" => {
                let tx = operand_or(&operation.operands, 0, 0.0);
                let ty = operand_or(&operation.operands, 1, 0.0);
                text.leading = -ty;
                text.matrix = Matrix::translate(tx, ty).mul(text.matrix);
                output.push(operation);
            }
            "Tm" => {
                if let Some(matrix) = matrix_operands(&operation.operands, 6) {
                    text.matrix = matrix;
                }
                output.push(operation);
            }
            "T*" => {
                text.matrix = Matrix::translate(0.0, -text.leading).mul(text.matrix);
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
                    .unwrap_or(&UNKNOWN_FONT);

                let Some(op_bounds) = operator_bounds(&tokens, &text, ctm, font) else {
                    output.push(operation);
                    continue;
                };

                let mut matched_idx = Vec::new();
                for (idx, rep) in replacements.iter().enumerate() {
                    if !applied[idx] && rep.rect.intersects(op_bounds) {
                        matched_idx.push(idx);
                    }
                }
                if matched_idx.is_empty() {
                    output.push(operation);
                    continue;
                }

                if font.is_type0() {
                    return Err(edit_error(
                        "la fuente Type0/CID (2 bytes por glifo) no admite reemplazo nativo"
                            .to_owned(),
                    ));
                }
                if font.is_type3() {
                    return Err(edit_error(
                        "la fuente Type3 no admite reemplazo nativo".to_owned(),
                    ));
                }

                let mut combined = Vec::new();
                for token in &tokens {
                    if let Token::Text(bytes) = token {
                        combined.extend_from_slice(bytes);
                    }
                }

                let mut changed = false;
                for idx in matched_idx {
                    let rep = &replacements[idx];
                    let needle = crate::encode_pdf_text(rep.original.trim());
                    if needle.is_empty() {
                        continue;
                    }
                    if let Some(pos) = combined
                        .windows(needle.len())
                        .position(|window| window == needle.as_slice())
                    {
                        let repl = crate::encode_pdf_text(&rep.replacement);
                        combined.splice(pos..pos + needle.len(), repl);
                        applied[idx] = true;
                        changed = true;
                    }
                }

                if changed {
                    let new_op = match operation.operator.as_str() {
                        "'" => Operation::new(
                            "'",
                            vec![Object::String(combined, StringFormat::Literal)],
                        ),
                        "\"" => {
                            let mut operands = operation.operands.clone();
                            if operands.len() >= 3 {
                                operands[2] = Object::String(combined, StringFormat::Literal);
                            }
                            Operation::new("\"", operands)
                        }
                        _ => Operation::new(
                            "Tj",
                            vec![Object::String(combined, StringFormat::Literal)],
                        ),
                    };
                    output.push(new_op);
                } else {
                    output.push(operation);
                }
            }
            _ => output.push(operation),
        }
    }

    let applied_count = applied.iter().filter(|&&done| done).count();
    if applied_count < replacements.len() {
        return Err(PdfEditError::UnsupportedTextEdit {
            page,
            detail: "no se encontró un operador Tj/TJ completo con ese texto (puede estar partido en varios operadores o usar otra codificación)".to_owned(),
        });
    }

    content.operations = output;
    let encoded = content.encode().map_err(|detail| PdfEditError::Save {
        path: target.to_path_buf(),
        detail,
    })?;
    let content_id = doc.add_object(Stream::new(Dictionary::new(), encoded));
    replace_page_contents(doc, page_id, content_id, target)?;
    Ok(applied_count)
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

    let mut pen = 0.0_f32;
    let mut bounds: Option<UserRect> = None;
    for token in tokens {
        match token {
            Token::Text(data) => {
                for &code in data {
                    let width = font.advance(code).unwrap_or(0.6);
                    let advance = width + char_units + if code == b' ' { word_units } else { 0.0 };
                    let glyph = render.bounds(pen, -0.2, pen + advance, 0.8);
                    bounds = Some(match bounds {
                        Some(acc) => UserRect {
                            x0: acc.x0.min(glyph.x0),
                            y0: acc.y0.min(glyph.y0),
                            x1: acc.x1.max(glyph.x1),
                            y1: acc.y1.max(glyph.y1),
                        },
                        None => glyph,
                    });
                    pen += advance;
                }
            }
            Token::Skip(value) => pen += -*value / 1000.0,
        }
    }
    bounds
}

#[derive(Clone, Copy)]
enum XObjectInfo {
    Image { id: ObjectId },
    Form(UserRect),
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
            (b"Form", _) => Self::Form(xobject_bbox(dict)),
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

fn dict_at<'a>(doc: &'a Document, object: &'a Object) -> Option<&'a Dictionary> {
    match object {
        Object::Dictionary(dict) => Some(dict),
        Object::Reference(id) => doc.get_object(*id).ok()?.as_dict().ok(),
        _ => None,
    }
}

/// Busca un recurso en la página o en sus páginas padre, con su identificador.
fn resolve_resource(
    doc: &Document,
    page_id: ObjectId,
    category: &[u8],
    name: &[u8],
) -> Option<(Dictionary, Option<ObjectId>)> {
    let mut current = Some(page_id);
    while let Some(id) = current {
        let page = doc.get_object(id).ok()?.as_dict().ok()?;
        if let Ok(resources) = page.get(b"Resources")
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
        current = page.get(b"Parent").and_then(Object::as_reference).ok();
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

    if font.is_type0() {
        return Err(
            "la fuente Type0/CID (2 bytes por glifo) no puede redactarse con seguridad".to_owned(),
        );
    }
    let mut pen = 0.0_f32;
    if !font.is_precise() {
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

    let mut output: Vec<Token> = Vec::new();
    let mut run: Vec<u8> = Vec::new();
    let mut skipped = 0.0_f32;
    let mut removed = 0_usize;
    let mut kept = 0_usize;

    for token in tokens {
        match token {
            Token::Text(data) => {
                for &code in data {
                    let width = font
                        .advance(code)
                        .ok_or_else(|| "ancho de glifo no disponible".to_owned())?;
                    let advance = width + char_units + if code == b' ' { word_units } else { 0.0 };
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
                        run.push(code);
                        kept += 1;
                    }
                    pen += advance;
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
            Token::Text(bytes) => Object::String(bytes, StringFormat::Literal),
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
        };
        assert_eq!(font.advance(b'S'), Some(0.667));
        assert_eq!(font.advance(b'i'), Some(0.222));
        assert_eq!(font.advance(b' '), Some(0.278));
    }
}
