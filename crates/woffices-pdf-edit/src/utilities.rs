//! Utilidades PDF locales (100 % offline): crear PDF desde imágenes, marca de agua,
//! numeración de páginas y compresión básica opcional de imágenes.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use image::codecs::jpeg::JpegEncoder;
use lopdf::{
    Dictionary, Document, Object, ObjectId, Stream,
    content::{Content, Operation},
    dictionary,
};
use woffices_core::{OcrWord, PdfColor, PdfFontFamily, estimate_text_width};

use crate::{
    EditReport, PageBox, PdfEditError, add_image_xobject, append_content_to_page, encode_pdf_text,
    ensure_resources_dict, ensure_subdict, find_or_create_alpha_gs, find_or_create_standard_font,
    same_path, save_atomically,
};

const A4_WIDTH_PT: f32 = 595.28;
const A4_HEIGHT_PT: f32 = 841.89;
const A4_MARGIN_PT: f32 = 24.0;
const MAX_MATCH_IMAGE_PT: f32 = 1440.0;

/// Cómo ajustar cada imagen al tamaño de página al crear un PDF desde imágenes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImagePageFit {
    /// Ajusta la imagen manteniendo proporción en hoja A4 (vertical u horizontal).
    #[default]
    FitA4,
    /// Usa el tamaño proporcional de la imagen (limitado a 1440 pt por lado).
    MatchImage,
}

/// Opciones para estampar una marca de agua de texto en todas las páginas.
#[derive(Clone, Debug, PartialEq)]
pub struct WatermarkOptions {
    /// Texto visible de la marca de agua.
    pub text: String,
    /// Opacidad en `0.05..=0.95`.
    pub opacity: f32,
    /// Ángulo en grados antihorario (p. ej. `45.0` diagonal ascendente).
    pub angle_deg: f32,
    /// Tamaño base de fuente en puntos PDF.
    pub font_size: f32,
    /// Color RGB de la marca.
    pub color: PdfColor,
}

impl Default for WatermarkOptions {
    fn default() -> Self {
        Self {
            text: "BORRADOR".to_owned(),
            opacity: 0.22,
            angle_deg: 45.0,
            font_size: 48.0,
            color: PdfColor::rgba(0.45, 0.45, 0.48, 1.0),
        }
    }
}

/// Ubicación del sello de numeración de página.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PageNumberPosition {
    BottomLeft,
    #[default]
    BottomCenter,
    BottomRight,
    TopLeft,
    TopCenter,
    TopRight,
}

/// Opciones para numerar todas las páginas de un PDF.
#[derive(Clone, Debug, PartialEq)]
pub struct PageNumberOptions {
    /// Posición dentro de la página.
    pub position: PageNumberPosition,
    /// Tamaño de fuente en puntos PDF.
    pub font_size: f32,
    /// Margen desde el borde más cercano en puntos PDF.
    pub margin: f32,
    /// Color del texto.
    pub color: PdfColor,
    /// Si es `true`, imprime `1 / N`; si es `false`, solo `1`.
    pub format_total: bool,
}

impl Default for PageNumberOptions {
    fn default() -> Self {
        Self {
            position: PageNumberPosition::BottomCenter,
            font_size: 10.0,
            margin: 22.0,
            color: PdfColor::rgba(0.25, 0.25, 0.28, 1.0),
            format_total: true,
        }
    }
}

