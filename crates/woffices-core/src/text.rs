//! Normalización de texto por página, detección de escaneados y extractos.
//!
//! Estas funciones son puras y viven en el dominio (`03-diseno-detallado.md`
//! §§ 7.3 y 7.5): ni la extracción con PDFium ni el índice Tantivy deciden qué
//! es un PDF escaneado o cómo se recorta un fragmento UTF-8.

use crate::DocumentMetadata;

/// Límite duro de bytes UTF-8 por página tras normalizar (`03-diseno-detallado.md` §7.3).
pub const MAX_PAGE_TEXT_BYTES: usize = 1_048_576;

/// Longitud recomendada en caracteres para un extracto de búsqueda.
pub const DEFAULT_SNIPPET_CHARS: usize = 240;

/// Umbral mínimo de caracteres totales por debajo del cual un PDF se considera escaneado.
pub const SCANNED_MIN_TOTAL_CHARS: u64 = 100;

/// Umbral de caracteres por página para considerar que una hoja apenas tiene texto.
pub const SCANNED_SPARSE_PAGE_CHARS: u32 = 20;

/// Resolución OCR rápida en puntos por pulgada (menor uso de RAM/CPU).
pub const OCR_MIN_DPI: u16 = 150;

/// Resolución OCR equilibrada predeterminada (~3.87 MB `Gray8` por hoja A4).
pub const OCR_DEFAULT_DPI: u16 = 200;

/// Resolución OCR de alta calidad en puntos por pulgada.
pub const OCR_MAX_DPI: u16 = 300;

/// Origen de la capa de texto indexada para un documento.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextSource {
    /// Texto extraído directamente del PDF por PDFium.
    #[default]
    Native,
    /// Texto reconocido localmente mediante OCR (al menos en parte del documento).
    Ocr,
}

impl TextSource {
    /// Identificador estable para almacenamiento y diagnóstico.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::Ocr => "ocr",
        }
    }
}

/// Palabra reconocida por OCR con coordenadas normalizadas en `[0.0, 1.0]`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OcrWord {
    /// Texto reconocido de la palabra.
    pub text: String,
    /// Posición horizontal izquierda normalizada respecto al ancho de la página.
    pub x: f32,
    /// Posición vertical superior normalizada respecto al alto de la página.
    pub y: f32,
    /// Ancho normalizado respecto al ancho de la página.
    pub width: f32,
    /// Alto normalizado respecto al alto de la página.
    pub height: f32,
}

/// Resultado de ejecutar OCR sobre una única página.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OcrPageResult {
    /// Índice de página (base 0).
    pub page: u32,
    /// Texto normalizado de la página.
    pub text: String,
    /// Palabras y cajas normalizadas (vacío si se ejecutó sin geometría).
    pub words: Vec<OcrWord>,
    /// Identificador del motor usado (por ejemplo `"windows"` o `"tesseract"`).
    pub engine: String,
    /// Código de idioma efectivo aplicado en la página.
    pub language: String,
}

/// Estado visible de un trabajo OCR en la cola local.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OcrJobStatus {
    /// Esperando turno en la cola.
    Queued,
    /// Procesando activamente páginas.
    Running {
        /// Páginas ya procesadas (completadas u omitidas por texto nativo).
        done: u32,
        /// Páginas totales del documento.
        total: u32,
    },
    /// Pausado por el usuario con avance guardado en disco.
    Paused {
        /// Páginas ya procesadas en el checkpoint.
        done: u32,
        /// Páginas totales del documento.
        total: u32,
    },
    /// Falló durante el procesamiento.
    Failed {
        /// Motivo legible del fallo.
        reason: String,
    },
}

/// Acota una resolución OCR a los perfiles soportados (`150`, `200` o `300`).
#[must_use]
pub const fn clamp_ocr_dpi(dpi: u16) -> u16 {
    if dpi <= 175 {
        OCR_MIN_DPI
    } else if dpi <= 250 {
        OCR_DEFAULT_DPI
    } else {
        OCR_MAX_DPI
    }
}

