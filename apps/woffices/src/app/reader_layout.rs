//! Geometría de filas, zoom, scroll elástico e historial de saltos del lector.

use std::time::{Duration, Instant};

use eframe::egui::{self, Vec2};
use woffices_ui::Theme;
use woffices_ui::reader::{
    CANVAS_BOTTOM_MARGIN, CANVAS_TOP_MARGIN, OMEGA_NAV, PAGE_GAP, SPREAD_GAP, WheelInput,
};

use super::WofficesApp;
use crate::tabs::JumpPoint;

impl WofficesApp {
    pub(super) fn set_zoom(&mut self, next_zoom: f32, anchor_screen: Option<egui::Pos2>) {
        let next_zoom = next_zoom.clamp(0.25, 4.0);
        let old_zoom = self.zoom;
        if (next_zoom - old_zoom).abs() < 0.001 {
            return;
        }

        let ratio = next_zoom / old_zoom.max(0.001);
        let (local_x, local_y) = if let Some(pos) = anchor_screen {
            let local = pos - self.canvas_rect.min;
            (
                local.x.clamp(0.0, self.viewport_width.max(1.0)),
                local.y.clamp(0.0, self.viewport_height.max(1.0)),
            )
        } else {
            (self.viewport_width * 0.5, self.viewport_height * 0.5)
        };
        let doc_x = (self.scroll_offset.x + local_x) / old_zoom.max(0.001);
        let doc_y = (self.scroll_offset.y + local_y) / old_zoom.max(0.001);
        self.desired_scroll_offset = Some(egui::vec2(
            (doc_x * next_zoom - local_x).max(0.0),
            (doc_y * next_zoom - local_y).max(0.0),
        ));

        self.zoom = next_zoom;
        // Actualizamos el tamaño lógico ya para que el layout no salte; la
        // textura antigua se estira unos milisegundos hasta la pasada rápida.
        for (&page, view) in &mut self.page_views {
            if let Some(size) = self.page_sizes.get(page) {
                view.display_size = *size * next_zoom;
            }
            for band in &mut view.bands {
                band.height *= ratio;
            }
        }
        self.zoom_settle_deadline = Some(Instant::now() + Duration::from_millis(140));
    }

    pub(super) fn row_count(&self) -> usize {
        if self.two_page {
            self.total_pages.div_ceil(2)
        } else {
            self.total_pages
        }
    }

    pub(super) fn row_pages(&self, row: usize) -> (usize, Option<usize>) {
        if self.two_page {
            let left = row * 2;
            let right = (left + 1 < self.total_pages).then_some(left + 1);
            (left, right)
        } else {
            (row, None)
        }
    }

    pub(super) fn page_row(&self, page: usize) -> usize {
        if self.two_page { page / 2 } else { page }
    }

    pub(super) fn row_size(&self, row: usize, zoom: f32) -> Vec2 {
        let (left, right) = self.row_pages(row);
        let ls = self.page_sizes.get(left).copied().unwrap_or(Vec2::ZERO) * zoom;
        if let Some(rp) = right {
            let rs = self.page_sizes.get(rp).copied().unwrap_or(Vec2::ZERO) * zoom;
            Vec2::new(ls.x + SPREAD_GAP + rs.x, ls.y.max(rs.y))
        } else {
            ls
        }
    }

    pub(super) fn ensure_row_layout(&mut self) {
        self.row_layout
            .ensure(&self.page_sizes, self.total_pages, self.zoom, self.two_page);
    }

    pub(super) fn total_content_height(&self, zoom: f32) -> f32 {
        if (zoom - self.zoom).abs() < 1e-4 && self.row_layout.row_count() == self.row_count() {
            return self.row_layout.total_height();
        }
        let rows_h: f32 = (0..self.row_count())
            .map(|row| self.row_size(row, zoom).y + PAGE_GAP)
            .sum();
        CANVAS_TOP_MARGIN + rows_h + CANVAS_BOTTOM_MARGIN
    }

    /// Recorta un desplazamiento a los límites del documento en el zoom actual (`O(1)` con layout cacheado).
    pub(super) fn clamp_scroll_offset(&self, offset: egui::Vec2) -> egui::Vec2 {
        let (total, max_width) = if self.row_layout.row_count() == self.row_count() {
            (self.row_layout.total_height(), self.row_layout.max_width())
        } else {
            let max_w = (0..self.row_count())
                .map(|row| self.row_size(row, self.zoom).x)
                .fold(0.0_f32, f32::max);
            (self.total_content_height(self.zoom), max_w)
        };
        let max_y = (total - self.viewport_height).max(0.0);
        let max_x = (max_width + 36.0 - self.viewport_width).max(0.0);
        egui::vec2(offset.x.clamp(0.0, max_x), offset.y.clamp(0.0, max_y))
    }

