//! Extracción segura de fuentes TrueType (`FontFile2`) embebidas en PDFs.
//!
//! Permite que el editor en vivo (`TextEdit`) utilice la fuente real del
//! documento cuando está incrustada como TrueType o `CIDFontType2`,
//! reconstruyendo una tabla `cmap` Unicode formato 4 a partir de `/ToUnicode` y
//! `/CIDToGIDMap` cuando el subconjunto original carece de `cmap`.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use lopdf::{Dictionary, Document, Object, ObjectId};
use woffices_core::clean_pdf_font_name;

use crate::PdfEditError;
use crate::encoding::FontEncoding;

/// Límite de fuentes extraídas por página para acotar memoria y tiempo.
const MAX_FONTS_PER_PAGE: usize = 32;
/// Tamaño máximo descomprimido aceptado para un stream `FontFile2` (4 MiB).
const MAX_TTF_BYTES: usize = 4 * 1024 * 1024;
/// Tamaño máximo aceptado para un stream `/CIDToGIDMap` (256 KiB).
const MAX_CID_TO_GID_BYTES: usize = 256 * 1024;
/// Número máximo de entradas Unicode al reconstruir una tabla `cmap`.
const MAX_CMAP_CHARS: usize = 16_384;

/// Fuente TrueType extraída de una página PDF lista para registrarse en `egui`.
#[derive(Clone, Debug)]
pub struct ExtractedPdfFont {
    /// Nombre `/BaseFont` normalizado sin `/` inicial (conserva prefijo `ABCDEF+`).
    pub pdf_name: String,
    /// Nombre limpio sin prefijo de subconjunto (p. ej. `Supply-Light`).
    pub clean_name: String,
    /// Bytes TTF con una tabla `cmap` Unicode BMP válida.
    pub ttf_bytes: Vec<u8>,
    /// Caracteres Unicode cubiertos por la tabla `cmap` resultante (con `gid != 0`).
    pub covered_chars: HashSet<char>,
    /// `true` si la fuente es un subconjunto (`ABCDEF+...` o `cmap` sintetizado).
    pub is_subset: bool,
}

/// Extrae las fuentes TrueType (`FontFile2`) utilizables de un lote de páginas
/// (`0`-based) cargando y parseando el PDF una sola vez.
///
/// Las páginas fuera de rango o sin fuentes utilizables se omiten sin fallar.
pub fn extract_pages_fonts(
    path: &Path,
    pages: &[usize],
) -> Result<Vec<(usize, Vec<ExtractedPdfFont>)>, PdfEditError> {
    if pages.is_empty() {
        return Ok(Vec::new());
    }
    let doc = Document::load(path).map_err(|detail| PdfEditError::Read {
        path: path.to_path_buf(),
        detail,
    })?;
    let page_map = doc.get_pages();
    let mut out = Vec::with_capacity(pages.len());
    for &page in pages {
        let Ok(page_num) = u32::try_from(page.saturating_add(1)) else {
            continue;
        };
        let Some(&page_id) = page_map.get(&page_num) else {
            continue;
        };
        out.push((page, extract_page_fonts_in_doc(&doc, page_id)));
    }
    Ok(out)
}

/// Extrae las fuentes TrueType (`FontFile2`) utilizables de una página (`0`-based).
///
/// Las fuentes Type1, Type3, CFF (`FontFile3`) o dañadas se omiten sin fallar
/// para que el editor pueda recurrir limpiamente a su fuente aproximada.
pub fn extract_page_fonts(path: &Path, page: usize) -> Result<Vec<ExtractedPdfFont>, PdfEditError> {
    let mut batch = extract_pages_fonts(path, &[page])?;
    if let Some((_, fonts)) = batch.pop() {
        Ok(fonts)
    } else {
        Err(PdfEditError::MissingPage {
            page: page.saturating_add(1),
        })
    }
}

