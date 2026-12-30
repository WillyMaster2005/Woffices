//! Motor OCR nativo de Windows 10/11 (`Windows.Media.Ocr`) en Rust seguro.
//!
//! No contiene bloques `unsafe`: envuelve el buffer `Gray8` mediante
//! `DataWriter` → `DetachBuffer` → `SoftwareBitmap::CreateCopyFromBuffer` y
//! espera `RecognizeAsync` de forma síncrona con `.get()` en el hilo trabajador.

use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::core::HSTRING;
use woffices_core::{OcrPageResult, OcrWord, normalize_page_text};

use crate::error::OcrError;

/// Lista los idiomas BCP-47 con paquete OCR instalado en Windows.
pub(crate) fn available_languages() -> Vec<String> {
    let Ok(list) = OcrEngine::AvailableRecognizerLanguages() else {
        return Vec::new();
    };
    let Ok(size) = list.Size() else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(size as usize);
    for idx in 0..size {
        if let Ok(lang) = list.GetAt(idx)
            && let Ok(tag) = lang.LanguageTag()
        {
            out.push(tag.to_string_lossy());
        }
    }
    out
}

/// Dimensión máxima admitida por `Windows.Media.Ocr` en este equipo.
pub(crate) fn max_image_dimension() -> u32 {
    OcrEngine::MaxImageDimension().unwrap_or(crate::DEFAULT_MAX_IMAGE_DIMENSION)
}

/// Ejecuta `Windows.Media.Ocr` sobre una imagen `Gray8` contigua.
pub(crate) fn recognize_gray8(
    page: u32,
    width: u32,
    height: u32,
    gray8: &[u8],
    requested_language: Option<&str>,
    with_words: bool,
) -> Result<OcrPageResult, OcrError> {
    let max_dim = max_image_dimension();
    if width > max_dim || height > max_dim {
        return Err(OcrError::ImageTooLarge {
            width,
            height,
            max_dimension: max_dim,
        });
    }

    let (engine, effective_lang) = create_engine(requested_language)?;

    let width_i32 =
        i32::try_from(width).map_err(|_| OcrError::InvalidImage("ancho excede i32".to_owned()))?;
    let height_i32 =
        i32::try_from(height).map_err(|_| OcrError::InvalidImage("alto excede i32".to_owned()))?;

    let writer = DataWriter::new().map_err(|e| OcrError::Backend(e.to_string()))?;
    writer
        .WriteBytes(gray8)
        .map_err(|e| OcrError::Backend(e.to_string()))?;
    let buffer = writer
        .DetachBuffer()
        .map_err(|e| OcrError::Backend(e.to_string()))?;

    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &buffer,
        BitmapPixelFormat::Gray8,
        width_i32,
        height_i32,
    )
    .map_err(|e| OcrError::Backend(e.to_string()))?;

    let result = engine
        .RecognizeAsync(&bitmap)
        .map_err(|e| OcrError::Backend(e.to_string()))?
        .get()
        .map_err(|e| OcrError::Backend(e.to_string()))?;

    let lines = result
        .Lines()
        .map_err(|e| OcrError::Backend(e.to_string()))?;
    let line_count = lines.Size().map_err(|e| OcrError::Backend(e.to_string()))?;

    let mut raw_text = String::new();
    let mut words = Vec::new();
    let mut prev_bottom: Option<f32> = None;
    let mut prev_height: f32 = 0.0;
    let inv_w = 1.0_f32 / (width as f32);
    let inv_h = 1.0_f32 / (height as f32);

    for idx in 0..line_count {
        let line = lines
            .GetAt(idx)
            .map_err(|e| OcrError::Backend(e.to_string()))?;
        let line_text = line
            .Text()
            .map_err(|e| OcrError::Backend(e.to_string()))?
            .to_string_lossy();

        let (line_top, line_bottom) =
            line_vertical_bounds(&line, with_words, inv_w, inv_h, &mut words);
        if !raw_text.is_empty() {
            let is_paragraph_break = match (prev_bottom, line_top) {
                (Some(pb), Some(lt)) => prev_height > 0.0 && (lt - pb) > prev_height * 0.85,
                _ => false,
            };
            if is_paragraph_break {
                raw_text.push_str("\n\n");
            } else {
                raw_text.push('\n');
            }
        }
        raw_text.push_str(line_text.trim());

        if let (Some(lt), Some(lb)) = (line_top, line_bottom) {
            prev_bottom = Some(lb);
            prev_height = (lb - lt).max(1.0);
        }
    }

    let text = normalize_page_text(&raw_text);
    Ok(OcrPageResult {
        page,
        text,
        words,
        engine: "windows".to_owned(),
        language: effective_lang,
    })
}

