/// Tamaño de una página en puntos PDF, sin zoom.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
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

/// Entrada del índice de capítulos (marcador) de un documento PDF.
#[derive(Clone, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct OutlineItem {
    pub title: String,
    /// Índice de la página destino (base 0), si el marcador apunta a una página.
    pub page: Option<usize>,
    /// Nivel de profundidad en el árbol (0 = raíz).
    pub depth: usize,
}

/// Información obtenida al abrir un documento.
#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct DocumentInfo {
    pub total_pages: usize,
    pub page_sizes: Vec<PageSize>,
    pub outline: Vec<OutlineItem>,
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
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct TextHit {
    /// Índice de la página, desde cero.
    pub page: usize,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Sugerencia de fuente del sistema Windows para reducir el salto visual al
/// editar párrafos PDF cuya fuente original se intenta conservar.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub enum SystemFontHint {
    Calibri,
    SegoeUi,
    Georgia,
    Verdana,
    Tahoma,
    Consolas,
}

impl SystemFontHint {
    /// Todas las sugerencias soportadas en orden estable (máx. 6 × 4 estilos = 24 bits).
    pub const ALL: [Self; 6] = [
        Self::Calibri,
        Self::SegoeUi,
        Self::Georgia,
        Self::Verdana,
        Self::Tahoma,
        Self::Consolas,
    ];

    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Calibri => 0,
            Self::SegoeUi => 1,
            Self::Georgia => 2,
            Self::Verdana => 3,
            Self::Tahoma => 4,
            Self::Consolas => 5,
        }
    }
}

/// Estilo tipográfico extraído de la fuente del PDF para conservar tamaño, peso y color al editar.
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct TextStyle {
    /// Tamaño real escalado en puntos PDF (`0.0` si no está disponible).
    pub font_size: f32,
    pub is_serif: bool,
    pub is_monospace: bool,
    pub is_bold: bool,
    pub is_italic: bool,
    /// Color RGB (0..=255) del relleno del glifo.
    pub color: [u8; 3],
    /// Fuente del sistema coincidente con el nombre de fuente del PDF, si aplica.
    pub font_hint: Option<SystemFontHint>,
    /// Peso numérico de la fuente (`100..=900`), o `0` si el PDF no lo declara.
    pub font_weight: u16,
    /// Identificador estable por página para detectar cambios de fuente entre líneas (`0` = desconocido).
    pub font_id: u32,
}

/// Carácter de una página con su caja en puntos PDF.
///
/// El origen está arriba a la izquierda, igual que la imagen rasterizada y que
/// [`TextHit`], para que la UI solo tenga que multiplicar por el zoom.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct TextChar {
    /// Carácter Unicode; puede ser un espacio o un salto de línea.
    pub ch: char,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub style: TextStyle,
}

/// Bloque de texto (línea) detectado sobre una página para edición directa.
#[derive(Clone, PartialEq, Debug)]
pub struct TextBlock {
    /// Caja ajustada de la línea en puntos PDF (origen arriba-izquierda).
    pub rect: crate::PdfRect,
    /// Texto reconstruido con espacios entre palabras.
    pub text: String,
    /// Tamaño estimado de la fuente en puntos PDF.
    pub font_size: f32,
}

/// Capa de texto de una página, en orden de lectura.
///
/// Se usa para seleccionar y copiar. Una hoja escaneada sin OCR no tiene
/// capa de texto y devuelve una lista vacía.
#[derive(Clone, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct PageText {
    pub chars: Vec<TextChar>,
    /// Nombres `/BaseFont` únicos de la página; indexados por `TextStyle::font_id - 1`.
    pub font_names: Vec<String>,
}

impl PageText {
    /// Nombre de la fuente PDF asociada a un `font_id` (1-based) de `TextStyle`.
    #[must_use]
    pub fn font_name(&self, font_id: u32) -> Option<&str> {
        let idx = usize::try_from(font_id.checked_sub(1)?).ok()?;
        self.font_names.get(idx).map(String::as_str)
    }

