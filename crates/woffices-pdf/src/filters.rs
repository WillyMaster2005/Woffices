use woffices_core::{ReaderTheme, map_rgb_for_reader_theme};

/// Rectángulo de una imagen incrustada en coordenadas de píxeles (`[x0..x1, y0..y1]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImagePixelRect {
    /// Borde izquierdo inclusivo en píxeles.
    pub x0: usize,
    /// Borde superior inclusivo en píxeles.
    pub y0: usize,
    /// Borde derecho exclusivo en píxeles.
    pub x1: usize,
    /// Borde inferior exclusivo en píxeles.
    pub y1: usize,
}

impl ImagePixelRect {
    /// Crea un rectángulo de imagen en coordenadas de píxeles semiabiertas.
    #[must_use]
    pub const fn new(x0: usize, y0: usize, x1: usize, y1: usize) -> Self {
        Self { x0, y0, x1, y1 }
    }
}

/// Bitmap RGBA recto (sin premultiplicar) de una imagen PDF con canal alfa (`SMask`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageOverlay {
    /// Ancho del bitmap en píxeles.
    pub width: usize,
    /// Alto del bitmap en píxeles.
    pub height: usize,
    /// Píxeles en orden RGBA8 recto.
    pub rgba: Vec<u8>,
}

/// Región de imagen incrustada en la página con overlay alfa opcional.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageRegion {
    /// Límites en píxeles dentro del búfer de página.
    pub rect: ImagePixelRect,
    /// Bitmap RGBA con transparencia real cuando el PDF define `SMask`/alfa.
    /// Si es `None`, la imagen se trata como rectángulo opaco.
    pub overlay: Option<ImageOverlay>,
}

impl ImageRegion {
    /// Crea una región opaca sin overlay alfa.
    #[must_use]
    pub const fn opaque(rect: ImagePixelRect) -> Self {
        Self {
            rect,
            overlay: None,
        }
    }
}

/// Recorta las regiones de imagen (en coordenadas de página completa) al *tile*
/// `[tile_x..tile_x+tile_w, tile_y..tile_y+tile_h]`, trasladándolas al origen local del *tile*.
pub(crate) fn clip_image_regions_to_tile(
    regions: &[ImageRegion],
    tile_x: usize,
    tile_y: usize,
    tile_w: usize,
    tile_h: usize,
) -> Vec<ImageRegion> {
    let tx1 = tile_x.saturating_add(tile_w);
    let ty1 = tile_y.saturating_add(tile_h);
    let mut out = Vec::new();
    for region in regions {
        let rx0 = region.rect.x0.max(tile_x);
        let ry0 = region.rect.y0.max(tile_y);
        let rx1 = region.rect.x1.min(tx1);
        let ry1 = region.rect.y1.min(ty1);
        if rx1 <= rx0 || ry1 <= ry0 {
            continue;
        }
        let local_rect =
            ImagePixelRect::new(rx0 - tile_x, ry0 - tile_y, rx1 - tile_x, ry1 - tile_y);
        let overlay = region.overlay.as_ref().and_then(|ov| {
            let rw = rx1 - rx0;
            let rh = ry1 - ry0;
            if ov.width != region.rect.x1.saturating_sub(region.rect.x0)
                || ov.height != region.rect.y1.saturating_sub(region.rect.y0)
            {
                return None;
            }
            let sx0 = rx0 - region.rect.x0;
            let sy0 = ry0 - region.rect.y0;
            let mut rgba = Vec::with_capacity(rw.saturating_mul(rh).saturating_mul(4));
            for row in 0..rh {
                let src_start = ((sy0 + row) * ov.width + sx0) * 4;
                let src_end = src_start + rw * 4;
                let slice = ov.rgba.get(src_start..src_end)?;
                rgba.extend_from_slice(slice);
            }
            Some(ImageOverlay {
                width: rw,
                height: rh,
                rgba,
            })
        });
        out.push(ImageRegion {
            rect: local_rect,
            overlay,
        });
    }
    out
}

