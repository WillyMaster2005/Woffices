//! Fuentes OFL estáticas integradas y lector mínimo de métricas TrueType.
//!
//! Mantiene `woffices-core` libre de dependencias externas y sin `unsafe`:
//! solo lee las tablas `head`, `hhea`, `hmtx`, `OS/2`, `post` y `cmap` (formato 4)
//! para calcular anchos exactos y construir descriptores `/FontFile2` en PDF.

use std::sync::LazyLock;

use crate::PdfFontFamily;

const OPEN_SANS_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/OpenSans-Regular.ttf");
const OPEN_SANS_BOLD: &[u8] = include_bytes!("../../../assets/fonts/OpenSans-Bold.ttf");
const OPEN_SANS_ITALIC: &[u8] = include_bytes!("../../../assets/fonts/OpenSans-Italic.ttf");
const OPEN_SANS_BOLD_ITALIC: &[u8] =
    include_bytes!("../../../assets/fonts/OpenSans-BoldItalic.ttf");

const MONTSERRAT_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Montserrat-Regular.ttf");
const MONTSERRAT_BOLD: &[u8] = include_bytes!("../../../assets/fonts/Montserrat-Bold.ttf");
const MONTSERRAT_ITALIC: &[u8] = include_bytes!("../../../assets/fonts/Montserrat-Italic.ttf");
const MONTSERRAT_BOLD_ITALIC: &[u8] =
    include_bytes!("../../../assets/fonts/Montserrat-BoldItalic.ttf");

const LORA_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Lora-Regular.ttf");
const LORA_BOLD: &[u8] = include_bytes!("../../../assets/fonts/Lora-Bold.ttf");
const LORA_ITALIC: &[u8] = include_bytes!("../../../assets/fonts/Lora-Italic.ttf");
const LORA_BOLD_ITALIC: &[u8] = include_bytes!("../../../assets/fonts/Lora-BoldItalic.ttf");

const ROBOTO_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Roboto-Regular.ttf");
const ROBOTO_BOLD: &[u8] = include_bytes!("../../../assets/fonts/Roboto-Bold.ttf");
const ROBOTO_ITALIC: &[u8] = include_bytes!("../../../assets/fonts/Roboto-Italic.ttf");
const ROBOTO_BOLD_ITALIC: &[u8] = include_bytes!("../../../assets/fonts/Roboto-BoldItalic.ttf");

const POPPINS_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Poppins-Regular.ttf");
const POPPINS_BOLD: &[u8] = include_bytes!("../../../assets/fonts/Poppins-Bold.ttf");
const POPPINS_ITALIC: &[u8] = include_bytes!("../../../assets/fonts/Poppins-Italic.ttf");
const POPPINS_BOLD_ITALIC: &[u8] = include_bytes!("../../../assets/fonts/Poppins-BoldItalic.ttf");

const MERRIWEATHER_REGULAR: &[u8] =
    include_bytes!("../../../assets/fonts/Merriweather-Regular.ttf");
const MERRIWEATHER_BOLD: &[u8] = include_bytes!("../../../assets/fonts/Merriweather-Bold.ttf");
const MERRIWEATHER_ITALIC: &[u8] = include_bytes!("../../../assets/fonts/Merriweather-Italic.ttf");
const MERRIWEATHER_BOLD_ITALIC: &[u8] =
    include_bytes!("../../../assets/fonts/Merriweather-BoldItalic.ttf");

const JETBRAINS_MONO_REGULAR: &[u8] =
    include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf");
const JETBRAINS_MONO_BOLD: &[u8] = include_bytes!("../../../assets/fonts/JetBrainsMono-Bold.ttf");
const JETBRAINS_MONO_ITALIC: &[u8] =
    include_bytes!("../../../assets/fonts/JetBrainsMono-Italic.ttf");
const JETBRAINS_MONO_BOLD_ITALIC: &[u8] =
    include_bytes!("../../../assets/fonts/JetBrainsMono-BoldItalic.ttf");

/// Métricas TrueType necesarias para layout exacto y descriptores PDF `/FontDescriptor`.
#[derive(Clone, Debug)]
pub struct TtfMetrics {
    pub units_per_em: u16,
    pub ascender: i16,
    pub descender: i16,
    pub cap_height: i16,
    pub bbox: [i16; 4],
    pub italic_angle: f32,
    num_h_metrics: usize,
    advances: Vec<u16>,
    cmap_segments: Vec<CmapSegment>,
}