/// Convierte palabras OCR normalizadas en `[0.0, 1.0]` a un [`PageText`] en puntos PDF.
///
/// Esto permite reutilizar la selección, copia y detección de bloques de texto
/// del modo editor sobre documentos escaneados sin modificar el PDF original.
#[must_use]
pub fn ocr_words_to_page_text(
    words: &[OcrWord],
    page_width: f32,
    page_height: f32,
) -> crate::PageText {
    if words.is_empty()
        || !page_width.is_finite()
        || !page_height.is_finite()
        || page_width <= 0.0
        || page_height <= 0.0
    {
        return crate::PageText::default();
    }

    let mut chars = Vec::new();
    let mut prev_right = 0.0_f32;
    let mut prev_top = 0.0_f32;
    let mut prev_bottom = 0.0_f32;
    let mut prev_height = 0.0_f32;
    let mut has_prev = false;

    for word in words {
        let trimmed = word.text.trim();
        if trimmed.is_empty() {
            continue;
        }
        let wx = word.x.clamp(0.0, 1.0) * page_width;
        let wy = word.y.clamp(0.0, 1.0) * page_height;
        let ww = (word.width.clamp(0.0, 1.0) * page_width).max(1.0);
        let wh = (word.height.clamp(0.0, 1.0) * page_height).max(1.0);
        let style = crate::TextStyle {
            font_size: (wh * 0.92).max(4.0),
            color: [0, 0, 0],
            font_id: 1,
            ..crate::TextStyle::default()
        };

        if has_prev {
            let prev_mid = (prev_top + prev_bottom) * 0.5;
            let curr_mid = wy + wh * 0.5;
            let same_line =
                (curr_mid - prev_mid).abs() <= prev_height.max(wh) * 0.6 && wx + 2.0 >= prev_right;
            if same_line {
                let gap = (wx - prev_right).max(0.5);
                chars.push(crate::TextChar {
                    ch: ' ',
                    x: prev_right,
                    y: prev_top,
                    width: gap.min(wh * 0.8),
                    height: prev_height,
                    style,
                });
            } else {
                let vertical_gap = wy - prev_bottom;
                let is_paragraph_break = vertical_gap > prev_height.max(wh) * 0.85;
                chars.push(crate::TextChar {
                    ch: '\n',
                    x: prev_right,
                    y: prev_top,
                    width: 0.0,
                    height: 0.0,
                    style,
                });
                if is_paragraph_break {
                    chars.push(crate::TextChar {
                        ch: '\n',
                        x: wx,
                        y: wy,
                        width: 0.0,
                        height: 0.0,
                        style,
                    });
                }
            }
        }

        let char_count = trimmed.chars().count().max(1) as f32;
        let char_w = ww / char_count;
        for (idx, ch) in trimmed.chars().enumerate() {
            chars.push(crate::TextChar {
                ch,
                x: wx + char_w * (idx as f32),
                y: wy,
                width: char_w,
                height: wh,
                style,
            });
        }

        prev_right = wx + ww;
        prev_top = wy;
        prev_bottom = wy + wh;
        prev_height = wh;
        has_prev = true;
    }

    crate::PageText {
        chars,
        font_names: vec!["Helvetica".to_owned()],
    }
}

