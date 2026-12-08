#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PageTheme {
    Light,          // Original
    DarkSoft,       // Confort visual (carbón suave y texto claro)
    DarkInverted,   // Inversión cromática pura
    Sepia,          // Tono cálido de lectura
}

impl PageTheme {
    pub fn label(&self) -> &'static str {
        match self {
            PageTheme::Light => "☀️ Claro (Original)",
            PageTheme::DarkSoft => "🌙 Oscuro Suave",
            PageTheme::DarkInverted => "🔄 Oscuro Invertido",
            PageTheme::Sepia => "📜 Sepia Cálido",
        }
    }
}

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
    let lum = (299 * r as u32 + 587 * g as u32 + 114 * b as u32) / 1000;
    SOFT_LUT[lum as usize]
}

pub fn apply_page_theme(rgba: &mut [u8], theme: PageTheme) {
    match theme {
        PageTheme::Light => {
            // Sin modificaciones
        }
        PageTheme::DarkInverted => {
            for pixel in rgba.chunks_exact_mut(4) {
                pixel[0] = 255 - pixel[0];
                pixel[1] = 255 - pixel[1];
                pixel[2] = 255 - pixel[2];
            }
        }
        PageTheme::DarkSoft => {
            for pixel in rgba.chunks_exact_mut(4) {
                let out = soft_lut_for(pixel[0], pixel[1], pixel[2]);
                pixel[0] = out[0];
                pixel[1] = out[1];
                pixel[2] = out[2];
            }
        }
        PageTheme::Sepia => {
            // Misma matriz, en aritmética entera (la más cercana a f32).
            for pixel in rgba.chunks_exact_mut(4) {
                let r = pixel[0] as u32;
                let g = pixel[1] as u32;
                let b = pixel[2] as u32;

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
    fn test_inverted_filter() {
        let mut pixel = [255, 255, 255, 255];
        apply_page_theme(&mut pixel, PageTheme::DarkInverted);
        assert_eq!(pixel, [0, 0, 0, 255]);
    }

    #[test]
    fn test_dark_soft_filter() {
        let mut white_pixel = [255, 255, 255, 255];
        apply_page_theme(&mut white_pixel, PageTheme::DarkSoft);
        // Debe ser fondo oscuro carbón
        assert!(white_pixel[0] < 40 && white_pixel[1] < 40 && white_pixel[2] < 45);

        let mut black_pixel = [0, 0, 0, 255];
        apply_page_theme(&mut black_pixel, PageTheme::DarkSoft);
        // Debe ser texto claro
        assert!(black_pixel[0] > 200 && black_pixel[1] > 200 && black_pixel[2] > 200);
    }
}
