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

/// Entrada del índice de capítulos (marcador) de un documento PDF.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct OutlineItem {
    pub title: String,
    /// Índice de la página destino (base 0), si el marcador apunta a una página.
    pub page: Option<usize>,
    /// Nivel de profundidad en el árbol (0 = raíz).
    pub depth: usize,
}

/// Información obtenida al abrir un documento.
#[derive(Clone, PartialEq, Debug)]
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
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TextHit {
    /// Índice de la página, desde cero.
    pub page: usize,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Carácter de una página con su caja en puntos PDF.
///
/// El origen está arriba a la izquierda, igual que la imagen rasterizada y que
/// [`TextHit`], para que la UI solo tenga que multiplicar por el zoom.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TextChar {
    /// Carácter Unicode; puede ser un espacio o un salto de línea.
    pub ch: char,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Capa de texto de una página, en orden de lectura.
///
/// Se usa para seleccionar y copiar. Una hoja escaneada sin OCR no tiene
/// capa de texto y devuelve una lista vacía.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct PageText {
    pub chars: Vec<TextChar>,
}

impl PageText {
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
            if let Some(last) = boxes.last_mut() {
                let line = ch.height.max(last.3).max(1.0);
                let same_line = (ch.y - last.1).abs() <= line * 0.5;
                // Un hueco de hasta 1,5 líneas es el espacio entre palabras;
                // más ancho suele ser otra columna y no se une.
                let touches = ch.x <= last.0 + last.2 + line * 1.5;
                if same_line && touches {
                    last.2 = (ch.x + ch.width).max(last.0 + last.2) - last.0;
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
#[derive(Clone, PartialEq, Debug)]
pub struct RenderedPage {
    pub image: RasterImage,
    /// Tamaño lógico en puntos escalados por el zoom actual.
    pub display_width: f32,
    pub display_height: f32,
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
}
