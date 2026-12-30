//! Adaptador de OCR 100 % local para Woffices Docs (`ADR-0022`).
//!
//! Depende únicamente de `woffices-core`, `thiserror` y, en Windows, de las
//! proyecciones seguras WinRT de `windows` (`Windows.Media.Ocr`). No usa red,
//! no crea archivos temporales y no contiene bloques `unsafe`.

#![cfg_attr(test, allow(clippy::expect_used, clippy::unwrap_used, clippy::panic))]

pub mod error;
mod tesseract;
#[cfg(target_os = "windows")]
mod windows_ocr;

use std::path::{Path, PathBuf};
use std::time::Duration;

use woffices_core::OcrPageResult;

pub use error::OcrError;

/// Límite defensivo por lado si el motor no reporta uno más estricto.
pub const DEFAULT_MAX_IMAGE_DIMENSION: u32 = 10_000;

/// Motor OCR seleccionado por el usuario o por detección automática.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OcrEngineKind {
    /// Usa `Windows.Media.Ocr` si está disponible; si no, `tesseract.exe`.
    #[default]
    Auto,
    /// Motor nativo de Windows 10/11 (0 MB adicionales).
    Windows,
    /// Ejecutable externo `tesseract.exe` aislado en subproceso.
    Tesseract,
}

impl OcrEngineKind {
    /// Nombre estable del motor para persistencia y diagnóstico.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Windows => "windows",
            Self::Tesseract => "tesseract",
        }
    }
}

/// Configuración de ejecución para reconocer una página en escala de grises.
#[derive(Clone, Debug)]
pub struct OcrConfig {
    /// Estrategia de selección del motor OCR.
    pub engine: OcrEngineKind,
    /// Código de idioma deseado (`es`, `es-ES`, `spa`, `eng` o `None` = auto).
    pub language: Option<String>,
    /// Ruta opcional a `tesseract.exe` cuando no está en `PATH`.
    pub tesseract_path: Option<PathBuf>,
    /// Tiempo máximo por página para motores de subproceso.
    pub page_timeout: Duration,
    /// Si `true`, también devuelve cajas normalizadas por palabra.
    pub with_words: bool,
}

impl Default for OcrConfig {
    fn default() -> Self {
        Self {
            engine: OcrEngineKind::Auto,
            language: None,
            tesseract_path: None,
            page_timeout: Duration::from_secs(45),
            with_words: false,
        }
    }
}

/// Capacidades OCR detectadas en el sistema sin realizar peticiones de red.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OcrCapabilities {
    /// `true` si `Windows.Media.Ocr` tiene al menos un idioma utilizable.
    pub windows_available: bool,
    /// Idiomas BCP-47 reportados por Windows (p. ej. `["es-ES", "en-US"]`).
    pub windows_languages: Vec<String>,
    /// Ruta resuelta de `tesseract.exe`, si se encontró.
    pub tesseract_path: Option<PathBuf>,
    /// Idiomas instalados reportados por `tesseract --list-langs`.
    pub tesseract_languages: Vec<String>,
}

impl OcrCapabilities {
    /// `true` si al menos un motor OCR está listo para ejecutarse.
    #[must_use]
    pub fn has_any_engine(&self) -> bool {
        self.windows_available || self.tesseract_path.is_some()
    }
}

/// Inspecciona los motores OCR y paquetes de idioma disponibles localmente.
#[must_use]
pub fn probe_capabilities(tesseract_override: Option<&Path>) -> OcrCapabilities {
    #[cfg(target_os = "windows")]
    let windows_languages = windows_ocr::available_languages();
    #[cfg(not(target_os = "windows"))]
    let windows_languages = Vec::new();

    let tesseract_path = tesseract::find_executable(tesseract_override);
    let tesseract_languages = tesseract_path
        .as_deref()
        .map(tesseract::list_languages)
        .unwrap_or_default();

    OcrCapabilities {
        windows_available: !windows_languages.is_empty(),
        windows_languages,
        tesseract_path,
        tesseract_languages,
    }
}

/// Devuelve la dimensión máxima de imagen aceptada por el motor configurado.
#[must_use]
pub fn max_image_dimension(engine: OcrEngineKind) -> u32 {
    #[cfg(target_os = "windows")]
    if matches!(engine, OcrEngineKind::Auto | OcrEngineKind::Windows) {
        return windows_ocr::max_image_dimension().min(DEFAULT_MAX_IMAGE_DIMENSION);
    }
    let _ = engine;
    DEFAULT_MAX_IMAGE_DIMENSION
}