#[derive(Clone, Copy, Debug)]
struct CmapSegment {
    start_code: u16,
    end_code: u16,
    id_delta: i16,
    id_range_offset: u16,
    range_pos: usize,
}

impl TtfMetrics {
    fn from_bytes(data: &[u8]) -> Option<Self> {
        let num_tables = usize::from(read_u16(data, 4)?);
        let mut head_off = None;
        let mut hhea_off = None;
        let mut hmtx_off = None;
        let mut os2_off = None;
        let mut post_off = None;
        let mut cmap_off = None;
        for i in 0..num_tables {
            let entry = 12_usize.checked_add(i.checked_mul(16)?)?;
            let tag = data.get(entry..entry.checked_add(4)?)?;
            let offset = usize::try_from(read_u32(data, entry.checked_add(8)?)?).ok()?;
            match tag {
                b"head" => head_off = Some(offset),
                b"hhea" => hhea_off = Some(offset),
                b"hmtx" => hmtx_off = Some(offset),
                b"OS/2" => os2_off = Some(offset),
                b"post" => post_off = Some(offset),
                b"cmap" => cmap_off = Some(offset),
                _ => {}
            }
        }

        let head = head_off?;
        let hhea = hhea_off?;
        let hmtx = hmtx_off?;
        let cmap = cmap_off?;

        let units_per_em = read_u16(data, head.checked_add(18)?)?;
        if units_per_em == 0 {
            return None;
        }
        let bbox = [
            read_i16(data, head.checked_add(36)?),
            read_i16(data, head.checked_add(38)?),
            read_i16(data, head.checked_add(40)?),
            read_i16(data, head.checked_add(42)?),
        ];
        let bbox = [bbox[0]?, bbox[1]?, bbox[2]?, bbox[3]?];

        let ascender = read_i16(data, hhea.checked_add(4)?)?;
        let descender = read_i16(data, hhea.checked_add(6)?)?;
        let num_h_metrics = usize::from(read_u16(data, hhea.checked_add(34)?)?);
        if num_h_metrics == 0 {
            return None;
        }

        let mut advances = Vec::with_capacity(num_h_metrics);
        for gid in 0..num_h_metrics {
            let pos = hmtx.checked_add(gid.checked_mul(4)?)?;
            advances.push(read_u16(data, pos)?);
        }

        let cap_height = os2_off
            .and_then(|off| {
                let version = read_u16(data, off)?;
                (version >= 2)
                    .then(|| read_i16(data, off.checked_add(88)?))
                    .flatten()
            })
            .filter(|&h| h > 0)
            .unwrap_or((f32::from(ascender) * 0.72).round() as i16);

        let italic_angle = post_off
            .and_then(|off| read_i32(data, off.checked_add(4)?))
            .map_or(0.0, |fixed| (fixed as f32) / 65_536.0);

        let cmap_segments = parse_cmap_format4(data, cmap)?;
        Some(Self {
            units_per_em,
            ascender,
            descender,
            cap_height,
            bbox,
            italic_angle,
            num_h_metrics,
            advances,
            cmap_segments,
        })
    }

    /// Escala una coordenada vertical/horizontal del `.ttf` a milésimas de em (espacio PDF).
    #[must_use]
    pub fn to_pdf_units(&self, value: i16) -> i64 {
        ((f64::from(value) * 1000.0) / f64::from(self.units_per_em)).round() as i64
    }

    /// Busca el avance de un carácter Unicode en `em` (`0.5` si no existe en `cmap`).
    #[must_use]
    pub fn char_width_em(&self, ch: char, raw_ttf: &[u8]) -> f32 {
        let ch_norm = if ch == '\u{00a0}' { ' ' } else { ch };
        let Ok(cp) = u16::try_from(ch_norm as u32) else {
            return 0.5;
        };
        let Some(gid) = self.glyph_id(cp, raw_ttf) else {
            return 0.5;
        };
        let idx = usize::from(gid).min(self.num_h_metrics.saturating_sub(1));
        self.advances
            .get(idx)
            .map_or(0.5, |&adv| f32::from(adv) / f32::from(self.units_per_em))
    }