fn line_vertical_bounds(
    line: &windows::Media::Ocr::OcrLine,
    with_words: bool,
    inv_w: f32,
    inv_h: f32,
    out_words: &mut Vec<OcrWord>,
) -> (Option<f32>, Option<f32>) {
    let Ok(words) = line.Words() else {
        return (None, None);
    };
    let Ok(count) = words.Size() else {
        return (None, None);
    };
    let mut min_top = f32::INFINITY;
    let mut max_bottom = f32::NEG_INFINITY;

    for idx in 0..count {
        let Ok(word) = words.GetAt(idx) else {
            continue;
        };
        let Ok(rect) = word.BoundingRect() else {
            continue;
        };
        min_top = min_top.min(rect.Y);
        max_bottom = max_bottom.max(rect.Y + rect.Height);
        if with_words && let Ok(text) = word.Text() {
            out_words.push(OcrWord {
                text: text.to_string_lossy(),
                x: (rect.X * inv_w).clamp(0.0, 1.0),
                y: (rect.Y * inv_h).clamp(0.0, 1.0),
                width: (rect.Width * inv_w).clamp(0.0, 1.0),
                height: (rect.Height * inv_h).clamp(0.0, 1.0),
            });
        }
    }

    if min_top.is_finite() && max_bottom.is_finite() {
        (Some(min_top), Some(max_bottom))
    } else {
        (None, None)
    }
}

fn create_engine(requested: Option<&str>) -> Result<(OcrEngine, String), OcrError> {
    let clean = requested.map(str::trim).filter(|s| !s.is_empty());
    let installed = available_languages();
    if installed.is_empty() {
        return Err(OcrError::NoEngineAvailable);
    }

    if let Some(req) = clean {
        let matched = match_language_tag(req, &installed)
            .ok_or_else(|| OcrError::LanguageUnavailable(req.to_owned()))?;
        let lang = Language::CreateLanguage(&HSTRING::from(matched.as_str()))
            .map_err(|e| OcrError::Backend(e.to_string()))?;
        let engine = OcrEngine::TryCreateFromLanguage(&lang)
            .map_err(|_| OcrError::LanguageUnavailable(matched.clone()))?;
        return Ok((engine, matched));
    }

    if let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() {
        let tag = engine
            .RecognizerLanguage()
            .and_then(|l| l.LanguageTag())
            .map(|t| t.to_string_lossy())
            .unwrap_or_else(|_| installed[0].clone());
        return Ok((engine, tag));
    }

    let fallback = installed[0].clone();
    let lang = Language::CreateLanguage(&HSTRING::from(fallback.as_str()))
        .map_err(|e| OcrError::Backend(e.to_string()))?;
    let engine =
        OcrEngine::TryCreateFromLanguage(&lang).map_err(|_| OcrError::NoEngineAvailable)?;
    Ok((engine, fallback))
}

fn match_language_tag(requested: &str, installed: &[String]) -> Option<String> {
    let req_norm = requested.to_ascii_lowercase().replace('_', "-");
    if let Some(exact) = installed
        .iter()
        .find(|tag| tag.to_ascii_lowercase() == req_norm)
    {
        return Some(exact.clone());
    }
    // Permite pasar códigos ISO-639-1 ("es", "en") o Tesseract ("spa", "eng").
    let base = match req_norm.as_str() {
        "spa" => "es",
        "eng" => "en",
        "fra" | "fre" => "fr",
        "deu" | "ger" => "de",
        "por" => "pt",
        "ita" => "it",
        other => other.split('-').next().unwrap_or(other),
    };
    installed
        .iter()
        .find(|tag| {
            let low = tag.to_ascii_lowercase();
            low == base || low.starts_with(&format!("{base}-"))
        })
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_exact_base_and_tesseract_language_tags() {
        let installed = vec!["es-ES".to_owned(), "en-US".to_owned()];
        assert_eq!(
            match_language_tag("es-es", &installed).as_deref(),
            Some("es-ES")
        );
        assert_eq!(
            match_language_tag("es", &installed).as_deref(),
            Some("es-ES")
        );
        assert_eq!(
            match_language_tag("spa", &installed).as_deref(),
            Some("es-ES")
        );
        assert_eq!(
            match_language_tag("eng", &installed).as_deref(),
            Some("en-US")
        );
        assert_eq!(match_language_tag("ja-JP", &installed), None);
    }

    #[test]
    fn runs_windows_ocr_on_blank_gray8_from_mta_thread() {
        let langs = available_languages();
        if langs.is_empty() {
            return;
        }
        let handle = std::thread::spawn(|| {
            let blank = vec![255_u8; 320 * 120];
            recognize_gray8(0, 320, 120, &blank, None, true)
        });
        let result = handle
            .join()
            .expect("join ocr thread")
            .expect("windows ocr blank image");
        assert_eq!(result.engine, "windows");
        assert!(result.text.is_empty());
    }
}
