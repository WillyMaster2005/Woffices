//! Logotipo de Woffices Docs.
//!
//! La imagen viaja dentro del binario (`assets/logo-woffices.webp`) y se
//! decodifica una sola vez por proceso: no se lee ningún archivo en tiempo de
//! ejecución, así que la UI sigue sin conocer el sistema de archivos.

use egui::{ColorImage, Context, TextureHandle, TextureOptions};

/// WebP del logotipo, embebido en el binario al compilar.
const LOGO_WEBP: &[u8] = include_bytes!("../../../assets/logo-woffices.webp");

/// Identificador de la textura cacheada en el contexto.
const LOGO_ID: &str = "woffices-logo";

/// Lado máximo de los píxeles decodificados.
///
/// El maestro mide 2000 × 2000 y se dibuja a 36 px (y como icono de ventana).
/// Decodificarlo entero subiría una textura de 16 MB a la GPU sin ganar nitidez;
/// 256 px cubre de sobra el tamaño de dibujo incluso en pantallas HiDPI.
const MAX_LOGO_SIDE: u32 = 256;

/// Píxeles RGBA del logotipo, para una textura o un icono de ventana.
///
/// La imagen se reduce a [`MAX_LOGO_SIDE`] si el archivo embebido es mayor. El
/// resultado conserva la proporción original.
///
/// # Errors
///
/// Devuelve un texto si la imagen embebida no se puede decodificar; el fallo es
/// de compilación y no debería ocurrir en una build válida.
pub fn logo_rgba() -> Result<(Vec<u8>, u32, u32), String> {
    let decoded = image::load_from_memory_with_format(LOGO_WEBP, image::ImageFormat::WebP)
        .map_err(|error| format!("no se pudo decodificar el logotipo: {error}"))?;
    let decoded = if decoded.width() > MAX_LOGO_SIDE || decoded.height() > MAX_LOGO_SIDE {
        decoded.thumbnail(MAX_LOGO_SIDE, MAX_LOGO_SIDE)
    } else {
        decoded
    };
    let decoded = decoded.to_rgba8();
    let (width, height) = decoded.dimensions();
    Ok((decoded.into_raw(), width, height))
}

/// Icono de ventana listo para `ViewportBuilder::with_icon`.
#[must_use]
pub fn window_icon() -> Option<egui::IconData> {
    let (rgba, width, height) = logo_rgba().ok()?;
    Some(egui::IconData {
        rgba,
        width,
        height,
    })
}

/// Textura del logotipo, cargada en el primer uso y cacheada en el contexto.
#[must_use]
pub fn logo_texture(ctx: &Context) -> Option<TextureHandle> {
    let id = egui::Id::new(LOGO_ID);
    if let Some(texture) = ctx.data(|data| data.get_temp::<TextureHandle>(id)) {
        return Some(texture);
    }

    let (rgba, width, height) = logo_rgba().ok()?;
    let size = [usize::try_from(width).ok()?, usize::try_from(height).ok()?];
    let pixels = ColorImage::from_rgba_unmultiplied(size, &rgba);
    let texture = ctx.load_texture(LOGO_ID, pixels, TextureOptions::LINEAR);
    ctx.data_mut(|data| data.insert_temp(id, texture.clone()));
    Some(texture)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_logo_decodes_to_a_square_rgba_image() {
        let (rgba, width, height) = logo_rgba().expect("el logotipo debe decodificarse");
        assert_eq!(width, height, "el logotipo es cuadrado");
        assert!(width >= 64, "el logotipo es demasiado pequeño");
        assert!(
            width <= MAX_LOGO_SIDE,
            "el logotipo no debe superar {MAX_LOGO_SIDE} px"
        );
        assert_eq!(
            rgba.len(),
            usize::try_from(width * height * 4).expect("tamaño válido"),
            "el búfer RGBA debe cubrir la imagen"
        );
    }
}