    /// Construye la tabla `/Widths` de 256 códigos en milésimas de em usando `decoder`.
    #[must_use]
    pub fn pdf_widths_256(&self, raw_ttf: &[u8], decoder: impl Fn(u8) -> Option<char>) -> Vec<i64> {
        let fallback = self
            .advances
            .first()
            .map_or(500_i64, |&adv| self.to_pdf_units(adv as i16));
        (0_u8..=255)
            .map(|byte| {
                let Some(ch) = decoder(byte) else {
                    return fallback;
                };
                let Ok(cp) = u16::try_from(ch as u32) else {
                    return fallback;
                };
                let Some(gid) = self.glyph_id(cp, raw_ttf) else {
                    return fallback;
                };
                let idx = usize::from(gid).min(self.num_h_metrics.saturating_sub(1));
                self.advances.get(idx).map_or(fallback, |&adv| {
                    ((f64::from(adv) * 1000.0) / f64::from(self.units_per_em)).round() as i64
                })
            })
            .collect()
    }

    fn glyph_id(&self, cp: u16, raw_ttf: &[u8]) -> Option<u16> {
        let seg = self
            .cmap_segments
            .iter()
            .find(|s| cp >= s.start_code && cp <= s.end_code)?;
        if seg.id_range_offset == 0 {
            return Some(cp.wrapping_add(seg.id_delta as u16));
        }
        let delta_bytes = usize::from(cp.saturating_sub(seg.start_code)).checked_mul(2)?;
        let pos = seg
            .range_pos
            .checked_add(usize::from(seg.id_range_offset))?
            .checked_add(delta_bytes)?;
        let g = read_u16(raw_ttf, pos)?;
        if g == 0 {
            Some(0)
        } else {
            Some(g.wrapping_add(seg.id_delta as u16))
        }
    }
}

fn parse_cmap_format4(data: &[u8], cmap_off: usize) -> Option<Vec<CmapSegment>> {
    let num_sub = usize::from(read_u16(data, cmap_off.checked_add(2)?)?);
    let mut sub_off = None;
    for i in 0..num_sub {
        let rec = cmap_off.checked_add(4)?.checked_add(i.checked_mul(8)?)?;
        let plat_id = read_u16(data, rec)?;
        let enc_id = read_u16(data, rec.checked_add(2)?)?;
        if (plat_id == 3 && enc_id == 1) || (plat_id == 0 && enc_id == 3) {
            let rel = usize::try_from(read_u32(data, rec.checked_add(4)?)?).ok()?;
            sub_off = Some(cmap_off.checked_add(rel)?);
            break;
        }
    }
    let sub = sub_off?;
    if read_u16(data, sub)? != 4 {
        return None;
    }
    let seg_count = usize::from(read_u16(data, sub.checked_add(6)?)?) / 2;
    let end_base = sub.checked_add(14)?;
    let start_base = end_base
        .checked_add(seg_count.checked_mul(2)?)?
        .checked_add(2)?;
    let delta_base = start_base.checked_add(seg_count.checked_mul(2)?)?;
    let range_base = delta_base.checked_add(seg_count.checked_mul(2)?)?;
    let mut segments = Vec::with_capacity(seg_count);
    for i in 0..seg_count {
        let off = i.checked_mul(2)?;
        segments.push(CmapSegment {
            start_code: read_u16(data, start_base.checked_add(off)?)?,
            end_code: read_u16(data, end_base.checked_add(off)?)?,
            id_delta: read_i16(data, delta_base.checked_add(off)?)?,
            id_range_offset: read_u16(data, range_base.checked_add(off)?)?,
            range_pos: range_base.checked_add(off)?,
        });
    }
    Some(segments)
}

fn read_u16(data: &[u8], off: usize) -> Option<u16> {
    let bytes = data.get(off..off.checked_add(2)?)?;
    Some(u16::from_be_bytes([bytes[0], bytes[1]]))
}

fn read_i16(data: &[u8], off: usize) -> Option<i16> {
    let bytes = data.get(off..off.checked_add(2)?)?;
    Some(i16::from_be_bytes([bytes[0], bytes[1]]))
}