#[inline]
fn pixel_luma_and_chroma(pixel: &[u8; 4]) -> (u32, u8) {
    let r = u32::from(pixel[0]);
    let g = u32::from(pixel[1]);
    let b = u32::from(pixel[2]);
    let luma = (299 * r + 587 * g + 114 * b) / 1000;
    let max_c = pixel[0].max(pixel[1]).max(pixel[2]);
    let min_c = pixel[0].min(pixel[1]).min(pixel[2]);
    (luma, max_c - min_c)
}

#[inline]
fn transform_pixel(pixel: &mut [u8; 4], theme: ReaderTheme) {
    let mapped = map_rgb_for_reader_theme([pixel[0], pixel[1], pixel[2]], theme);
    pixel[0] = mapped[0];
    pixel[1] = mapped[1];
    pixel[2] = mapped[2];
}

/// Umbral mínimo de píxeles para paralelizar el filtro de tema entre hilos.
const PARALLEL_PIXEL_THRESHOLD: usize = 1_000_000;
/// Tope de hilos para el filtro paralelo de una sola página.
const MAX_FILTER_THREADS: usize = 4;

fn filter_thread_count(pixel_count: usize) -> usize {
    if pixel_count < PARALLEL_PIXEL_THRESHOLD {
        return 1;
    }
    std::thread::available_parallelism().map_or(2, |n| n.get().clamp(2, MAX_FILTER_THREADS))
}

fn transform_pixels_slice(pixels: &mut [[u8; 4]], theme: ReaderTheme) {
    let threads = filter_thread_count(pixels.len());
    if threads <= 1 {
        for pixel in pixels {
            transform_pixel(pixel, theme);
        }
        return;
    }
    let chunk_len = pixels.len().div_ceil(threads);
    std::thread::scope(|scope| {
        for chunk in pixels.chunks_mut(chunk_len) {
            scope.spawn(move || {
                for pixel in chunk {
                    transform_pixel(pixel, theme);
                }
            });
        }
    });
}

fn transform_pixels_masked(pixels: &mut [[u8; 4]], mask: &[bool], theme: ReaderTheme) {
    let threads = filter_thread_count(pixels.len());
    if threads <= 1 {
        for (pixel, &keep) in pixels.iter_mut().zip(mask.iter()) {
            if !keep {
                transform_pixel(pixel, theme);
            }
        }
        return;
    }
    let chunk_len = pixels.len().div_ceil(threads);
    std::thread::scope(|scope| {
        for (px_chunk, mask_chunk) in pixels.chunks_mut(chunk_len).zip(mask.chunks(chunk_len)) {
            scope.spawn(move || {
                for (pixel, &keep) in px_chunk.iter_mut().zip(mask_chunk.iter()) {
                    if !keep {
                        transform_pixel(pixel, theme);
                    }
                }
            });
        }
    });
}

/// Aplica el tema de hoja a un búfer RGBA8 sin premultiplicar.
///
/// El canal alfa no se modifica: PDFium entrega páginas opacas y la UI
/// conserva la transparencia si algún día llega un raster con ella.
pub fn apply_page_theme(rgba: &mut [u8], theme: ReaderTheme) {
    if matches!(theme, ReaderTheme::Light) {
        return;
    }
    let (pixels, _remainder) = rgba.as_chunks_mut::<4>();
    transform_pixels_slice(pixels, theme);
}