/// Variante en memoria sobre un [`Document`] ya cargado.
pub(crate) fn extract_page_fonts_in_doc(
    doc: &Document,
    page_id: ObjectId,
) -> Vec<ExtractedPdfFont> {
    let mut by_key: BTreeMap<String, ExtractedPdfFont> = BTreeMap::new();
    let mut current = Some(page_id);

    while let Some(id) = current {
        if by_key.len() >= MAX_FONTS_PER_PAGE {
            break;
        }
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
            for (_, val) in fonts_dict.iter() {
                if by_key.len() >= MAX_FONTS_PER_PAGE {
                    break;
                }
                let Some(font_dict) = dict_at(doc, val) else {
                    continue;
                };
                let Some(extracted) = extract_single_font(doc, font_dict) else {
                    continue;
                };
                let key = extracted.pdf_name.to_ascii_lowercase();
                let replace = by_key
                    .get(&key)
                    .is_none_or(|prev| extracted.covered_chars.len() > prev.covered_chars.len());
                if replace {
                    by_key.insert(key, extracted);
                }
            }
        }
        current = page_dict.get(b"Parent").and_then(Object::as_reference).ok();
    }

    by_key.into_values().collect()
}

fn dict_at<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Dictionary> {
    match obj {
        Object::Dictionary(d) => Some(d),
        Object::Reference(id) => doc.get_dictionary(*id).ok(),
        _ => None,
    }
}

fn extract_single_font(doc: &Document, dict: &Dictionary) -> Option<ExtractedPdfFont> {
    let subtype = dict.get(b"Subtype").and_then(Object::as_name).ok()?;
    let is_type0 = subtype == b"Type0";
    if !is_type0 && subtype != b"TrueType" {
        return None;
    }

    let raw_name = dict
        .get(b"BaseFont")
        .and_then(Object::as_name)
        .ok()
        .map(|s| {
            String::from_utf8_lossy(s)
                .trim_start_matches('/')
                .to_owned()
        })?;
    let clean_name = clean_pdf_font_name(&raw_name).to_owned();
    let has_subset_prefix = clean_name.len() < raw_name.len();

    let (desc_dict, cid_to_gid_obj) = if is_type0 {
        let descendant = dict
            .get(b"DescendantFonts")
            .ok()
            .and_then(|o| match o {
                Object::Array(a) => a.first(),
                Object::Reference(id) => doc.get_object(*id).ok()?.as_array().ok()?.first(),
                _ => None,
            })
            .and_then(|o| dict_at(doc, o))?;
        if descendant.get(b"Subtype").and_then(Object::as_name).ok() != Some(b"CIDFontType2") {
            return None;
        }
        let desc = descendant
            .get(b"FontDescriptor")
            .ok()
            .and_then(|o| dict_at(doc, o))?;
        (desc, descendant.get(b"CIDToGIDMap").ok())
    } else {
        let desc = dict
            .get(b"FontDescriptor")
            .ok()
            .and_then(|o| dict_at(doc, o))?;
        (desc, None)
    };

    let ff2_id = desc_dict
        .get(b"FontFile2")
        .and_then(Object::as_reference)
        .ok()?;
    let ff2_stream = doc.get_object(ff2_id).ok()?.as_stream().ok()?;
    let raw_ttf = ff2_stream.decompressed_content().ok()?;
    if raw_ttf.is_empty() || raw_ttf.len() > MAX_TTF_BYTES {
        return None;
    }
    let tables = parse_sfnt_tables(&raw_ttf)?;
    let num_glyphs = tables
        .get(b"maxp")
        .and_then(|&(off, len)| (len >= 6).then(|| read_u16_be(&raw_ttf, off + 4)).flatten())?;
    if num_glyphs == 0 {
        return None;
    }

    // Caso 1: el TTF ya trae una tabla `cmap` Unicode utilizable.
    if let Some(&(cmap_off, cmap_len)) = tables.get(b"cmap")
        && let Some(cmap_bytes) = raw_ttf.get(cmap_off..cmap_off.checked_add(cmap_len)?)
        && let Some(existing) = read_unicode_cmap(cmap_bytes, num_glyphs)
        && !existing.is_empty()
    {
        return Some(ExtractedPdfFont {
            pdf_name: raw_name,
            clean_name,
            ttf_bytes: raw_ttf,
            covered_chars: existing,
            is_subset: has_subset_prefix,
        });
    }

    // Caso 2: falta `cmap` Unicode (típico en subconjuntos CIDFontType2 o Symbol/MacRoman).
    let encoding = FontEncoding::from_font_dict(doc, dict);
    let pairs = encoding.code_to_char_pairs();
    if pairs.is_empty() {
        return None;
    }

    let mut uni_to_gid: BTreeMap<u16, u16> = BTreeMap::new();
    if is_type0 {
        let cid_map = parse_cid_to_gid_map(doc, cid_to_gid_obj);
        for (cid, ch) in pairs {
            if uni_to_gid.len() >= MAX_CMAP_CHARS {
                break;
            }
            let Ok(cp) = u16::try_from(ch as u32) else {
                continue;
            };
            if cp == 0 || cp == 0xFFFF {
                continue;
            }
            let gid = cid_map.lookup(cid);
            if gid > 0 && gid < num_glyphs {
                uni_to_gid.entry(cp).or_insert(gid);
            }
        }
    } else {
        let existing_cmap = tables
            .get(b"cmap")
            .and_then(|&(off, len)| raw_ttf.get(off..off.checked_add(len)?));
        let mac_map = existing_cmap.map(read_mac_cmap).unwrap_or_default();
        let sym_map = existing_cmap.map(read_symbol_cmap).unwrap_or_default();
        for (code, ch) in pairs {
            if uni_to_gid.len() >= MAX_CMAP_CHARS {
                break;
            }
            let Ok(cp) = u16::try_from(ch as u32) else {
                continue;
            };
            if cp == 0 || cp == 0xFFFF {
                continue;
            }
            let byte = u8::try_from(code).ok();
            let gid = byte
                .and_then(|b| {
                    sym_map
                        .get(&u16::from(b))
                        .or_else(|| sym_map.get(&(0xF000 + u16::from(b))))
                        .or_else(|| mac_map.get(&b))
                        .copied()
                })
                .unwrap_or_else(|| u16::try_from(code).unwrap_or(0));
            if gid > 0 && gid < num_glyphs {
                uni_to_gid.entry(cp).or_insert(gid);
            }
        }
    }

    if uni_to_gid.is_empty() {
        return None;
    }

    let cmap_table = build_unicode_cmap_table(&uni_to_gid)?;
    let rebuilt = rebuild_sfnt_with_table(&raw_ttf, &tables, *b"cmap", &cmap_table)?;
    let covered_chars: HashSet<char> = uni_to_gid
        .keys()
        .filter_map(|&cp| char::from_u32(u32::from(cp)))
        .collect();

    Some(ExtractedPdfFont {
        pdf_name: raw_name,
        clean_name,
        ttf_bytes: rebuilt,
        covered_chars,
        is_subset: true,
    })
}

