//! Codificación de texto y mapeo `/Encoding` / `/ToUnicode` para fuentes PDF.
//!
//! Resuelve el paso entre códigos de byte crudos en los operadores `Tj`/`TJ` y
//! texto Unicode real, respetando `/WinAnsiEncoding`, `/MacRomanEncoding`,
//! tablas `/Differences` y CMaps `/ToUnicode` (con límites estrictos para
//! protegerse frente a streams malformados o desmesurados).

use std::collections::HashMap;

use lopdf::{Dictionary, Document, Object, StringFormat};

/// Tamaño máximo aceptado para un stream `/ToUnicode` descomprimido (512 KiB).
const MAX_CMAP_BYTES: usize = 512 * 1024;
/// Número máximo de entradas `code -> Unicode` extraídas de un CMap.
const MAX_CMAP_ENTRIES: usize = 8_192;
/// Amplitud máxima permitida para un único rango `beginbfrange`.
const MAX_BFRANGE_SPAN: u32 = 1_024;

/// Entradas `0x80..=0x9F` específicas de `WinAnsiEncoding` (Windows-1252).
const WINANSI_80_9F: [Option<char>; 32] = [
    Some('\u{20AC}'), // 0x80 €
    None,             // 0x81
    Some('\u{201A}'), // 0x82 ‚
    Some('\u{0192}'), // 0x83 ƒ
    Some('\u{201E}'), // 0x84 „
    Some('\u{2026}'), // 0x85 …
    Some('\u{2020}'), // 0x86 †
    Some('\u{2021}'), // 0x87 ‡
    Some('\u{02C6}'), // 0x88 ˆ
    Some('\u{2030}'), // 0x89 ‰
    Some('\u{0160}'), // 0x8A Š
    Some('\u{2039}'), // 0x8B ‹
    Some('\u{0152}'), // 0x8C Œ
    None,             // 0x8D
    Some('\u{017D}'), // 0x8E Ž
    None,             // 0x8F
    None,             // 0x90
    Some('\u{2018}'), // 0x91 ‘
    Some('\u{2019}'), // 0x92 ’
    Some('\u{201C}'), // 0x93 “
    Some('\u{201D}'), // 0x94 ”
    Some('\u{2022}'), // 0x95 •
    Some('\u{2013}'), // 0x96 –
    Some('\u{2014}'), // 0x97 —
    Some('\u{02DC}'), // 0x98 ˜
    Some('\u{2122}'), // 0x99 ™
    Some('\u{0161}'), // 0x9A š
    Some('\u{203A}'), // 0x9B ›
    Some('\u{0153}'), // 0x9C œ
    None,             // 0x9D
    Some('\u{017E}'), // 0x9E ž
    Some('\u{0178}'), // 0x9F Ÿ
];

/// Tabla completa `0x80..=0xFF` de `MacRomanEncoding`.
const MACROMAN_80_FF: [char; 128] = [
    '\u{00C4}', '\u{00C5}', '\u{00C7}', '\u{00C9}', '\u{00D1}', '\u{00D6}', '\u{00DC}', '\u{00E1}',
    '\u{00E0}', '\u{00E2}', '\u{00E4}', '\u{00E3}', '\u{00E5}', '\u{00E7}', '\u{00E9}', '\u{00E8}',
    '\u{00EA}', '\u{00EB}', '\u{00ED}', '\u{00EC}', '\u{00EE}', '\u{00EF}', '\u{00F1}', '\u{00F3}',
    '\u{00F2}', '\u{00F4}', '\u{00F6}', '\u{00F5}', '\u{00FA}', '\u{00F9}', '\u{00FB}', '\u{00FC}',
    '\u{2020}', '\u{00B0}', '\u{00A2}', '\u{00A3}', '\u{00A7}', '\u{2022}', '\u{00B6}', '\u{00DF}',
    '\u{00AE}', '\u{00A9}', '\u{2122}', '\u{00B4}', '\u{00A8}', '\u{2260}', '\u{00C6}', '\u{00D8}',
    '\u{221E}', '\u{00B1}', '\u{2264}', '\u{2265}', '\u{00A5}', '\u{00B5}', '\u{2202}', '\u{2211}',
    '\u{220F}', '\u{03C0}', '\u{222B}', '\u{00AA}', '\u{00BA}', '\u{03A9}', '\u{00E6}', '\u{00F8}',
    '\u{00BF}', '\u{00A1}', '\u{00AC}', '\u{221A}', '\u{0192}', '\u{2248}', '\u{2206}', '\u{00AB}',
    '\u{00BB}', '\u{2026}', '\u{00A0}', '\u{00C0}', '\u{00C3}', '\u{00D5}', '\u{0152}', '\u{0153}',
    '\u{2013}', '\u{2014}', '\u{201C}', '\u{201D}', '\u{2018}', '\u{2019}', '\u{00F7}', '\u{25CA}',
    '\u{00FF}', '\u{0178}', '\u{2044}', '\u{20AC}', '\u{2039}', '\u{203A}', '\u{FB01}', '\u{FB02}',
    '\u{2021}', '\u{00B7}', '\u{201A}', '\u{201E}', '\u{2030}', '\u{00C2}', '\u{00CA}', '\u{00C1}',
    '\u{00CB}', '\u{00C8}', '\u{00CD}', '\u{00CE}', '\u{00CF}', '\u{00CC}', '\u{00D3}', '\u{00D4}',
    '\u{F8FF}', '\u{00D2}', '\u{00DA}', '\u{00DB}', '\u{00D9}', '\u{0131}', '\u{02C6}', '\u{02DC}',
    '\u{00AF}', '\u{02D8}', '\u{02D9}', '\u{02DA}', '\u{00B8}', '\u{02DD}', '\u{02DB}', '\u{02C7}',
];

