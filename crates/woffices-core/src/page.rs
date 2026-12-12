/// Tamaño de una página en puntos PDF, sin zoom.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PageSize {
    pub width: f32,
    pub height: f32,
}

impl PageSize {
    #[must_use]
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

/// Información obtenida al abrir un documento.
#[derive(Clone, PartialEq, Debug)]
pub struct DocumentInfo {
    pub total_pages: usize,
    pub page_sizes: Vec<PageSize>,
}

impl DocumentInfo {
    #[must_use]
    pub fn page_size(&self, page: usize) -> Option<PageSize> {
        self.page_sizes.get(page).copied()
    }
}

/// Píxeles RGBA8 sin premultiplicar, propiedad de Rust.
///
/// La UI decide cómo convertirlos en textura; el motor no conoce egui.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RasterImage {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// Coincidencia de texto dentro de una página.
///
/// Las coordenadas están en puntos PDF con el origen arriba a la izquierda,
/// igual que la imagen renderizada: así el lienzo solo tiene que multiplicar
/// por el zoom.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TextHit {
    /// Índice de la página, desde cero.
    pub page: usize,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Página rasterizada lista para dibujar.
#[derive(Clone, PartialEq, Debug)]
pub struct RenderedPage {
    pub image: RasterImage,
    /// Tamaño lógico en puntos escalados por el zoom actual.
    pub display_width: f32,
    pub display_height: f32,
}