/// Busca `query` (sin distinguir mayúsculas ni acentos básicos) en las palabras OCR de una página.
#[must_use]
pub fn find_in_ocr_words(
    page: usize,
    words: &[OcrWord],
    page_width: f32,
    page_height: f32,
    query: &str,
) -> Vec<crate::TextHit> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty()
        || words.is_empty()
        || !page_width.is_finite()
        || !page_height.is_finite()
        || page_width <= 0.0
        || page_height <= 0.0
    {
        return Vec::new();
    }

    let mut flat = String::new();
    let mut byte_ranges: Vec<(usize, usize, usize)> = Vec::with_capacity(words.len());
    for (idx, word) in words.iter().enumerate() {
        let trimmed = word.text.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !flat.is_empty() {
            flat.push(' ');
        }
        let start = flat.len();
        for ch in trimmed.chars().flat_map(char::to_lowercase) {
            flat.push(ch);
        }
        let end = flat.len();
        byte_ranges.push((start, end, idx));
    }

    let mut hits = Vec::new();
    let mut cursor = 0_usize;
    while let Some(rel) = flat[cursor..].find(&needle) {
        let m_start = cursor + rel;
        let m_end = m_start + needle.len();
        let mut x0 = f32::INFINITY;
        let mut y0 = f32::INFINITY;
        let mut x1 = f32::NEG_INFINITY;
        let mut y1 = f32::NEG_INFINITY;
        for &(ws, we, idx) in &byte_ranges {
            if we <= m_start || ws >= m_end {
                continue;
            }
            let w = &words[idx];
            let wx = w.x.clamp(0.0, 1.0) * page_width;
            let wy = w.y.clamp(0.0, 1.0) * page_height;
            let ww = w.width.clamp(0.0, 1.0) * page_width;
            let wh = w.height.clamp(0.0, 1.0) * page_height;
            x0 = x0.min(wx);
            y0 = y0.min(wy);
            x1 = x1.max(wx + ww);
            y1 = y1.max(wy + wh);
        }
        if x0.is_finite() && y0.is_finite() && x1 > x0 && y1 > y0 {
            hits.push(crate::TextHit {
                page,
                x: x0,
                y: y0,
                width: x1 - x0,
                height: y1 - y0,
            });
        }
        cursor = m_end.max(cursor + needle.chars().next().map_or(1, char::len_utf8));
    }

    hits
}

/// Texto normalizado extraído de una página individual.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ExtractedPage {
    /// Índice de página (base 0).
    pub page: u32,
    /// Texto normalizado y acotado a [`MAX_PAGE_TEXT_BYTES`].
    pub text: String,
    /// Recuento de valores escalares Unicode (`char`) en `text`.
    pub char_count: u32,
}

impl ExtractedPage {
    /// Construye una página normalizando el texto crudo devuelto por el motor PDF.
    #[must_use]
    pub fn from_raw(page: u32, raw: &str) -> Self {
        let text = normalize_page_text(raw);
        let char_count = u32::try_from(text.chars().count()).unwrap_or(u32::MAX);
        Self {
            page,
            text,
            char_count,
        }
    }
}

/// Resultado completo de extraer metadatos y texto de un documento PDF.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ExtractedDocument {
    /// Metadatos básicos del archivo.
    pub metadata: DocumentMetadata,
    /// Páginas extraídas en orden ascendente.
    pub pages: Vec<ExtractedPage>,
    /// Suma total de caracteres extraídos en todo el documento.
    pub total_chars: u64,
    /// `true` si el documento carece de capa de texto útil (PDF escaneado).
    pub scanned: bool,
}

impl ExtractedDocument {
    /// Ensambla el resultado calculando estadísticas totales y si es escaneado.
    #[must_use]
    pub fn new(metadata: DocumentMetadata, pages: Vec<ExtractedPage>) -> Self {
        let counts: Vec<u32> = pages.iter().map(|page| page.char_count).collect();
        let total_chars = counts.iter().copied().map(u64::from).sum();
        let scanned = is_scanned_document(metadata.page_count, &counts);
        Self {
            metadata,
            pages,
            total_chars,
            scanned,
        }
    }
}

/// Fragmento contextual centrado en la primera coincidencia de una consulta.
///
/// La interfaz pinta `matched` con énfasis tipográfico mediante `LayoutJob`;
/// nunca se inserta ni interpreta HTML (`03-diseno-detallado.md` §7.5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextSnippet {
    /// Texto previo al término encontrado (incluye `…` si se recortó al inicio).
    pub before: String,
    /// Subcadena exacta del documento que coincidió con la búsqueda.
    pub matched: String,
    /// Texto posterior al término encontrado (incluye `…` si continúa).
    pub after: String,
}

