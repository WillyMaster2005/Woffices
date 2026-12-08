use woffices_core::ReaderTheme;

/// LUT de 256 entradas para el remapeo de luminancia de `DarkSoft`.
/// Se calcula en compilación: invierte la luminancia y la interpola entre
/// el fondo carbón (30,32,37) y el texto hueso (219,224,232).
const fn build_soft_lut() -> [[u8; 3]; 256] {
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

const SOFT_LUT: [[u8; 3]; 256] = build_soft_lut();

#[inline]
fn soft_lut_for(r: u8, g: u8, b: u8) -> [u8; 3] {
    // 0.299 / 0.587 / 0.114 en enteros, con el mismo resultado que f32.
    let lum = (299 * u32::from(r) + 587 * u32::from(g) + 114 * u32::from(b)) / 1000;
    SOFT_LUT[lum as usize]
}

/// Aplica el tema de hoja a un búfer RGBA8 sin premultiplicar.
///
/// El canal alfa no se modifica: PDFium entrega páginas opacas y la UI
/// conserva la transparencia si algún día llega un raster con ella.
pub fn apply_page_theme(rgba: &mut [u8], theme: ReaderTheme) {
    let (pixels, _remainder) = rgba.as_chunks_mut::<4>();

    match theme {
        ReaderTheme::Light => {}
        ReaderTheme::DarkInverted => {
            for pixel in pixels {
                pixel[0] = 255 - pixel[0];
                pixel[1] = 255 - pixel[1];
                pixel[2] = 255 - pixel[2];
            }
        }
        ReaderTheme::DarkSoft => {
            for pixel in pixels {
                let out = soft_lut_for(pixel[0], pixel[1], pixel[2]);
                pixel[0] = out[0];
                pixel[1] = out[1];
                pixel[2] = out[2];
            }
        }
        ReaderTheme::Sepia => {
            // Misma matriz que el prototipo, en aritmética entera.
            for pixel in pixels {
                let r = u32::from(pixel[0]);
                let g = u32::from(pixel[1]);
                let b = u32::from(pixel[2]);

                pixel[0] = ((393 * r + 769 * g + 189 * b) / 1000).min(255) as u8;
                pixel[1] = ((349 * r + 686 * g + 168 * b) / 1000).min(255) as u8;
                pixel[2] = ((272 * r + 534 * g + 131 * b) / 1000).min(255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverted_filter_flips_rgb_and_keeps_alpha() {
        let mut pixel = [255, 255, 255, 128];
        apply_page_theme(&mut pixel, ReaderTheme::DarkInverted);
        assert_eq!(pixel, [0, 0, 0, 128]);
    }

    #[test]
    fn dark_soft_maps_white_to_charcoal_and_black_to_bone() {
        let mut white = [255, 255, 255, 255];
        apply_page_theme(&mut white, ReaderTheme::DarkSoft);
        assert!(white[0] < 40 && white[1] < 40 && white[2] < 45);

        let mut black = [0, 0, 0, 255];
        apply_page_theme(&mut black, ReaderTheme::DarkSoft);
        assert!(black[0] > 200 && black[1] > 200 && black[2] > 200);
    }
}