fn read_u32(data: &[u8], off: usize) -> Option<u32> {
    let bytes = data.get(off..off.checked_add(4)?)?;
    Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn read_i32(data: &[u8], off: usize) -> Option<i32> {
    let bytes = data.get(off..off.checked_add(4)?)?;
    Some(i32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// Información de una fuente OFL integrada identificada por su nombre PostScript.
#[derive(Clone, Copy, Debug)]
pub struct EmbeddedFontRef {
    pub family: PdfFontFamily,
    pub bold: bool,
    pub italic: bool,
    pub postscript_name: &'static str,
    pub ttf_bytes: &'static [u8],
}

/// Devuelve los bytes `.ttf` de una fuente integrada OFL si `family` lo es.
#[must_use]
pub const fn embedded_font_bytes(
    family: PdfFontFamily,
    bold: bool,
    italic: bool,
) -> Option<&'static [u8]> {
    match (family, bold, italic) {
        (PdfFontFamily::OpenSans, false, false) => Some(OPEN_SANS_REGULAR),
        (PdfFontFamily::OpenSans, true, false) => Some(OPEN_SANS_BOLD),
        (PdfFontFamily::OpenSans, false, true) => Some(OPEN_SANS_ITALIC),
        (PdfFontFamily::OpenSans, true, true) => Some(OPEN_SANS_BOLD_ITALIC),
        (PdfFontFamily::Montserrat, false, false) => Some(MONTSERRAT_REGULAR),
        (PdfFontFamily::Montserrat, true, false) => Some(MONTSERRAT_BOLD),
        (PdfFontFamily::Montserrat, false, true) => Some(MONTSERRAT_ITALIC),
        (PdfFontFamily::Montserrat, true, true) => Some(MONTSERRAT_BOLD_ITALIC),
        (PdfFontFamily::Lora, false, false) => Some(LORA_REGULAR),
        (PdfFontFamily::Lora, true, false) => Some(LORA_BOLD),
        (PdfFontFamily::Lora, false, true) => Some(LORA_ITALIC),
        (PdfFontFamily::Lora, true, true) => Some(LORA_BOLD_ITALIC),
        (PdfFontFamily::Roboto, false, false) => Some(ROBOTO_REGULAR),
        (PdfFontFamily::Roboto, true, false) => Some(ROBOTO_BOLD),
        (PdfFontFamily::Roboto, false, true) => Some(ROBOTO_ITALIC),
        (PdfFontFamily::Roboto, true, true) => Some(ROBOTO_BOLD_ITALIC),
        (PdfFontFamily::Poppins, false, false) => Some(POPPINS_REGULAR),
        (PdfFontFamily::Poppins, true, false) => Some(POPPINS_BOLD),
        (PdfFontFamily::Poppins, false, true) => Some(POPPINS_ITALIC),
        (PdfFontFamily::Poppins, true, true) => Some(POPPINS_BOLD_ITALIC),
        (PdfFontFamily::Merriweather, false, false) => Some(MERRIWEATHER_REGULAR),
        (PdfFontFamily::Merriweather, true, false) => Some(MERRIWEATHER_BOLD),
        (PdfFontFamily::Merriweather, false, true) => Some(MERRIWEATHER_ITALIC),
        (PdfFontFamily::Merriweather, true, true) => Some(MERRIWEATHER_BOLD_ITALIC),
        (PdfFontFamily::JetBrainsMono, false, false) => Some(JETBRAINS_MONO_REGULAR),
        (PdfFontFamily::JetBrainsMono, true, false) => Some(JETBRAINS_MONO_BOLD),
        (PdfFontFamily::JetBrainsMono, false, true) => Some(JETBRAINS_MONO_ITALIC),
        (PdfFontFamily::JetBrainsMono, true, true) => Some(JETBRAINS_MONO_BOLD_ITALIC),
        (PdfFontFamily::Helvetica | PdfFontFamily::Times | PdfFontFamily::Courier, _, _) => None,
    }
}

/// Localiza una fuente OFL integrada a partir de su nombre PostScript (`BaseFont`).
#[must_use]
pub fn embedded_font_by_postscript_name(name: &str) -> Option<EmbeddedFontRef> {
    for family in PdfFontFamily::EMBEDDED {
        for bold in [false, true] {
            for italic in [false, true] {
                let ps = family.base_font_name(bold, italic);
                if ps == name {
                    let ttf_bytes = embedded_font_bytes(family, bold, italic)?;
                    return Some(EmbeddedFontRef {
                        family,
                        bold,
                        italic,
                        postscript_name: ps,
                        ttf_bytes,
                    });
                }
            }
        }
    }
    None
}

static PARSED_CACHE: [LazyLock<Option<TtfMetrics>>; 28] = [
    LazyLock::new(|| TtfMetrics::from_bytes(OPEN_SANS_REGULAR)),
    LazyLock::new(|| TtfMetrics::from_bytes(OPEN_SANS_BOLD)),
    LazyLock::new(|| TtfMetrics::from_bytes(OPEN_SANS_ITALIC)),
    LazyLock::new(|| TtfMetrics::from_bytes(OPEN_SANS_BOLD_ITALIC)),
    LazyLock::new(|| TtfMetrics::from_bytes(MONTSERRAT_REGULAR)),
    LazyLock::new(|| TtfMetrics::from_bytes(MONTSERRAT_BOLD)),
    LazyLock::new(|| TtfMetrics::from_bytes(MONTSERRAT_ITALIC)),
    LazyLock::new(|| TtfMetrics::from_bytes(MONTSERRAT_BOLD_ITALIC)),
    LazyLock::new(|| TtfMetrics::from_bytes(LORA_REGULAR)),
    LazyLock::new(|| TtfMetrics::from_bytes(LORA_BOLD)),
    LazyLock::new(|| TtfMetrics::from_bytes(LORA_ITALIC)),
    LazyLock::new(|| TtfMetrics::from_bytes(LORA_BOLD_ITALIC)),
    LazyLock::new(|| TtfMetrics::from_bytes(ROBOTO_REGULAR)),
    LazyLock::new(|| TtfMetrics::from_bytes(ROBOTO_BOLD)),
    LazyLock::new(|| TtfMetrics::from_bytes(ROBOTO_ITALIC)),
    LazyLock::new(|| TtfMetrics::from_bytes(ROBOTO_BOLD_ITALIC)),
    LazyLock::new(|| TtfMetrics::from_bytes(POPPINS_REGULAR)),
    LazyLock::new(|| TtfMetrics::from_bytes(POPPINS_BOLD)),
    LazyLock::new(|| TtfMetrics::from_bytes(POPPINS_ITALIC)),
    LazyLock::new(|| TtfMetrics::from_bytes(POPPINS_BOLD_ITALIC)),
    LazyLock::new(|| TtfMetrics::from_bytes(MERRIWEATHER_REGULAR)),
    LazyLock::new(|| TtfMetrics::from_bytes(MERRIWEATHER_BOLD)),
    LazyLock::new(|| TtfMetrics::from_bytes(MERRIWEATHER_ITALIC)),
    LazyLock::new(|| TtfMetrics::from_bytes(MERRIWEATHER_BOLD_ITALIC)),
    LazyLock::new(|| TtfMetrics::from_bytes(JETBRAINS_MONO_REGULAR)),
    LazyLock::new(|| TtfMetrics::from_bytes(JETBRAINS_MONO_BOLD)),
    LazyLock::new(|| TtfMetrics::from_bytes(JETBRAINS_MONO_ITALIC)),
    LazyLock::new(|| TtfMetrics::from_bytes(JETBRAINS_MONO_BOLD_ITALIC)),
];

/// Devuelve las métricas cacheadas para una variante OFL integrada.
#[must_use]
pub fn embedded_font_metrics(
    family: PdfFontFamily,
    bold: bool,
    italic: bool,
) -> Option<&'static TtfMetrics> {
    let base = match family {
        PdfFontFamily::OpenSans => 0,
        PdfFontFamily::Montserrat => 4,
        PdfFontFamily::Lora => 8,
        PdfFontFamily::Roboto => 12,
        PdfFontFamily::Poppins => 16,
        PdfFontFamily::Merriweather => 20,
        PdfFontFamily::JetBrainsMono => 24,
        PdfFontFamily::Helvetica | PdfFontFamily::Times | PdfFontFamily::Courier => return None,
    };
    let style = (usize::from(bold)) + (usize::from(italic) * 2);
    PARSED_CACHE.get(base + style)?.as_ref()
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "pruebas unitarias")]
mod tests {
    use super::*;

    #[test]
    fn all_embedded_ofl_fonts_parse_and_cover_spanish_glyphs() {
        for family in PdfFontFamily::EMBEDDED {
            for bold in [false, true] {
                for italic in [false, true] {
                    let bytes = embedded_font_bytes(family, bold, italic).expect("ttf bytes");
                    let metrics = embedded_font_metrics(family, bold, italic).expect("metrics");
                    assert!(metrics.units_per_em >= 1000);
                    assert!(metrics.ascender > 0);
                    assert!(metrics.descender < 0);
                    assert!(metrics.cap_height > 0);
                    for ch in "AaZz09áéíóúüñÁÉÍÓÚÜÑ¿¡«»–—…€".chars() {
                        let w = metrics.char_width_em(ch, bytes);
                        assert!(w > 0.1 && w < 2.0, "{family:?} {ch:?}: {w}");
                    }
                    let ps = family.base_font_name(bold, italic);
                    assert!(embedded_font_by_postscript_name(ps).is_some());
                }
            }
        }
    }
}