/// Crea un PDF nuevo colocando una imagen (PNG o JPEG) por página.
///
/// # Errors
///
/// Devuelve [`PdfEditError::InvalidOperation`] si no se entregan imágenes o alguna
/// no se puede decodificar, o [`PdfEditError::Save`] / [`PdfEditError::Persist`]
/// si falla la escritura atómica.
pub fn create_pdf_from_images(
    images: &[PathBuf],
    target: &Path,
    page_fit: ImagePageFit,
) -> Result<EditReport, PdfEditError> {
    if images.is_empty() {
        return Err(PdfEditError::InvalidOperation {
            detail: "no se seleccionó ninguna imagen".to_owned(),
        });
    }

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut kids = Vec::with_capacity(images.len());

    for img_path in images {
        let rgba = image::open(img_path)
            .map_err(|detail| PdfEditError::InvalidOperation {
                detail: format!("no se pudo leer «{}»: {detail}", img_path.display()),
            })?
            .to_rgba8();
        let (pw, ph) = rgba.dimensions();
        if pw == 0 || ph == 0 {
            return Err(PdfEditError::InvalidOperation {
                detail: format!("la imagen «{}» está vacía", img_path.display()),
            });
        }
        let img_w = pw as f32;
        let img_h = ph as f32;
        let (page_w, page_h, draw_x, draw_y, draw_w, draw_h) = match page_fit {
            ImagePageFit::FitA4 => {
                let (pw_pt, ph_pt) = if img_w > img_h {
                    (A4_HEIGHT_PT, A4_WIDTH_PT)
                } else {
                    (A4_WIDTH_PT, A4_HEIGHT_PT)
                };
                let avail_w = (pw_pt - A4_MARGIN_PT * 2.0).max(36.0);
                let avail_h = (ph_pt - A4_MARGIN_PT * 2.0).max(36.0);
                let scale = (avail_w / img_w).min(avail_h / img_h);
                let dw = img_w * scale;
                let dh = img_h * scale;
                (pw_pt, ph_pt, (pw_pt - dw) * 0.5, (ph_pt - dh) * 0.5, dw, dh)
            }
            ImagePageFit::MatchImage => {
                let scale = (MAX_MATCH_IMAGE_PT / img_w.max(img_h)).min(1.0);
                let dw = (img_w * scale).max(1.0);
                let dh = (img_h * scale).max(1.0);
                (dw, dh, 0.0, 0.0, dw, dh)
            }
        };

        let xobj_id = add_image_xobject(&mut doc, &rgba.into_raw(), pw, ph)?;
        let content = Content {
            operations: vec![
                Operation::new("q", vec![]),
                Operation::new(
                    "cm",
                    vec![
                        draw_w.into(),
                        0.0_f32.into(),
                        0.0_f32.into(),
                        draw_h.into(),
                        draw_x.into(),
                        draw_y.into(),
                    ],
                ),
                Operation::new("Do", vec![Object::Name(b"Im0".to_vec())]),
                Operation::new("Q", vec![]),
            ],
        };
        let encoded = content.encode().map_err(|detail| PdfEditError::Save {
            path: target.to_path_buf(),
            detail,
        })?;
        let content_id = doc.add_object(Stream::new(Dictionary::new(), encoded));
        let resources = dictionary! {
            "XObject" => dictionary! {
                "Im0" => Object::Reference(xobj_id),
            },
        };
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.0_f32.into(), 0.0_f32.into(), page_w.into(), page_h.into()],
            "Resources" => resources,
            "Contents" => content_id,
        });
        kids.push(Object::Reference(page_id));
    }

    let count = i64::try_from(kids.len()).unwrap_or(0);
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => kids,
            "Count" => count,
        }),
    );
    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);

    save_atomically(&mut doc, target)?;
    Ok(EditReport {
        output: target.to_path_buf(),
        operations_applied: images.len(),
        redactions_applied: 0,
    })
}