    /// Desplazamiento vertical que se guarda al cerrar o cambiar de pestaña.
    ///
    /// Si la animación del resorte sigue en curso se guarda su destino, no la
    /// posición intermedia, para no perder el tramo que el usuario ya pidió.
    pub(super) fn saved_scroll_y(&self) -> f32 {
        self.scroll_spring.target().unwrap_or(self.scroll_offset).y
    }

    /// Indica si hay una capa, menú contextual o diálogo modal abierto sobre el lector.
    pub(super) fn reader_modal_open(&self) -> bool {
        self.overlays.any_open()
            || self.context_menu.is_some()
            || self.edit_text.is_some()
            || self.sticky_note_draft.is_some()
            || self.pending_overwrite_confirm
            || self.pending_page_op_dialog.is_some()
            || self.extract_pages_dialog.is_some()
            || self.signature_dialog.open
            || self.pdf_utility_dialog.is_some()
            || self.pending_close_tab.is_some()
            || self.pending_close_app
            || self.pending_redaction_fallback.is_some()
    }

    /// Convierte los eventos de rueda o *touchpad* interceptados en `raw_input_hook`
    /// en impulsos del resorte.
    pub(super) fn capture_canvas_wheel(&mut self, ctx: &egui::Context, scroll_to: bool) {
        if self.reader_modal_open() {
            // No borrar `smooth_scroll_delta`: la paleta Ctrl+K y los diálogos
            // necesitan la rueda del ratón aunque estén abiertos sobre el lector.
            self.pending_wheel_events.clear();
            return;
        }
        let ctrl = ctx.input(|input| input.modifiers.ctrl || input.modifiers.command);
        let now_secs = ctx.input(|input| input.time);
        let pointer_on_canvas = ctx
            .input(|input| input.pointer.hover_pos())
            .is_some_and(|pos| {
                self.canvas_rect.contains(pos)
                    && !ctx
                        .layer_id_at(pos)
                        .is_some_and(|layer| layer.order != egui::Order::Background)
            });
        if ctrl || pointer_on_canvas {
            // Evita que la rueda sobre el lienzo (o con Ctrl para zoom) también desplace el ScrollArea.
            ctx.input_mut(|input| {
                input.smooth_scroll_delta = Vec2::ZERO;
            });
        }
        let wheel_events = std::mem::take(&mut self.pending_wheel_events);
        if ctrl {
            self.scroll_spring.stop();
        } else if !wheel_events.is_empty() && !scroll_to {
            let current = self.scroll_offset;
            let total = self.row_layout.total_height();
            let max_width = self.row_layout.max_width();
            let max_y = (total - self.viewport_height).max(0.0);
            let max_x = (max_width + 36.0 - self.viewport_width).max(0.0);
            for (unit, delta) in wheel_events {
                if delta == Vec2::ZERO {
                    continue;
                }
                self.scroll_spring.push_wheel_event(
                    current,
                    WheelInput {
                        unit,
                        delta,
                        viewport_height: self.viewport_height,
                        wheel_scroll_lines: self.wheel_scroll_lines,
                        now_secs,
                    },
                    |pos| egui::vec2(pos.x.clamp(0.0, max_x), pos.y.clamp(0.0, max_y)),
                );
            }
            self.mark_interacted();
        }
    }

    /// Solicita el siguiente fotograma sin forzar `ControlFlow::Poll` (`Duration::ZERO`)
    /// mientras el resorte de scroll sigue activo.
    ///
    /// En `egui 0.29`, `request_repaint_after(delay)` resta `predicted_dt` antes de
    /// avisar a `eframe`; por eso sumamos `predicted_dt` al margen de `18 ms` para que
    /// `eframe` entre realmente en `ControlFlow::WaitUntil` tras `swap_buffers` y
    /// Windows entregue la inercia del *touchpad* sin retenerla detrás de `WM_PAINT`.
    pub(super) fn request_scroll_aware_repaint(&self, ctx: &egui::Context) {
        if self.scroll_spring.target().is_some() || self.scroll_spring.velocity_y().abs() >= 5.0 {
            let predicted = ctx.input(|input| input.predicted_dt).clamp(0.0, 0.033);
            ctx.request_repaint_after(Duration::from_secs_f32(predicted + 0.018));
        } else {
            ctx.request_repaint();
        }
    }