/// Reconoce texto sobre un bitmap `Gray8` contiguo (`width * height` bytes).
///
/// # Errors
///
/// Devuelve [`OcrError`] si el buffer es inválido, excede límites, no existe
/// ningún motor o idioma compatible, o el reconocimiento falla/expira.
pub fn recognize_gray8(
    config: &OcrConfig,
    page: u32,
    width: u32,
    height: u32,
    gray8: &[u8],
) -> Result<OcrPageResult, OcrError> {
    validate_gray8(width, height, gray8)?;

    match config.engine {
        OcrEngineKind::Windows => run_windows(config, page, width, height, gray8),
        OcrEngineKind::Tesseract => run_tesseract(config, page, width, height, gray8),
        OcrEngineKind::Auto => {
            #[cfg(target_os = "windows")]
            {
                match windows_ocr::recognize_gray8(
                    page,
                    width,
                    height,
                    gray8,
                    config.language.as_deref(),
                    config.with_words,
                ) {
                    Ok(result) => Ok(result),
                    Err(OcrError::NoEngineAvailable | OcrError::LanguageUnavailable(_)) => {
                        if tesseract::find_executable(config.tesseract_path.as_deref()).is_some() {
                            return run_tesseract(config, page, width, height, gray8);
                        }
                        Err(OcrError::NoEngineAvailable)
                    }
                    Err(error) => Err(error),
                }
            }
            #[cfg(not(target_os = "windows"))]
            {
                run_tesseract(config, page, width, height, gray8)
            }
        }
    }
}

fn run_windows(
    config: &OcrConfig,
    page: u32,
    width: u32,
    height: u32,
    gray8: &[u8],
) -> Result<OcrPageResult, OcrError> {
    #[cfg(target_os = "windows")]
    {
        windows_ocr::recognize_gray8(
            page,
            width,
            height,
            gray8,
            config.language.as_deref(),
            config.with_words,
        )
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (config, page, width, height, gray8);
        Err(OcrError::NoEngineAvailable)
    }
}

fn run_tesseract(
    config: &OcrConfig,
    page: u32,
    width: u32,
    height: u32,
    gray8: &[u8],
) -> Result<OcrPageResult, OcrError> {
    let exe = tesseract::find_executable(config.tesseract_path.as_deref())
        .ok_or(OcrError::NoEngineAvailable)?;
    tesseract::recognize_gray8(
        &exe,
        page,
        width,
        height,
        gray8,
        config.language.as_deref(),
        config.page_timeout,
        config.with_words,
    )
}

/// Comprueba dimensiones positivas y longitud exacta de un buffer `Gray8`.
pub(crate) fn validate_gray8(width: u32, height: u32, gray8: &[u8]) -> Result<(), OcrError> {
    if width == 0 || height == 0 {
        return Err(OcrError::InvalidImage(
            "ancho y alto deben ser mayores que cero".to_owned(),
        ));
    }
    let expected = usize::try_from(width)
        .ok()
        .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
        .ok_or_else(|| OcrError::InvalidImage("dimensiones con desbordamiento".to_owned()))?;
    if gray8.len() != expected {
        return Err(OcrError::InvalidImage(format!(
            "longitud inesperada: {} bytes para {width}x{height} (se esperaban {expected})",
            gray8.len()
        )));
    }
    Ok(())
}

/// Codifica un bitmap `Gray8` en formato PGM binario `P5` para `tesseract stdin`.
pub(crate) fn encode_pgm_p5(width: u32, height: u32, gray8: &[u8]) -> Vec<u8> {
    let header = format!("P5\n{width} {height}\n255\n");
    let mut out = Vec::with_capacity(header.len().saturating_add(gray8.len()));
    out.extend_from_slice(header.as_bytes());
    out.extend_from_slice(gray8);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_gray8_buffer_bounds() {
        assert!(validate_gray8(0, 10, &[]).is_err());
        assert!(validate_gray8(4, 4, &[0; 15]).is_err());
        assert!(validate_gray8(4, 4, &[0; 16]).is_ok());
    }

    #[test]
    fn encodes_valid_pgm_p5_header_and_pixels() {
        let pgm = encode_pgm_p5(2, 2, &[10, 20, 30, 255]);
        assert!(pgm.starts_with(b"P5\n2 2\n255\n"));
        assert_eq!(&pgm[11..], &[10, 20, 30, 255]);
    }
}