impl TextSnippet {
    /// Devuelve el fragmento plano concatenado para salidas sin formato (p. ej. CLI).
    #[must_use]
    pub fn plain_text(&self) -> String {
        let mut out =
            String::with_capacity(self.before.len() + self.matched.len() + self.after.len());
        out.push_str(&self.before);
        out.push_str(&self.matched);
        out.push_str(&self.after);
        out
    }
}

/// Normaliza el texto crudo de una página PDF.
///
/// - Elimina caracteres de control salvo saltos de línea.
/// - Une saltos de renglón simples dentro de un mismo párrafo con un espacio
///   para que las frases partidas al final de línea sigan coincidiendo.
/// - Conserva los saltos de párrafo (`\n\n`).
/// - Colapsa espacios repetidos y recorta a [`MAX_PAGE_TEXT_BYTES`] sin partir
///   ningún carácter UTF-8.
#[must_use]
pub fn normalize_page_text(raw: &str) -> String {
    if raw.is_empty() {
        return String::new();
    }

    let mut out = String::with_capacity(raw.len().min(MAX_PAGE_TEXT_BYTES));
    let mut consecutive_newlines: u8 = 0;
    let mut pending_space = false;

    for ch in raw.chars() {
        if ch == '\r' {
            continue;
        }
        if ch == '\n' {
            consecutive_newlines = consecutive_newlines.saturating_add(1);
            pending_space = false;
            continue;
        }
        if ch.is_whitespace() {
            if !out.is_empty() && consecutive_newlines == 0 {
                pending_space = true;
            }
            continue;
        }
        if ch.is_control() {
            continue;
        }

        if !out.is_empty() {
            if consecutive_newlines >= 2 {
                if !push_bounded(&mut out, "\n\n") {
                    break;
                }
            } else if (consecutive_newlines == 1 || pending_space) && !push_bounded(&mut out, " ") {
                break;
            }
        }
        consecutive_newlines = 0;
        pending_space = false;

        if out.len().saturating_add(ch.len_utf8()) > MAX_PAGE_TEXT_BYTES {
            break;
        }
        out.push(ch);
    }

    out
}

fn push_bounded(out: &mut String, piece: &str) -> bool {
    if out.len().saturating_add(piece.len()) > MAX_PAGE_TEXT_BYTES {
        return false;
    }
    out.push_str(piece);
    true
}

/// Determina si un PDF debe marcarse como escaneado («Sin texto»).
///
/// Sigue la regla de `03-diseno-detallado.md` §7.3:
/// - menos de 100 caracteres en total, o
/// - más del 90 % de sus páginas tienen menos de 20 caracteres.
///
/// Un documento con `total_pages == 0` devuelve `false` (no es un escaneado,
/// sino un documento vacío o aún sin sondear).
#[must_use]
pub fn is_scanned_document(total_pages: u32, page_char_counts: &[u32]) -> bool {
    if total_pages == 0 {
        return false;
    }

    let total_chars: u64 = page_char_counts.iter().copied().map(u64::from).sum();
    if total_chars < SCANNED_MIN_TOTAL_CHARS {
        return true;
    }

    let provided = u32::try_from(page_char_counts.len()).unwrap_or(u32::MAX);
    let missing_pages = total_pages.saturating_sub(provided);
    let sparse_in_slice = u32::try_from(
        page_char_counts
            .iter()
            .take(total_pages as usize)
            .filter(|&&count| count < SCANNED_SPARSE_PAGE_CHARS)
            .count(),
    )
    .unwrap_or(u32::MAX);
    let sparse_pages = u64::from(sparse_in_slice).saturating_add(u64::from(missing_pages));

    sparse_pages.saturating_mul(10) > u64::from(total_pages).saturating_mul(9)
}

