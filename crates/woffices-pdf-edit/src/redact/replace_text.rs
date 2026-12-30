//! Reemplazo nativo de texto dentro de operadores `Tj`/`TJ` preservando `kerning`.

use std::collections::HashMap;
use std::path::Path;

use lopdf::{
    Dictionary, Document, Object, ObjectId, Stream, StringFormat,
    content::{Content, Operation},
};

use super::fonts::FontInfo;
use super::xobjects::{
    XObjectInfo, clone_form_if_shared, matrix_operands, operand_or, read_form_stream_bytes,
    replace_page_contents, resolve_resource_stack, write_form_stream_bytes,
};
use super::{MAX_FORM_DEPTH, Matrix, StreamPass, TextState, Token, UserRect, text_tokens};
use crate::PdfEditError;
use crate::encoding::FontEncoding;

#[derive(Clone, Debug)]
pub(crate) struct TextReplacement {
    pub(crate) rect: UserRect,
    pub(crate) original: String,
    pub(crate) replacement: String,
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
                    deferred_error = Some(reason.to_string());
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
                        deferred_error = Some(reason.to_string());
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
pub(super) fn replace_in_tokens(
    tokens: &mut Vec<Token>,
    needle: &str,
    replacement: &str,
    encoding: &FontEncoding,
) -> Result<bool, crate::error::CodecError> {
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
) -> Result<bool, crate::error::CodecError> {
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
    first_font
        .can_replace_natively()
        .map_err(crate::error::CodecError::NativeReplaceUnsupported)?;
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