enum CidToGidMap {
    Identity,
    Table(Vec<u8>),
}

impl CidToGidMap {
    fn lookup(&self, cid: u32) -> u16 {
        match self {
            Self::Identity => u16::try_from(cid).unwrap_or(0),
            Self::Table(bytes) => {
                let off = usize::try_from(cid).ok().and_then(|i| i.checked_mul(2));
                off.and_then(|o| read_u16_be(bytes, o)).unwrap_or(0)
            }
        }
    }
}

fn parse_cid_to_gid_map(doc: &Document, obj: Option<&Object>) -> CidToGidMap {
    let Some(obj) = obj else {
        return CidToGidMap::Identity;
    };
    let resolved = match obj {
        Object::Reference(id) => doc.get_object(*id).ok(),
        other => Some(other),
    };
    match resolved {
        Some(Object::Stream(stream)) => stream
            .decompressed_content()
            .ok()
            .filter(|b| b.len() <= MAX_CID_TO_GID_BYTES)
            .map_or(CidToGidMap::Identity, CidToGidMap::Table),
        _ => CidToGidMap::Identity,
    }
}

fn read_u16_be(data: &[u8], off: usize) -> Option<u16> {
    let bytes = data.get(off..off.checked_add(2)?)?;
    Some(u16::from_be_bytes([bytes[0], bytes[1]]))
}

fn read_i16_be(data: &[u8], off: usize) -> Option<i16> {
    let bytes = data.get(off..off.checked_add(2)?)?;
    Some(i16::from_be_bytes([bytes[0], bytes[1]]))
}