    /// Índice del carácter más cercano a un punto, en puntos PDF.
    ///
    /// La distancia vertical pesa más que la horizontal: al arrastrar importa
    /// quedarse en el renglón correcto antes que acertar la letra.
    #[must_use]
    pub fn char_at(&self, x: f32, y: f32) -> Option<usize> {
        let mut best: Option<(usize, f32)> = None;
        for (index, ch) in self.chars.iter().enumerate() {
            let dx = if x < ch.x {
                ch.x - x
            } else if x > ch.x + ch.width {
                x - (ch.x + ch.width)
            } else {
                0.0
            };
            let dy = if y < ch.y {
                ch.y - y
            } else if y > ch.y + ch.height {
                y - (ch.y + ch.height)
            } else {
                0.0
            };
            let distance = dy * 3.0 + dx;
            if best.is_none_or(|(_, best)| distance < best) {
                best = Some((index, distance));
            }
        }
        best.map(|(index, _)| index)
    }

    /// Texto entre dos índices, con espacios y saltos de línea reconstruidos.
    ///
    /// PDFium entrega los caracteres sin separadores: el salto de renglón y el
    /// espacio se deducen de la separación entre cajas.
    #[must_use]
    pub fn text_between(&self, anchor: usize, focus: usize) -> String {
        let (start, end) = if anchor <= focus {
            (anchor, focus)
        } else {
            (focus, anchor)
        };
        let Some(chars) = self.chars.get(start..=end) else {
            return String::new();
        };

        let mut out = String::new();
        let mut previous: Option<&TextChar> = None;
        for ch in chars {
            // El PDF trae sus propios saltos y tabuladores; el salto real se
            // deduce de la posición. Si no se ignoran, salen líneas de más.
            if matches!(ch.ch, '\n' | '\r' | '\t') {
                continue;
            }
            if let Some(prev) = previous {
                let line = prev.height.max(ch.height).max(1.0);
                if (ch.y - prev.y).abs() > line * 0.5 {
                    // Sin espacios colgando al final del renglón ni líneas vacías.
                    while out.ends_with(' ') {
                        out.pop();
                    }
                    if !out.ends_with('\n') {
                        out.push('\n');
                    }
                } else if ch.x > prev.x + prev.width + line * 0.25
                    && !ch.ch.is_whitespace()
                    && !out.ends_with(' ')
                    && !out.ends_with('\n')
                {
                    // Un espacio ya presente en el PDF no se duplica.
                    out.push(' ');
                }
            }
            out.push(ch.ch);
            previous = Some(ch);
        }
        out
    }

    /// Agrupa los caracteres en líneas editables con su caja y texto reconstruido.
    #[must_use]
    pub fn text_blocks(&self) -> Vec<TextBlock> {
        let mut blocks = Vec::new();
        let mut current_text = String::new();
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut previous: Option<&TextChar> = None;

        let flush = |blocks: &mut Vec<TextBlock>,
                     text: &mut String,
                     min_x: f32,
                     min_y: f32,
                     max_x: f32,
                     max_y: f32| {
            let trimmed = text.trim();
            if !trimmed.is_empty() && max_x > min_x && max_y > min_y {
                let width = max_x - min_x;
                let height = max_y - min_y;
                blocks.push(TextBlock {
                    rect: crate::PdfRect::new(min_x, min_y, width, height),
                    text: trimmed.to_owned(),
                    font_size: (height * 0.9).clamp(6.0, 72.0),
                });
            }
            text.clear();
        };

        for ch in &self.chars {
            if matches!(ch.ch, '\n' | '\r' | '\t')
                || (ch.ch.is_control() && ch.ch != ' ')
                || (ch.width <= 0.0 && ch.height <= 0.0)
            {
                continue;
            }
            if let Some(prev) = previous {
                let line = prev.height.max(ch.height).max(1.0);
                if (ch.y - prev.y).abs() > line * 0.55 {
                    flush(&mut blocks, &mut current_text, min_x, min_y, max_x, max_y);
                    min_x = f32::INFINITY;
                    min_y = f32::INFINITY;
                    max_x = f32::NEG_INFINITY;
                    max_y = f32::NEG_INFINITY;
                } else if ch.x > prev.x + prev.width + line * 0.25
                    && !ch.ch.is_whitespace()
                    && !current_text.ends_with(' ')
                    && !current_text.is_empty()
                {
                    current_text.push(' ');
                }
            }
            min_x = min_x.min(ch.x);
            min_y = min_y.min(ch.y);
            max_x = max_x.max(ch.x + ch.width.max(0.5));
            max_y = max_y.max(ch.y + ch.height.max(0.5));
            current_text.push(ch.ch);
            previous = Some(ch);
        }
        flush(&mut blocks, &mut current_text, min_x, min_y, max_x, max_y);
        blocks
    }

