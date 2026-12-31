//! Índice espacial `O(log N)` para el escenario de lectura.
//!
//! [`RowLayout`] precalcula una sola vez las posiciones verticales acumuladas
//! de todas las filas cuando cambia el documento, el zoom o el modo de doble
//! página. Durante el desplazamiento no reserva memoria (`0` asignaciones por
//! fotograma) y resuelve las filas visibles con búsqueda binaria (`O(log N)`).
//!
//! La física de desplazamiento ([`ScrollSpring`], [`WheelInput`], `OMEGA_*`)
//! vive ahora en [`crate::scroll`] y se reexporta aquí por compatibilidad.

use std::ops::RangeInclusive;

use egui::Vec2;

use crate::reader::canvas::{CANVAS_BOTTOM_MARGIN, CANVAS_TOP_MARGIN, PAGE_GAP, SPREAD_GAP};
pub use crate::scroll::{
    OMEGA_NAV, OMEGA_TOUCHPAD, OMEGA_TOUCHPAD_FLICK, OMEGA_WHEEL, ScrollSpring, WheelInput,
};

/// Índice espacial cacheado de filas del documento en el zoom actual.
///
/// Reutiliza sus vectores internos en cada reconstrucción para no pedir memoria
/// al *allocator* durante el zoom continuo ni durante el scroll.
#[derive(Clone, Debug, Default)]
pub struct RowLayout {
    cached_pages: usize,
    cached_zoom_bits: u32,
    cached_two_page: bool,
    tops: Vec<f32>,
    sizes: Vec<Vec2>,
    total_height: f32,
    max_width: f32,
}

impl RowLayout {
    /// Asegura que el índice corresponde a `(page_sizes, total_pages, zoom, two_page)`.
    ///
    /// Si la clave coincide, retorna en `O(1)` sin tocar memoria.
    pub fn ensure(&mut self, page_sizes: &[Vec2], total_pages: usize, zoom: f32, two_page: bool) {
        let effective_pages = total_pages.min(page_sizes.len());
        let zoom_bits = zoom.to_bits();
        if self.cached_pages == effective_pages
            && self.cached_zoom_bits == zoom_bits
            && self.cached_two_page == two_page
            && (!self.tops.is_empty() || effective_pages == 0)
        {
            return;
        }

        self.cached_pages = effective_pages;
        self.cached_zoom_bits = zoom_bits;
        self.cached_two_page = two_page;
        self.tops.clear();
        self.sizes.clear();

        if effective_pages == 0 {
            self.total_height = 0.0;
            self.max_width = 0.0;
            return;
        }

        let row_count = if two_page {
            effective_pages.div_ceil(2)
        } else {
            effective_pages
        };
        if self.tops.capacity() < row_count {
            self.tops.reserve(row_count - self.tops.capacity());
        }
        if self.sizes.capacity() < row_count {
            self.sizes.reserve(row_count - self.sizes.capacity());
        }

        let mut y = CANVAS_TOP_MARGIN;
        let mut max_w = 0.0_f32;
        for row in 0..row_count {
            let size = compute_row_size(page_sizes, effective_pages, row, zoom, two_page);
            self.tops.push(y);
            self.sizes.push(size);
            max_w = max_w.max(size.x);
            y += size.y + PAGE_GAP;
        }

        self.total_height = y + CANVAS_BOTTOM_MARGIN;
        self.max_width = max_w;
    }

    /// Invalida la clave cacheada para forzar reconstrucción en el próximo fotograma.
    #[inline]
    pub fn invalidate(&mut self) {
        self.cached_pages = usize::MAX;
    }

    /// Número de filas activas.
    #[inline]
    #[must_use]
    pub fn row_count(&self) -> usize {
        self.tops.len()
    }

    /// Alto total del escenario en píxeles lógicos (`O(1)`).
    #[inline]
    #[must_use]
    pub fn total_height(&self) -> f32 {
        self.total_height
    }

    /// Ancho máximo entre todas las filas (`O(1)`).
    #[inline]
    #[must_use]
    pub fn max_width(&self) -> f32 {
        self.max_width
    }