/// Codifica texto en `WinAnsiEncoding` sustituyendo caracteres no representables por `?`.
///
/// Se mantiene para `AddText`, donde la fuente insertada es Type1 estándar con WinAnsi.
pub(crate) fn encode_winansi_lossy(text: &str) -> Vec<u8> {
    text.chars()
        .map(|ch| encode_winansi_char(ch).unwrap_or(b'?'))
        .collect()
}

fn encode_winansi_char(ch: char) -> Option<u8> {
    if let Some((idx, _)) = WINANSI_80_9F
        .iter()
        .enumerate()
        .find(|(_, entry)| **entry == Some(ch))
    {
        return Some(0x80 + idx as u8);
    }
    let code = ch as u32;
    if code <= 0x7F || (0xA0..=0xFF).contains(&code) {
        Some(code as u8)
    } else {
        None
    }
}

pub(crate) fn decode_winansi_byte(byte: u8) -> Option<char> {
    if (0x80..=0x9F).contains(&byte) {
        WINANSI_80_9F[usize::from(byte - 0x80)]
    } else {
        char::from_u32(u32::from(byte))
    }
}

fn encode_macroman_char(ch: char) -> Option<u8> {
    let code = ch as u32;
    if code <= 0x7F {
        return Some(code as u8);
    }
    MACROMAN_80_FF
        .iter()
        .position(|&entry| entry == ch)
        .map(|idx| 0x80 + idx as u8)
}