    /// Rango de la palabra que contiene un carácter, ambos incluidos.
    ///
    /// Si el carácter no es una letra ni un número (un espacio o un signo), el
    /// rango es solo ese carácter.
    #[must_use]
    pub fn word_at(&self, index: usize) -> Option<(usize, usize)> {
        let ch = self.chars.get(index)?;
        if !ch.ch.is_alphanumeric() {
            return Some((index, index));
        }
        // Una palabra no cruza de renglón aunque no haya espacio entre medias.
        let line = ch.height.max(1.0);
        let same_line = |other: &TextChar| (other.y - ch.y).abs() <= line * 0.5;

        let mut start = index;
        while start > 0
            && self.chars[start - 1].ch.is_alphanumeric()
            && same_line(&self.chars[start - 1])
        {
            start -= 1;
        }
        let mut end = index;
        while end + 1 < self.chars.len()
            && self.chars[end + 1].ch.is_alphanumeric()
            && same_line(&self.chars[end + 1])
        {
            end += 1;
        }
        Some((start, end))
    }

    /// Rango del renglón que contiene un carácter, ambos incluidos.
    ///
    /// Se compara la altura de las cajas: los caracteres del mismo renglón
    /// comparten la coordenada vertical.
    #[must_use]
    pub fn line_at(&self, index: usize) -> Option<(usize, usize)> {
        let ch = self.chars.get(index)?;
        let line = ch.height.max(1.0);
        let same_line = |other: &TextChar| (other.y - ch.y).abs() <= line * 0.5;

        let mut start = index;
        while start > 0 && same_line(&self.chars[start - 1]) {
            start -= 1;
        }
        let mut end = index;
        while end + 1 < self.chars.len() && same_line(&self.chars[end + 1]) {
            end += 1;
        }
        Some((start, end))
    }

    /// Cajas de la selección, una por tramo de renglón, en puntos PDF.
    ///
    /// Se agrupan los caracteres seguidos para no pintar un rectángulo por
    /// letra. Cada caja es `(x, y, ancho, alto)`.
    #[must_use]
    pub fn selection_boxes(&self, anchor: usize, focus: usize) -> Vec<(f32, f32, f32, f32)> {
        let (start, end) = if anchor <= focus {
            (anchor, focus)
        } else {
            (focus, anchor)
        };
        let Some(chars) = self.chars.get(start..=end) else {
            return Vec::new();
        };

        let mut boxes: Vec<(f32, f32, f32, f32)> = Vec::new();
        for ch in chars {
            // Los saltos de línea y caracteres de control suelen traer cajas 0×0:
            // incluirlos creaba una caja de 0.5 px en la que se fusionaba la
            // primera palabra de la línea siguiente.
            if ch.ch.is_control() {
                continue;
            }
            if ch.width <= 0.0 && ch.height <= 0.0 {
                continue;
            }
            if let Some(last) = boxes.last_mut() {
                let line = ch.height.max(last.3).max(1.0);
                let same_line = (ch.y - last.1).abs() <= line * 0.5;
                // Un hueco de hasta 1,5 líneas es el espacio entre palabras;
                // más ancho suele ser otra columna y no se une.
                let touches = ch.x <= last.0 + last.2 + line * 1.5;
                if same_line && touches {
                    let right = (ch.x + ch.width).max(last.0 + last.2);
                    let top = ch.y.min(last.1);
                    let bottom = (ch.y + ch.height).max(last.1 + last.3);
                    last.1 = top;
                    last.2 = right - last.0;
                    last.3 = (bottom - top).max(0.5);
                    continue;
                }
            }
            boxes.push((ch.x, ch.y, ch.width.max(0.5), ch.height.max(0.5)));
        }
        boxes
    }
}