    /// Avanza el resorte críticamente amortiguado y solicita repintado mientras haya movimiento.
    pub(super) fn step_wheel_scroll(&mut self, ctx: &egui::Context) -> Option<egui::Vec2> {
        let dt = ctx.input(|input| input.stable_dt);
        let total = self.row_layout.total_height();
        let max_width = self.row_layout.max_width();
        let max_y = (total - self.viewport_height).max(0.0);
        let max_x = (max_width + 36.0 - self.viewport_width).max(0.0);
        let next = self.scroll_spring.step(
            self.scroll_offset,
            dt,
            self.pixels_per_point,
            Theme::reduce_motion(),
            |pos| egui::vec2(pos.x.clamp(0.0, max_x), pos.y.clamp(0.0, max_y)),
        );
        if self.scroll_spring.target().is_some() || self.scroll_spring.velocity_y().abs() >= 5.0 {
            self.request_scroll_aware_repaint(ctx);
        }
        next
    }

    pub(super) fn page_top(&self, page: usize, zoom: f32) -> f32 {
        let target_row = self.page_row(page);
        if target_row == 0 {
            return 0.0;
        }
        if (zoom - self.zoom).abs() < 1e-4 && self.row_layout.row_count() == self.row_count() {
            return (self.row_layout.row_top(target_row) - 12.0).max(0.0);
        }
        let sum: f32 = (0..target_row)
            .map(|row| self.row_size(row, zoom).y + PAGE_GAP)
            .sum();
        (CANVAS_TOP_MARGIN + sum - 12.0).max(0.0)
    }

    pub(super) fn goto_page(&mut self, page: usize) {
        if page >= self.total_pages {
            return;
        }
        let adjacent = page.abs_diff(self.current_page) == 1 && !Theme::reduce_motion();
        self.current_page = page;
        self.page_input = (page + 1).to_string();
        self.ensure_row_layout();
        let target_y = self.page_top(page, self.zoom);
        let target = self.clamp_scroll_offset(egui::vec2(self.scroll_offset.x, target_y));
        if adjacent {
            self.scroll_spring.glide_to(target, OMEGA_NAV);
        } else {
            self.scroll_spring.stop();
            self.desired_scroll_offset = Some(egui::vec2(0.0, target.y));
        }
        self.mark_interacted();
        self.maybe_mark_current_doc_read();
    }

    pub(super) fn current_jump_point(&self) -> JumpPoint {
        JumpPoint {
            page: self.current_page,
            scroll_y: self.scroll_offset.y,
        }
    }

    pub(super) fn record_jump_origin(&mut self) {
        if self.total_pages > 0 {
            self.jump_history.push(self.current_jump_point());
        }
    }

    pub(super) fn goto_page_recorded(&mut self, page: usize) {
        if page >= self.total_pages {
            return;
        }
        if page != self.current_page {
            self.record_jump_origin();
        }
        self.goto_page(page);
    }

    pub(super) fn jump_to_point(&mut self, target: JumpPoint) {
        if self.total_pages == 0 {
            return;
        }
        let page = target.page.min(self.total_pages - 1);
        self.current_page = page;
        self.page_input = (page + 1).to_string();
        self.ensure_row_layout();
        let fallback_y = self.page_top(page, self.zoom);
        let target_y = if target.scroll_y.is_finite() && target.scroll_y >= 0.0 {
            target.scroll_y
        } else {
            fallback_y
        };
        let clamped = self.clamp_scroll_offset(egui::vec2(self.scroll_offset.x, target_y));
        self.scroll_spring.stop();
        self.desired_scroll_offset = Some(egui::vec2(0.0, clamped.y));
        self.mark_interacted();
    }

    pub(super) fn history_back(&mut self) {
        let current = self.current_jump_point();
        if let Some(target) = self.jump_history.go_back(current) {
            self.jump_to_point(target);
        }
    }

    pub(super) fn history_forward(&mut self) {
        let current = self.current_jump_point();
        if let Some(target) = self.jump_history.go_forward(current) {
            self.jump_to_point(target);
        }
    }
}