    /// Coordenada Y superior de `row` (`O(1)`).
    #[inline]
    #[must_use]
    pub fn row_top(&self, row: usize) -> f32 {
        self.tops.get(row).copied().unwrap_or(CANVAS_TOP_MARGIN)
    }

    /// Tamaño `(ancho, alto)` de `row` (`O(1)`).
    #[inline]
    #[must_use]
    pub fn row_size(&self, row: usize) -> Vec2 {
        self.sizes.get(row).copied().unwrap_or(Vec2::ZERO)
    }

    /// Posición de desplazamiento vertical al inicio de `row` (`0.0` para la primera fila).
    #[inline]
    #[must_use]
    pub fn scroll_top_for_row(&self, row: usize) -> f32 {
        if row == 0 { 0.0 } else { self.row_top(row) }
    }

    /// Páginas `(izquierda, derecha_opcional)` que componen `row`.
    #[inline]
    #[must_use]
    pub fn row_pages(&self, row: usize) -> (usize, Option<usize>) {
        if self.cached_two_page {
            let left = row * 2;
            let right = (left + 1 < self.cached_pages).then_some(left + 1);
            (left, right)
        } else {
            (row, None)
        }
    }

    /// Primera fila cuyo borde inferior supera `y`, resuelta en `O(log N)`.
    #[must_use]
    pub fn row_at_y(&self, y: f32) -> usize {
        if self.tops.is_empty() {
            return 0;
        }
        let idx = self.tops.partition_point(|&top| top <= y).saturating_sub(1);
        // Si `y` ya cayó en el hueco debajo de `idx`, avanzamos a la siguiente fila.
        if idx + 1 < self.tops.len() && self.tops[idx] + self.sizes[idx].y <= y {
            idx + 1
        } else {
            idx
        }
    }

    /// Rango inclusivo de filas que intersectan `[window_start, window_end]` en `O(log N)`.
    #[must_use]
    pub fn visible_rows(
        &self,
        window_start: f32,
        window_end: f32,
    ) -> Option<RangeInclusive<usize>> {
        let count = self.tops.len();
        if count == 0 {
            return None;
        }
        let first = self.row_at_y(window_start.max(0.0)).min(count - 1);
        let last = self
            .tops
            .partition_point(|&top| top <= window_end)
            .saturating_sub(1)
            .max(first)
            .min(count - 1);
        Some(first..=last)
    }
}

#[inline]
fn compute_row_size(
    page_sizes: &[Vec2],
    total_pages: usize,
    row: usize,
    zoom: f32,
    two_page: bool,
) -> Vec2 {
    if two_page {
        let left = row * 2;
        let ls = page_sizes.get(left).copied().unwrap_or(Vec2::ZERO) * zoom;
        if left + 1 < total_pages {
            let rs = page_sizes.get(left + 1).copied().unwrap_or(Vec2::ZERO) * zoom;
            Vec2::new(ls.x + SPREAD_GAP + rs.x, ls.y.max(rs.y))
        } else {
            ls
        }
    } else {
        page_sizes.get(row).copied().unwrap_or(Vec2::ZERO) * zoom
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_layout_binary_searches_visible_window_and_row_at_y() {
        let pages: Vec<Vec2> = (0..1000).map(|_| Vec2::new(600.0, 800.0)).collect();
        let mut layout = RowLayout::default();
        layout.ensure(&pages, pages.len(), 1.0, false);

        assert_eq!(layout.row_count(), 1000);
        assert_eq!(layout.row_at_y(0.0), 0);
        // Cada fila ocupa 800 + PAGE_GAP (20) = 820 px desde CANVAS_TOP_MARGIN (24).
        let row_10_top = CANVAS_TOP_MARGIN + 10.0 * (800.0 + PAGE_GAP);
        assert_eq!(layout.row_at_y(row_10_top + 5.0), 10);

        let vis = layout
            .visible_rows(row_10_top + 10.0, row_10_top + 1650.0)
            .expect("must have visible rows");
        assert_eq!(*vis.start(), 10);
        assert_eq!(*vis.end(), 12);

        // En modo doble página 1000 páginas forman 500 filas.
        layout.ensure(&pages, pages.len(), 1.0, true);
        assert_eq!(layout.row_count(), 500);
        assert_eq!(layout.row_pages(499), (998, Some(999)));
    }
}