/// Punto de texto dentro de un documento: página e índice de carácter.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TextPoint {
    /// Índice de la página, desde cero.
    pub page: usize,
    /// Índice del carácter dentro de la página.
    pub index: usize,
}

impl TextPoint {
    #[must_use]
    pub const fn new(page: usize, index: usize) -> Self {
        Self { page, index }
    }
}

/// Texto seleccionado: el ancla es donde empezó el arrastre y el foco donde
/// está ahora. Los dos pueden estar en hojas distintas, y el orden no importa.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TextSelection {
    pub anchor: TextPoint,
    pub focus: TextPoint,
}

impl TextSelection {
    /// Ancla y foco en orden de lectura: primero página, después carácter.
    #[must_use]
    pub const fn ordered(&self) -> (TextPoint, TextPoint) {
        let anchor_first = self.anchor.page < self.focus.page
            || (self.anchor.page == self.focus.page && self.anchor.index <= self.focus.index);
        if anchor_first {
            (self.anchor, self.focus)
        } else {
            (self.focus, self.anchor)
        }
    }

    /// Índices de carácter que toca la selección en una hoja, ambos incluidos.
    ///
    /// Devuelve `None` si la hoja queda fuera de la selección o no tiene texto.
    /// Las hojas intermedias se toman enteras.
    #[must_use]
    pub fn range_in(&self, page: usize, chars: usize) -> Option<(usize, usize)> {
        if chars == 0 {
            return None;
        }
        let (start, end) = self.ordered();
        if page < start.page || page > end.page {
            return None;
        }
        let last = chars - 1;
        let from = (if page == start.page { start.index } else { 0 }).min(last);
        let to = (if page == end.page { end.index } else { last }).min(last);
        (from <= to).then_some((from, to))
    }
}

/// Página rasterizada lista para dibujar.
/// Clase de objeto visible dentro de una página PDF.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum PageObjectKind {
    /// Imagen raster embebida.
    Image,
    /// Form XObject (contenido vectorial reutilizable).
    FormXObject,
    /// Trazado vectorial.
    Path,
    /// Sombreado/patrón.
    Shading,
    /// Otro tipo no clasificado.
    Other,
}

/// Objeto visible de una página, con bounds en coordenadas PDF (origen arriba-izquierda).
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct PageObject {
    /// Índice local estable dentro de la página (orden de enumeración).
    pub index: usize,
    pub kind: PageObjectKind,
    /// Rectángulo envolvente en puntos PDF.
    pub bounds: crate::PdfRect,
    /// Ancho en píxeles de origen cuando aplica (imágenes).
    pub pixel_width: Option<u32>,
    /// Alto en píxeles de origen cuando aplica (imágenes).
    pub pixel_height: Option<u32>,
}

/// Clase de anotación estándar PDF leída de un documento.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum AnnotationKind {
    /// Nota adhesiva (`/Annot /Text`).
    #[default]
    Note,
    /// Resaltado de texto (`/Annot /Highlight`).
    Highlight,
    /// Subrayado de texto (`/Annot /Underline`).
    Underline,
    /// Tachado de texto (`/Annot /StrikeOut`).
    StrikeOut,
}

/// Anotación leída de una página PDF (nota adhesiva o marcado de texto).
#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct PageAnnotation {
    /// Índice de página (base 0).
    pub page: usize,
    /// Índice dentro del arreglo `/Annots` de la página (base 0).
    pub annot_index: usize,
    /// Clase de anotación (`/Text`, `/Highlight`, `/Underline`, `/StrikeOut`).
    pub kind: AnnotationKind,
    /// Rectángulo envolvente en puntos PDF (origen arriba-izquierda).
    pub bounds: crate::PdfRect,
    /// Contenido textual de la nota o comentario asociado al marcado.
    pub contents: String,
    /// Color RGB si la anotación lo declara.
    pub color: Option<crate::PdfColor>,
}

/// Objetos visibles de una página.
#[derive(Clone, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct PageObjects {
    pub items: Vec<PageObject>,
    /// Notas adhesivas (`/Annot /Text`) con contenido legible en la página.
    pub annotations: Vec<PageAnnotation>,
}