/// Estampa una marca de agua de texto en todas las páginas guardando en `target`.
///
/// # Errors
///
/// Devuelve [`PdfEditError::InvalidOperation`] si `source == target` o el texto
/// está vacío, o errores de lectura/escritura de `lopdf`.
pub fn apply_watermark(
    source: &Path,
    target: &Path,
    opts: &WatermarkOptions,
) -> Result<EditReport, PdfEditError> {
    if same_path(source, target) {
        return Err(PdfEditError::InvalidOperation {
            detail: "el destino debe ser distinto al original".to_owned(),
        });
    }
    let text = opts.text.trim();
    if text.is_empty() {
        return Err(PdfEditError::InvalidOperation {
            detail: "el texto de la marca de agua no puede estar vacío".to_owned(),
        });
    }
    let mut doc = Document::load(source).map_err(|detail| PdfEditError::Read {
        path: source.to_path_buf(),
        detail,
    })?;
    let pages: Vec<ObjectId> = doc.get_pages().into_values().collect();
    if pages.is_empty() {
        return Err(PdfEditError::InvalidOperation {
            detail: "el PDF no tiene páginas".to_owned(),
        });
    }

    let font_id = find_or_create_standard_font(&mut doc, "Helvetica-Bold");
    let gs_id = find_or_create_alpha_gs(&mut doc, opts.opacity.clamp(0.05, 0.95));
    let font_size = opts.font_size.clamp(8.0, 180.0);
    let rad = opts.angle_deg.to_radians();
    let (sin, cos) = rad.sin_cos();
    let est_w = (text.chars().count() as f32) * font_size * 0.54;
    let est_h = font_size * 0.35;
    let encoded_text = encode_pdf_text(text);
    let r = opts.color.r.clamp(0.0, 1.0);
    let g = opts.color.g.clamp(0.0, 1.0);
    let b = opts.color.b.clamp(0.0, 1.0);

    for page_id in &pages {
        let Some(page_box) = PageBox::from_doc(&doc, *page_id) else {
            continue;
        };
        let cx = page_box.llx + page_box.width * 0.5;
        let cy = page_box.lly + page_box.height * 0.5;
        let tx = cx - (est_w * 0.5 * cos - est_h * sin);
        let ty = cy - (est_w * 0.5 * sin + est_h * cos);

        let resources_id = ensure_resources_dict(&mut doc, *page_id, target)?;
        let font_dict_id = ensure_subdict(&mut doc, resources_id, b"Font", target)?;
        if let Ok(fd) = doc
            .get_object_mut(font_dict_id)
            .and_then(Object::as_dict_mut)
        {
            fd.set("WoffWmF", Object::Reference(font_id));
        }
        let ext_id = ensure_subdict(&mut doc, resources_id, b"ExtGState", target)?;
        if let Ok(ext) = doc.get_object_mut(ext_id).and_then(Object::as_dict_mut) {
            ext.set("WoffWmGS", Object::Reference(gs_id));
        }

        let content = Content {
            operations: vec![
                Operation::new("q", vec![]),
                Operation::new("gs", vec![Object::Name(b"WoffWmGS".to_vec())]),
                Operation::new("rg", vec![r.into(), g.into(), b.into()]),
                Operation::new("BT", vec![]),
                Operation::new(
                    "Tf",
                    vec![Object::Name(b"WoffWmF".to_vec()), font_size.into()],
                ),
                Operation::new(
                    "Tm",
                    vec![
                        cos.into(),
                        sin.into(),
                        (-sin).into(),
                        cos.into(),
                        tx.into(),
                        ty.into(),
                    ],
                ),
                Operation::new(
                    "Tj",
                    vec![Object::String(
                        encoded_text.clone(),
                        lopdf::StringFormat::Literal,
                    )],
                ),
                Operation::new("ET", vec![]),
                Operation::new("Q", vec![]),
            ],
        };
        let mut bytes = content.encode().map_err(|detail| PdfEditError::Save {
            path: target.to_path_buf(),
            detail,
        })?;
        bytes.insert(0, b'\n');
        let content_id = doc.add_object(Stream::new(Dictionary::new(), bytes));
        append_content_to_page(&mut doc, *page_id, content_id, target)?;
    }

    save_atomically(&mut doc, target)?;
    Ok(EditReport {
        output: target.to_path_buf(),
        operations_applied: pages.len(),
        redactions_applied: 0,
    })
}

