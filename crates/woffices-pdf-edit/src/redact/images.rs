//! Transformación geométrica, reemplazo y cambio de capa de imágenes `XObject`.

use std::collections::HashMap;
use std::path::Path;

use lopdf::{
    Dictionary, Document, Object, ObjectId, Stream,
    content::{Content, Operation},
};

use super::xobjects::{
    XObjectInfo, matrix_operands, register_xobject_on_owner, replace_page_contents,
    resolve_resource_stack,
};
use super::{MAX_FORM_DEPTH, Matrix, StreamPass, UserRect};
use crate::PdfEditError;

/// Transformación geométrica (y reemplazo opcional) sin pérdida para una imagen `XObject`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ImageTransform<'a> {
    pub(crate) original: UserRect,
    pub(crate) target: UserRect,
    /// Giros de 90° en sentido horario (`0..=3`) respecto a pantalla.
    pub(crate) quarter_turns: u8,
    /// Rotación horaria libre en grados respecto a pantalla (además de `quarter_turns`).
    pub(crate) rotation_deg: f32,
    /// Espejo horizontal en pantalla (aplicado tras rotar).
    pub(crate) flip_x: bool,
    /// Espejo vertical en pantalla (aplicado tras rotar).
    pub(crate) flip_y: bool,
    /// Imagen RGBA8 opcional que sustituye al `XObject` original sin borrar texto solapado.
    pub(crate) replacement: Option<&'a woffices_core::ReplacementImage>,
    /// Posición de capa y recorte al transformar la imagen dentro de la página.
    pub(crate) layer: woffices_core::ImageLayer,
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
        let free_rot = if self.rotation_deg.is_finite() && self.rotation_deg.abs() > 0.01 {
            let (sin, cos) = self.rotation_deg.to_radians().sin_cos();
            Matrix::new(cos, -sin, sin, cos, 0.0, 0.0)
        } else {
            Matrix::IDENTITY
        };
        Some(
            Matrix::translate(new_cx, new_cy)
                .mul(free_rot)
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

/// Mueve, redimensiona o rota sin pérdida imágenes `XObject`.
///
/// - [`woffices_core::ImageLayer::OriginalSlot`]: envuelve su `Do` en su recorte y Z-order originales.
/// - [`woffices_core::ImageLayer::BehindText`]: retira el `Do` de cualquier `W n` / `Form XObject`
///   y lo inserta a nivel superior antes del primer bloque de texto (`BT`).
/// - [`woffices_core::ImageLayer::Front`]: retira el `Do` y lo dibuja al final de la página, encima de todo.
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
    let mut detached = DetachedImageDraws::default();
    let (mut encoded, changed) = transform_images_stream(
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
        &mut detached,
    )?;
    if changed {
        if !detached.behind.is_empty() || !detached.front.is_empty() {
            let mut content = Content::decode(&encoded)
                .map_err(|detail| PdfEditError::ContentDecode { page, detail })?;
            let behind_splice = if !detached.behind.is_empty() {
                find_before_first_bt_top_level(&content.operations)
            } else {
                None
            };
            if let Some((insert_idx, insert_ctm)) = behind_splice {
                let insert_inv = insert_ctm.inverse().unwrap_or(Matrix::IDENTITY);
                let mut ops = Vec::with_capacity(detached.behind.len() * 4);
                for (img_id, m) in detached.behind.drain(..) {
                    let name = register_xobject_on_owner(doc, page_id, img_id)?;
                    push_image_draw_ops(&mut ops, name, insert_inv.mul(m));
                }
                content.operations.splice(insert_idx..insert_idx, ops);
            } else if !detached.behind.is_empty() {
                // Sin `BT` en la página, las imágenes libres se dibujan al final.
                detached.front.splice(0..0, detached.behind.drain(..));
            }
            encoded = content.encode().map_err(|detail| PdfEditError::Save {
                path: target.to_path_buf(),
                detail,
            })?;
            if !detached.front.is_empty() {
                // Aísla el stream original en `q ... Q` para que ningún `W n` o CTM abierto
                // recorte las imágenes movidas al frente.
                let mut wrapped = Vec::with_capacity(encoded.len() + 6 + detached.front.len() * 64);
                wrapped.extend_from_slice(b"q\n");
                wrapped.extend_from_slice(&encoded);
                wrapped.extend_from_slice(b"\nQ\n");
                let mut overlay_ops = Vec::with_capacity(detached.front.len() * 4);
                for (img_id, m) in detached.front {
                    let name = register_xobject_on_owner(doc, page_id, img_id)?;
                    push_image_draw_ops(&mut overlay_ops, name, m);
                }
                let tail = Content {
                    operations: overlay_ops,
                }
                .encode()
                .map_err(|detail| PdfEditError::Save {
                    path: target.to_path_buf(),
                    detail,
                })?;
                wrapped.extend_from_slice(&tail);
                encoded = wrapped;
            }
        }
        let content_id = doc.add_object(Stream::new(Dictionary::new(), encoded));
        replace_page_contents(doc, page_id, content_id, target)?;
    }
    Ok(transforms.iter().filter(|t| t.matched).count())
}