impl PageObjects {
    /// Devuelve los objetos cuya envolvente intersecta el rectángulo dado.
    #[must_use]
    pub fn intersecting(&self, rect: crate::PdfRect) -> Vec<PageObject> {
        self.items
            .iter()
            .copied()
            .filter(|object| rects_intersect(object.bounds, rect))
            .collect()
    }
}

fn rects_intersect(a: crate::PdfRect, b: crate::PdfRect) -> bool {
    let ax1 = a.x + a.width;
    let ay1 = a.y + a.height;
    let bx1 = b.x + b.width;
    let by1 = b.y + b.height;
    a.x < bx1 && b.x < ax1 && a.y < by1 && b.y < ay1
}

/// Pǭgina rasterizada lista para dibujar.
#[derive(Clone, PartialEq, Debug)]
pub struct RenderedPage {
    pub image: RasterImage,
    /// Tamaño lógico en puntos escalados por el zoom actual.
    pub display_width: f32,
    pub display_height: f32,
}

/// Rectángulo de un *tile* en píxeles físicos de la página completa (`zoom * ppp`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub struct TileRect {
    /// Origen X en píxeles físicos desde el borde izquierdo de la hoja.
    pub x: u32,
    /// Origen Y en píxeles físicos desde el borde superior de la hoja.
    pub y: u32,
    /// Ancho del *tile* en píxeles físicos.
    pub width: u32,
    /// Alto del *tile* en píxeles físicos.
    pub height: u32,
}

/// *Tile* de alta resolución renderizado para un recorte visible del viewport.
#[derive(Clone, PartialEq, Debug)]
pub struct RenderedTile {
    /// Ubicación del *tile* dentro de la página completa en píxeles físicos.
    pub rect: TileRect,
    /// Ancho total de la página a la misma escala (`zoom * ppp`).
    pub full_width: u32,
    /// Alto total de la página a la misma escala (`zoom * ppp`).
    pub full_height: u32,
    /// Imagen RGBA del recorte (`rect.width × rect.height`).
    pub image: RasterImage,
}

#[cfg(test)]
mod tests {
    use super::{PageText, TextChar, TextPoint, TextSelection};

    fn ch(value: char, x: f32, y: f32, width: f32, height: f32) -> TextChar {
        TextChar {
            ch: value,
            x,
            y,
            width,
            height,
            style: super::TextStyle::default(),
        }
    }

    /// «ab» en un renglón y «cd» debajo, más una palabra separada.
    fn sample() -> PageText {
        PageText {
            chars: vec![
                ch('a', 0.0, 0.0, 10.0, 10.0),
                ch('b', 10.0, 0.0, 10.0, 10.0),
                ch(' ', 20.0, 0.0, 5.0, 10.0),
                ch('c', 40.0, 0.0, 10.0, 10.0),
                ch('d', 0.0, 20.0, 10.0, 10.0),
            ],
            font_names: Vec::new(),
        }
    }

    #[test]
    fn char_at_chooses_the_nearest_character() {
        let text = sample();
        assert_eq!(text.char_at(-5.0, -5.0), Some(0));
        assert_eq!(text.char_at(45.0, 5.0), Some(3));
        // Por debajo del primer renglón gana el carácter de abajo.
        assert_eq!(text.char_at(5.0, 22.0), Some(4));
        assert_eq!(PageText::default().char_at(1.0, 1.0), None);
    }

    #[test]
    fn text_between_rebuilds_spaces_and_line_breaks() {
        let text = sample();
        assert_eq!(text.text_between(0, 3), "ab c");
        assert_eq!(text.text_between(4, 0), "ab c\nd");
        assert_eq!(text.text_between(0, 99), "");
    }

    #[test]
    fn word_and_line_ranges() {
        let text = sample();
        // «ab» es una palabra; el espacio y «c» son rangos de un carácter.
        assert_eq!(text.word_at(1), Some((0, 1)));
        assert_eq!(text.word_at(2), Some((2, 2)));
        assert_eq!(text.word_at(3), Some((3, 3)));
        // La «d» está en otro renglón: no se une a «c».
        assert_eq!(text.word_at(4), Some((4, 4)));
        assert_eq!(text.word_at(99), None);

        assert_eq!(text.line_at(1), Some((0, 3)));
        assert_eq!(text.line_at(4), Some((4, 4)));
        assert_eq!(text.line_at(99), None);
    }

