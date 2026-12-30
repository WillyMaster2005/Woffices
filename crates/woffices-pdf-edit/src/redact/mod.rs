//! Redacción y reemplazo nativo acotado de contenido PDF.
//!
//! Reescribe los streams de una página (y, de forma acotada, de sus `Form XObjects`
//! clonando los compartidos) para eliminar texto e imágenes bajo un rectángulo o
//! reemplazar texto conservando posición, tipografía, arrays `TJ` y *kerning*.
//! La redacción sigue siendo conservadora: ante fuentes `Type0/CID` verticales
//! o sin `DescendantFonts`, `Type3`, imágenes parcialmente cubiertas o imágenes
//! en línea (`BI`) se aborta sin guardar.

mod fonts;
mod images;
mod replace_text;
mod xobjects;

use std::collections::HashMap;
use std::path::Path;

use lopdf::{
    Dictionary, Document, Object, ObjectId, Stream,
    content::{Content, Operation},
};

use fonts::{FontInfo, FontKind};
pub(crate) use fonts::{RemovedTextMeta, find_font_meta_by_base_name};
pub(crate) use images::{ImageTransform, transform_page_images};
pub(crate) use replace_text::{TextReplacement, replace_page_text};
use xobjects::{
    XObjectInfo, blank_image, clone_form_if_shared, matrix_operands, operand_or,
    read_form_stream_bytes, replace_page_contents, resolve_resource_stack, write_form_stream_bytes,
};

use crate::PdfEditError;

/// Profundidad máxima de recursión al descender en `Form XObjects` anidados.
const MAX_FORM_DEPTH: usize = 4;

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

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct RedactionStats {
    pub(crate) text_operators_removed: usize,
    pub(crate) images_removed: usize,
    pub(crate) annotations_removed: usize,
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
                    Err(detail) => return Err(page_error(detail.to_string())),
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
) -> Result<Option<Operation>, crate::error::RewriteError> {
    let size = text.size.abs();
    let scale = Matrix::new(size * text.h_scale, 0.0, 0.0, size, 0.0, text.rise);
    let render = ctm.mul(text.matrix.mul(scale));
    let (char_units, word_units) = if size > 0.0 {
        (text.char_spacing / size, text.word_spacing / size)
    } else {
        (0.0, 0.0)
    };

    if font.is_type3() {
        return if type3_conservative_intersects(tokens, render, char_units, word_units, font, rects)
        {
            Err(crate::error::RewriteError::Type3UnderRedaction)
        } else {
            Ok(Some(original.clone()))
        };
    }

    if let FontKind::Type0 {
        has_descendant,
        is_vertical,
        ..
    } = &font.kind
    {
        if *is_vertical {
            return if type0_conservative_intersects(
                tokens, render, char_units, word_units, 2, true, rects,
            ) {
                Err(crate::error::RewriteError::VerticalType0)
            } else {
                Ok(Some(original.clone()))
            };
        }
        if !*has_descendant {
            return if type0_conservative_intersects(
                tokens, render, char_units, word_units, 2, false, rects,
            ) {
                Err(crate::error::RewriteError::Type0MissingDescendant)
            } else {
                Ok(Some(original.clone()))
            };
        }
        if font.encoding.code_len() != 2 {
            let step = font.encoding.code_len().max(1);
            return if type0_conservative_intersects(
                tokens, render, char_units, word_units, step, false, rects,
            ) {
                Err(crate::error::RewriteError::Type0UnexpectedCodeLen)
            } else {
                Ok(Some(original.clone()))
            };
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
                    return Err(crate::error::RewriteError::OddType0Bytes);
                }
                let mut offset = 0_usize;
                while offset + step <= data.len() {
                    let code = &data[offset..offset + step];
                    let width = if step == 1 {
                        font.advance(code[0])
                            .ok_or(crate::error::RewriteError::MissingGlyphWidth)?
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

fn type3_conservative_intersects(
    tokens: &[Token],
    render: Matrix,
    char_units: f32,
    word_units: f32,
    font: &FontInfo,
    rects: &[UserRect],
) -> bool {
    let mut pen = 0.0_f32;
    for token in tokens {
        match token {
            Token::Text(data) => {
                for &byte in data {
                    let base = font.advance(byte).unwrap_or(0.6).max(0.6);
                    let advance = base + char_units + if byte == b' ' { word_units } else { 0.0 };
                    let bounds = render.bounds(pen, -0.4, pen + advance * 1.25, 1.0);
                    if rects.iter().any(|rect| rect.intersects(bounds)) {
                        return true;
                    }
                    pen += advance;
                }
            }
            Token::Skip(value) => pen += -*value / 1000.0,
        }
    }
    false
}

fn type0_conservative_intersects(
    tokens: &[Token],
    render: Matrix,
    char_units: f32,
    word_units: f32,
    step: usize,
    is_vertical: bool,
    rects: &[UserRect],
) -> bool {
    let mut pen = 0.0_f32;
    for token in tokens {
        match token {
            Token::Text(data) => {
                if step == 2 && !data.len().is_multiple_of(2) {
                    return true;
                }
                let mut offset = 0_usize;
                while offset + step <= data.len() {
                    let is_space = step == 1 && data[offset] == b' ';
                    let advance = 1.2 + char_units + if is_space { word_units } else { 0.0 };
                    let bounds = if is_vertical {
                        render.bounds(-1.2, -pen - advance, 1.2, -pen + 1.2)
                    } else {
                        render.bounds(pen, -0.4, pen + advance, 1.0)
                    };
                    if rects.iter().any(|rect| rect.intersects(bounds)) {
                        return true;
                    }
                    pen += advance;
                    offset += step;
                }
            }
            Token::Skip(value) => pen += -*value / 1000.0,
        }
    }
    false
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

#[cfg(test)]
mod tests;
