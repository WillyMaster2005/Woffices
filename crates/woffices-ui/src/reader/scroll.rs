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

        let mut y = f64::from(CANVAS_TOP_MARGIN);
        let mut max_w = 0.0_f32;
        for row in 0..row_count {
            let size = compute_row_size(page_sizes, effective_pages, row, zoom, two_page);
            self.tops.push(y as f32);
            self.sizes.push(size);
            max_w = max_w.max(size.x);
            y += f64::from(size.y) + f64::from(PAGE_GAP);
        }

        self.total_height = (y + f64::from(CANVAS_BOTTOM_MARGIN)) as f32;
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

    /// Calcula el nuevo `scroll_offset.x` al cambiar de `old_zoom` a `next_zoom`
    /// manteniendo inmóvil el punto situado en `local_x` dentro del visor,
    /// descontando el margen izquierdo de centrado o el margen fijo de `18 px`
    /// y recortando al rango válido del nuevo zoom para que `ScrollArea` no
    /// dibuje ningún fotograma fuera de límites.
    #[must_use]
    pub fn anchor_scroll_x(
        &self,
        old_scroll_x: f32,
        local_x: f32,
        viewport_w: f32,
        old_zoom: f32,
        next_zoom: f32,
    ) -> f32 {
        let safe_old = old_zoom.max(0.001);
        let ratio = f64::from(next_zoom) / f64::from(safe_old);
        let old_max_w = f64::from(self.max_width);
        let new_max_w = old_max_w * ratio;
        let vw = f64::from(viewport_w.max(1.0));
        let new_max_x = (new_max_w + 36.0 - vw).max(0.0);
        if new_max_x <= 0.0 {
            return 0.0;
        }

        let old_avail_w = vw.max(old_max_w + 36.0);
        let old_margin = ((old_avail_w - old_max_w) * 0.5).max(18.0);
        let new_avail_w = vw.max(new_max_w + 36.0);
        let new_margin = ((new_avail_w - new_max_w) * 0.5).max(18.0);

        let local_x = f64::from(local_x);
        let doc_x = (f64::from(old_scroll_x) + local_x - old_margin) / f64::from(safe_old);
        (doc_x * f64::from(next_zoom) + new_margin - local_x).clamp(0.0, new_max_x) as f32
    }

    /// Calcula el nuevo `scroll_offset.y` al cambiar de `old_zoom` a `next_zoom`
    /// manteniendo inmóvil el punto situado en `local_y` dentro del visor, sin
    /// escalar [`CANVAS_TOP_MARGIN`] ni los [`PAGE_GAP`] fijos entre filas.
    #[must_use]
    pub fn anchor_scroll_y(
        &self,
        old_scroll_y: f32,
        local_y: f32,
        old_zoom: f32,
        next_zoom: f32,
    ) -> f32 {
        let safe_old = old_zoom.max(0.001);
        let ratio = f64::from(next_zoom) / f64::from(safe_old);
        let anchor_y = (f64::from(old_scroll_y) + f64::from(local_y)).max(0.0);
        if self.tops.is_empty() {
            return (anchor_y * ratio - f64::from(local_y)).max(0.0) as f32;
        }

        let row = self.row_at_y(anchor_y as f32);
        let old_top = f64::from(self.row_top(row));
        let old_h = f64::from(self.row_size(row).y);
        let fixed_before = f64::from(CANVAS_TOP_MARGIN) + (row as f64) * f64::from(PAGE_GAP);
        let scaled_before = (old_top - fixed_before).max(0.0);
        let new_top = fixed_before + scaled_before * ratio;

        let new_anchor_y = if row == 0 && anchor_y < old_top {
            // Margen superior fijo: no escala con el zoom.
            anchor_y
        } else if anchor_y < old_top {
            // Hueco fijo (`PAGE_GAP`) justo encima de `row`: conserva distancia.
            new_top + (anchor_y - old_top)
        } else if row + 1 == self.tops.len() && anchor_y > old_top + old_h {
            // Margen inferior fijo bajo la última fila: conserva distancia.
            new_top + old_h * ratio + (anchor_y - (old_top + old_h))
        } else {
            // Dentro de la fila: escala únicamente la posición relativa al papel.
            new_top + (anchor_y - old_top) * ratio
        };

        (new_anchor_y - f64::from(local_y)).max(0.0) as f32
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

    #[test]
    fn anchor_scroll_y_keeps_page_166_line_pinned_across_zoom_changes() {
        let pages: Vec<Vec2> = (0..208).map(|_| Vec2::new(600.0, 792.0)).collect();
        let old_zoom = 1.53_f32;
        let next_zoom = 2.48_f32;
        let local_y = 320.0_f32;
        let offset_in_page_old = 250.0_f32;

        let mut old_layout = RowLayout::default();
        old_layout.ensure(&pages, pages.len(), old_zoom, false);
        let old_scroll_y = old_layout.row_top(166) + offset_in_page_old - local_y;

        let new_scroll_y = old_layout.anchor_scroll_y(old_scroll_y, local_y, old_zoom, next_zoom);

        let mut new_layout = RowLayout::default();
        new_layout.ensure(&pages, pages.len(), next_zoom, false);
        let expected_offset_in_page = offset_in_page_old * (next_zoom / old_zoom);
        let actual_offset_in_page = new_scroll_y + local_y - new_layout.row_top(166);
        assert!(
            (actual_offset_in_page - expected_offset_in_page).abs() < 0.5,
            "expected {expected_offset_in_page}, got {actual_offset_in_page}"
        );

        // El viaje de vuelta (`2.48 -> 1.53`) vuelve al mismo punto exacto.
        let roundtrip_scroll_y =
            new_layout.anchor_scroll_y(new_scroll_y, local_y, next_zoom, old_zoom);
        assert!(
            (roundtrip_scroll_y - old_scroll_y).abs() < 0.5,
            "expected {old_scroll_y}, got {roundtrip_scroll_y}"
        );
    }

    #[test]
    fn anchor_scroll_y_handles_mixed_heights_two_page_and_fixed_gaps() {
        let pages: Vec<Vec2> = (0..40)
            .map(|i| {
                if i % 3 == 0 {
                    Vec2::new(792.0, 612.0)
                } else {
                    Vec2::new(595.0, 842.0)
                }
            })
            .collect();
        let old_zoom = 1.0_f32;
        let next_zoom = 2.0_f32;
        let local_y = 200.0_f32;

        // Doble página con alturas mixtas.
        let mut old_layout = RowLayout::default();
        old_layout.ensure(&pages, pages.len(), old_zoom, true);
        let row = 12;
        let old_scroll_y = old_layout.row_top(row) + 150.0 - local_y;
        let new_scroll_y = old_layout.anchor_scroll_y(old_scroll_y, local_y, old_zoom, next_zoom);

        let mut new_layout = RowLayout::default();
        new_layout.ensure(&pages, pages.len(), next_zoom, true);
        let actual_offset = new_scroll_y + local_y - new_layout.row_top(row);
        assert!(
            (actual_offset - 300.0).abs() < 0.5,
            "expected 300.0, got {actual_offset}"
        );

        // Hueco fijo entre filas: mantiene distancia al borde superior de la fila siguiente.
        let gap_anchor_y = old_layout.row_top(row) - 6.0;
        let gap_scroll_y = (gap_anchor_y - local_y).max(0.0);
        let next_gap_scroll =
            old_layout.anchor_scroll_y(gap_scroll_y, local_y, old_zoom, next_zoom);
        let next_gap_dist = new_layout.row_top(row) - (next_gap_scroll + local_y);
        assert!(
            (next_gap_dist - 6.0).abs() < 0.5,
            "expected 6.0 px from row top, got {next_gap_dist}"
        );

        // Margen superior fijo: permanece en 0 sin empujar hacia abajo.
        assert_eq!(
            old_layout.anchor_scroll_y(0.0, 10.0, old_zoom, next_zoom),
            0.0
        );

        // Margen inferior fijo bajo la última fila: conserva distancia.
        let last = old_layout.row_count() - 1;
        let below_last = old_layout.row_top(last) + old_layout.row_size(last).y + 18.0;
        let below_scroll = below_last - local_y;
        let next_below_scroll =
            old_layout.anchor_scroll_y(below_scroll, local_y, old_zoom, next_zoom);
        let next_below_dist = (next_below_scroll + local_y)
            - (new_layout.row_top(last) + new_layout.row_size(last).y);
        assert!(
            (next_below_dist - 18.0).abs() < 0.5,
            "expected 18.0 px below last row, got {next_below_dist}"
        );
    }

    #[test]
    fn anchor_scroll_x_prevents_overshoot_and_pins_column_across_zoom() {
        let pages = vec![Vec2::new(600.0, 800.0); 5];
        let viewport_w = 1200.0_f32;
        let mut layout = RowLayout::default();

        // Hoja más estrecha que el visor: nunca genera desplazamiento horizontal fantasma.
        layout.ensure(&pages, pages.len(), 1.0, false);
        assert_eq!(
            layout.anchor_scroll_x(0.0, 1050.0, viewport_w, 1.0, 1.05),
            0.0
        );

        // Cruce del umbral de barra horizontal: se recorta exactamente al nuevo máximo (`36 px`).
        let crossed = layout.anchor_scroll_x(0.0, 950.0, viewport_w, 1.0, 2.0);
        assert!(
            (crossed - 36.0).abs() < 0.01,
            "expected clamped 36.0, got {crossed}"
        );

        // Zoom con barra horizontal ya activa: mantiene fija la columna bajo `local_x`.
        let old_zoom = 2.5_f32;
        let next_zoom = 3.0_f32;
        layout.ensure(&pages, pages.len(), old_zoom, false);
        let old_scroll_x = 120.0_f32;
        let local_x = 500.0_f32;
        let next_scroll_x =
            layout.anchor_scroll_x(old_scroll_x, local_x, viewport_w, old_zoom, next_zoom);
        let old_doc_x = (old_scroll_x + local_x - 18.0) / old_zoom;
        let new_doc_x = (next_scroll_x + local_x - 18.0) / next_zoom;
        assert!(
            (new_doc_x - old_doc_x).abs() < 0.1,
            "expected doc_x {old_doc_x}, got {new_doc_x}"
        );

        // Al borde derecho: nunca sobrepasa el máximo del nuevo zoom.
        let max_old = (layout.max_width() + 36.0 - viewport_w).max(0.0);
        let right_next = layout.anchor_scroll_x(max_old, 1150.0, viewport_w, old_zoom, next_zoom);
        let max_new = (600.0 * next_zoom + 36.0 - viewport_w).max(0.0);
        assert!(
            right_next <= max_new + 0.01 && right_next >= 0.0,
            "expected within [0, {max_new}], got {right_next}"
        );
    }
}