/// Aplica el tema de hoja preservando fotografías, capturas y gráficos en color
/// en los modos oscuros (`DarkSoft` y `DarkInverted`) y `Sepia`.
///
/// - Las imágenes que cubren `>= 75 %` del área de la página (p. ej. escaneos
///   o fondos completos) y las imágenes monocromas/escala de grises de alto
///   contraste (diagramas de línea, logotipos B/N o texto escaneado) se siguen
///   filtrando para mantener legibilidad.
/// - Las imágenes con transparencia real en el PDF (`overlay` con alfa/`SMask`)
///   se recomponen sobre el papel ya filtrado usando su alfa exacto, evitando
///   halos blancos y sin recortar blancos internos de fotos opacas.
/// - Las imágenes opacas se preservan íntegras dentro de su rectángulo.
/// - En `Light`, o cuando `preserve_images` es `false`, se delega directamente
///   en [`apply_page_theme`].
pub fn apply_page_theme_with_images(
    rgba: &mut [u8],
    width: usize,
    height: usize,
    theme: ReaderTheme,
    preserve_images: bool,
    images: &[ImageRegion],
) {
    if !preserve_images
        || images.is_empty()
        || matches!(theme, ReaderTheme::Light)
        || width == 0
        || height == 0
    {
        apply_page_theme(rgba, theme);
        return;
    }

    let Some(pixel_count) = width.checked_mul(height) else {
        apply_page_theme(rgba, theme);
        return;
    };
    let (pixels, _remainder) = rgba.as_chunks_mut::<4>();
    if pixels.len() < pixel_count {
        apply_page_theme(rgba, theme);
        return;
    }

    // Evaluamos qué imágenes se preservan ANTES de filtrar la página.
    let mut keep_indices = Vec::new();
    for (idx, region) in images.iter().enumerate() {
        let x0 = region.rect.x0.min(width);
        let x1 = region.rect.x1.min(width);
        let y0 = region.rect.y0.min(height);
        let y1 = region.rect.y1.min(height);
        let rw = x1.saturating_sub(x0);
        let rh = y1.saturating_sub(y0);
        if rw < 4 || rh < 4 {
            continue;
        }
        // Las imágenes que cubren casi toda la hoja suelen ser escaneos o fondos.
        let rect_area = rw.saturating_mul(rh);
        if rect_area.saturating_mul(4) >= pixel_count.saturating_mul(3) {
            continue;
        }
        if is_photo_or_color_region(pixels, width, x0, y0, x1, y1) {
            keep_indices.push((idx, x0, y0, x1, y1));
        }
    }

    if keep_indices.is_empty() {
        transform_pixels_slice(&mut pixels[..pixel_count], theme);
        return;
    }

    // Guardamos los píxeles originales solo de las regiones opacas preservadas.
    let mut opaque_mask: Option<Vec<bool>> = None;
    let mut has_overlay = false;
    for &(idx, x0, y0, x1, y1) in &keep_indices {
        if images[idx].overlay.is_some() {
            has_overlay = true;
            continue;
        }
        let mask = opaque_mask.get_or_insert_with(|| vec![false; pixel_count]);
        for y in y0..y1 {
            let row_start = y * width;
            for x in x0..x1 {
                if pixels[row_start + x][3] >= 16 {
                    mask[row_start + x] = true;
                }
            }
        }
    }

    // 1) Filtramos toda la página excepto las regiones opacas preservadas.
    if let Some(mask) = opaque_mask.as_deref() {
        transform_pixels_masked(&mut pixels[..pixel_count], &mask[..pixel_count], theme);
    } else {
        transform_pixels_slice(&mut pixels[..pixel_count], theme);
    }

    if !has_overlay {
        return;
    }

    // 2) Recompone imágenes con canal alfa real (`SMask`) sobre el papel filtrado.
    let mut filtered_paper = [255_u8, 255, 255, 255];
    transform_pixel(&mut filtered_paper, theme);

    for &(idx, x0, y0, x1, y1) in &keep_indices {
        let Some(overlay) = images[idx].overlay.as_ref() else {
            continue;
        };
        composite_overlay(pixels, width, x0, y0, x1, y1, overlay, filtered_paper);
    }
}