    #[test]
    fn selection_crosses_pages() {
        let selection = TextSelection {
            anchor: TextPoint::new(0, 5),
            focus: TextPoint::new(2, 3),
        };
        // La primera hoja empieza en el ancla y llega al final.
        assert_eq!(selection.range_in(0, 10), Some((5, 9)));
        // Las hojas intermedias van enteras.
        assert_eq!(selection.range_in(1, 4), Some((0, 3)));
        // La última acaba en el foco.
        assert_eq!(selection.range_in(2, 10), Some((0, 3)));
        assert_eq!(selection.range_in(3, 10), None);
        // Una hoja sin texto no tiene nada que seleccionar.
        assert_eq!(selection.range_in(1, 0), None);

        // El arrastre puede ir de abajo arriba.
        let backwards = TextSelection {
            anchor: TextPoint::new(2, 3),
            focus: TextPoint::new(0, 5),
        };
        assert_eq!(backwards.range_in(1, 4), Some((0, 3)));
        assert_eq!(backwards.range_in(0, 10), Some((5, 9)));
    }

    #[test]
    fn text_between_ignores_the_pdf_line_breaks() {
        let text = PageText {
            chars: vec![
                ch('a', 0.0, 0.0, 10.0, 10.0),
                ch('b', 10.0, 0.0, 10.0, 10.0),
                ch(' ', 20.0, 0.0, 5.0, 10.0),
                ch('\n', 25.0, 0.0, 0.0, 10.0),
                ch('c', 0.0, 20.0, 10.0, 10.0),
            ],
            font_names: Vec::new(),
        };
        // El salto que trae el PDF se ignora y queda uno solo, sin espacio final.
        assert_eq!(text.text_between(0, 4), "ab\nc");
    }

    #[test]
    fn selection_boxes_join_a_line_and_split_lines() {
        let text = sample();
        // Un renglón con un hueco entre palabras da una sola caja.
        let boxes = text.selection_boxes(0, 3);
        assert_eq!(boxes.len(), 1);
        assert!((boxes[0].0 - 0.0).abs() < f32::EPSILON);
        assert!((boxes[0].2 - 50.0).abs() < f32::EPSILON);

        // Al pasar al renglón de abajo hay una caja más.
        let boxes = text.selection_boxes(0, 4);
        assert_eq!(boxes.len(), 2);
        assert!((boxes[1].1 - 20.0).abs() < f32::EPSILON);
    }

    #[test]
    fn selection_boxes_ignore_zero_height_newlines_before_next_line() {
        let text = PageText {
            chars: vec![
                ch('A', 10.0, 10.0, 6.0, 10.0),
                ch('\n', 10.0, 25.0, 0.0, 0.0),
                ch('B', 10.0, 25.0, 6.0, 10.0),
                ch('C', 16.0, 25.0, 6.0, 10.0),
            ],
            font_names: Vec::new(),
        };
        let boxes = text.selection_boxes(0, 3);
        assert_eq!(boxes.len(), 2);
        assert_eq!(boxes[1], (10.0, 25.0, 12.0, 10.0));
    }

    #[test]
    fn text_blocks_groups_same_line_and_splits_lines() {
        let page = PageText {
            chars: vec![
                ch('H', 10.0, 20.0, 6.0, 12.0),
                ch('i', 16.0, 20.0, 4.0, 12.0),
                ch('!', 26.0, 20.0, 3.0, 12.0),
                ch('\n', 0.0, 0.0, 0.0, 0.0),
                ch('O', 10.0, 40.0, 7.0, 12.0),
                ch('k', 17.0, 40.0, 6.0, 12.0),
            ],
            font_names: Vec::new(),
        };

        let blocks = page.text_blocks();
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].text, "Hi !");
        assert_eq!(blocks[0].rect.x, 10.0);
        assert_eq!(blocks[0].rect.y, 20.0);
        assert_eq!(blocks[1].text, "Ok");
        assert_eq!(blocks[1].rect.y, 40.0);
    }
}
