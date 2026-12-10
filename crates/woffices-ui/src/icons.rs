//! Iconos vectoriales lineales propios dibujados sobre `egui::Painter`.
//!
//! No usan emojis ni imágenes externas; se escalan con el DPI y heredan el
//! color del texto del tema activo.

use egui::{Color32, Pos2, Rect, Stroke, Vec2};

/// Dibuja un icono de sol (para cambiar a modo claro).
pub fn paint_sun(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    let stroke = Stroke::new(1.3_f32, color);
    painter.circle_stroke(center, radius * 0.48, stroke);
    for i in 0..8 {
        let angle = (i as f32) * std::f32::consts::FRAC_PI_4;
        let (sin, cos) = angle.sin_cos();
        let inner = center + Vec2::new(cos * radius * 0.72, sin * radius * 0.72);
        let outer = center + Vec2::new(cos * radius, sin * radius);
        painter.line_segment([inner, outer], stroke);
    }
}

/// Dibuja un icono de luna creciente (para cambiar a modo oscuro).
pub fn paint_moon(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    let stroke = Stroke::new(1.3_f32, color);
    let points = [
        center + Vec2::new(radius * 0.1, -radius * 0.85),
        center + Vec2::new(-radius * 0.55, -radius * 0.45),
        center + Vec2::new(-radius * 0.7, 0.0),
        center + Vec2::new(-radius * 0.55, radius * 0.5),
        center + Vec2::new(radius * 0.05, radius * 0.85),
        center + Vec2::new(radius * 0.7, radius * 0.55),
        center + Vec2::new(radius * 0.15, radius * 0.4),
        center + Vec2::new(-radius * 0.05, 0.0),
        center + Vec2::new(radius * 0.15, -radius * 0.4),
        center + Vec2::new(radius * 0.1, -radius * 0.85),
    ];
    for pair in points.windows(2) {
        painter.line_segment([pair[0], pair[1]], stroke);
    }
}

/// Dibuja un icono de carpeta.
pub fn paint_folder(painter: &egui::Painter, rect: Rect, color: Color32) {
    let stroke = Stroke::new(1.3_f32, color);
    let top = rect.top() + rect.height() * 0.2;
    let tab_right = rect.left() + rect.width() * 0.45;
    let body = Rect::from_min_max(
        Pos2::new(rect.left(), top),
        Pos2::new(rect.right(), rect.bottom()),
    );
    painter.rect_stroke(body, 2.0_f32, stroke);
    painter.line_segment(
        [
            Pos2::new(rect.left(), top),
            Pos2::new(rect.left() + 1.5, rect.top()),
        ],
        stroke,
    );
    painter.line_segment(
        [
            Pos2::new(rect.left() + 1.5, rect.top()),
            Pos2::new(tab_right, rect.top()),
        ],
        stroke,
    );
    painter.line_segment(
        [
            Pos2::new(tab_right, rect.top()),
            Pos2::new(tab_right + 2.0, top),
        ],
        stroke,
    );
}