/// Construye un extracto centrado en el primer término que aparece en `text`.
///
/// Devuelve `None` si el texto está vacío, si `terms` no tiene términos útiles
/// o si ninguno aparece en `text`. Nunca corta a mitad de un punto de código UTF-8.
#[must_use]
pub fn build_snippet(text: &str, terms: &[String], max_chars: usize) -> Option<TextSnippet> {
    if text.is_empty() || max_chars == 0 || terms.is_empty() {
        return None;
    }

    let clean_terms: Vec<String> = terms
        .iter()
        .map(|term| collapse_inline_whitespace(term))
        .filter(|clean| !clean.is_empty())
        .collect();
    if clean_terms.is_empty() {
        return None;
    }

    // Ruta rápida sin asignaciones sobre todo el texto para términos ASCII de una palabra:
    // en UTF-8 ningún byte < 0x80 aparece dentro de secuencias multibyte.
    if clean_terms
        .iter()
        .all(|term| term.is_ascii() && !term.contains(' '))
    {
        return build_snippet_ascii_fast(text, &clean_terms, max_chars);
    }

    build_snippet_full(text, &clean_terms, max_chars)
}

fn build_snippet_ascii_fast(
    text: &str,
    clean_terms: &[String],
    max_chars: usize,
) -> Option<TextSnippet> {
    let (match_byte_start, match_byte_end) =
        find_earliest_ascii_match(text.as_bytes(), clean_terms)?;
    let match_len_bytes = match_byte_end.saturating_sub(match_byte_start);
    let pad = max_chars
        .max(match_len_bytes)
        .saturating_mul(2)
        .saturating_add(64);

    let raw_start = floor_char_boundary(text, match_byte_start.saturating_sub(pad));
    let raw_end = ceil_char_boundary(text, match_byte_end.saturating_add(pad).min(text.len()));

    let has_prefix = text[..raw_start]
        .chars()
        .any(|ch| !ch.is_whitespace() && !ch.is_control());
    let has_suffix = text[raw_end..]
        .chars()
        .any(|ch| !ch.is_whitespace() && !ch.is_control());

    let raw_prefix = &text[raw_start..match_byte_start];
    let matched_slice = &text[match_byte_start..match_byte_end];
    let raw_suffix = &text[match_byte_end..raw_end];

    let mut flat = String::with_capacity(raw_end.saturating_sub(raw_start));
    let prefix_collapsed = collapse_inline_whitespace(raw_prefix);
    let prefix_trailing_ws = raw_prefix
        .chars()
        .next_back()
        .is_some_and(char::is_whitespace);
    flat.push_str(&prefix_collapsed);
    if prefix_trailing_ws && !flat.is_empty() {
        flat.push(' ');
    }
    let flat_match_byte_start = flat.len();
    flat.push_str(matched_slice);
    let flat_match_byte_end = flat.len();
    let suffix_leading_ws = raw_suffix.chars().next().is_some_and(char::is_whitespace);
    let suffix_collapsed = collapse_inline_whitespace(raw_suffix);
    if suffix_leading_ws && !suffix_collapsed.is_empty() {
        flat.push(' ');
    }
    flat.push_str(&suffix_collapsed);

    let mut char_offsets: Vec<usize> = Vec::with_capacity(flat.len().min(4096));
    let mut match_start = 0_usize;
    let mut match_end = 0_usize;
    for (char_idx, (byte_idx, _)) in flat.char_indices().enumerate() {
        if byte_idx == flat_match_byte_start {
            match_start = char_idx;
        }
        if byte_idx == flat_match_byte_end {
            match_end = char_idx;
        }
        char_offsets.push(byte_idx);
    }
    let total_chars = char_offsets.len();
    if flat_match_byte_end == flat.len() {
        match_end = total_chars;
    }
    char_offsets.push(flat.len());

    Some(slice_snippet_window(
        &flat,
        &char_offsets,
        SnippetWindow {
            total_chars,
            match_start,
            match_end,
            max_chars,
            has_prefix,
            has_suffix,
        },
    ))
}