/// Recompone un bitmap RGBA recto con transparencia real sobre la región `[x0..x1, y0..y1]`.
///
/// - `alpha == 0`: conserva el píxel de página ya filtrado (respeta texto/fondos detrás).
/// - `alpha == 255`: copia el píxel original exacto.
/// - `0 < alpha < 255`: mezcla sobre `filtered_paper` para evitar halos blancos o
///   franjas invertidas en los bordes suavizados y sombras suaves.
#[expect(
    clippy::too_many_arguments,
    reason = "parámetros explícitos de destino, rectángulo, overlay y papel filtrado"
)]
fn composite_overlay(
    pixels: &mut [[u8; 4]],
    stride: usize,
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    overlay: &ImageOverlay,
    filtered_paper: [u8; 4],
) {
    let rw = x1.saturating_sub(x0);
    let rh = y1.saturating_sub(y0);
    if rw == 0 || rh == 0 || overlay.width == 0 || overlay.height == 0 {
        return;
    }
    let (src_pixels, _rem) = overlay.rgba.as_chunks::<4>();
    if src_pixels.len() < overlay.width.saturating_mul(overlay.height) {
        return;
    }

    for ly in 0..rh {
        let sy = (ly.saturating_mul(overlay.height)) / rh;
        let src_row = sy * overlay.width;
        let dst_row = (y0 + ly) * stride + x0;
        for lx in 0..rw {
            let sx = (lx.saturating_mul(overlay.width)) / rw;
            let src = src_pixels[src_row + sx];
            let alpha = u16::from(src[3]);
            if alpha == 0 {
                continue;
            }
            let dst = &mut pixels[dst_row + lx];
            if alpha == 255 {
                dst[0] = src[0];
                dst[1] = src[1];
                dst[2] = src[2];
                continue;
            }
            let inv = 255 - alpha;
            dst[0] = ((u16::from(src[0]) * alpha + u16::from(filtered_paper[0]) * inv + 127) / 255)
                as u8;
            dst[1] = ((u16::from(src[1]) * alpha + u16::from(filtered_paper[1]) * inv + 127) / 255)
                as u8;
            dst[2] = ((u16::from(src[2]) * alpha + u16::from(filtered_paper[2]) * inv + 127) / 255)
                as u8;
        }
    }
}