/// Numera todas las páginas de un PDF guardando en `target`.
///
/// # Errors
///
/// Devuelve [`PdfEditError::InvalidOperation`] si `source == target` o el PDF no
/// tiene páginas, o errores de lectura/escritura de `lopdf`.
pub fn apply_page_numbers(
    source: &Path,
    target: &Path,
    opts: &PageNumberOptions,
) -> Result<EditReport, PdfEditError> {
    if same_path(source, target) {
        return Err(PdfEditError::InvalidOperation {
            detail: "el destino debe ser distinto al original".to_owned(),
        });
    }
    let mut doc = Document::load(source).map_err(|detail| PdfEditError::Read {
        path: source.to_path_buf(),
        detail,
    })?;
    let pages: Vec<(u32, ObjectId)> = doc.get_pages().into_iter().collect();
    let total = pages.len();
    if total == 0 {
        return Err(PdfEditError::InvalidOperation {
            detail: "el PDF no tiene páginas".to_owned(),
        });
    }

    let font_id = find_or_create_standard_font(&mut doc, "Helvetica");
    let font_size = opts.font_size.clamp(6.0, 36.0);
    let margin = opts.margin.clamp(6.0, 96.0);
    let r = opts.color.r.clamp(0.0, 1.0);
    let g = opts.color.g.clamp(0.0, 1.0);
    let b = opts.color.b.clamp(0.0, 1.0);

    for (idx, (_, page_id)) in pages.iter().enumerate() {
        let Some(page_box) = PageBox::from_doc(&doc, *page_id) else {
            continue;
        };
        let label = if opts.format_total {
            format!("{} / {total}", idx + 1)
        } else {
            format!("{}", idx + 1)
        };
        let est_w = (label.chars().count() as f32) * font_size * 0.52;
        let x = match opts.position {
            PageNumberPosition::BottomLeft | PageNumberPosition::TopLeft => page_box.llx + margin,
            PageNumberPosition::BottomCenter | PageNumberPosition::TopCenter => {
                page_box.llx + (page_box.width - est_w) * 0.5
            }
            PageNumberPosition::BottomRight | PageNumberPosition::TopRight => {
                page_box.llx + (page_box.width - margin - est_w).max(margin)
            }
        };
        let y = match opts.position {
            PageNumberPosition::BottomLeft
            | PageNumberPosition::BottomCenter
            | PageNumberPosition::BottomRight => page_box.lly + margin,
            PageNumberPosition::TopLeft
            | PageNumberPosition::TopCenter
            | PageNumberPosition::TopRight => {
                page_box.lly + (page_box.height - margin - font_size).max(margin)
            }
        };

        let resources_id = ensure_resources_dict(&mut doc, *page_id, target)?;
        let font_dict_id = ensure_subdict(&mut doc, resources_id, b"Font", target)?;
        if let Ok(fd) = doc
            .get_object_mut(font_dict_id)
            .and_then(Object::as_dict_mut)
        {
            fd.set("WoffPnF", Object::Reference(font_id));
        }

        let content = Content {
            operations: vec![
                Operation::new("q", vec![]),
                Operation::new("rg", vec![r.into(), g.into(), b.into()]),
                Operation::new("BT", vec![]),
                Operation::new(
                    "Tf",
                    vec![Object::Name(b"WoffPnF".to_vec()), font_size.into()],
                ),
                Operation::new(
                    "Tm",
                    vec![
                        1.0_f32.into(),
                        0.0_f32.into(),
                        0.0_f32.into(),
                        1.0_f32.into(),
                        x.into(),
                        y.into(),
                    ],
                ),
                Operation::new(
                    "Tj",
                    vec![Object::String(
                        encode_pdf_text(&label),
                        lopdf::StringFormat::Literal,
                    )],
                ),
                Operation::new("ET", vec![]),
                Operation::new("Q", vec![]),
            ],
        };
        let mut bytes = content.encode().map_err(|detail| PdfEditError::Save {
            path: target.to_path_buf(),
            detail,
        })?;
        bytes.insert(0, b'\n');
        let content_id = doc.add_object(Stream::new(Dictionary::new(), bytes));
        append_content_to_page(&mut doc, *page_id, content_id, target)?;
    }

    save_atomically(&mut doc, target)?;
    Ok(EditReport {
        output: target.to_path_buf(),
        operations_applied: total,
        redactions_applied: 0,
    })
}