fn decode_macroman_byte(byte: u8) -> char {
    if byte < 0x80 {
        byte as char
    } else {
        MACROMAN_80_FF[usize::from(byte - 0x80)]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BaseEncoding {
    WinAnsi,
    MacRoman,
}

impl BaseEncoding {
    fn decode(self, byte: u8) -> Option<char> {
        match self {
            Self::WinAnsi => decode_winansi_byte(byte),
            Self::MacRoman => Some(decode_macroman_byte(byte)),
        }
    }

    fn encode(self, ch: char) -> Option<u8> {
        match self {
            Self::WinAnsi => encode_winansi_char(ch),
            Self::MacRoman => encode_macroman_char(ch),
        }
    }
}

#[derive(Clone, Debug)]
enum EncodingKind {
    Simple {
        base: BaseEncoding,
        overrides: HashMap<u8, String>,
        reverse_overrides: HashMap<char, u8>,
    },
    ToUnicode {
        code_len: usize,
        decode_map: HashMap<Vec<u8>, String>,
        encode_map: HashMap<char, Vec<u8>>,
    },
    /// Fuente compuesta `Type0/CID` de 2 bytes sin `/ToUnicode` válido.
    /// Permite medir y borrar glifos de 2 bytes sin corromper fronteras.
    RawTwoByte,
}

/// Codificación resuelta de una fuente PDF concreta.
#[derive(Clone, Debug)]
pub(crate) struct FontEncoding {
    kind: EncodingKind,
}

impl FontEncoding {
    /// Codificación `WinAnsiEncoding` por defecto (p. ej. fuentes estándar sin diccionario).
    pub(crate) fn winansi() -> Self {
        Self {
            kind: EncodingKind::Simple {
                base: BaseEncoding::WinAnsi,
                overrides: HashMap::new(),
                reverse_overrides: HashMap::new(),
            },
        }
    }

    /// Codificación de 2 bytes sin mapa `/ToUnicode` para fuentes `Type0/CID`.
    pub(crate) fn raw_two_byte() -> Self {
        Self {
            kind: EncodingKind::RawTwoByte,
        }
    }

    /// Resuelve `/ToUnicode`, `/Encoding` y `/Differences` desde el diccionario de la fuente.
    pub(crate) fn from_font_dict(doc: &Document, dict: &Dictionary) -> Self {
        if let Some(cmap) = resolve_tounicode(doc, dict) {
            return Self {
                kind: EncodingKind::ToUnicode {
                    code_len: cmap.code_len,
                    decode_map: cmap.decode_map,
                    encode_map: cmap.encode_map,
                },
            };
        }

        let Some(encoding_obj) = dict.get(b"Encoding").ok() else {
            return Self::winansi();
        };

        let resolved = match encoding_obj {
            Object::Reference(id) => doc.get_object(*id).ok(),
            other => Some(other),
        };

        match resolved {
            Some(Object::Name(name)) => {
                let base = if name == b"MacRomanEncoding" {
                    BaseEncoding::MacRoman
                } else {
                    BaseEncoding::WinAnsi
                };
                Self {
                    kind: EncodingKind::Simple {
                        base,
                        overrides: HashMap::new(),
                        reverse_overrides: HashMap::new(),
                    },
                }
            }
            Some(Object::Dictionary(enc_dict)) => {
                let base = match enc_dict.get(b"BaseEncoding").and_then(Object::as_name) {
                    Ok(b"MacRomanEncoding") => BaseEncoding::MacRoman,
                    _ => BaseEncoding::WinAnsi,
                };
                let (overrides, reverse_overrides) = parse_differences(enc_dict);
                Self {
                    kind: EncodingKind::Simple {
                        base,
                        overrides,
                        reverse_overrides,
                    },
                }
            }
            _ => Self::winansi(),
        }
    }

    /// Longitud fija de cada código de glifo en bytes (`1` o `2`).
    pub(crate) fn code_len(&self) -> usize {
        match &self.kind {
            EncodingKind::Simple { .. } => 1,
            EncodingKind::ToUnicode { code_len, .. } => *code_len,
            EncodingKind::RawTwoByte => 2,
        }
    }

    /// Indica si la fuente dispone de un mapa `/ToUnicode` válido.
    pub(crate) fn is_tounicode(&self) -> bool {
        matches!(self.kind, EncodingKind::ToUnicode { .. })
    }

    /// Pares `(código, char)` disponibles para reconstruir `cmap` Unicode o validar glifos.
    pub(crate) fn code_to_char_pairs(&self) -> Vec<(u32, char)> {
        match &self.kind {
            EncodingKind::Simple {
                base, overrides, ..
            } => {
                let mut out = Vec::with_capacity(224);
                for byte in 0x20_u8..=0xFF {
                    let ch = overrides
                        .get(&byte)
                        .and_then(|text| {
                            let mut chars = text.chars();
                            let ch = chars.next()?;
                            chars.next().is_none().then_some(ch)
                        })
                        .or_else(|| match base {
                            BaseEncoding::WinAnsi => decode_winansi_byte(byte),
                            BaseEncoding::MacRoman => Some(decode_macroman_byte(byte)),
                        });
                    if let Some(ch) = ch {
                        out.push((u32::from(byte), ch));
                    }
                }
                out
            }
            EncodingKind::ToUnicode { decode_map, .. } => {
                let mut out = Vec::with_capacity(decode_map.len());
                for (code_bytes, text) in decode_map {
                    let mut chars = text.chars();
                    let (Some(ch), None) = (chars.next(), chars.next()) else {
                        continue;
                    };
                    let code = code_bytes
                        .iter()
                        .fold(0_u32, |acc, &b| (acc << 8) | u32::from(b));
                    out.push((code, ch));
                }
                out
            }
            EncodingKind::RawTwoByte => Vec::new(),
        }
    }

    /// Formato de cadena PDF preferido al reescribir operadores con esta fuente.
    pub(crate) fn string_format(&self) -> StringFormat {
        if self.code_len() > 1 {
            StringFormat::Hexadecimal
        } else {
            StringFormat::Literal
        }
    }

    /// Decodifica bytes crudos devolviendo el texto UTF-8 y el rango `(raw_start, raw_end)`
    /// correspondiente a cada carácter Unicode emitido.
    pub(crate) fn decode_bytes(&self, bytes: &[u8]) -> (String, Vec<(usize, usize)>) {
        let step = self.code_len().max(1);
        let mut text = String::with_capacity(bytes.len());
        let mut spans = Vec::with_capacity(bytes.len() / step);

        let mut offset = 0_usize;
        while offset + step <= bytes.len() {
            let chunk = &bytes[offset..offset + step];
            match &self.kind {
                EncodingKind::Simple {
                    base, overrides, ..
                } => {
                    let code = chunk[0];
                    if let Some(mapped) = overrides.get(&code) {
                        for ch in mapped.chars() {
                            text.push(ch);
                            spans.push((offset, offset + 1));
                        }
                    } else if let Some(ch) = base.decode(code) {
                        text.push(ch);
                        spans.push((offset, offset + 1));
                    } else {
                        text.push('\u{FFFD}');
                        spans.push((offset, offset + 1));
                    }
                }
                EncodingKind::ToUnicode { decode_map, .. } => {
                    if let Some(mapped) = decode_map.get(chunk) {
                        for ch in mapped.chars() {
                            text.push(ch);
                            spans.push((offset, offset + step));
                        }
                    } else {
                        text.push('\u{FFFD}');
                        spans.push((offset, offset + step));
                    }
                }
                EncodingKind::RawTwoByte => {
                    text.push('\u{FFFD}');
                    spans.push((offset, offset + step));
                }
            }
            offset += step;
        }
        (text, spans)
    }

    /// Codifica texto Unicode de forma estricta usando la codificación real de la fuente.
    ///
    /// Devuelve un error si algún carácter no existe en la codificación o subconjunto
    /// `/ToUnicode`, evitando introducir `?` silenciosos en un reemplazo nativo.
    pub(crate) fn encode_str(&self, text: &str) -> Result<Vec<u8>, crate::error::CodecError> {
        match &self.kind {
            EncodingKind::Simple {
                base,
                overrides,
                reverse_overrides,
            } => {
                let mut out = Vec::with_capacity(text.len());
                for ch in text.chars() {
                    if let Some(&code) = reverse_overrides.get(&ch) {
                        out.push(code);
                    } else if let Some(code) = base.encode(ch)
                        && !overrides.contains_key(&code)
                    {
                        out.push(code);
                    } else {
                        return Err(crate::error::CodecError::UnencodableSimpleChar { ch });
                    }
                }
                Ok(out)
            }
            EncodingKind::ToUnicode {
                code_len,
                encode_map,
                ..
            } => {
                let mut out = Vec::with_capacity(text.chars().count() * (*code_len));
                for ch in text.chars() {
                    let Some(bytes) = encode_map.get(&ch) else {
                        return Err(crate::error::CodecError::UnencodableToUnicodeChar { ch });
                    };
                    out.extend_from_slice(bytes);
                }
                Ok(out)
            }
            EncodingKind::RawTwoByte => Err(crate::error::CodecError::ReadOnlyType0),
        }
    }
}

struct ToUnicodeMap {
    code_len: usize,
    decode_map: HashMap<Vec<u8>, String>,
    encode_map: HashMap<char, Vec<u8>>,
}

fn resolve_tounicode(doc: &Document, font_dict: &Dictionary) -> Option<ToUnicodeMap> {
    let obj = font_dict.get(b"ToUnicode").ok()?;
    let stream = match obj {
        Object::Reference(id) => doc.get_object(*id).ok()?.as_stream().ok()?,
        Object::Stream(stream) => stream,
        _ => return None,
    };
    let decompressed = stream
        .decompressed_content()
        .unwrap_or_else(|_| stream.content.clone());
    if decompressed.len() > MAX_CMAP_BYTES {
        return None;
    }
    parse_tounicode(&decompressed)
}

/// Parsea de forma acotada un stream CMap `/ToUnicode` (`bfchar` y `bfrange`).
fn parse_tounicode(bytes: &[u8]) -> Option<ToUnicodeMap> {
    if bytes.len() > MAX_CMAP_BYTES {
        return None;
    }
    let text = strip_cmap_comments(&String::from_utf8_lossy(bytes));
    let mut code_len: Option<usize> = None;
    let mut decode_map: HashMap<Vec<u8>, String> = HashMap::new();
    let mut encode_map: HashMap<char, Vec<u8>> = HashMap::new();

    let mut pos = 0_usize;
    while pos < text.len() && decode_map.len() < MAX_CMAP_ENTRIES {
        let next_char = text[pos..].find("beginbfchar").map(|idx| pos + idx);
        let next_range = text[pos..].find("beginbfrange").map(|idx| pos + idx);

        let pick_char = match (next_char, next_range) {
            (Some(c), Some(r)) => Some((c < r, c.min(r))),
            (Some(c), None) => Some((true, c)),
            (None, Some(r)) => Some((false, r)),
            (None, None) => None,
        };
        let Some((is_char, section_pos)) = pick_char else {
            break;
        };

        if is_char {
            let start = section_pos + "beginbfchar".len();
            let end_rel = text[start..].find("endbfchar")?;
            let section = &text[start..start + end_rel];
            let tokens = extract_hex_tokens(section);
            for pair in tokens.as_chunks::<2>().0 {
                if decode_map.len() >= MAX_CMAP_ENTRIES {
                    break;
                }
                let src = parse_hex_bytes(pair[0])?;
                let dst = decode_utf16be_hex(pair[1])?;
                if !register_code_len(&mut code_len, src.len()) {
                    return None;
                }
                insert_mapping(&mut decode_map, &mut encode_map, src, dst);
            }
            pos = start + end_rel + "endbfchar".len();
        } else {
            let start = section_pos + "beginbfrange".len();
            let end_rel = text[start..].find("endbfrange")?;
            let section = &text[start..start + end_rel];
            if !parse_bfrange_section(section, &mut code_len, &mut decode_map, &mut encode_map) {
                return None;
            }
            pos = start + end_rel + "endbfrange".len();
        }
    }

    let final_len = code_len?;
    if decode_map.is_empty() {
        return None;
    }
    Some(ToUnicodeMap {
        code_len: final_len,
        decode_map,
        encode_map,
    })
}

fn strip_cmap_comments(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for line in input.lines() {
        let trimmed = match line.find('%') {
            Some(idx) => &line[..idx],
            None => line,
        };
        out.push_str(trimmed);
        out.push('\n');
    }
    out
}

fn register_code_len(current: &mut Option<usize>, len: usize) -> bool {
    if len == 0 || len > 2 {
        return false;
    }
    match current {
        Some(existing) => *existing == len,
        None => {
            *current = Some(len);
            true
        }
    }
}

fn insert_mapping(
    decode_map: &mut HashMap<Vec<u8>, String>,
    encode_map: &mut HashMap<char, Vec<u8>>,
    src: Vec<u8>,
    dst: String,
) {
    if dst.chars().count() == 1
        && let Some(ch) = dst.chars().next()
    {
        encode_map.entry(ch).or_insert_with(|| src.clone());
    }
    decode_map.insert(src, dst);
}

fn parse_bfrange_section(
    section: &str,
    code_len: &mut Option<usize>,
    decode_map: &mut HashMap<Vec<u8>, String>,
    encode_map: &mut HashMap<char, Vec<u8>>,
) -> bool {
    let bytes = section.as_bytes();
    let mut i = 0_usize;

    while i < bytes.len() && decode_map.len() < MAX_CMAP_ENTRIES {
        let Some(start_hex) = next_hex_slice(section, &mut i) else {
            break;
        };
        let Some(end_hex) = next_hex_slice(section, &mut i) else {
            return false;
        };
        let start_bytes = match parse_hex_bytes(start_hex) {
            Some(b) => b,
            None => return false,
        };
        let end_bytes = match parse_hex_bytes(end_hex) {
            Some(b) => b,
            None => return false,
        };
        if start_bytes.len() != end_bytes.len() || !register_code_len(code_len, start_bytes.len()) {
            return false;
        }
        let start_code = bytes_to_u32(&start_bytes);
        let end_code = bytes_to_u32(&end_bytes);
        if end_code < start_code || end_code - start_code > MAX_BFRANGE_SPAN {
            return false;
        }

        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            return false;
        }

        if bytes[i] == b'[' {
            i += 1;
            let mut code = start_code;
            while i < bytes.len() {
                while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                if i < bytes.len() && bytes[i] == b']' {
                    i += 1;
                    break;
                }
                let Some(dst_hex) = next_hex_slice(section, &mut i) else {
                    return false;
                };
                if code <= end_code && decode_map.len() < MAX_CMAP_ENTRIES {
                    let Some(dst) = decode_utf16be_hex(dst_hex) else {
                        return false;
                    };
                    insert_mapping(
                        decode_map,
                        encode_map,
                        u32_to_bytes(code, start_bytes.len()),
                        dst,
                    );
                }
                code = code.saturating_add(1);
            }
        } else {
            let Some(dst_hex) = next_hex_slice(section, &mut i) else {
                return false;
            };
            let Some(mut dst_bytes) = parse_hex_bytes(dst_hex) else {
                return false;
            };
            if dst_bytes.is_empty() || !dst_bytes.len().is_multiple_of(2) {
                return false;
            }
            for code in start_code..=end_code {
                if decode_map.len() >= MAX_CMAP_ENTRIES {
                    break;
                }
                if let Some(dst) = decode_utf16be_bytes(&dst_bytes) {
                    insert_mapping(
                        decode_map,
                        encode_map,
                        u32_to_bytes(code, start_bytes.len()),
                        dst,
                    );
                }
                increment_be_bytes(&mut dst_bytes);
            }
        }
    }
    true
}

fn extract_hex_tokens(section: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut i = 0_usize;
    while let Some(tok) = next_hex_slice(section, &mut i) {
        out.push(tok);
    }
    out
}

fn next_hex_slice<'a>(text: &'a str, cursor: &mut usize) -> Option<&'a str> {
    let rest = &text[*cursor..];
    let open = rest.find('<')?;
    let after_open = *cursor + open + 1;
    let close = text[after_open..].find('>')?;
    let end = after_open + close;
    *cursor = end + 1;
    Some(&text[after_open..end])
}