fn find_earliest_ascii_match(haystack: &[u8], needles: &[String]) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize)> = None;
    for needle in needles {
        let nb = needle.as_bytes();
        let nlen = nb.len();
        if nlen == 0 || nlen > haystack.len() {
            continue;
        }
        let max_start = haystack.len() - nlen;
        let limit = match best {
            Some((prev_start, _)) => prev_start.min(max_start),
            None => max_start,
        };
        let first_lo = nb[0].to_ascii_lowercase();
        let first_hi = nb[0].to_ascii_uppercase();
        let mut i = 0_usize;
        while i <= limit {
            let b = haystack[i];
            if (b == first_lo || b == first_hi) && haystack[i..i + nlen].eq_ignore_ascii_case(nb) {
                let candidate = (i, i + nlen);
                best = match best {
                    None => Some(candidate),
                    Some((prev_start, prev_end)) => {
                        if i < prev_start || (i == prev_start && nlen > (prev_end - prev_start)) {
                            Some(candidate)
                        } else {
                            Some((prev_start, prev_end))
                        }
                    }
                };
                break;
            }
            i += 1;
        }
    }
    best
}

fn floor_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn ceil_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx < s.len() && !s.is_char_boundary(idx) {
        idx += 1;
    }
    idx
}

fn build_snippet_full(text: &str, clean_terms: &[String], max_chars: usize) -> Option<TextSnippet> {
    let flat = collapse_inline_whitespace(text);
    if flat.is_empty() {
        return None;
    }

    // Tabla de índices de byte por carácter para recortar en O(1) sin partir UTF-8.
    let mut char_offsets: Vec<usize> = Vec::with_capacity(flat.len());
    let mut lower = String::with_capacity(flat.len());
    let mut lower_byte_to_char: Vec<usize> = Vec::with_capacity(flat.len());

    for (char_idx, (byte_idx, ch)) in flat.char_indices().enumerate() {
        char_offsets.push(byte_idx);
        for lower_ch in ch.to_lowercase() {
            lower.push(lower_ch);
            while lower_byte_to_char.len() < lower.len() {
                lower_byte_to_char.push(char_idx);
            }
        }
    }
    let total_chars = char_offsets.len();
    char_offsets.push(flat.len());

    let mut best_match: Option<(usize, usize)> = None;
    for clean in clean_terms {
        let needle: String = clean.chars().flat_map(char::to_lowercase).collect();
        if needle.is_empty() {
            continue;
        }
        if let Some(byte_pos) = lower.find(&needle) {
            let byte_end = byte_pos + needle.len();
            let start_char = lower_byte_to_char[byte_pos];
            let end_char = lower_byte_to_char[byte_end.saturating_sub(1)].saturating_add(1);
            match best_match {
                None => best_match = Some((start_char, end_char)),
                Some((prev_start, prev_end)) => {
                    if start_char < prev_start
                        || (start_char == prev_start
                            && (end_char - start_char) > (prev_end - prev_start))
                    {
                        best_match = Some((start_char, end_char));
                    }
                }
            }
        }
    }

    let (match_start, match_end) = best_match?;
    Some(slice_snippet_window(
        &flat,
        &char_offsets,
        SnippetWindow {
            total_chars,
            match_start,
            match_end,
            max_chars,
            has_prefix: false,
            has_suffix: false,
        },
    ))
}

struct SnippetWindow {
    total_chars: usize,
    match_start: usize,
    match_end: usize,
    max_chars: usize,
    has_prefix: bool,
    has_suffix: bool,
}