#[derive(Default)]
struct DetachedImageDraws {
    behind: Vec<(ObjectId, Matrix)>,
    front: Vec<(ObjectId, Matrix)>,
}

fn push_image_draw_ops(ops: &mut Vec<Operation>, name: Vec<u8>, m: Matrix) {
    ops.push(Operation::new("q", vec![]));
    ops.push(Operation::new(
        "cm",
        vec![
            m.a.into(),
            m.b.into(),
            m.c.into(),
            m.d.into(),
            m.e.into(),
            m.f.into(),
        ],
    ));
    ops.push(Operation::new("Do", vec![Object::Name(name)]));
    ops.push(Operation::new("Q", vec![]));
}

/// Encuentra la última frontera segura de pila `q_depth == 0` justo antes del
/// primer operador `BT` de la página, evitando insertar dentro de un `W n` activo.
fn find_before_first_bt_top_level(operations: &[Operation]) -> Option<(usize, Matrix)> {
    let mut q_depth = 0_usize;
    let mut ctm_stack = Vec::new();
    let mut ctm = Matrix::IDENTITY;
    let mut last_top = (0_usize, Matrix::IDENTITY);

    for (idx, op) in operations.iter().enumerate() {
        match op.operator.as_str() {
            "BT" => return Some(last_top),
            "q" => {
                if q_depth == 0 {
                    last_top = (idx, ctm);
                }
                q_depth += 1;
                ctm_stack.push(ctm);
            }
            "Q" => {
                if let Some(prev) = ctm_stack.pop() {
                    ctm = prev;
                    q_depth = q_depth.saturating_sub(1);
                }
                if q_depth == 0 {
                    last_top = (idx + 1, ctm);
                }
            }
            "cm" => {
                if let Some(m) = matrix_operands(&op.operands, 6) {
                    ctm = ctm.mul(m);
                }
                if q_depth == 0 {
                    last_top = (idx + 1, ctm);
                }
            }
            _ => {
                if q_depth == 0 {
                    last_top = (idx + 1, ctm);
                }
            }
        }
    }
    None
}

fn transform_images_stream(
    doc: &mut Document,
    raw: &[u8],
    pass: StreamPass<'_>,
    transforms: &mut [ImageTransform<'_>],
    detached_draws: &mut DetachedImageDraws,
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
                    XObjectInfo::Image { id } => {
                        let img_id = *id;
                        let drawn = ctm.bounds(0.0, 0.0, 1.0, 1.0);
                        let hit = transforms
                            .iter_mut()
                            .find(|t| !t.matched && t.matches(drawn));
                        if let Some(transform) = hit
                            && let Some(user_m) = transform.user_matrix()
                            && let Some(ctm_inv) = ctm.inverse()
                        {
                            let replacement_id = if let Some(repl) = transform.replacement {
                                Some(crate::add_image_xobject(
                                    doc,
                                    &repl.pixels,
                                    repl.pixel_width,
                                    repl.pixel_height,
                                )?)
                            } else {
                                None
                            };
                            transform.matched = true;
                            changed = true;
                            match transform.layer {
                                woffices_core::ImageLayer::BehindText => {
                                    let target_obj_id = replacement_id.unwrap_or(img_id);
                                    detached_draws.behind.push((target_obj_id, user_m.mul(ctm)));
                                }
                                woffices_core::ImageLayer::Front => {
                                    let target_obj_id = replacement_id.unwrap_or(img_id);
                                    detached_draws.front.push((target_obj_id, user_m.mul(ctm)));
                                }
                                woffices_core::ImageLayer::OriginalSlot => {
                                    let local = ctm_inv.mul(user_m).mul(ctm);
                                    let draw_op = if let Some(new_obj) = replacement_id {
                                        let owner_id = owners.last().copied().unwrap_or((0, 0));
                                        let new_name =
                                            register_xobject_on_owner(doc, owner_id, new_obj)?;
                                        Operation::new("Do", vec![Object::Name(new_name)])
                                    } else {
                                        operation
                                    };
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
                                }
                            }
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
                                detached_draws,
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