fn parse_hex_bytes(hex: &str) -> Option<Vec<u8>> {
    let cleaned: Vec<u8> = hex.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if cleaned.is_empty() || !cleaned.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(cleaned.len() / 2);
    for pair in cleaned.as_chunks::<2>().0 {
        let hi = hex_digit(pair[0])?;
        let lo = hex_digit(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Some(out)
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn decode_utf16be_hex(hex: &str) -> Option<String> {
    let bytes = parse_hex_bytes(hex)?;
    decode_utf16be_bytes(&bytes)
}

fn decode_utf16be_bytes(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() || !bytes.len().is_multiple_of(2) {
        return None;
    }
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
        .collect();
    String::from_utf16(&units).ok()
}

fn bytes_to_u32(bytes: &[u8]) -> u32 {
    bytes
        .iter()
        .fold(0_u32, |acc, &b| (acc << 8) | u32::from(b))
}

fn u32_to_bytes(value: u32, len: usize) -> Vec<u8> {
    let full = value.to_be_bytes();
    full[4 - len..].to_vec()
}

fn increment_be_bytes(bytes: &mut [u8]) {
    for b in bytes.iter_mut().rev() {
        let (next, overflow) = b.overflowing_add(1);
        *b = next;
        if !overflow {
            break;
        }
    }
}

fn parse_differences(enc_dict: &Dictionary) -> (HashMap<u8, String>, HashMap<char, u8>) {
    let mut overrides = HashMap::new();
    let mut reverse = HashMap::new();
    let Ok(items) = enc_dict.get(b"Differences").and_then(Object::as_array) else {
        return (overrides, reverse);
    };

    let mut current_code: Option<i64> = None;
    for item in items {
        match item {
            Object::Integer(code) => current_code = Some(*code),
            Object::Name(name) => {
                if let Some(code) = current_code {
                    if (0..256).contains(&code)
                        && let Some(mapped) = glyph_name_to_str(name)
                    {
                        let byte = code as u8;
                        if mapped.chars().count() == 1
                            && let Some(ch) = mapped.chars().next()
                        {
                            reverse.entry(ch).or_insert(byte);
                        }
                        overrides.insert(byte, mapped);
                    }
                    current_code = Some(code.saturating_add(1));
                }
            }
            _ => {}
        }
    }
    (overrides, reverse)
}

/// Convierte un nombre de glifo estándar (AGL / `uniXXXX` / `uXXXX`) a texto Unicode.
fn glyph_name_to_str(name: &[u8]) -> Option<String> {
    if name.len() == 1 && name[0].is_ascii_alphanumeric() {
        return Some((name[0] as char).to_string());
    }
    if let Some(rest) = name.strip_prefix(b"uni")
        && rest.len() >= 4
        && rest.len().is_multiple_of(4)
        && let Ok(text) = std::str::from_utf8(rest)
    {
        let mut out = String::new();
        for chunk in text.as_bytes().as_chunks::<4>().0 {
            let s = std::str::from_utf8(chunk).ok()?;
            let code = u16::from_str_radix(s, 16).ok()?;
            out.push(char::from_u32(u32::from(code))?);
        }
        return Some(out);
    }
    if let Some(rest) = name.strip_prefix(b"u")
        && (4..=6).contains(&rest.len())
        && rest.iter().all(u8::is_ascii_hexdigit)
        && let Ok(s) = std::str::from_utf8(rest)
        && let Ok(code) = u32::from_str_radix(s, 16)
        && let Some(ch) = char::from_u32(code)
    {
        return Some(ch.to_string());
    }

    let mapped = match name {
        b"space" | b"nbspace" => " ",
        b"exclam" => "!",
        b"quotedbl" => "\"",
        b"numbersign" => "#",
        b"dollar" => "$",
        b"percent" => "%",
        b"ampersand" => "&",
        b"quotesingle" | b"quoteright" => "'",
        b"parenleft" => "(",
        b"parenright" => ")",
        b"asterisk" => "*",
        b"plus" => "+",
        b"comma" => ",",
        b"hyphen" | b"minus" => "-",
        b"period" => ".",
        b"slash" => "/",
        b"zero" => "0",
        b"one" => "1",
        b"two" => "2",
        b"three" => "3",
        b"four" => "4",
        b"five" => "5",
        b"six" => "6",
        b"seven" => "7",
        b"eight" => "8",
        b"nine" => "9",
        b"colon" => ":",
        b"semicolon" => ";",
        b"less" => "<",
        b"equal" => "=",
        b"greater" => ">",
        b"question" => "?",
        b"at" => "@",
        b"bracketleft" => "[",
        b"backslash" => "\\",
        b"bracketright" => "]",
        b"asciicircum" => "^",
        b"underscore" => "_",
        b"grave" => "`",
        b"braceleft" => "{",
        b"bar" => "|",
        b"braceright" => "}",
        b"asciitilde" => "~",
        b"exclamdown" => "\u{00A1}",
        b"cent" => "\u{00A2}",
        b"sterling" => "\u{00A3}",
        b"yen" => "\u{00A5}",
        b"section" => "\u{00A7}",
        b"copyright" => "\u{00A9}",
        b"ordfeminine" => "\u{00AA}",
        b"guillemotleft" => "\u{00AB}",
        b"registered" => "\u{00AE}",
        b"degree" => "\u{00B0}",
        b"plusminus" => "\u{00B1}",
        b"paragraph" => "\u{00B6}",
        b"periodcentered" => "\u{00B7}",
        b"ordmasculine" => "\u{00BA}",
        b"guillemotright" => "\u{00BB}",
        b"questiondown" => "\u{00BF}",
        b"Agrave" => "\u{00C0}",
        b"Aacute" => "\u{00C1}",
        b"Acircumflex" => "\u{00C2}",
        b"Atilde" => "\u{00C3}",
        b"Adieresis" => "\u{00C4}",
        b"Aring" => "\u{00C5}",
        b"AE" => "\u{00C6}",
        b"Ccedilla" => "\u{00C7}",
        b"Egrave" => "\u{00C8}",
        b"Eacute" => "\u{00C9}",
        b"Ecircumflex" => "\u{00CA}",
        b"Edieresis" => "\u{00CB}",
        b"Igrave" => "\u{00CC}",
        b"Iacute" => "\u{00CD}",
        b"Icircumflex" => "\u{00CE}",
        b"Idieresis" => "\u{00CF}",
        b"Ntilde" => "\u{00D1}",
        b"Ograve" => "\u{00D2}",
        b"Oacute" => "\u{00D3}",
        b"Ocircumflex" => "\u{00D4}",
        b"Otilde" => "\u{00D5}",
        b"Odieresis" => "\u{00D6}",
        b"Ugrave" => "\u{00D9}",
        b"Uacute" => "\u{00DA}",
        b"Ucircumflex" => "\u{00DB}",
        b"Udieresis" => "\u{00DC}",
        b"Yacute" => "\u{00DD}",
        b"germandbls" => "\u{00DF}",
        b"agrave" => "\u{00E0}",
        b"aacute" => "\u{00E1}",
        b"acircumflex" => "\u{00E2}",
        b"atilde" => "\u{00E3}",
        b"adieresis" => "\u{00E4}",
        b"aring" => "\u{00E5}",
        b"ae" => "\u{00E6}",
        b"ccedilla" => "\u{00E7}",
        b"egrave" => "\u{00E8}",
        b"eacute" => "\u{00E9}",
        b"ecircumflex" => "\u{00EA}",
        b"edieresis" => "\u{00EB}",
        b"igrave" => "\u{00EC}",
        b"iacute" => "\u{00ED}",
        b"icircumflex" => "\u{00EE}",
        b"idieresis" => "\u{00EF}",
        b"ntilde" => "\u{00F1}",
        b"ograve" => "\u{00F2}",
        b"oacute" => "\u{00F3}",
        b"ocircumflex" => "\u{00F4}",
        b"otilde" => "\u{00F5}",
        b"odieresis" => "\u{00F6}",
        b"divide" => "\u{00F7}",
        b"oslash" => "\u{00F8}",
        b"ugrave" => "\u{00F9}",
        b"uacute" => "\u{00FA}",
        b"ucircumflex" => "\u{00FB}",
        b"udieresis" => "\u{00FC}",
        b"yacute" => "\u{00FD}",
        b"ydieresis" => "\u{00FF}",
        b"Euro" => "\u{20AC}",
        b"bullet" => "\u{2022}",
        b"ellipsis" => "\u{2026}",
        b"endash" => "\u{2013}",
        b"emdash" => "\u{2014}",
        b"quoteleft" => "\u{2018}",
        b"quotedblleft" => "\u{201C}",
        b"quotedblright" => "\u{201D}",
        b"trademark" => "\u{2122}",
        b"guilsinglleft" => "\u{2039}",
        b"guilsinglright" => "\u{203A}",
        b"fi" => "fi",
        b"fl" => "fl",
        b"ff" => "ff",
        b"ffi" => "ffi",
        b"ffl" => "ffl",
        _ => return None,
    };
    Some(mapped.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tounicode_bfchar_and_bfrange() {
        let cmap = br#"
/CIDInit /ProcSet findresource begin
12 dict begin
begincmap
1 begincodespacerange
<0000> <FFFF>
endcodespacerange
2 beginbfchar
<0001> <0048>
<0002> <00F1>
endbfchar
1 beginbfrange
<0003> <0005> <0061>
endbfrange
1 beginbfrange
<0006> <0007> [<006F> <0020>]
endbfrange
endcmap
"#;
        let parsed = parse_tounicode(cmap).expect("cmap válido");
        assert_eq!(parsed.code_len, 2);
        let encoding = FontEncoding {
            kind: EncodingKind::ToUnicode {
                code_len: parsed.code_len,
                decode_map: parsed.decode_map,
                encode_map: parsed.encode_map,
            },
        };
        let raw = [0x00, 0x01, 0x00, 0x03, 0x00, 0x02, 0x00, 0x06];
        let (decoded, spans) = encoding.decode_bytes(&raw);
        assert_eq!(decoded, "Haño");
        assert_eq!(spans, vec![(0, 2), (2, 4), (4, 6), (6, 8)]);

        let reencoded = encoding.encode_str("año").expect("re-encode");
        assert_eq!(reencoded, vec![0x00, 0x03, 0x00, 0x02, 0x00, 0x06]);
        assert!(encoding.encode_str("z").is_err());
    }

    #[test]
    fn rejects_excessive_bfrange_span() {
        let cmap = br#"
1 beginbfrange
<0000> <FFFF> <0000>
endbfrange
"#;
        assert!(parse_tounicode(cmap).is_none());
    }

    #[test]
    fn differences_encoding_decodes_and_encodes_custom_codes() {
        let enc_dict = Dictionary::from_iter(vec![
            ("BaseEncoding", Object::Name(b"WinAnsiEncoding".to_vec())),
            (
                "Differences",
                Object::Array(vec![
                    Object::Integer(130),
                    Object::Name(b"ntilde".to_vec()),
                    Object::Name(b"Euro".to_vec()),
                ]),
            ),
        ]);
        let font_dict = Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Font".to_vec())),
            ("Subtype", Object::Name(b"Type1".to_vec())),
            ("Encoding", Object::Dictionary(enc_dict)),
        ]);
        let doc = Document::with_version("1.5");
        let encoding = FontEncoding::from_font_dict(&doc, &font_dict);

        let (decoded, _) = encoding.decode_bytes(&[b'a', 130, b'o', b' ', 131]);
        assert_eq!(decoded, "año €");
        assert_eq!(
            encoding.encode_str("año €").expect("encode"),
            vec![b'a', 130, b'o', b' ', 131]
        );
    }

    #[test]
    fn macroman_round_trips_spanish_accents() {
        let font_dict = Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Font".to_vec())),
            ("Subtype", Object::Name(b"Type1".to_vec())),
            ("Encoding", Object::Name(b"MacRomanEncoding".to_vec())),
        ]);
        let doc = Document::with_version("1.5");
        let encoding = FontEncoding::from_font_dict(&doc, &font_dict);
        let bytes = encoding.encode_str("café ñ").expect("macroman encode");
        assert_ne!(bytes[3], 0xE9); // MacRoman é es 0x8E, no WinAnsi 0xE9.
        let (decoded, _) = encoding.decode_bytes(&bytes);
        assert_eq!(decoded, "café ñ");
    }

    #[test]
    fn tounicode_ignores_comments_and_non_utf8_comment_bytes() {
        let mut cmap = b"% comentario con <FFFF> y byte latin1: ".to_vec();
        cmap.push(0xE1);
        cmap.extend_from_slice(
            br#"
1 beginbfchar
<0001> <0041> % comentario <0099>
<0002> <0042>
endbfchar
"#,
        );
        let parsed = parse_tounicode(&cmap).expect("cmap con comentarios");
        assert_eq!(parsed.code_len, 2);
        assert_eq!(
            parsed.decode_map.get(&vec![0x00, 0x01]).map(String::as_str),
            Some("A")
        );
        assert_eq!(
            parsed.decode_map.get(&vec![0x00, 0x02]).map(String::as_str),
            Some("B")
        );
        assert_eq!(parsed.decode_map.len(), 2);
    }

    #[test]
    fn tounicode_handles_bfrange_span_up_to_1024() {
        let cmap = br#"
1 beginbfrange
<0000> <02FF> <0020>
endbfrange
"#;
        let parsed = parse_tounicode(cmap).expect("rango 768 glifos");
        assert_eq!(parsed.decode_map.len(), 768);
        assert_eq!(
            parsed.decode_map.get(&vec![0x00, 0x00]).map(String::as_str),
            Some(" ")
        );
    }

    #[test]
    fn raw_two_byte_steps_in_pairs_and_rejects_encode() {
        let enc = FontEncoding::raw_two_byte();
        assert_eq!(enc.code_len(), 2);
        assert_eq!(enc.string_format(), StringFormat::Hexadecimal);
        let (decoded, spans) = enc.decode_bytes(&[0x00, 0x01, 0x00, 0x02]);
        assert_eq!(decoded.chars().count(), 2);
        assert_eq!(spans, vec![(0, 2), (2, 4)]);
        assert!(enc.encode_str("A").is_err());
    }
}