/// Re-codifica imágenes RGB sin máscara de tamaño `>= 64x64` a JPEG si reduce el tamaño.
///
/// Omite imágenes con `/SMask`, `/Mask`, espacio no `DeviceRGB` o cuando la salida
/// JPEG no resulta estrictamente menor que el stream original.
///
/// # Errors
///
/// Devuelve [`PdfEditError::InvalidOperation`] si `source == target`, o errores
/// de lectura/escritura de `lopdf`.
pub fn compress_images_in_pdf(
    source: &Path,
    target: &Path,
    jpeg_quality: u8,
) -> Result<EditReport, PdfEditError> {
    if same_path(source, target) {
        return Err(PdfEditError::InvalidOperation {
            detail: "el destino debe ser distinto al original".to_owned(),
        });
    }
    let mut doc = Document::load(source).map_err(|detail| PdfEditError::Read {
        path: source.to_path_buf(),
        detail,
    })?;
    let quality = jpeg_quality.clamp(35, 95);
    let obj_ids: Vec<ObjectId> = doc.objects.keys().copied().collect();
    let mut compressed_count = 0_usize;

    for obj_id in obj_ids {
        let Some(Object::Stream(stream)) = doc.objects.get(&obj_id) else {
            continue;
        };
        let is_rgb_image = stream
            .dict
            .get(b"Subtype")
            .and_then(Object::as_name)
            .is_ok_and(|n| n == b"Image")
            && stream
                .dict
                .get(b"ColorSpace")
                .and_then(Object::as_name)
                .is_ok_and(|n| n == b"DeviceRGB")
            && stream
                .dict
                .get(b"BitsPerComponent")
                .and_then(Object::as_i64)
                .is_ok_and(|b| b == 8)
            && !stream.dict.has(b"SMask")
            && !stream.dict.has(b"Mask");
        if !is_rgb_image {
            continue;
        }
        let Ok(width) = stream.dict.get(b"Width").and_then(Object::as_i64) else {
            continue;
        };
        let Ok(height) = stream.dict.get(b"Height").and_then(Object::as_i64) else {
            continue;
        };
        if width < 64 || height < 64 {
            continue;
        }
        let filter_name = match stream.dict.get(b"Filter") {
            Ok(obj) => match obj.as_name() {
                Ok(name) => Some(name),
                Err(_) => continue,
            },
            Err(_) => None,
        };
        let raw_rgb = match filter_name {
            None => stream.content.clone(),
            Some(b"FlateDecode") => {
                // `lopdf::Stream::decompressed_content` rechaza `/Subtype /Image`
                // con `Error::Type`; clonamos sin `Subtype` para reusar su zlib/predictor.
                let mut tmp = stream.clone();
                tmp.dict.remove(b"Subtype");
                let Ok(bytes) = tmp.decompressed_content() else {
                    continue;
                };
                bytes
            }
            Some(_) => continue,
        };
        let Ok(w_u32) = u32::try_from(width) else {
            continue;
        };
        let Ok(h_u32) = u32::try_from(height) else {
            continue;
        };
        let expected = (w_u32 as usize)
            .checked_mul(h_u32 as usize)
            .and_then(|n| n.checked_mul(3));
        if expected != Some(raw_rgb.len()) {
            continue;
        }

        let original_len = stream.content.len();
        let mut jpeg_buf = Vec::new();
        let mut encoder = JpegEncoder::new_with_quality(Cursor::new(&mut jpeg_buf), quality);
        if encoder
            .encode(&raw_rgb, w_u32, h_u32, image::ColorType::Rgb8.into())
            .is_err()
        {
            continue;
        }
        if jpeg_buf.len() >= original_len {
            continue;
        }

        if let Some(Object::Stream(stream_mut)) = doc.objects.get_mut(&obj_id) {
            stream_mut.set_plain_content(jpeg_buf);
            stream_mut
                .dict
                .set("Filter", Object::Name(b"DCTDecode".to_vec()));
            stream_mut.dict.remove(b"DecodeParms");
            compressed_count += 1;
        }
    }

    save_atomically(&mut doc, target)?;
    Ok(EditReport {
        output: target.to_path_buf(),
        operations_applied: compressed_count,
        redactions_applied: 0,
    })
}