fn slice_snippet_window(
    flat: &str,
    char_offsets: &[usize],
    window_spec: SnippetWindow,
) -> TextSnippet {
    let SnippetWindow {
        total_chars,
        match_start,
        match_end,
        max_chars,
        has_prefix,
        has_suffix,
    } = window_spec;
    let match_len = match_end.saturating_sub(match_start);
    let window = max_chars.max(match_len);
    let half = window.saturating_sub(match_len) / 2;

    let mut win_start = match_start.saturating_sub(half);
    let mut win_end = (win_start + window).min(total_chars);
    if win_end == total_chars {
        win_start = total_chars.saturating_sub(window);
    }

    // Ajustar a límite de palabra cercano para no cortar palabras por la mitad.
    if win_start > 0 {
        win_start = snap_word_start(flat, char_offsets, win_start, match_start);
    }
    if win_end < total_chars {
        win_end = snap_word_end(flat, char_offsets, win_end, match_end, total_chars);
    }

    let before_slice = flat[char_offsets[win_start]..char_offsets[match_start]].trim_start();
    let matched_slice = &flat[char_offsets[match_start]..char_offsets[match_end]];
    let after_slice = flat[char_offsets[match_end]..char_offsets[win_end]].trim_end();

    let before = if win_start > 0 || has_prefix {
        format!("…{before_slice}")
    } else {
        before_slice.to_owned()
    };
    let after = if win_end < total_chars || has_suffix {
        format!("{after_slice}…")
    } else {
        after_slice.to_owned()
    };

    TextSnippet {
        before,
        matched: matched_slice.to_owned(),
        after,
    }
}

fn collapse_inline_whitespace(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut pending_space = false;
    for ch in input.chars() {
        if ch.is_whitespace() {
            if !out.is_empty() {
                pending_space = true;
            }
            continue;
        }
        if ch.is_control() {
            continue;
        }
        if pending_space {
            out.push(' ');
            pending_space = false;
        }
        out.push(ch);
    }
    out
}

fn snap_word_start(flat: &str, offsets: &[usize], candidate: usize, limit: usize) -> usize {
    let max_shift = 18.min(limit.saturating_sub(candidate));
    for shift in 0..=max_shift {
        let idx = candidate + shift;
        if idx == 0 {
            return 0;
        }
        let prev = flat[offsets[idx - 1]..offsets[idx]].chars().next();
        if prev == Some(' ') {
            return idx;
        }
    }
    candidate
}

