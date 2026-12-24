//! Física de desplazamiento (resorte críticamente amortiguado) e índice espacial
//! `O(log N)` para el escenario de lectura.
//!
//! Separa dos responsabilidades calientes del lector:
//! - [`RowLayout`] precalcula una sola vez las posiciones verticales acumuladas
//!   de todas las filas cuando cambia el documento, el zoom o el modo de doble
//!   página. Durante el desplazamiento no reserva memoria (`0` asignaciones por
//!   fotograma) y resuelve las filas visibles con búsqueda binaria (`O(log N)`).
//! - [`ScrollSpring`] integra de forma analítica exacta un sistema masa-resorte
//!   críticamente amortiguado (`ζ = 1.0`), adaptando su frecuencia natural `ω`
//!   entre gestos continuos de *touchpad*, muescas discretas de rueda de ratón y
//!   saltos cortos de teclado. Conserva el momento lineal entre eventos sin
//!   sobreimpulso (*overshoot*) ni saltos bruscos de velocidad.

use std::ops::RangeInclusive;

use egui::Vec2;

use crate::reader::canvas::{CANVAS_BOTTOM_MARGIN, CANVAS_TOP_MARGIN, PAGE_GAP, SPREAD_GAP};

/// Frecuencia natural (`rad/s`) para gestos continuos de alta frecuencia (*touchpad*).
/// Seguimiento casi directo (~95 % en ~85 ms) sin sensación gomosa.
pub const OMEGA_TOUCHPAD: f32 = 35.0;

/// Frecuencia natural (`rad/s`) para ráfagas grandes de inercia de *touchpad*
/// (`>= 150 px` en un solo fotograma), evitando valles bruscos entre lotes del SO.
pub const OMEGA_TOUCHPAD_FLICK: f32 = 22.0;

/// Umbral (px) a partir del cual un delta de *touchpad* se trata como inercia rápida.
const TOUCHPAD_FLICK_THRESHOLD_PX: f32 = 150.0;

/// Frecuencia natural (`rad/s`) para muescas discretas de rueda de ratón.
/// Deslizamiento ágil y sedoso (~95 % en ~125 ms) sin sensación lenta al arrancar.
pub const OMEGA_WHEEL: f32 = 24.5;

/// Frecuencia natural (`rad/s`) para desplazamientos cortos de teclado (`Espacio`, flechas, pág. vecina).
pub const OMEGA_NAV: f32 = 17.5;

/// Píxeles lógicos por línea de scroll (coincide con el valor base de `egui`).
const LINE_SCROLL_PX: f32 = 40.0;

/// A partir de esta magnitud (líneas) el evento proviene de una muesca de rueda
/// y no de un gesto fraccional de *touchpad*.
const DISCRETE_LINE_THRESHOLD: f32 = 0.95;

/// Umbral (px) para eventos ya convertidos a píxeles.
const DISCRETE_WHEEL_THRESHOLD: f32 = 22.0;

/// Ventana temporal (s) durante la cual un evento `Line` entero se sigue
/// tratando como parte del gesto de *touchpad* si hubo un delta fraccional.
const TOUCHPAD_GESTURE_WINDOW_SECS: f64 = 0.25;
/// Tolerancia para distinguir muescas enteras de rueda física (`±1.0`, `±2.0`, …)
/// frente a los valores fraccionales del *touchpad* de precisión de Windows.
const INTEGER_NOTCH_TOLERANCE: f32 = 1e-3;

/// Ventana temporal (s) para encadenar aceleración de rueda al girar muy rápido.
const BURST_WINDOW_SECS: f64 = 0.14;
/// Máxima aceleración de ráfaga (p. ej. `2.25` ⇒ hasta 2.25× en giros continuos).
const MAX_BURST_STEPS: f32 = 5.0;
const BURST_ACCEL_PER_STEP: f32 = 0.25;

/// Distancia (px) y velocidad (px/s) bajo las cuales el resorte se da por asentado.
const SETTLE_DISTANCE_PX: f32 = 0.35;
const SETTLE_VELOCITY_PX_S: f32 = 12.0;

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

/// Parámetros de un evento `MouseWheel` entregado al resorte de desplazamiento.
#[derive(Clone, Copy, Debug)]
pub struct WheelInput {
    pub unit: egui::MouseWheelUnit,
    pub delta: Vec2,
    pub viewport_height: f32,
    pub wheel_scroll_lines: f32,
    pub now_secs: f64,
}

/// Animador de desplazamiento basado en un resorte críticamente amortiguado (`ζ = 1.0`).
#[derive(Clone, Copy, Debug, Default)]
pub struct ScrollSpring {
    target: Option<Vec2>,
    velocity: Vec2,
    omega: f32,
    last_notch_time: Option<f64>,
    last_fractional_time: Option<f64>,
    burst_steps: f32,
    last_dir_y: f32,
}