/// Incrusta una capa de texto invisible (`3 Tr`) a partir de palabras OCR normalizadas
/// en `[0.0, 1.0]` y guarda el resultado en `target` sin modificar `source`.
///
/// Usa la fuente estándar `Helvetica` (`WinAnsiEncoding`/Latin-1), adecuada para
/// español e idiomas europeos occidentales; nunca sobrescribe el archivo original.
///
/// # Errors
///
/// Devuelve [`PdfEditError::InvalidOperation`] si `target` coincide con `source` o
/// no hay palabras para incrustar, o errores de carga/guardado de `lopdf`.
pub fn embed_ocr_text_layer(
    source: &Path,
    target: &Path,
    pages_words: &[(u32, Vec<OcrWord>)],
) -> Result<EditReport, PdfEditError> {
    if same_path(source, target) {
        return Err(PdfEditError::InvalidOperation {
            detail: "no se puede sobrescribir el PDF original al exportar copia OCR".to_owned(),
        });
    }
    let has_any = pages_words.iter().any(|(_, words)| !words.is_empty());
    if !has_any {
        return Err(PdfEditError::InvalidOperation {
            detail: "no hay palabras OCR con coordenadas para incrustar".to_owned(),
        });
    }

    let mut doc = Document::load(source).map_err(|detail| PdfEditError::Read {
        path: source.to_path_buf(),
        detail,
    })?;
    let page_map = doc.get_pages();
    let font_id = find_or_create_standard_font(&mut doc, "Helvetica");
    let mut applied_words = 0_usize;

    for (page_zero_based, words) in pages_words {
        if words.is_empty() {
            continue;
        }
        let page_num = page_zero_based.saturating_add(1);
        let Some(&page_id) = page_map.get(&page_num) else {
            continue;
        };
        let Some(page_box) = PageBox::from_doc(&doc, page_id) else {
            continue;
        };

        let mut ops = Vec::with_capacity(words.len().saturating_mul(7));
        for word in words {
            let trimmed = word.text.trim();
            if trimmed.is_empty() {
                continue;
            }
            let wx = word.x.clamp(0.0, 1.0) * page_box.width;
            let wy = word.y.clamp(0.0, 1.0) * page_box.height;
            let ww = (word.width.clamp(0.0, 1.0) * page_box.width).max(1.0);
            let wh = (word.height.clamp(0.0, 1.0) * page_box.height).max(1.0);
            let font_size = (wh * 0.90).max(4.0);
            let est_w =
                estimate_text_width(trimmed, font_size, PdfFontFamily::Helvetica, false).max(1.0);
            let tz = ((ww / est_w) * 100.0).clamp(10.0, 400.0);
            let baseline_y = wy + wh * 0.85;
            let tm = page_box.rotated_text_matrix((wx, baseline_y), wx, baseline_y, 0.0);
            let encoded = encode_pdf_text(trimmed);

            ops.push(Operation::new("BT", vec![]));
            ops.push(Operation::new(
                "Tf",
                vec![Object::Name(b"WoffOcrF".to_vec()), font_size.into()],
            ));
            ops.push(Operation::new("Tr", vec![3_i64.into()]));
            ops.push(Operation::new("Tz", vec![tz.into()]));
            ops.push(Operation::new(
                "Tm",
                tm.into_iter().map(Object::from).collect(),
            ));
            ops.push(Operation::new(
                "Tj",
                vec![Object::String(encoded, lopdf::StringFormat::Literal)],
            ));
            ops.push(Operation::new("ET", vec![]));
            applied_words += 1;
        }

        if ops.is_empty() {
            continue;
        }
        let resources_id = ensure_resources_dict(&mut doc, page_id, target)?;
        let font_dict_id = ensure_subdict(&mut doc, resources_id, b"Font", target)?;
        if let Ok(fd) = doc
            .get_object_mut(font_dict_id)
            .and_then(Object::as_dict_mut)
        {
            fd.set("WoffOcrF", Object::Reference(font_id));
        }

        let content = Content { operations: ops };
        let mut bytes = content.encode().map_err(|detail| PdfEditError::Save {
            path: target.to_path_buf(),
            detail,
        })?;
        bytes.insert(0, b'\n');
        let content_id = doc.add_object(Stream::new(Dictionary::new(), bytes));
        append_content_to_page(&mut doc, page_id, content_id, target)?;
    }

    if applied_words == 0 {
        return Err(PdfEditError::InvalidOperation {
            detail: "ninguna página válida coincidió con las palabras OCR".to_owned(),
        });
    }
    save_atomically(&mut doc, target)?;
    Ok(EditReport {
        output: target.to_path_buf(),
        operations_applied: applied_words,
        redactions_applied: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(name: &str) -> PathBuf {
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("woffices_util_{name}_{}_{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn write_test_png(path: &Path, w: u32, h: u32) {
        let mut img = image::RgbaImage::new(w, h);
        for (x, y, px) in img.enumerate_pixels_mut() {
            *px = image::Rgba([(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8, 255]);
        }
        img.save(path).expect("save png");
    }

    #[test]
    fn creates_pdf_from_images_in_a4_and_match_modes() {
        let dir = temp_dir("img2pdf");
        let p1 = dir.join("portrait.png");
        let p2 = dir.join("landscape.png");
        write_test_png(&p1, 100, 200);
        write_test_png(&p2, 240, 120);
        let out_a4 = dir.join("a4.pdf");
        let out_match = dir.join("match.pdf");

        let report_a4 =
            create_pdf_from_images(&[p1.clone(), p2.clone()], &out_a4, ImagePageFit::FitA4)
                .expect("a4 pdf");
        assert_eq!(report_a4.operations_applied, 2);
        let doc = Document::load(&out_a4).expect("reload a4");
        assert_eq!(doc.get_pages().len(), 2);

        let report_match = create_pdf_from_images(&[p1, p2], &out_match, ImagePageFit::MatchImage)
            .expect("match pdf");
        assert_eq!(report_match.operations_applied, 2);
        let doc_m = Document::load(&out_match).expect("reload match");
        let first_id = *doc_m.get_pages().get(&1).expect("page 1");
        let mb = PageBox::from_doc(&doc_m, first_id).expect("mediabox");
        assert!((mb.width - 100.0).abs() < 0.1);
        assert!((mb.height - 200.0).abs() < 0.1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn applies_watermark_and_page_numbers_and_rejects_same_path() {
        let dir = temp_dir("wm_pn");
        let p1 = dir.join("a.png");
        write_test_png(&p1, 80, 100);
        let src = dir.join("src.pdf");
        let wm = dir.join("wm.pdf");
        let pn = dir.join("pn.pdf");
        create_pdf_from_images(&[p1.clone(), p1], &src, ImagePageFit::FitA4).expect("src");

        assert!(apply_watermark(&src, &src, &WatermarkOptions::default()).is_err());
        assert!(apply_page_numbers(&src, &src, &PageNumberOptions::default()).is_err());

        let wm_rep = apply_watermark(
            &src,
            &wm,
            &WatermarkOptions {
                text: "CONFIDENCIAL".to_owned(),
                ..WatermarkOptions::default()
            },
        )
        .expect("watermark");
        assert_eq!(wm_rep.operations_applied, 2);
        let wm_doc = Document::load(&wm).expect("reload wm");
        let p1_id = *wm_doc.get_pages().get(&1).expect("p1");
        let raw_wm = wm_doc.get_page_content(p1_id).expect("wm content");
        assert!(String::from_utf8_lossy(&raw_wm).contains("CONFIDENCIAL"));

        let pn_rep = apply_page_numbers(&wm, &pn, &PageNumberOptions::default()).expect("numbers");
        assert_eq!(pn_rep.operations_applied, 2);
        let pn_doc = Document::load(&pn).expect("reload pn");
        let p2_id = *pn_doc.get_pages().get(&2).expect("p2");
        let raw_pn = pn_doc.get_page_content(p2_id).expect("pn content");
        assert!(String::from_utf8_lossy(&raw_pn).contains("2 / 2"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn compress_images_reencodes_large_rgb_stream_to_jpeg() {
        let dir = temp_dir("compress");
        let p1 = dir.join("big.png");
        // Textura suave pero con entropía por celda: FlateDecode casi no reduce y JPEG sí.
        let mut img = image::RgbaImage::new(256, 256);
        let mut state: u32 = 0x1234_5678;
        for by in (0..256).step_by(4) {
            for bx in (0..256).step_by(4) {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let base_r = (state >> 24) as u8;
                let base_g = ((state >> 16) as u8).saturating_add((bx / 4) as u8);
                let base_b = ((state >> 8) as u8).saturating_add((by / 4) as u8);
                for dy in 0..4 {
                    for dx in 0..4 {
                        img.put_pixel(
                            bx + dx,
                            by + dy,
                            image::Rgba([
                                base_r.wrapping_add((dx * 3) as u8),
                                base_g.wrapping_add((dy * 3) as u8),
                                base_b.wrapping_add(((dx + dy) * 2) as u8),
                                255,
                            ]),
                        );
                    }
                }
            }
        }
        img.save(&p1).expect("save photo-like png");
        let src = dir.join("raw.pdf");
        let dst = dir.join("small.pdf");
        create_pdf_from_images(&[p1], &src, ImagePageFit::MatchImage).expect("src");

        let rep = compress_images_in_pdf(&src, &dst, 60).expect("compress");
        assert_eq!(rep.operations_applied, 1);
        let doc = Document::load(&dst).expect("reload compressed");
        let has_dct = doc.objects.values().any(|obj| {
            matches!(
                obj,
                Object::Stream(s)
                    if s.dict.get(b"Filter").and_then(Object::as_name).ok() == Some(b"DCTDecode")
            )
        });
        assert!(has_dct);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn embed_ocr_text_layer_writes_invisible_3_tr_text_and_rejects_same_path() {
        let dir = temp_dir("ocr_layer");
        let p1 = dir.join("scan.png");
        write_test_png(&p1, 200, 100);
        let src = dir.join("scan.pdf");
        let dst = dir.join("scan-searchable.pdf");
        create_pdf_from_images(&[p1], &src, ImagePageFit::FitA4).expect("src");

        let words = vec![(
            0_u32,
            vec![
                OcrWord {
                    text: "Factura".to_owned(),
                    x: 0.1,
                    y: 0.1,
                    width: 0.2,
                    height: 0.04,
                },
                OcrWord {
                    text: "2026".to_owned(),
                    x: 0.35,
                    y: 0.1,
                    width: 0.12,
                    height: 0.04,
                },
            ],
        )];
        assert!(embed_ocr_text_layer(&src, &src, &words).is_err());

        let rep = embed_ocr_text_layer(&src, &dst, &words).expect("embed");
        assert_eq!(rep.operations_applied, 2);

        let reloaded = Document::load(&dst).expect("reload");
        let page1_id = *reloaded.get_pages().get(&1).expect("page 1");
        let content_bytes = reloaded.get_page_content(page1_id).expect("content");
        let content_str = String::from_utf8_lossy(&content_bytes);
        assert!(content_str.contains("3 Tr"), "got: {content_str}");
        assert!(content_str.contains("Factura"), "got: {content_str}");
        assert!(content_str.contains("2026"), "got: {content_str}");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
