//! Motor unificado de desplazamiento suave (resorte críticamente amortiguado).
//!
//! Centraliza [`ScrollSpring`], [`WheelInput`] y los envoltorios
//! [`smooth_scroll_show`] / [`smooth_scroll_show_rows`] para que todos los
//! `ScrollArea` verticales de la aplicación compartan la misma física, la misma
//! aceleración de rueda (`WheelScrollLines`), el mismo ritmo `WaitUntil` a
//! `~60 Hz` (evitando `ControlFlow::Poll` en Windows/Alps) y la supresión de
//! tooltips durante el gesto (`crate::theme::note_external_scroll`).

use std::hash::Hash;
use std::ops::Range;
use std::time::{Duration, Instant};

use egui::Vec2;
use rustc_hash::FxHashMap;

use crate::theme::{Theme, note_external_scroll};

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

/// Presupuesto de fotograma (`~62.5 Hz`) ligeramente por debajo del vblank de `60 Hz`
/// (`16.67 ms`) para evitar caer a `~50 Hz` (`19–21 ms`) y mantener `ControlFlow::WaitUntil`.
pub const FRAME_TARGET: Duration = Duration::from_millis(16);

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

const SCROLL_ROUTER_ID: &str = "__woffices_smooth_scroll_router";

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

    /// Indica si el resorte sigue en movimiento o tiene un destino pendiente.
    #[inline]
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.target.is_some() || self.velocity.y.abs() >= 5.0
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

        // Solo amortiguamos la velocidad residual cuando la posición visible ya
        // llegó al borde; si `current` sigue lejos de `next_target`, recortar
        // `velocity` en pleno vuelo produce un frenazo artificial.
        if (next_target.y - unclamped.y).abs() > 0.5 && (current.y - next_target.y).abs() <= 2.0 {
            self.velocity.y *= 0.25;
        }
        if (next_target.x - unclamped.x).abs() > 0.5 && (current.x - next_target.x).abs() <= 2.0 {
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

/// Solicita el siguiente fotograma con ritmo de `60 Hz` descontando el trabajo
/// ya hecho en `update()`, manteniendo un margen mínimo de `2 ms` para seguir en
/// `ControlFlow::WaitUntil` y no retener la inercia del touchpad en Windows.
pub fn request_smooth_repaint(ctx: &egui::Context, update_started_at: Instant) {
    let predicted =
        Duration::from_secs_f32(ctx.input(|input| input.predicted_dt).clamp(0.0, 0.033));
    let remaining = FRAME_TARGET
        .saturating_sub(update_started_at.elapsed())
        .max(Duration::from_millis(2));
    ctx.request_repaint_after(predicted.saturating_add(remaining));
}

#[derive(Clone, Copy)]
struct RegisteredScrollArea {
    layer_id: egui::LayerId,
    rect: egui::Rect,
    scroll_id: egui::Id,
}

#[derive(Clone)]
struct SmoothScrollRouter {
    /// Áreas registradas durante el fotograma anterior (para hit-test en `raw_input_hook`).
    prev_areas: Vec<RegisteredScrollArea>,
    /// Áreas registradas durante el fotograma actual.
    curr_areas: Vec<RegisteredScrollArea>,
    /// Eventos verticales interceptados en `raw_input_hook`, indexados por `scroll_id`.
    inbox: FxHashMap<egui::Id, Vec<(egui::MouseWheelUnit, Vec2)>>,
    update_started_at: Instant,
    wheel_scroll_lines: f32,
}

impl Default for SmoothScrollRouter {
    fn default() -> Self {
        Self {
            prev_areas: Vec::new(),
            curr_areas: Vec::new(),
            inbox: FxHashMap::default(),
            update_started_at: Instant::now(),
            wheel_scroll_lines: 3.0,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct AreaSpringState {
    spring: ScrollSpring,
    last_offset_y: f32,
    last_max_y: f32,
    last_applied_y: Option<f32>,
}

/// Prepara el enrutador de scroll suave al inicio de `update()`.
///
/// Intercambia la lista de áreas del fotograma anterior con la actual sin
/// realocar memoria.
pub fn begin_scroll_frame(
    ctx: &egui::Context,
    update_started_at: Instant,
    wheel_scroll_lines: f32,
) {
    let router_id = egui::Id::new(SCROLL_ROUTER_ID);
    ctx.data_mut(|data| {
        let router = data.get_temp_mut_or_default::<SmoothScrollRouter>(router_id);
        std::mem::swap(&mut router.prev_areas, &mut router.curr_areas);
        router.curr_areas.clear();
        router.update_started_at = update_started_at;
        router.wheel_scroll_lines = wheel_scroll_lines.clamp(1.0, 10.0);
    });
}

/// Intercepta eventos `MouseWheel` verticales sobre la `smooth_scroll_area` más
/// interna en la capa superior bajo el cursor.
///
/// No consume eventos con `Ctrl`/`Cmd` (zoom), deltas puramente horizontales
/// (barra de pestañas) ni ruedas dirigidas a widgets no registrados (p. ej.
/// `ComboBox` desplegado o modo presentación).
pub fn route_smooth_wheel(ctx: &egui::Context, raw_input: &mut egui::RawInput) {
    let pointer_pos = raw_input
        .events
        .iter()
        .rev()
        .find_map(|event| match event {
            egui::Event::PointerMoved(pos) => Some(*pos),
            _ => None,
        })
        .or_else(|| ctx.input(|input| input.pointer.hover_pos()));
    let Some(pos) = pointer_pos else {
        return;
    };
    if raw_input.modifiers.ctrl || raw_input.modifiers.command || raw_input.modifiers.mac_cmd {
        return;
    }
    let Some(top_layer) = ctx.layer_id_at(pos) else {
        return;
    };
    let router_id = egui::Id::new(SCROLL_ROUTER_ID);
    let target_id = ctx.data(|data| {
        let router = data.get_temp::<SmoothScrollRouter>(router_id)?;
        // `prev_areas` se recorre al revés para dar prioridad al área anidada más interna.
        router
            .prev_areas
            .iter()
            .rev()
            .find(|area| area.layer_id == top_layer && area.rect.contains(pos))
            .map(|area| area.scroll_id)
    });
    let Some(scroll_id) = target_id else {
        return;
    };

    let mut captured: Vec<(egui::MouseWheelUnit, Vec2)> = Vec::new();
    raw_input.events.retain(|event| {
        if let egui::Event::MouseWheel {
            unit,
            delta,
            modifiers,
        } = event
        {
            if modifiers.ctrl || modifiers.command || modifiers.mac_cmd || delta.y == 0.0 {
                return true;
            }
            captured.push((*unit, egui::vec2(0.0, delta.y)));
            return false;
        }
        true
    });
    if !captured.is_empty() {
        ctx.data_mut(|data| {
            let router = data.get_temp_mut_or_default::<SmoothScrollRouter>(router_id);
            router.inbox.entry(scroll_id).or_default().extend(captured);
        });
    }
}

/// Detiene el resorte asociado a `scroll_id` (p. ej. al cambiar filtros o vista).
pub fn reset_smooth_scroll(ctx: &egui::Context, scroll_id: egui::Id) {
    let state_id = scroll_id.with("__spring_state");
    ctx.data_mut(|data| {
        if let Some(mut state) = data.get_temp::<AreaSpringState>(state_id) {
            state.spring.stop();
            state.last_applied_y = None;
            data.insert_temp(state_id, state);
        }
    });
    let router_id = egui::Id::new(SCROLL_ROUTER_ID);
    ctx.data_mut(|data| {
        if let Some(mut router) = data.get_temp::<SmoothScrollRouter>(router_id) {
            router.inbox.remove(&scroll_id);
            data.insert_temp(router_id, router);
        }
    });
}

struct PreparedAreaSpring {
    scroll_id: egui::Id,
    state: AreaSpringState,
    update_started_at: Instant,
    had_wheel: bool,
}

fn prepare_area_spring(
    ui: &egui::Ui,
    scroll_id: egui::Id,
    scroll: egui::ScrollArea,
) -> (egui::ScrollArea, PreparedAreaSpring) {
    let ctx = ui.ctx();
    let router_id = egui::Id::new(SCROLL_ROUTER_ID);
    let (events, update_started_at, wheel_scroll_lines) = ctx.data_mut(|data| {
        let router = data.get_temp_mut_or_default::<SmoothScrollRouter>(router_id);
        let events = router.inbox.remove(&scroll_id).unwrap_or_default();
        (events, router.update_started_at, router.wheel_scroll_lines)
    });
    let state_id = scroll_id.with("__spring_state");
    let mut state = ctx
        .data(|data| data.get_temp::<AreaSpringState>(state_id))
        .unwrap_or_default();

    let max_y = state.last_max_y.max(0.0);
    let current_y = state.last_offset_y.clamp(0.0, max_y);
    let had_wheel = !events.is_empty();
    let now_secs = ctx.input(|input| input.time);
    let viewport_height = ui.available_height().max(120.0);

    for (unit, delta) in events {
        if delta.y == 0.0 {
            continue;
        }
        state.spring.push_wheel_event(
            egui::vec2(0.0, current_y),
            WheelInput {
                unit,
                delta,
                viewport_height,
                wheel_scroll_lines,
                now_secs,
            },
            |pos| egui::vec2(0.0, pos.y.clamp(0.0, max_y)),
        );
    }

    let dt = ctx.input(|input| input.stable_dt);
    let ppp = ctx.pixels_per_point().max(1.0);
    let scroll = if let Some(next) = state.spring.step(
        egui::vec2(0.0, current_y),
        dt,
        ppp,
        Theme::reduce_motion(),
        |pos| egui::vec2(0.0, pos.y.clamp(0.0, max_y)),
    ) {
        state.last_applied_y = Some(next.y);
        scroll.vertical_scroll_offset(next.y)
    } else {
        state.last_applied_y = None;
        scroll
    };

    (
        scroll,
        PreparedAreaSpring {
            scroll_id,
            state,
            update_started_at,
            had_wheel,
        },
    )
}

fn finish_area_spring(
    ui: &egui::Ui,
    mut prepared: PreparedAreaSpring,
    inner_rect: egui::Rect,
    offset_y: f32,
    max_y: f32,
) {
    let ctx = ui.ctx();
    let scroll_id = prepared.scroll_id;
    // Si otro agente (arrastre de la barra de scroll, `scroll_to_me`, teclado)
    // movió la vista fuera del último paso del resorte, detenemos el resorte
    // para no pelear contra la posición elegida por el usuario.
    if let Some(applied_y) = prepared.state.last_applied_y
        && (offset_y - applied_y).abs() > 2.0
    {
        prepared.state.spring.stop();
        prepared.state.last_applied_y = None;
    }
    prepared.state.last_offset_y = offset_y;
    prepared.state.last_max_y = max_y;
    let active = prepared.state.spring.is_active();
    ctx.data_mut(|data| {
        data.insert_temp(scroll_id.with("__spring_state"), prepared.state);
        let router =
            data.get_temp_mut_or_default::<SmoothScrollRouter>(egui::Id::new(SCROLL_ROUTER_ID));
        router.curr_areas.push(RegisteredScrollArea {
            layer_id: ui.layer_id(),
            rect: inner_rect,
            scroll_id,
        });
    });
    if prepared.had_wheel || active {
        note_external_scroll(ctx);
    }
    if active {
        request_smooth_repaint(ctx, prepared.update_started_at);
    }
}

/// Ejecuta `ScrollArea::show` conectado al motor unificado [`ScrollSpring`].
pub fn smooth_scroll_show<R>(
    ui: &mut egui::Ui,
    id_salt: impl Hash,
    scroll: egui::ScrollArea,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::scroll_area::ScrollAreaOutput<R> {
    let scroll_id = ui.make_persistent_id(&id_salt);
    let scroll = scroll.id_salt(id_salt);
    let (scroll, prepared) = prepare_area_spring(ui, scroll_id, scroll);
    let output = scroll.show(ui, add_contents);
    let max_y = (output.content_size.y - output.inner_rect.height()).max(0.0);
    finish_area_spring(
        ui,
        prepared,
        output.inner_rect,
        output.state.offset.y,
        max_y,
    );
    output
}

/// Ejecuta `ScrollArea::show_rows` conectado al motor unificado [`ScrollSpring`].
pub fn smooth_scroll_show_rows<R>(
    ui: &mut egui::Ui,
    id_salt: impl Hash,
    scroll: egui::ScrollArea,
    row_height_sans_spacing: f32,
    total_rows: usize,
    add_contents: impl FnOnce(&mut egui::Ui, Range<usize>) -> R,
) -> egui::scroll_area::ScrollAreaOutput<R> {
    let scroll_id = ui.make_persistent_id(&id_salt);
    let scroll = scroll.id_salt(id_salt);
    let (scroll, prepared) = prepare_area_spring(ui, scroll_id, scroll);
    let output = scroll.show_rows(ui, row_height_sans_spacing, total_rows, add_contents);
    let max_y = (output.content_size.y - output.inner_rect.height()).max(0.0);
    finish_area_spring(
        ui,
        prepared,
        output.inner_rect,
        output.state.offset.y,
        max_y,
    );
    output
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn clamping_at_bottom_wall_preserves_midflight_speed_and_damps_at_edge() {
        let mut spring = ScrollSpring::new();
        let max_y = 1000.0_f32;
        let clamp = |pos: Vec2| Vec2::new(0.0, pos.y.clamp(0.0, max_y));
        let mut pos = Vec2::new(0.0, 200.0);
        spring.push_wheel_delta(pos, Vec2::new(0.0, -1200.0), clamp);
        assert_eq!(spring.target(), Some(Vec2::new(0.0, max_y)));
        for _ in 0..4 {
            if let Some(next) = spring.step(pos, 1.0 / 60.0, 1.0, false, clamp) {
                assert!(next.y <= max_y + 0.01);
                pos = next;
            }
        }
        let vel_mid = spring.velocity_y();
        assert!(vel_mid > 0.0);
        // Mientras `pos` sigue lejos del borde, otro delta más allá de `max_y` no frena en seco.
        spring.push_wheel_delta(pos, Vec2::new(0.0, -240.0), clamp);
        assert!((spring.velocity_y() - vel_mid).abs() < 1e-4);
        assert_eq!(spring.target(), Some(Vec2::new(0.0, max_y)));

        // Ya apoyado en el borde inferior sí amortigua la velocidad residual.
        spring.push_wheel_delta(Vec2::new(0.0, max_y), Vec2::new(0.0, -240.0), clamp);
        assert!(spring.velocity_y() < vel_mid * 0.5);
    }

    #[test]
    fn route_smooth_wheel_prefers_innermost_registered_area_and_skips_ctrl_and_horizontal() {
        let ctx = egui::Context::default();
        let layer = egui::LayerId::background();
        let outer_id = egui::Id::new("outer");
        let inner_id = egui::Id::new("inner");
        let outer_rect = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(600.0, 600.0));
        let inner_rect =
            egui::Rect::from_min_max(egui::pos2(100.0, 100.0), egui::pos2(300.0, 300.0));

        // Frame 1: registrar primero exterior, luego interior.
        let now = Instant::now();
        begin_scroll_frame(&ctx, now, 3.0);
        ctx.data_mut(|data| {
            let router =
                data.get_temp_mut_or_default::<SmoothScrollRouter>(egui::Id::new(SCROLL_ROUTER_ID));
            router.curr_areas.push(RegisteredScrollArea {
                layer_id: layer,
                rect: outer_rect,
                scroll_id: outer_id,
            });
            router.curr_areas.push(RegisteredScrollArea {
                layer_id: layer,
                rect: inner_rect,
                scroll_id: inner_id,
            });
        });
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            let _ = ctx.layer_id_at(egui::pos2(150.0, 150.0));
        });

        // Frame 2: intercambiar a `prev_areas` y probar enrutamiento sobre el área interna.
        begin_scroll_frame(&ctx, now, 3.0);
        let mut raw = egui::RawInput {
            events: vec![
                egui::Event::PointerMoved(egui::pos2(150.0, 150.0)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: egui::vec2(0.0, -1.0),
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: egui::vec2(1.0, 0.0),
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: egui::vec2(0.0, -1.0),
                    modifiers: egui::Modifiers::CTRL,
                },
            ],
            ..Default::default()
        };
        route_smooth_wheel(&ctx, &mut raw);

        // Solo el evento vertical sin Ctrl se consumió.
        assert_eq!(
            raw.events
                .iter()
                .filter(|e| matches!(e, egui::Event::MouseWheel { .. }))
                .count(),
            2
        );
        let (inner_len, outer_len) = ctx.data(|data| {
            let router = data
                .get_temp::<SmoothScrollRouter>(egui::Id::new(SCROLL_ROUTER_ID))
                .expect("router should exist");
            (
                router.inbox.get(&inner_id).map_or(0, Vec::len),
                router.inbox.get(&outer_id).map_or(0, Vec::len),
            )
        });
        assert_eq!(inner_len, 1);
        assert_eq!(outer_len, 0);
    }
}