impl ScrollSpring {
    /// Crea un resorte en reposo.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            target: None,
            velocity: Vec2::ZERO,
            omega: OMEGA_WHEEL,
            last_notch_time: None,
            last_fractional_time: None,
            burst_steps: 0.0,
            last_dir_y: 0.0,
        }
    }

    /// Cancela cualquier animación en curso y pone la velocidad y ráfaga a cero.
    #[inline]
    pub fn stop(&mut self) {
        self.target = None;
        self.velocity = Vec2::ZERO;
        self.last_notch_time = None;
        self.burst_steps = 0.0;
        self.last_dir_y = 0.0;
    }

    /// Objetivo actual del resorte, si está activo.
    #[inline]
    #[must_use]
    pub const fn target(&self) -> Option<Vec2> {
        self.target
    }

    /// Velocidad vertical instantánea en `px/s`.
    #[inline]
    #[must_use]
    pub const fn velocity_y(&self) -> f32 {
        self.velocity.y
    }

    /// Convierte un evento `MouseWheel` de `egui` en un impulso del resorte.
    ///
    /// En Windows, `winit` envía `LineDelta` tanto para la rueda física (enteros
    /// exactos `±1`, `±2`, …) como para el *touchpad* de precisión (fraccionales
    /// que en *flicks* rápidos superan `1.0`). Por eso solo aplicamos
    /// `WheelScrollLines` y la aceleración por ráfaga a muescas enteras fuera de
    /// un gesto reciente de *touchpad*. Los gestos de *touchpad* (`Point` o
    /// `Line` fraccional) pasan sin amplificación.
    pub fn push_wheel_event<F>(&mut self, current: Vec2, event: WheelInput, clamp: F)
    where
        F: FnOnce(Vec2) -> Vec2,
    {
        let (points, is_discrete) = match event.unit {
            egui::MouseWheelUnit::Point => {
                self.last_fractional_time = Some(event.now_secs);
                self.burst_steps = 0.0;
                (event.delta, false)
            }
            egui::MouseWheelUnit::Page => (event.delta * event.viewport_height.max(100.0), true),
            egui::MouseWheelUnit::Line => {
                let mag = event.delta.y.abs().max(event.delta.x.abs());
                let is_integer = (event.delta.x - event.delta.x.round()).abs()
                    < INTEGER_NOTCH_TOLERANCE
                    && (event.delta.y - event.delta.y.round()).abs() < INTEGER_NOTCH_TOLERANCE;
                let in_touchpad_gesture = self.last_fractional_time.is_some_and(|prev| {
                    (event.now_secs - prev).max(0.0) <= TOUCHPAD_GESTURE_WINDOW_SECS
                });
                if is_integer && mag >= DISCRETE_LINE_THRESHOLD && !in_touchpad_gesture {
                    let lines = event.wheel_scroll_lines.clamp(1.0, 10.0);
                    let dir_y = if event.delta.y.abs() > 1e-4 {
                        event.delta.y.signum()
                    } else {
                        0.0
                    };
                    let reversed =
                        dir_y != 0.0 && self.last_dir_y != 0.0 && dir_y != self.last_dir_y;
                    let rapid = self
                        .last_notch_time
                        .is_some_and(|prev| (event.now_secs - prev).max(0.0) <= BURST_WINDOW_SECS);
                    if reversed {
                        self.burst_steps = 0.0;
                        self.velocity.y = 0.0;
                    } else if rapid {
                        self.burst_steps = (self.burst_steps + 1.0).min(MAX_BURST_STEPS);
                    } else {
                        self.burst_steps = 0.0;
                    }
                    self.last_notch_time = Some(event.now_secs);
                    if dir_y != 0.0 {
                        self.last_dir_y = dir_y;
                    }
                    let accel = 1.0 + self.burst_steps * BURST_ACCEL_PER_STEP;
                    (event.delta * (LINE_SCROLL_PX * lines * accel), true)
                } else {
                    if !is_integer {
                        self.last_fractional_time = Some(event.now_secs);
                    }
                    self.burst_steps = 0.0;
                    (event.delta * LINE_SCROLL_PX, false)
                }
            }
        };

        self.apply_delta(current, points, is_discrete, clamp);
    }

    /// Acumula un delta ya expresado en píxeles (`raw_delta`: positivo hacia arriba).
    pub fn push_wheel_delta<F>(&mut self, current: Vec2, raw_delta: Vec2, clamp: F)
    where
        F: FnOnce(Vec2) -> Vec2,
    {
        let mag = raw_delta.y.abs().max(raw_delta.x.abs());
        self.apply_delta(current, raw_delta, mag >= DISCRETE_WHEEL_THRESHOLD, clamp);
    }

    fn apply_delta<F>(&mut self, current: Vec2, raw_delta: Vec2, is_discrete: bool, clamp: F)
    where
        F: FnOnce(Vec2) -> Vec2,
    {
        let base = self.target.unwrap_or(current);
        let unclamped = base - raw_delta;
        let next_target = clamp(unclamped);

        // Si el objetivo choca contra el borde superior o inferior, amortiguamos la
        // velocidad residual en ese eje para no acumular energía fantasma.
        if (next_target.y - unclamped.y).abs() > 0.5 {
            self.velocity.y *= 0.25;
        }
        if (next_target.x - unclamped.x).abs() > 0.5 {
            self.velocity.x *= 0.25;
        }

        let desired_omega = if is_discrete {
            OMEGA_WHEEL
        } else if raw_delta.length() >= TOUCHPAD_FLICK_THRESHOLD_PX {
            OMEGA_TOUCHPAD_FLICK
        } else {
            OMEGA_TOUCHPAD
        };
        self.omega = if self.target.is_some() {
            // Mezcla suave si se pasa de muesca rápida a ajuste fino.
            self.omega * 0.35 + desired_omega * 0.65
        } else {
            desired_omega
        };
        self.target = Some(next_target);
    }

    /// Inicia una transición suave hacia `target` con frecuencia `omega` (`OMEGA_NAV`).
    pub fn glide_to(&mut self, target: Vec2, omega: f32) {
        self.omega = omega.max(4.0);
        self.target = Some(target);
    }

    /// Avanza la simulación un paso `dt` (segundos) desde la posición `current`.
    ///
    /// Solución analítica exacta para `x'' + 2ωx' + ω²(x - target) = 0`:
    /// `x(dt) = target + (x₀ + (v₀ + ω·x₀)·dt) · e^(-ω·dt)` (donde `x₀ = current - target`).
    pub fn step<F>(
        &mut self,
        current: Vec2,
        dt: f32,
        pixels_per_point: f32,
        reduce_motion: bool,
        clamp: F,
    ) -> Option<Vec2>
    where
        F: FnOnce(Vec2) -> Vec2,
    {
        let dt = dt.clamp(0.001, 0.05);
        let Some(raw_target) = self.target else {
            self.velocity *= (-dt / 0.045).exp();
            if self.velocity.length_sq() < 25.0 {
                self.velocity = Vec2::ZERO;
            }
            return None;
        };

        let target = clamp(raw_target);
        if reduce_motion {
            self.stop();
            return Some(snap_to_pixel_grid(target, pixels_per_point));
        }

        let omega = self.omega.max(8.0);
        let x0 = current - target;
        let v0 = self.velocity;
        let exp = (-omega * dt).exp();

        let c1 = v0 + x0 * omega;
        let x1 = (x0 + c1 * dt) * exp;
        let v1 = (v0 - c1 * (omega * dt)) * exp;

        let next = target + x1;
        self.velocity = v1;

        if x1.length() <= SETTLE_DISTANCE_PX && v1.length() <= SETTLE_VELOCITY_PX_S {
            self.stop();
            Some(snap_to_pixel_grid(target, pixels_per_point))
        } else {
            self.target = Some(target);
            Some(next)
        }
    }
}

