//! Cálculo de guías magnéticas (*smart guides*) para alinear overlays en el lienzo.

use eframe::egui;
use woffices_core::PdfRect;

/// Margen de página sugerido (0.5 pulgadas = 36 pt).
pub(in crate::app) const PAGE_MARGIN_GUIDE_PT: f32 = 36.0;

/// Línea guía activa devuelta tras aplicar el imantado `(page, vertical, pos_pdf)`.
pub(in crate::app) type SnapGuide = (usize, bool, f32);

/// Ajusta `delta_pdf` imantando bordes y centros de `moving` contra los márgenes,
/// el centro de la hoja y los demás overlays (`others`).
#[must_use]
pub(in crate::app) fn compute_snap_guides(
    page: usize,
    moving: PdfRect,
    page_size: egui::Vec2,
    others: &[PdfRect],
    tolerance_pdf: f32,
) -> (egui::Vec2, Vec<SnapGuide>) {
    if !tolerance_pdf.is_finite() || tolerance_pdf <= 0.0 || !moving.is_visible() {
        return (egui::Vec2::ZERO, Vec::new());
    }

    let mut x_targets = vec![0.0_f32, page_size.x * 0.5, page_size.x];
    let mut y_targets = vec![0.0_f32, page_size.y * 0.5, page_size.y];
    if page_size.x > PAGE_MARGIN_GUIDE_PT * 2.0 {
        x_targets.push(PAGE_MARGIN_GUIDE_PT);
        x_targets.push(page_size.x - PAGE_MARGIN_GUIDE_PT);
    }
    if page_size.y > PAGE_MARGIN_GUIDE_PT * 2.0 {
        y_targets.push(PAGE_MARGIN_GUIDE_PT);
        y_targets.push(page_size.y - PAGE_MARGIN_GUIDE_PT);
    }
    for other in others {
        if !other.is_visible() {
            continue;
        }
        x_targets.push(other.x);
        x_targets.push(other.x + other.width * 0.5);
        x_targets.push(other.x + other.width);
        y_targets.push(other.y);
        y_targets.push(other.y + other.height * 0.5);
        y_targets.push(other.y + other.height);
    }

    let moving_xs = [
        moving.x,
        moving.x + moving.width * 0.5,
        moving.x + moving.width,
    ];
    let moving_ys = [
        moving.y,
        moving.y + moving.height * 0.5,
        moving.y + moving.height,
    ];

    let best_x = closest_snap(&moving_xs, &x_targets, tolerance_pdf);
    let best_y = closest_snap(&moving_ys, &y_targets, tolerance_pdf);

    let mut guides = Vec::with_capacity(2);
    let dx = match best_x {
        Some((delta, target)) => {
            guides.push((page, true, target));
            delta
        }
        None => 0.0,
    };
    let dy = match best_y {
        Some((delta, target)) => {
            guides.push((page, false, target));
            delta
        }
        None => 0.0,
    };

    (egui::vec2(dx, dy), guides)
}

fn closest_snap(anchors: &[f32; 3], targets: &[f32], tolerance: f32) -> Option<(f32, f32)> {
    let mut best: Option<(f32, f32)> = None;
    for &anchor in anchors {
        for &target in targets {
            let diff = target - anchor;
            let abs = diff.abs();
            if abs <= tolerance && best.is_none_or(|(prev, _)| abs < prev.abs()) {
                best = Some((diff, target));
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snaps_to_page_center_and_margin_within_tolerance() {
        let page = egui::vec2(600.0, 800.0);
        // Centro horizontal en 300.0; moving center en 297.5 (diff +2.5).
        let moving = PdfRect::new(247.5, 38.0, 100.0, 40.0);
        let (adj, guides) = compute_snap_guides(0, moving, page, &[], 4.0);
        assert!((adj.x - 2.5).abs() < 0.01);
        assert!((adj.y - (-2.0)).abs() < 0.01);
        assert!(guides.contains(&(0, true, 300.0)));
        assert!(guides.contains(&(0, false, 36.0)));
    }

    #[test]
    fn snaps_to_sibling_edge_and_ignores_outside_tolerance() {
        let page = egui::vec2(600.0, 800.0);
        let sibling = PdfRect::new(100.0, 120.0, 140.0, 30.0);
        let near = PdfRect::new(103.0, 200.0, 80.0, 30.0);
        let (adj, guides) = compute_snap_guides(0, near, page, &[sibling], 4.0);
        assert!((adj.x - (-3.0)).abs() < 0.01);
        assert_eq!(adj.y, 0.0);
        assert_eq!(guides, vec![(0, true, 100.0)]);

        let far = PdfRect::new(180.0, 200.0, 80.0, 30.0);
        let (adj_far, guides_far) = compute_snap_guides(0, far, page, &[sibling], 4.0);
        assert_eq!(adj_far, egui::Vec2::ZERO);
        assert!(guides_far.is_empty());
    }
}