fn snap_word_end(
    flat: &str,
    offsets: &[usize],
    candidate: usize,
    min_limit: usize,
    total_chars: usize,
) -> usize {
    let max_shift = 18.min(candidate.saturating_sub(min_limit));
    for shift in 0..=max_shift {
        let idx = candidate - shift;
        if idx >= total_chars {
            return total_chars;
        }
        let next = flat[offsets[idx]..offsets[idx + 1]].chars().next();
        if next == Some(' ') {
            return idx;
        }
    }
    candidate
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_line_wraps_and_preserves_paragraphs() {
        let raw =
            "  Cláusula   de\r\nconfidencialidad\t\x07estricta.\r\n\r\n\r\nSegundo   párrafo. ";
        assert_eq!(
            normalize_page_text(raw),
            "Cláusula de confidencialidad estricta.\n\nSegundo párrafo."
        );
    }

    #[test]
    fn truncates_page_text_at_utf8_boundary() {
        // 'á' ocupa 2 bytes en UTF-8; verificamos que nunca se corte a mitad ni supere el tope.
        let repeated = "á".repeat(MAX_PAGE_TEXT_BYTES);
        let normalized = normalize_page_text(&repeated);
        assert!(normalized.len() <= MAX_PAGE_TEXT_BYTES);
        assert_eq!(normalized.len() % 2, 0);
    }

    #[test]
    fn detects_scanned_documents_by_total_and_sparse_pages() {
        assert!(!is_scanned_document(0, &[]));
        assert!(is_scanned_document(3, &[10, 20, 30])); // 60 < 100
        assert!(!is_scanned_document(2, &[80, 75])); // 155 >= 100 y 0 % páginas dispersas

        // 10 páginas: 1 con 500 chars y 9 con 5 chars -> 90 % exacto NO supera > 90 %.
        let mut counts = vec![5_u32; 10];
        counts[0] = 500;
        assert!(!is_scanned_document(10, &counts));

        // 11 páginas: 1 con 500 chars y 10 con 5 chars -> 10/11 = 90.9 % > 90 % -> escaneado.
        let mut mostly_empty = vec![5_u32; 11];
        mostly_empty[0] = 500;
        assert!(is_scanned_document(11, &mostly_empty));
    }

    #[test]
    fn snippet_centers_on_first_match_and_respects_utf8() {
        let text = "Introducción general con acentos áéíóúñ. En la sección cuarta aparece la \
                    cláusula de confidencialidad aplicable a proveedores externos durante cinco años.";
        let terms = vec!["CONFIDENCIALIDAD".to_owned()];
        let snippet = build_snippet(text, &terms, 70).expect("debe construir snippet");
        assert_eq!(snippet.matched, "confidencialidad");
        assert!(snippet.before.starts_with('…'));
        assert!(snippet.after.ends_with('…'));
        assert!(snippet.plain_text().contains("confidencialidad"));
    }

    #[test]
    fn snippet_returns_none_when_no_term_matches() {
        assert!(build_snippet("Texto corto", &["inexistente".to_owned()], 120).is_none());
        assert!(build_snippet("", &["texto".to_owned()], 120).is_none());
        assert!(build_snippet("Texto corto", &[], 120).is_none());
    }

    #[test]
    fn snippet_ascii_fast_path_handles_edges_and_utf8_neighbors() {
        let prefix = "áéíóúñ ".repeat(200);
        let suffix = " gestión técnica".repeat(200);
        let text = format!("{prefix}Arquitectura local-first{suffix}");
        let fast = build_snippet(&text, &["arquitectura".to_owned()], 60).expect("fast");
        let full = build_snippet_full(&text, &["arquitectura".to_owned()], 60).expect("full");
        assert_eq!(fast.matched, "Arquitectura");
        assert_eq!(fast.matched, full.matched);
        assert!(fast.before.starts_with('…'));
        assert!(fast.after.ends_with('…'));

        let at_start =
            build_snippet("Arquitectura moderna", &["arquitectura".to_owned()], 40).expect("start");
        assert_eq!(at_start.before, "");
        assert_eq!(at_start.matched, "Arquitectura");
    }

    #[test]
    fn converts_ocr_words_into_page_text_and_finds_matches() {
        let words = vec![
            OcrWord {
                text: "Hola".to_owned(),
                x: 0.10,
                y: 0.10,
                width: 0.12,
                height: 0.04,
            },
            OcrWord {
                text: "mundo".to_owned(),
                x: 0.24,
                y: 0.10,
                width: 0.16,
                height: 0.04,
            },
            OcrWord {
                text: "Factura".to_owned(),
                x: 0.10,
                y: 0.25,
                width: 0.18,
                height: 0.04,
            },
        ];
        let pt = ocr_words_to_page_text(&words, 600.0, 800.0);
        assert_eq!(pt.font_names, vec!["Helvetica"]);
        assert_eq!(
            pt.text_between(0, pt.chars.len() - 1),
            "Hola mundo\nFactura"
        );

        let hits = find_in_ocr_words(2, &words, 600.0, 800.0, "hola mundo");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].page, 2);
        assert!((hits[0].x - 60.0).abs() < 1e-2);
        assert!((hits[0].width - 180.0).abs() < 1e-2);

        // Con una separación vertical grande entre líneas (`0.25 - 0.14 = 0.11 > 0.04 * 0.85`),
        // `group_page_text_blocks` debe dividir los dos renglones en bloques separados.
        let blocks = crate::group_page_text_blocks(2, &pt);
        assert_eq!(blocks.len(), 2);
        assert!(blocks[0].text.contains("Hola mundo"));
        assert!(blocks[1].text.contains("Factura"));
    }
}