#[inline]
fn snap_to_pixel_grid(pos: Vec2, pixels_per_point: f32) -> Vec2 {
    let ppp = pixels_per_point.max(1.0);
    Vec2::new((pos.x * ppp).round() / ppp, (pos.y * ppp).round() / ppp)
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
    fn critically_damped_spring_converges_monotonically_without_overshoot() {
        let mut spring = ScrollSpring::new();
        let mut pos = Vec2::new(0.0, 100.0);
        spring.push_wheel_delta(pos, Vec2::new(0.0, -240.0), |v| v);

        let target_y = 340.0_f32;
        let mut prev_y = pos.y;
        let mut settled = false;
        for _ in 0..120 {
            if let Some(next) = spring.step(pos, 1.0 / 120.0, 1.0, false, |v| v) {
                // Avance monótono y sin sobreimpulso más allá de 340.0.
                assert!(
                    next.y >= prev_y - 1e-4,
                    "retrocedió: {} < {}",
                    next.y,
                    prev_y
                );
                assert!(
                    next.y <= target_y + 0.5,
                    "sobreimpulso: {} > {}",
                    next.y,
                    target_y
                );
                prev_y = next.y;
                pos = next;
                if spring.target().is_none() {
                    settled = true;
                    break;
                }
            }
        }
        assert!(settled, "el resorte debe asentarse en menos de 1 s");
        assert!((pos.y - target_y).abs() < 1.0);
    }

    #[test]
    fn spring_preserves_momentum_across_rapid_wheel_ticks() {
        let mut spring = ScrollSpring::new();
        let mut pos = Vec2::new(0.0, 100.0);
        spring.push_wheel_delta(pos, Vec2::new(0.0, -120.0), |v| v);

        // Avanzamos unos fotogramas para adquirir velocidad positiva.
        for _ in 0..4 {
            if let Some(next) = spring.step(pos, 1.0 / 60.0, 1.0, false, |v| v) {
                pos = next;
            }
        }
        let vel_before = spring.velocity_y();
        assert!(vel_before > 50.0);

        // Un segundo giro rápido acumula desde el objetivo pendiente sin borrar la velocidad.
        spring.push_wheel_delta(pos, Vec2::new(0.0, -120.0), |v| v);
        assert_eq!(spring.target(), Some(Vec2::new(0.0, 340.0)));
        assert!((spring.velocity_y() - vel_before).abs() < 1e-4);
    }

    #[test]
    fn discrete_mouse_wheel_scales_by_windows_lines_and_accelerates_on_burst() {
        let mut spring = ScrollSpring::new();
        let start = Vec2::ZERO;
        let wheel = |dy: f32, now_secs: f64| WheelInput {
            unit: egui::MouseWheelUnit::Line,
            delta: Vec2::new(0.0, dy),
            viewport_height: 700.0,
            wheel_scroll_lines: 3.0,
            now_secs,
        };
        // Primera muesca (WheelScrollLines = 3): 1 * 40 * 3 * 1.0 = 120 px.
        spring.push_wheel_event(start, wheel(-1.0, 1.00), |v| v);
        assert_eq!(spring.target(), Some(Vec2::new(0.0, 120.0)));

        // Ráfaga rápida (< 140 ms): acelera a 1.25× (150 px).
        spring.push_wheel_event(start, wheel(-1.0, 1.04), |v| v);
        assert_eq!(spring.target(), Some(Vec2::new(0.0, 270.0)));

        // Pausa larga (> 140 ms): vuelve a 1.0× (120 px).
        spring.push_wheel_event(start, wheel(-1.0, 1.50), |v| v);
        assert_eq!(spring.target(), Some(Vec2::new(0.0, 390.0)));

        // Cambio de dirección: reinicia ráfaga a 1.0× (-120 px en destino = +120 delta).
        spring.push_wheel_event(start, wheel(1.0, 1.53), |v| v);
        assert_eq!(spring.target(), Some(Vec2::new(0.0, 270.0)));
    }

    #[test]
    fn fractional_touchpad_delta_is_not_boosted() {
        let mut spring = ScrollSpring::new();
        spring.push_wheel_event(
            Vec2::ZERO,
            WheelInput {
                unit: egui::MouseWheelUnit::Line,
                delta: Vec2::new(0.0, -0.25),
                viewport_height: 700.0,
                wheel_scroll_lines: 3.0,
                now_secs: 1.00,
            },
            |v| v,
        );
        // 0.25 * 40 = 10 px (no multiplicado por 3).
        assert_eq!(spring.target(), Some(Vec2::new(0.0, 10.0)));
    }

    #[test]
    fn fast_fractional_touchpad_flick_and_trailing_integer_are_not_boosted() {
        let mut spring = ScrollSpring::new();
        let wheel = |dy: f32, now_secs: f64| WheelInput {
            unit: egui::MouseWheelUnit::Line,
            delta: Vec2::new(0.0, dy),
            viewport_height: 700.0,
            wheel_scroll_lines: 3.0,
            now_secs,
        };
        // Un flick rápido de touchpad (> 1.0 pero fraccional) no debe multiplicarse por 3× ni por ráfaga.
        spring.push_wheel_event(Vec2::ZERO, wheel(-2.25, 1.00), |v| v);
        assert_eq!(spring.target(), Some(Vec2::new(0.0, 90.0)));

        // Un delta entero exacto dentro del mismo gesto (<= 250 ms) sigue en modo touchpad (40 px).
        spring.push_wheel_event(Vec2::ZERO, wheel(-1.0, 1.08), |v| v);
        assert_eq!(spring.target(), Some(Vec2::new(0.0, 130.0)));

        // Pasada la ventana del gesto (> 250 ms), una muesca entera sí vuelve a rueda física (120 px).
        spring.push_wheel_event(Vec2::ZERO, wheel(-1.0, 1.50), |v| v);
        assert_eq!(spring.target(), Some(Vec2::new(0.0, 250.0)));
    }
}
