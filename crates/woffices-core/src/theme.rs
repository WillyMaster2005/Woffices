/// Tema de la hoja del lector. Es independiente del tema de la interfaz:
/// se puede leer en sepia con la aplicación en oscuro.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum ReaderTheme {
    Light,
    DarkSoft,
    DarkInverted,
    Sepia,
}

/// Familia de acento de la interfaz. Solo hay un acento activo a la vez para
/// no competir con las portadas de los documentos.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum AccentPreset {
    /// Tinta monocroma editorial (predeterminado), sin competencia cromática con las portadas.
    #[default]
    Ink,
    /// Cobalto equilibrado.
    Cobalt,
    /// Verde bosque/salvia profundo, sereno y orgánico.
    Sage,
    /// Ámbar/ocre de encuadernación.
    Amber,
}

impl AccentPreset {
    /// Todos los presets en el orden en que se ofrecen al usuario.
    pub const ALL: [Self; 4] = [Self::Ink, Self::Cobalt, Self::Sage, Self::Amber];
}

/// Calidad de una pasada de render.
///
/// `Fast` aparece primero mientras el usuario interactúa; `Sharp` la sustituye
/// cuando la interacción se detiene.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum RenderQuality {
    Fast,
    Sharp,
}

/// LUT de 256 entradas para el remapeo de luminancia de [`ReaderTheme::DarkSoft`].
/// Invierte la luminancia y la interpola entre el fondo carbón `(30, 32, 37)` y
/// el texto hueso `(219, 224, 232)`.
const fn build_dark_soft_lut() -> [[u8; 3]; 256] {
    let mut lut = [[0u8; 3]; 256];
    let mut lum = 0usize;
    while lum < 256 {
        let inv = 255 - lum;
        lut[lum][0] = (30 + inv * 189 / 255) as u8;
        lut[lum][1] = (32 + inv * 192 / 255) as u8;
        lut[lum][2] = (37 + inv * 195 / 255) as u8;
        lum += 1;
    }
    lut
}

const DARK_SOFT_LUT: [[u8; 3]; 256] = build_dark_soft_lut();

/// Transforma un color RGB8 según el tema de hoja activo.
///
/// Única fuente de verdad compartida entre el renderizado de PDFium y los
/// controles de edición superpuestos en la interfaz.
#[must_use]
pub fn map_rgb_for_reader_theme(rgb: [u8; 3], theme: ReaderTheme) -> [u8; 3] {
    match theme {
        ReaderTheme::Light => rgb,
        ReaderTheme::DarkInverted => [255 - rgb[0], 255 - rgb[1], 255 - rgb[2]],
        ReaderTheme::DarkSoft => {
            let lum = (299 * u32::from(rgb[0]) + 587 * u32::from(rgb[1]) + 114 * u32::from(rgb[2]))
                / 1000;
            DARK_SOFT_LUT[lum as usize]
        }
        ReaderTheme::Sepia => {
            let r = u32::from(rgb[0]);
            let g = u32::from(rgb[1]);
            let b = u32::from(rgb[2]);
            [
                ((393 * r + 769 * g + 189 * b) / 1000).min(255) as u8,
                ((349 * r + 686 * g + 168 * b) / 1000).min(255) as u8,
                ((272 * r + 534 * g + 131 * b) / 1000).min(255) as u8,
            ]
        }
    }
}

/// Recupera de forma aproximada el color original del PDF a partir de una
/// muestra tomada sobre una página ya filtrada con `theme`.
#[must_use]
pub fn approx_unmap_rgb_from_reader_theme(rgb: [u8; 3], theme: ReaderTheme) -> [u8; 3] {
    match theme {
        ReaderTheme::Light => rgb,
        ReaderTheme::DarkInverted => [255 - rgb[0], 255 - rgb[1], 255 - rgb[2]],
        ReaderTheme::DarkSoft => {
            let inv = ((i32::from(rgb[0]) - 30) * 255 / 189).clamp(0, 255);
            let lum = (255 - inv) as u8;
            if lum >= 248 {
                [255, 255, 255]
            } else {
                [lum, lum, lum]
            }
        }
        ReaderTheme::Sepia => {
            if rgb[0] >= 248 && rgb[1] >= 248 && rgb[2] >= 230 && rgb[0] >= rgb[2] {
                [255, 255, 255]
            } else {
                rgb
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_themes_map_black_ink_to_visible_light_and_unmap_paper_to_white() {
        assert_eq!(
            map_rgb_for_reader_theme([0, 0, 0], ReaderTheme::DarkInverted),
            [255, 255, 255]
        );
        assert_eq!(
            approx_unmap_rgb_from_reader_theme([0, 0, 0], ReaderTheme::DarkInverted),
            [255, 255, 255]
        );

        let soft_paper = map_rgb_for_reader_theme([255, 255, 255], ReaderTheme::DarkSoft);
        let soft_ink = map_rgb_for_reader_theme([0, 0, 0], ReaderTheme::DarkSoft);
        assert!(soft_paper[0] < 40 && soft_ink[0] > 200);
        assert_eq!(
            approx_unmap_rgb_from_reader_theme(soft_paper, ReaderTheme::DarkSoft),
            [255, 255, 255]
        );

        let sepia_paper = map_rgb_for_reader_theme([255, 255, 255], ReaderTheme::Sepia);
        assert_eq!(
            approx_unmap_rgb_from_reader_theme(sepia_paper, ReaderTheme::Sepia),
            [255, 255, 255]
        );
    }
}