/// Comprueba si la región corresponde a una imagen en color (incluyendo fotos
/// de producto casi neutras con pequeños LEDs o pantallas en color) o a una
/// fotografía en escala de grises de tono continuo, distinguiéndolas de texto o
/// logotipos monocromos de alto contraste.
fn is_photo_or_color_region(
    pixels: &[[u8; 4]],
    stride: usize,
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
) -> bool {
    let mut non_white = 0_usize;
    let mut colored = 0_usize;
    let mut midgray = 0_usize;
    let mut seen_luma = [false; 256];
    let rect_area = x1.saturating_sub(x0).saturating_mul(y1.saturating_sub(y0));
    for y in y0..y1 {
        let row_start = y * stride;
        for pixel in &pixels[row_start + x0..row_start + x1] {
            if pixel[3] < 16 {
                continue;
            }
            let (luma, chroma) = pixel_luma_and_chroma(pixel);
            if let Some(slot) = seen_luma.get_mut(luma as usize) {
                *slot = true;
            }
            if !(luma >= 242 && chroma <= 14) {
                non_white += 1;
            }
            if chroma > 18 {
                colored += 1;
            }
            if luma > 40 && luma < 215 {
                midgray += 1;
            }
        }
    }
    let is_color = colored >= 128 || (colored >= 16 && colored.saturating_mul(100) >= non_white);
    if is_color {
        return true;
    }
    let distinct_tones = seen_luma.into_iter().filter(|&seen| seen).count();
    rect_area >= 4_000
        && distinct_tones >= 120
        && midgray.saturating_mul(100) >= non_white.saturating_mul(35)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_rgba(width: usize, height: usize, color: [u8; 4]) -> Vec<u8> {
        color.repeat(width * height)
    }

    fn pixel_at(rgba: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
        let i = (y * width + x) * 4;
        [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
    }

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

    #[test]
    fn dark_theme_preserves_opaque_color_image_including_white_border_details() {
        let (w, h) = (100, 100);
        let mut rgba = solid_rgba(w, h, [255, 255, 255, 255]);
        // Simula una foto opaca con teclas blancas tocando el borde inferior y
        // una pantalla azul pequeña (< 2 % del área no blanca).
        for y in 20..50 {
            for x in 10..90 {
                let is_screen = (45..55).contains(&x) && (30..33).contains(&y);
                let is_white_key = y >= 42 && (x % 4 < 2);
                let color = if is_screen {
                    [20, 120, 230, 255]
                } else if is_white_key {
                    [255, 255, 255, 255]
                } else {
                    [30, 30, 32, 255]
                };
                let i = (y * w + x) * 4;
                rgba[i..i + 4].copy_from_slice(&color);
            }
        }
        apply_page_theme_with_images(
            &mut rgba,
            w,
            h,
            ReaderTheme::DarkInverted,
            true,
            &[ImageRegion::opaque(ImagePixelRect::new(10, 20, 90, 50))],
        );
        // Papel exterior invertido a negro.
        assert_eq!(pixel_at(&rgba, w, 0, 0), [0, 0, 0, 255]);
        // Pantalla azul, cuerpo oscuro Y teclas blancas en el borde inferior intactas.
        assert_eq!(pixel_at(&rgba, w, 46, 31), [20, 120, 230, 255]);
        assert_eq!(pixel_at(&rgba, w, 15, 25), [30, 30, 32, 255]);
        assert_eq!(pixel_at(&rgba, w, 12, 49), [255, 255, 255, 255]);
    }

    #[test]
    fn dark_theme_composites_smask_overlay_without_white_halo() {
        let (w, h) = (40, 40);
        // Página blanca con un logotipo naranja renderizado con borde semitransparente.
        let mut rgba = solid_rgba(w, h, [255, 255, 255, 255]);
        let (rx0, ry0, rx1, ry1) = (4, 4, 24, 24);
        let (rw, rh) = (rx1 - rx0, ry1 - ry0);
        let mut overlay = vec![0_u8; rw * rh * 4];
        for ly in 0..rh {
            for lx in 0..rw {
                let i = (ly * rw + lx) * 4;
                let page_i = ((ry0 + ly) * w + (rx0 + lx)) * 4;
                if (6..14).contains(&lx) && (6..14).contains(&ly) {
                    overlay[i..i + 4].copy_from_slice(&[245, 110, 20, 255]);
                    rgba[page_i..page_i + 4].copy_from_slice(&[245, 110, 20, 255]);
                } else if (5..15).contains(&lx) && (5..15).contains(&ly) {
                    // Borde suavizado (alpha = 128) que sobre blanco luce claro.
                    overlay[i..i + 4].copy_from_slice(&[245, 110, 20, 128]);
                    rgba[page_i..page_i + 4].copy_from_slice(&[250, 182, 137, 255]);
                }
            }
        }
        apply_page_theme_with_images(
            &mut rgba,
            w,
            h,
            ReaderTheme::DarkInverted,
            true,
            &[ImageRegion {
                rect: ImagePixelRect::new(rx0, ry0, rx1, ry1),
                overlay: Some(ImageOverlay {
                    width: rw,
                    height: rh,
                    rgba: overlay,
                }),
            }],
        );
        // Esquina transparente -> papel negro puro (sin recuadro blanco).
        assert_eq!(pixel_at(&rgba, w, rx0 + 1, ry0 + 1), [0, 0, 0, 255]);
        // Centro del logo -> naranja intacto.
        assert_eq!(pixel_at(&rgba, w, rx0 + 8, ry0 + 8), [245, 110, 20, 255]);
        // Borde semitransparente -> mezclado sobre negro (sin halo blanco ni azul invertido).
        let edge = pixel_at(&rgba, w, rx0 + 5, ry0 + 5);
        assert!(edge[0] > edge[2] && edge[0] > 100 && edge[0] < 140);
        assert!(edge[1] > 40 && edge[1] < 70);
        assert!(edge[2] < 20);
    }

    #[test]
    fn dark_theme_preserves_continuous_tone_grayscale_photo() {
        let (w, h) = (160, 160);
        let mut rgba = solid_rgba(w, h, [255, 255, 255, 255]);
        for y in 10..80 {
            for x in 20..120 {
                let shade = (((x - 20) * 2 + (y - 10)) % 220 + 20) as u8;
                let i = (y * w + x) * 4;
                rgba[i..i + 4].copy_from_slice(&[shade, shade, shade, 255]);
            }
        }
        apply_page_theme_with_images(
            &mut rgba,
            w,
            h,
            ReaderTheme::DarkInverted,
            true,
            &[ImageRegion::opaque(ImagePixelRect::new(20, 10, 120, 80))],
        );
        assert_eq!(pixel_at(&rgba, w, 0, 0), [0, 0, 0, 255]);
        let expected_shade = ((50 - 20) * 2 + (40 - 10) + 20) as u8;
        assert_eq!(
            pixel_at(&rgba, w, 50, 40),
            [expected_shade, expected_shade, expected_shade, 255]
        );
    }

    #[test]
    fn dark_theme_inverts_monochrome_and_full_page_scanned_images() {
        let (w, h) = (40, 40);
        // 1) Diagrama monocromo pequeño: debe invertirse.
        let mut mono = solid_rgba(w, h, [255, 255, 255, 255]);
        for y in 6..18 {
            for x in 6..18 {
                let i = (y * w + x) * 4;
                mono[i..i + 4].copy_from_slice(&[20, 20, 20, 255]);
            }
        }
        apply_page_theme_with_images(
            &mut mono,
            w,
            h,
            ReaderTheme::DarkInverted,
            true,
            &[ImageRegion::opaque(ImagePixelRect::new(6, 6, 18, 18))],
        );
        assert_eq!(pixel_at(&mono, w, 10, 10), [235, 235, 235, 255]);

        // 2) Escaneo de página completa (>= 75 % del área) aunque tenga color: debe invertirse.
        let mut scan = solid_rgba(w, h, [255, 255, 255, 255]);
        for y in 2..38 {
            for x in 2..38 {
                let i = (y * w + x) * 4;
                scan[i..i + 4].copy_from_slice(&[240, 220, 200, 255]);
            }
        }
        apply_page_theme_with_images(
            &mut scan,
            w,
            h,
            ReaderTheme::DarkInverted,
            true,
            &[ImageRegion::opaque(ImagePixelRect::new(2, 2, 38, 38))],
        );
        assert_eq!(pixel_at(&scan, w, 20, 20), [15, 35, 55, 255]);
    }

    #[test]
    fn disabled_flag_filters_entire_page_and_sepia_preserves_when_enabled() {
        let (w, h) = (40, 40);
        let mut dark = solid_rgba(w, h, [230, 80, 40, 255]);
        apply_page_theme_with_images(
            &mut dark,
            w,
            h,
            ReaderTheme::DarkInverted,
            false,
            &[ImageRegion::opaque(ImagePixelRect::new(2, 2, 12, 12))],
        );
        assert_eq!(pixel_at(&dark, w, 6, 6), [25, 175, 215, 255]);

        let mut sepia_off = solid_rgba(w, h, [230, 80, 40, 255]);
        let mut expected = solid_rgba(w, h, [230, 80, 40, 255]);
        apply_page_theme(&mut expected, ReaderTheme::Sepia);
        apply_page_theme_with_images(
            &mut sepia_off,
            w,
            h,
            ReaderTheme::Sepia,
            false,
            &[ImageRegion::opaque(ImagePixelRect::new(2, 2, 12, 12))],
        );
        assert_eq!(sepia_off, expected);

        let mut sepia_on = solid_rgba(w, h, [255, 255, 255, 255]);
        for y in 4..16 {
            for x in 4..20 {
                let is_border = x == 4 || x == 19 || y == 4 || y == 15;
                let color = if is_border {
                    [70, 74, 80, 255]
                } else {
                    [235, 120, 30, 255]
                };
                let i = (y * w + x) * 4;
                sepia_on[i..i + 4].copy_from_slice(&color);
            }
        }
        apply_page_theme_with_images(
            &mut sepia_on,
            w,
            h,
            ReaderTheme::Sepia,
            true,
            &[ImageRegion::opaque(ImagePixelRect::new(4, 4, 20, 16))],
        );
        // Papel blanco exterior tintado a sepia (canal azul < rojo).
        let paper = pixel_at(&sepia_on, w, 0, 0);
        assert!(paper[2] < paper[0]);
        // Imagen en color conservada intacta.
        assert_eq!(pixel_at(&sepia_on, w, 10, 10), [235, 120, 30, 255]);
    }
}