fn read_u32_be(data: &[u8], off: usize) -> Option<u32> {
    let bytes = data.get(off..off.checked_add(4)?)?;
    Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn parse_sfnt_tables(data: &[u8]) -> Option<BTreeMap<[u8; 4], (usize, usize)>> {
    if data.len() < 12 {
        return None;
    }
    let sfnt = &data[0..4];
    if sfnt != [0x00, 0x01, 0x00, 0x00] && sfnt != b"true" {
        return None;
    }
    let num_tables = usize::from(read_u16_be(data, 4)?);
    if num_tables == 0 || num_tables > 64 {
        return None;
    }
    let dir_end = 12_usize.checked_add(num_tables.checked_mul(16)?)?;
    if dir_end > data.len() {
        return None;
    }
    let mut tables = BTreeMap::new();
    for i in 0..num_tables {
        let off = 12 + i * 16;
        let tag: [u8; 4] = data.get(off..off + 4)?.try_into().ok()?;
        let t_off = usize::try_from(read_u32_be(data, off + 8)?).ok()?;
        let t_len = usize::try_from(read_u32_be(data, off + 12)?).ok()?;
        let t_end = t_off.checked_add(t_len)?;
        if t_end > data.len() {
            return None;
        }
        tables.insert(tag, (t_off, t_len));
    }
    Some(tables)
}

fn read_unicode_cmap(cmap: &[u8], num_glyphs: u16) -> Option<HashSet<char>> {
    if cmap.len() < 4 {
        return None;
    }
    let num_sub = usize::from(read_u16_be(cmap, 2)?);
    let mut best_off = None;
    let mut best_prio = 0_u8;
    for i in 0..num_sub {
        let rec = 4 + i * 8;
        let platform = read_u16_be(cmap, rec)?;
        let encoding = read_u16_be(cmap, rec + 2)?;
        let sub_off = usize::try_from(read_u32_be(cmap, rec + 4)?).ok()?;
        let prio = match (platform, encoding) {
            (3, 10) => 4,
            (0, 4) => 3,
            (3, 1) => 2,
            (0, 3) | (0, _) => 1,
            _ => 0,
        };
        if prio > best_prio && sub_off < cmap.len() {
            best_prio = prio;
            best_off = Some(sub_off);
        }
    }
    let sub = cmap.get(best_off?..)?;
    let fmt = read_u16_be(sub, 0)?;
    let mut out = HashSet::new();
    match fmt {
        4 => {
            let seg_count_x2 = usize::from(read_u16_be(sub, 6)?);
            let seg_count = seg_count_x2 / 2;
            let end_base = 14_usize;
            let start_base = end_base.checked_add(seg_count_x2 + 2)?;
            let delta_base = start_base.checked_add(seg_count_x2)?;
            let ro_base = delta_base.checked_add(seg_count_x2)?;
            for i in 0..seg_count {
                if out.len() >= MAX_CMAP_CHARS {
                    break;
                }
                let end = read_u16_be(sub, end_base + i * 2)?;
                let start = read_u16_be(sub, start_base + i * 2)?;
                if start == 0xFFFF && end == 0xFFFF {
                    break;
                }
                if start > end {
                    continue;
                }
                let delta = read_i16_be(sub, delta_base + i * 2)?;
                let ro_pos = ro_base + i * 2;
                let ro = usize::from(read_u16_be(sub, ro_pos)?);
                for cp in start..=end {
                    let gid = if ro == 0 {
                        (i32::from(cp) + i32::from(delta)).rem_euclid(65_536) as u16
                    } else {
                        let glyph_pos = ro_pos
                            .checked_add(ro)
                            .and_then(|b| b.checked_add(usize::from(cp - start) * 2));
                        let Some(raw) = glyph_pos.and_then(|p| read_u16_be(sub, p)) else {
                            continue;
                        };
                        if raw == 0 {
                            0
                        } else {
                            (i32::from(raw) + i32::from(delta)).rem_euclid(65_536) as u16
                        }
                    };
                    if gid > 0
                        && gid < num_glyphs
                        && let Some(ch) = char::from_u32(u32::from(cp))
                    {
                        out.insert(ch);
                        if out.len() >= MAX_CMAP_CHARS {
                            break;
                        }
                    }
                }
            }
        }
        12 => {
            let num_groups = usize::try_from(read_u32_be(sub, 12)?).ok()?;
            for i in 0..num_groups.min(4_096) {
                if out.len() >= MAX_CMAP_CHARS {
                    break;
                }
                let off = 16 + i * 12;
                let start = read_u32_be(sub, off)?;
                let end = read_u32_be(sub, off + 4)?;
                let start_gid = read_u32_be(sub, off + 8)?;
                if start > end || end.saturating_sub(start) > 16_384 {
                    continue;
                }
                for cp in start..=end {
                    let gid = start_gid.saturating_add(cp - start);
                    if gid > 0
                        && gid < u32::from(num_glyphs)
                        && let Some(ch) = char::from_u32(cp)
                    {
                        out.insert(ch);
                        if out.len() >= MAX_CMAP_CHARS {
                            break;
                        }
                    }
                }
            }
        }
        _ => return None,
    }
    Some(out)
}

fn read_mac_cmap(cmap: &[u8]) -> BTreeMap<u8, u16> {
    let mut out = BTreeMap::new();
    let Some(num_sub) = read_u16_be(cmap, 2).map(usize::from) else {
        return out;
    };
    for i in 0..num_sub {
        let rec = 4 + i * 8;
        let (Some(platform), Some(encoding), Some(sub_off)) = (
            read_u16_be(cmap, rec),
            read_u16_be(cmap, rec + 2),
            read_u32_be(cmap, rec + 4).and_then(|o| usize::try_from(o).ok()),
        ) else {
            break;
        };
        if platform == 1
            && encoding == 0
            && let Some(sub) = cmap.get(sub_off..)
            && read_u16_be(sub, 0) == Some(0)
            && let Some(glyphs) = sub.get(6..262)
        {
            for (b, &g) in glyphs.iter().enumerate() {
                if g > 0 {
                    out.insert(b as u8, u16::from(g));
                }
            }
            break;
        }
    }
    out
}

fn read_symbol_cmap(cmap: &[u8]) -> BTreeMap<u16, u16> {
    let mut out = BTreeMap::new();
    let Some(num_sub) = read_u16_be(cmap, 2).map(usize::from) else {
        return out;
    };
    for i in 0..num_sub {
        let rec = 4 + i * 8;
        let (Some(platform), Some(encoding), Some(sub_off)) = (
            read_u16_be(cmap, rec),
            read_u16_be(cmap, rec + 2),
            read_u32_be(cmap, rec + 4).and_then(|o| usize::try_from(o).ok()),
        ) else {
            break;
        };
        if platform == 3
            && encoding == 0
            && let Some(sub) = cmap.get(sub_off..)
            && read_u16_be(sub, 0) == Some(4)
            && let Some(seg_x2) = read_u16_be(sub, 6).map(usize::from)
        {
            let segs = seg_x2 / 2;
            let end_base = 14_usize;
            let start_base = end_base + seg_x2 + 2;
            let delta_base = start_base + seg_x2;
            let ro_base = delta_base + seg_x2;
            for s in 0..segs {
                let (Some(end), Some(start), Some(delta), Some(ro)) = (
                    read_u16_be(sub, end_base + s * 2),
                    read_u16_be(sub, start_base + s * 2),
                    read_i16_be(sub, delta_base + s * 2),
                    read_u16_be(sub, ro_base + s * 2).map(usize::from),
                ) else {
                    break;
                };
                if start == 0xFFFF && end == 0xFFFF {
                    break;
                }
                for cp in start..=end {
                    let gid = if ro == 0 {
                        (i32::from(cp) + i32::from(delta)).rem_euclid(65_536) as u16
                    } else {
                        let ro_pos = ro_base + s * 2;
                        let Some(raw) = read_u16_be(sub, ro_pos + ro + usize::from(cp - start) * 2)
                        else {
                            continue;
                        };
                        if raw == 0 {
                            0
                        } else {
                            (i32::from(raw) + i32::from(delta)).rem_euclid(65_536) as u16
                        }
                    };
                    if gid > 0 {
                        out.insert(cp, gid);
                    }
                }
            }
            break;
        }
    }
    out
}

/// Construye una tabla `cmap` con subtabla formato 4 compartida por `(0, 3)` y `(3, 1)`.
fn build_unicode_cmap_table(uni_to_gid: &BTreeMap<u16, u16>) -> Option<Vec<u8>> {
    let entries: Vec<(u16, u16)> = uni_to_gid.iter().map(|(&cp, &g)| (cp, g)).collect();
    if entries.is_empty() {
        return None;
    }
    let mut segs: Vec<(u16, u16, usize)> = Vec::new();
    let mut glyph_ids: Vec<u16> = Vec::new();

    for (cp, gid) in entries {
        if let Some(last) = segs.last_mut()
            && cp == last.1.saturating_add(1)
        {
            last.1 = cp;
            glyph_ids.push(gid);
        } else {
            segs.push((cp, cp, glyph_ids.len()));
            glyph_ids.push(gid);
        }
    }

    let seg_count = segs.len().checked_add(1)?; // + centinela 0xFFFF
    let seg_count_x2 = u16::try_from(seg_count.checked_mul(2)?).ok()?;
    let max_pow2 = seg_count.next_power_of_two() / 2;
    let search_range = u16::try_from(max_pow2.saturating_mul(2).max(2)).ok()?;
    let entry_selector = u16::try_from(max_pow2.max(1).ilog2()).ok()?;
    let range_shift = seg_count_x2.saturating_sub(search_range);

    let sub_len = 16_usize
        .checked_add(seg_count.checked_mul(8)?)?
        .checked_add(glyph_ids.len().checked_mul(2)?)?;
    let mut sub = Vec::with_capacity(sub_len);
    sub.extend_from_slice(&4_u16.to_be_bytes());
    sub.extend_from_slice(&u16::try_from(sub_len).ok()?.to_be_bytes());
    sub.extend_from_slice(&0_u16.to_be_bytes()); // language
    sub.extend_from_slice(&seg_count_x2.to_be_bytes());
    sub.extend_from_slice(&search_range.to_be_bytes());
    sub.extend_from_slice(&entry_selector.to_be_bytes());
    sub.extend_from_slice(&range_shift.to_be_bytes());

    for &(_, end, _) in &segs {
        sub.extend_from_slice(&end.to_be_bytes());
    }
    sub.extend_from_slice(&0xFFFF_u16.to_be_bytes());
    sub.extend_from_slice(&0_u16.to_be_bytes()); // reservedPad

    for &(start, _, _) in &segs {
        sub.extend_from_slice(&start.to_be_bytes());
    }
    sub.extend_from_slice(&0xFFFF_u16.to_be_bytes());

    for _ in 0..seg_count {
        sub.extend_from_slice(&0_i16.to_be_bytes()); // idDelta = 0
    }

    for (idx, &(_, _, gid_start)) in segs.iter().enumerate() {
        let remaining_segs = seg_count - idx;
        let ro_bytes = remaining_segs
            .checked_mul(2)?
            .checked_add(gid_start.checked_mul(2)?)?;
        sub.extend_from_slice(&u16::try_from(ro_bytes).ok()?.to_be_bytes());
    }
    sub.extend_from_slice(&0_u16.to_be_bytes()); // centinela idRangeOffset = 0

    for gid in glyph_ids {
        sub.extend_from_slice(&gid.to_be_bytes());
    }

    let mut cmap = Vec::with_capacity(20 + sub.len());
    cmap.extend_from_slice(&0_u16.to_be_bytes()); // version
    cmap.extend_from_slice(&2_u16.to_be_bytes()); // numTables: (0, 3) y (3, 1)
    for (platform, encoding) in [(0_u16, 3_u16), (3_u16, 1_u16)] {
        cmap.extend_from_slice(&platform.to_be_bytes());
        cmap.extend_from_slice(&encoding.to_be_bytes());
        cmap.extend_from_slice(&20_u32.to_be_bytes());
    }
    cmap.extend_from_slice(&sub);
    Some(cmap)
}

fn table_checksum(data: &[u8]) -> u32 {
    let mut sum = 0_u32;
    let (chunks, rem) = data.as_chunks::<4>();
    for chunk in chunks {
        sum = sum.wrapping_add(u32::from_be_bytes(*chunk));
    }
    if !rem.is_empty() {
        let mut tail = [0_u8; 4];
        tail[..rem.len()].copy_from_slice(rem);
        sum = sum.wrapping_add(u32::from_be_bytes(tail));
    }
    sum
}

fn rebuild_sfnt_with_table(
    original: &[u8],
    tables: &BTreeMap<[u8; 4], (usize, usize)>,
    new_tag: [u8; 4],
    new_data: &[u8],
) -> Option<Vec<u8>> {
    let mut merged: BTreeMap<[u8; 4], Vec<u8>> = BTreeMap::new();
    for (&tag, &(off, len)) in tables {
        let slice = original.get(off..off.checked_add(len)?)?;
        merged.insert(tag, slice.to_vec());
    }
    merged.insert(new_tag, new_data.to_vec());
    if let Some(head) = merged.get_mut(b"head")
        && head.len() >= 12
    {
        head[8..12].copy_from_slice(&[0, 0, 0, 0]);
    }

    let num_tables = merged.len();
    let max_pow2 = num_tables.next_power_of_two() / 2;
    let search_range = u16::try_from(max_pow2.saturating_mul(16)).ok()?;
    let entry_selector = u16::try_from(max_pow2.max(1).ilog2()).ok()?;
    let range_shift = u16::try_from(num_tables.checked_mul(16)?)
        .ok()?
        .saturating_sub(search_range);

    let header_len = 12_usize.checked_add(num_tables.checked_mul(16)?)?;
    let mut out = vec![0_u8; header_len];
    out[0..4].copy_from_slice(original.get(0..4)?);
    out[4..6].copy_from_slice(&u16::try_from(num_tables).ok()?.to_be_bytes());
    out[6..8].copy_from_slice(&search_range.to_be_bytes());
    out[8..10].copy_from_slice(&entry_selector.to_be_bytes());
    out[10..12].copy_from_slice(&range_shift.to_be_bytes());

    let mut head_offset = None;
    for (idx, (&tag, data)) in merged.iter().enumerate() {
        let offset = out.len();
        if tag == *b"head" {
            head_offset = Some(offset);
        }
        let checksum = table_checksum(data);
        let len = u32::try_from(data.len()).ok()?;
        let dir = 12 + idx * 16;
        out[dir..dir + 4].copy_from_slice(&tag);
        out[dir + 4..dir + 8].copy_from_slice(&checksum.to_be_bytes());
        out[dir + 8..dir + 12].copy_from_slice(&u32::try_from(offset).ok()?.to_be_bytes());
        out[dir + 12..dir + 16].copy_from_slice(&len.to_be_bytes());

        out.extend_from_slice(data);
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
    }

    if let Some(h_off) = head_offset
        && h_off + 12 <= out.len()
    {
        let whole_checksum = table_checksum(&out);
        let adj = 0xB1B0_AFBA_u32.wrapping_sub(whole_checksum);
        out[h_off + 8..h_off + 12].copy_from_slice(&adj.to_be_bytes());
    }

    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthetic_unicode_cmap_round_trips_non_contiguous_glyphs() {
        let mut map = BTreeMap::new();
        map.insert(u16::from(b'A'), 10);
        map.insert(u16::from(b'B'), 42);
        map.insert(u16::from(b'C'), 11);
        map.insert(u16::from(b'z'), 7);
        let cmap = build_unicode_cmap_table(&map).expect("cmap");
        let chars = read_unicode_cmap(&cmap, 100).expect("read cmap");
        for ch in ['A', 'B', 'C', 'z'] {
            assert!(chars.contains(&ch), "faltó {ch:?}");
        }
        assert!(!chars.contains(&'D'));
    }

    #[test]
    fn extracts_keylab_mk3_embedded_supply_fonts_when_present() {
        let path = Path::new(
            r"C:\Users\User\Documents\Image-Line\FL Studio\Settings\Hardware\Arturia KeyLab mk3\KeyLab_mk3__1_0__2024_08_27__FL_Studio__DAW_User_Guide.pdf",
        );
        if !path.exists() {
            return;
        }
        let doc = Document::load(path).expect("load keylab mk3");
        let mut found_supply = false;
        for &page_id in doc.get_pages().values() {
            for font in extract_page_fonts_in_doc(&doc, page_id) {
                if font.clean_name.contains("Supply") {
                    found_supply = true;
                    assert!(!font.ttf_bytes.is_empty());
                    assert!(!font.covered_chars.is_empty());
                }
            }
        }
        assert!(found_supply, "no se extrajo ninguna fuente Supply");
    }

    #[test]
    fn find_font_meta_prefers_truetype_covering_text_over_small_type0_subset() {
        let path = Path::new(
            r"C:\Users\User\Documents\Image-Line\FL Studio\Settings\Hardware\Arturia KeyLab mk3\KeyLab_mk3__1_0__2024_08_27__FL_Studio__DAW_User_Guide.pdf",
        );
        if !path.exists() {
            return;
        }
        let doc = Document::load(path).expect("load keylab mk3");
        let page_id = *doc.get_pages().get(&4).expect("page 4");
        let meta = crate::redact::find_font_meta_by_base_name(
            &doc,
            page_id,
            "Supply-Light",
            "2.Script features",
        )
        .expect("meta");
        assert_eq!(meta.font_name.as_deref(), Some(b"TT0".as_slice()));
        assert!(!meta.encoding.is_tounicode() || meta.original_chars.contains(&'2'));
    }
}
