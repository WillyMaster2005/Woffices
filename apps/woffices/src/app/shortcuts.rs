//! Atajos de teclado de biblioteca/lector, barra de herramientas y pantalla completa.

use std::time::{Duration, Instant};

use eframe::egui::{self, Vec2};
use woffices_core::ReaderTheme;
use woffices_ui::reader::{OMEGA_NAV, PAGE_INPUT_ID, SPREAD_GAP, ToolbarAction};
use woffices_ui::{LibraryMode, Theme};

use super::library_helpers::{LibraryShortcut, library_shortcut};
use super::{ARROW_SCROLL_STEP, SavedWindowState, WofficesApp};
use crate::config::PageTheme;
use crate::editor::EditorTool;

impl WofficesApp {
    pub(super) fn handle_library_shortcuts(&mut self, ctx: &egui::Context) {
        // La paleta, el diálogo y Quick Look consumen sus propias teclas.
        if self.overlays.any_open() || self.quick_look.is_some() {
            return;
        }
        // Con el foco en un campo de texto, «Enter» y «Esc» son de ese campo.
        let editing = ctx.memory(|memory| memory.focused()).is_some();
        let mut actions = Vec::new();
        ctx.input(|input| {
            for event in &input.events {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    repeat,
                    modifiers,
                    ..
                } = event
                    && let Some(action) = library_shortcut(*key, *modifiers, editing)
                {
                    if *repeat && action == LibraryShortcut::QuickLook {
                        continue;
                    }
                    actions.push(action);
                }
            }
        });

        for action in actions {
            match action {
                LibraryShortcut::Import => self.import_folder(),
                LibraryShortcut::Grid => self.library_view.mode = LibraryMode::Grid,
                LibraryShortcut::List => self.library_view.mode = LibraryMode::List,
                LibraryShortcut::OpenSelected => {
                    let id = self
                        .library_view
                        .selection
                        .first()
                        .cloned()
                        .or_else(|| self.library_view.hovered.clone());
                    if let Some(id) = id {
                        self.open_document_by_id(&id);
                    }
                }
                LibraryShortcut::QuickLook => {
                    let id = self
                        .library_view
                        .selection
                        .first()
                        .cloned()
                        .or_else(|| self.library_view.hovered.clone());
                    if let Some(id) = id {
                        self.open_quick_look(&id);
                    }
                }
                // «Esc» cierra los detalles; sin panel abierto no hace nada.
                LibraryShortcut::CloseDetails => self.library_view.selection.clear(),
                LibraryShortcut::SelectAll => {
                    self.library_view.selection = self
                        .visible_indices
                        .iter()
                        .filter_map(|&idx| self.all_documents.get(idx).map(|doc| doc.id.clone()))
                        .collect();
                }
            }
        }
    }

    pub(super) fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.overlays.any_open() {
            return;
        }
        let editing_page =
            ctx.memory(|memory| memory.focused() == Some(egui::Id::new(PAGE_INPUT_ID)));
        // Con un campo de texto enfocado, egui ya atiende el copiar.
        let editing_text = ctx.memory(|memory| memory.focused().is_some());
        let mut consume_wheel = false;
        let mut copy_selection = false;
        let mut select_all = false;
        let mut close_tab = false;
        let mut next_tab = false;
        let mut undo_edit = false;
        let mut redo_edit = false;

        let mut toggle_two_page = false;
        let mut toggle_book_mode = false;
        let mut toggle_split = false;
        let mut rotate_view = false;
        let mut open_print = false;
        let mut history_back = false;
        let mut history_forward = false;
        let mut toggle_bookmark = false;
        let right_focused =
            self.split.active && self.split.focus == super::split::SplitFocus::Right;
        let mut split_zoom_wheel: Option<(f32, Option<egui::Pos2>)> = None;
        let mut split_zoom_step: Option<f32> = None;
        let mut split_zoom_reset = false;
        let mut split_scroll_delta: Option<f32> = None;
        let mut split_page_step: Option<isize> = None;
        let mut split_jump_page: Option<usize> = None;

        ctx.input(|input| {
            if self.total_pages == 0 {
                return;
            }

            let over_right = self.split.active
                && input
                    .pointer
                    .hover_pos()
                    .is_some_and(|p| self.split.canvas_rect.contains(p));
            if input.modifiers.ctrl && input.raw_scroll_delta.y != 0.0 {
                let delta = input.raw_scroll_delta.y.clamp(-300.0, 300.0);
                let anchor = input.pointer.hover_pos();
                if over_right {
                    split_zoom_wheel = Some((self.split.zoom * (delta * 0.0015).exp(), anchor));
                } else {
                    let next = self.zoom * (delta * 0.0015).exp();
                    self.set_zoom(next, anchor);
                }
                consume_wheel = true;
            }

            if input.modifiers.ctrl
                && (input.key_pressed(egui::Key::Plus) || input.key_pressed(egui::Key::Equals))
            {
                if right_focused {
                    split_zoom_step = Some(0.15);
                } else {
                    let zoom = self.zoom + 0.15;
                    self.set_zoom(zoom, None);
                }
            }
            if input.modifiers.ctrl && input.key_pressed(egui::Key::Minus) {
                if right_focused {
                    split_zoom_step = Some(-0.15);
                } else {
                    let zoom = self.zoom - 0.15;
                    self.set_zoom(zoom, None);
                }
            }
            if input.modifiers.ctrl && input.key_pressed(egui::Key::Num0) {
                if right_focused {
                    split_zoom_reset = true;
                } else {
                    self.set_zoom(1.0, None);
                }
            }

            if editing_page || editing_text {
                return;
            }

            if input.modifiers.ctrl && input.key_pressed(egui::Key::Backslash) {
                toggle_split = true;
            }
            if input.modifiers.ctrl
                && input.modifiers.shift
                && !input.modifiers.alt
                && input.key_pressed(egui::Key::R)
                && !editing_text
            {
                rotate_view = true;
            }

            if input.modifiers.ctrl && input.key_pressed(egui::Key::Z) {
                if input.modifiers.shift {
                    redo_edit = true;
                } else {
                    undo_edit = true;
                }
            }
            if input.modifiers.ctrl && input.key_pressed(egui::Key::Y) {
                redo_edit = true;
            }

            if input.modifiers.ctrl && input.key_pressed(egui::Key::F) {
                self.find.open = true;
                self.find.focus = true;
            }
            if input.modifiers.ctrl && input.key_pressed(egui::Key::P) && !editing_text {
                open_print = true;
            }
            if input.modifiers.ctrl
                && !input.modifiers.shift
                && !input.modifiers.alt
                && input.key_pressed(egui::Key::B)
                && !editing_text
            {
                toggle_bookmark = true;
            }
            if input.modifiers.alt && input.key_pressed(egui::Key::ArrowLeft) {
                history_back = true;
            }
            if input.modifiers.alt && input.key_pressed(egui::Key::ArrowRight) {
                history_forward = true;
            }

            // `Ctrl+C` llega como `Event::Copy`, no como tecla: lo traduce así
            // la capa de ventana. Con un campo de texto enfocado, no se toca.
            let copy_command = input
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::Copy));
            if copy_command && !editing_text {
                copy_selection = true;
            }

            if input.modifiers.ctrl && input.key_pressed(egui::Key::A) && !editing_text {
                select_all = true;
            }

            // Pestañas: `Ctrl+W` cierra la activa y `Ctrl+Tab` pasa a la
            // siguiente. La barra visible llega en la fase 2.
            if input.modifiers.ctrl && input.key_pressed(egui::Key::W) && !editing_text {
                close_tab = true;
            }
            if input.modifiers.ctrl && input.key_pressed(egui::Key::Tab) {
                next_tab = true;
            }

            if input.key_pressed(egui::Key::I) && !input.modifiers.ctrl {
                self.sidebar_open = !self.sidebar_open;
            }
            if input.key_pressed(egui::Key::M) && !input.modifiers.ctrl {
                self.show_minimap = !self.show_minimap;
            }
            if input.key_pressed(egui::Key::D) && !input.modifiers.ctrl {
                toggle_two_page = true;
            }
            if input.key_pressed(egui::Key::B)
                && !input.modifiers.ctrl
                && !input.modifiers.alt
                && !input.modifiers.shift
                && !editing_text
                && !editing_page
            {
                toggle_book_mode = true;
            }

            if input.key_pressed(egui::Key::Space) {
                let direction = if input.modifiers.shift { -1.0 } else { 1.0 };
                if right_focused {
                    split_scroll_delta = Some(direction * self.split.viewport_height * 0.85);
                } else {
                    let base_y = self.scroll_spring.target().unwrap_or(self.scroll_offset).y;
                    let target = self.clamp_scroll_offset(egui::vec2(
                        self.scroll_offset.x,
                        base_y + direction * self.viewport_height * 0.85,
                    ));
                    if Theme::reduce_motion() {
                        self.desired_scroll_offset = Some(target);
                    } else {
                        self.scroll_spring.glide_to(target, OMEGA_NAV);
                    }
                    self.mark_interacted();
                }
            }

            if input.key_pressed(egui::Key::ArrowDown) && !input.modifiers.ctrl {
                if right_focused {
                    split_scroll_delta = Some(ARROW_SCROLL_STEP);
                } else {
                    let base_y = self.scroll_spring.target().unwrap_or(self.scroll_offset).y;
                    let target = self.clamp_scroll_offset(egui::vec2(
                        self.scroll_offset.x,
                        base_y + ARROW_SCROLL_STEP,
                    ));
                    if Theme::reduce_motion() {
                        self.desired_scroll_offset = Some(target);
                    } else {
                        self.scroll_spring.glide_to(target, OMEGA_NAV);
                    }
                    self.mark_interacted();
                }
            }
            if input.key_pressed(egui::Key::ArrowUp) && !input.modifiers.ctrl {
                if right_focused {
                    split_scroll_delta = Some(-ARROW_SCROLL_STEP);
                } else {
                    let base_y = self.scroll_spring.target().unwrap_or(self.scroll_offset).y;
                    let target = self.clamp_scroll_offset(egui::vec2(
                        self.scroll_offset.x,
                        base_y - ARROW_SCROLL_STEP,
                    ));
                    if Theme::reduce_motion() {
                        self.desired_scroll_offset = Some(target);
                    } else {
                        self.scroll_spring.glide_to(target, OMEGA_NAV);
                    }
                    self.mark_interacted();
                }
            }

            if !input.modifiers.alt
                && (input.key_pressed(egui::Key::ArrowRight)
                    || input.key_pressed(egui::Key::PageDown))
            {
                if right_focused {
                    split_page_step = Some(1);
                } else if self.current_page + 1 < self.total_pages {
                    let page = self.current_page + 1;
                    self.goto_page(page);
                }
            }
            if !input.modifiers.alt
                && (input.key_pressed(egui::Key::ArrowLeft) || input.key_pressed(egui::Key::PageUp))
            {
                if right_focused {
                    split_page_step = Some(-1);
                } else if self.current_page > 0 {
                    let page = self.current_page - 1;
                    self.goto_page(page);
                }
            }
            if input.key_pressed(egui::Key::Home) {
                if right_focused {
                    split_jump_page = Some(0);
                } else if self.current_page > 0 {
                    self.goto_page_recorded(0);
                }
            }
            if input.key_pressed(egui::Key::End) {
                if right_focused {
                    let last = self.split_total_pages().saturating_sub(1);
                    split_jump_page = Some(last);
                } else if self.current_page + 1 < self.total_pages {
                    let page = self.total_pages - 1;
                    self.goto_page_recorded(page);
                }
            }
        });

        if let Some((zoom, anchor)) = split_zoom_wheel {
            self.set_split_zoom(zoom, anchor);
        }
        if let Some(step) = split_zoom_step {
            self.set_split_zoom(self.split.zoom + step, None);
        }
        if split_zoom_reset {
            self.set_split_zoom(1.0, None);
        }
        if let Some(dy) = split_scroll_delta {
            let max_y =
                (self.split.row_layout.total_height() - self.split.viewport_height).max(0.0);
            let base_y = self
                .split
                .scroll_spring
                .target()
                .unwrap_or(self.split.scroll_offset)
                .y;
            let target = egui::vec2(self.split.scroll_offset.x, (base_y + dy).clamp(0.0, max_y));
            if Theme::reduce_motion() {
                self.split.desired_scroll_offset = Some(target);
            } else {
                self.split.scroll_spring.glide_to(target, OMEGA_NAV);
            }
        }
        if let Some(target_page) = split_jump_page {
            self.goto_split_page(target_page);
        } else if let Some(step) = split_page_step {
            let next = if step >= 0 {
                self.split
                    .current_page
                    .saturating_add(step.unsigned_abs())
                    .min(self.split_total_pages().saturating_sub(1))
            } else {
                self.split.current_page.saturating_sub(step.unsigned_abs())
            };
            self.goto_split_page(next);
        }

        if select_all && !right_focused {
            self.select_all_text();
        }
        if copy_selection {
            if right_focused {
                self.copy_split_selection(ctx);
            } else {
                self.copy_selection(ctx);
            }
        }
        if undo_edit {
            self.undo_edit();
        }
        if redo_edit {
            self.redo_edit();
        }
        if close_tab {
            self.close_active_tab();
        } else if next_tab {
            self.next_tab();
        }

        if toggle_two_page {
            self.toggle_two_page();
        }
        if toggle_book_mode {
            self.toggle_book_mode();
        }
        if toggle_split {
            self.toggle_split_view();
        }
        if rotate_view {
            self.rotate_view_cw();
        }
        if open_print {
            self.open_print_dialog();
        }
        if history_back {
            self.history_back();
        } else if history_forward {
            self.history_forward();
        }
        if toggle_bookmark {
            self.toggle_bookmark_on_current_page();
        }
        if consume_wheel {
            // Evita que la rueda con Ctrl también desplace el ScrollArea.
            ctx.input_mut(|input| {
                input.smooth_scroll_delta = Vec2::ZERO;
            });
        }
    }

    pub(super) fn toggle_two_page(&mut self) {
        if self.book_mode {
            self.exit_book_mode();
        }
        self.two_page = !self.two_page;
        let anchor_page = self.current_page;
        self.fit_current_width();
        self.desired_scroll_offset = Some(egui::vec2(0.0, self.page_top(anchor_page, self.zoom)));
        self.mark_interacted();
    }

    pub(super) fn toggle_book_mode(&mut self) {
        if self.book_mode {
            self.exit_book_mode();
        } else {
            self.enter_book_mode();
        }
    }

    pub(super) fn enter_book_mode(&mut self) {
        if self.screen != super::Screen::Reader || self.total_pages == 0 || self.book_mode {
            return;
        }
        self.presentation_mode = false;
        if self.split.active {
            self.split.close();
            self.split.sync_scroll = false;
        }
        if self.edit_mode {
            self.edit_mode = false;
            self.edit_tool = EditorTool::Select;
        }
        self.find.close();
        self.context_menu = None;
        self.scroll_spring.stop();
        self.book_mode = true;
        self.book_fit = woffices_ui::BookFit::Spread;
        self.book_zoom_mult = 1.0;
        self.book_scroll_y = 0.0;
        self.book_max_scroll_y = 0.0;
        self.book_turn = None;
        self.last_book_wheel = None;
        self.invalidate_render_cache();
        self.mark_interacted();
        self.show_toast(woffices_ui::tr(
            "Modo libro · ←/→ hojear · F ancho/pliego · F11 sin barras · B/Esc salir",
            "Book mode · ←/→ flip · F width/spread · F11 fullscreen · B/Esc exit",
        ));
    }

    pub(super) fn exit_book_mode(&mut self) {
        if !self.book_mode {
            return;
        }
        self.book_mode = false;
        self.book_fit = woffices_ui::BookFit::Spread;
        self.book_zoom_mult = 1.0;
        self.book_scroll_y = 0.0;
        self.book_max_scroll_y = 0.0;
        self.book_turn = None;
        self.last_book_wheel = None;
        if self.total_pages > 0 {
            self.desired_scroll_offset =
                Some(egui::vec2(0.0, self.page_top(self.current_page, self.zoom)));
            self.scroll_spring.stop();
            self.invalidate_render_cache();
            self.mark_interacted();
        }
    }

    pub(super) fn toggle_book_cover(&mut self) {
        self.book_standalone_cover = !self.book_standalone_cover;
        self.book_scroll_y = 0.0;
        self.book_turn = None;
        self.mark_interacted();
        self.show_toast(if self.book_standalone_cover {
            woffices_ui::tr("Portada suelta activada", "Standalone cover on")
        } else {
            woffices_ui::tr("Portada suelta desactivada", "Standalone cover off")
        });
    }

    pub(super) fn toggle_book_fit(&mut self) {
        self.book_fit = match self.book_fit {
            woffices_ui::BookFit::Spread => woffices_ui::BookFit::Width,
            woffices_ui::BookFit::Width => woffices_ui::BookFit::Spread,
        };
        self.book_zoom_mult = 1.0;
        self.book_scroll_y = 0.0;
        self.book_turn = None;
        self.invalidate_render_cache();
        self.mark_interacted();
        self.show_toast(match self.book_fit {
            woffices_ui::BookFit::Spread => {
                woffices_ui::tr("Ajuste: pliego completo", "Fit: full spread")
            }
            woffices_ui::BookFit::Width => woffices_ui::tr(
                "Ajuste: ancho (rueda desplaza)",
                "Fit: width (wheel scrolls)",
            ),
        });
    }

    pub(super) fn step_book_spread(&mut self, delta: isize) {
        if self.total_pages == 0 {
            return;
        }
        let spread_count =
            woffices_ui::book_spread_count(self.total_pages, self.book_standalone_cover);
        if spread_count == 0 {
            return;
        }
        let current_spread = woffices_ui::book_page_spread(
            self.current_page,
            self.total_pages,
            self.book_standalone_cover,
        );
        let max_spread = spread_count - 1;
        let next_spread = if delta >= 0 {
            current_spread
                .saturating_add(delta.unsigned_abs())
                .min(max_spread)
        } else {
            current_spread.saturating_sub(delta.unsigned_abs())
        };
        if next_spread == current_spread {
            return;
        }
        let spread = woffices_ui::book_spread_pages(
            next_spread,
            self.total_pages,
            self.book_standalone_cover,
        );
        if let Some(first) = spread.first_page() {
            self.current_page = first;
            self.book_scroll_y = 0.0;
            self.book_turn = if !Theme::reduce_motion() {
                Some(super::BookTurnAnim {
                    started_at: Instant::now(),
                    direction: if delta >= 0 { 1 } else { -1 },
                })
            } else {
                None
            };
            self.mark_interacted();
        }
    }

    pub(super) fn handle_book_shortcuts(&mut self, ctx: &egui::Context) {
        if self.reader_modal_open() || self.total_pages == 0 {
            return;
        }
        let mut spread_delta: isize = 0;
        let mut jump_page: Option<usize> = None;
        let mut toggle_cover = false;
        let mut toggle_fit = false;
        let mut exit_book = false;
        let mut rotate_view = false;
        let mut wheel_step: isize = 0;
        let mut scroll_delta_y = 0.0_f32;
        let mut zoom_wheel_delta = 0.0_f32;
        let mut open_print = false;
        let mut toggle_bookmark = false;
        let can_scroll = self.book_max_scroll_y > 0.5;

        ctx.input(|input| {
            if input.key_pressed(egui::Key::ArrowRight)
                || input.key_pressed(egui::Key::PageDown)
                || (input.key_pressed(egui::Key::Space) && !input.modifiers.shift)
                || (!can_scroll && input.key_pressed(egui::Key::ArrowDown))
            {
                spread_delta += 1;
            }
            if input.key_pressed(egui::Key::ArrowLeft)
                || input.key_pressed(egui::Key::PageUp)
                || input.key_pressed(egui::Key::Backspace)
                || (input.key_pressed(egui::Key::Space) && input.modifiers.shift)
                || (!can_scroll && input.key_pressed(egui::Key::ArrowUp))
            {
                spread_delta -= 1;
            }
            if can_scroll && input.key_pressed(egui::Key::ArrowDown) {
                scroll_delta_y -= ARROW_SCROLL_STEP;
            }
            if can_scroll && input.key_pressed(egui::Key::ArrowUp) {
                scroll_delta_y += ARROW_SCROLL_STEP;
            }
            if input.key_pressed(egui::Key::Home) {
                jump_page = Some(0);
            }
            if input.key_pressed(egui::Key::End) {
                jump_page = Some(self.total_pages - 1);
            }
            if input.key_pressed(egui::Key::F)
                && !input.modifiers.ctrl
                && !input.modifiers.alt
                && !input.modifiers.shift
            {
                toggle_fit = true;
            }
            if input.key_pressed(egui::Key::C)
                && !input.modifiers.ctrl
                && !input.modifiers.alt
                && !input.modifiers.shift
            {
                toggle_cover = true;
            }
            if input.key_pressed(egui::Key::B)
                && !input.modifiers.ctrl
                && !input.modifiers.alt
                && !input.modifiers.shift
            {
                exit_book = true;
            }
            if input.modifiers.ctrl && input.key_pressed(egui::Key::B) {
                toggle_bookmark = true;
            }
            if input.modifiers.ctrl && input.key_pressed(egui::Key::P) {
                open_print = true;
            }
            if input.modifiers.ctrl
                && input.modifiers.shift
                && !input.modifiers.alt
                && input.key_pressed(egui::Key::R)
            {
                rotate_view = true;
            }
            if input.key_pressed(egui::Key::I) && !input.modifiers.ctrl {
                self.sidebar_open = !self.sidebar_open;
            }
            if input.modifiers.ctrl && input.raw_scroll_delta.y != 0.0 {
                zoom_wheel_delta = input.raw_scroll_delta.y.clamp(-300.0, 300.0);
            } else {
                for event in &input.events {
                    if let egui::Event::MouseWheel { unit, delta, .. } = event
                        && delta.y != 0.0
                    {
                        if can_scroll {
                            let scale = match unit {
                                egui::MouseWheelUnit::Point => 1.0,
                                egui::MouseWheelUnit::Line => 64.0,
                                egui::MouseWheelUnit::Page => 400.0,
                            };
                            scroll_delta_y += delta.y * scale;
                        } else {
                            wheel_step = if delta.y < 0.0 { 1 } else { -1 };
                        }
                    }
                }
            }
        });

        if exit_book {
            self.exit_book_mode();
            ctx.request_repaint();
            return;
        }
        if rotate_view {
            self.rotate_view_cw();
            ctx.request_repaint();
        }
        if toggle_fit {
            self.toggle_book_fit();
            ctx.request_repaint();
        }
        if toggle_cover {
            self.toggle_book_cover();
            ctx.request_repaint();
        }
        if zoom_wheel_delta != 0.0 {
            let next = (self.book_zoom_mult * (zoom_wheel_delta * 0.0015).exp()).clamp(0.85, 2.2);
            if (next - self.book_zoom_mult).abs() > 0.005 {
                self.book_zoom_mult = next;
                self.zoom_settle_deadline = Some(Instant::now() + Duration::from_millis(140));
                self.mark_interacted();
                ctx.request_repaint();
            }
        }
        if scroll_delta_y != 0.0 {
            self.book_scroll_y =
                (self.book_scroll_y - scroll_delta_y).clamp(0.0, self.book_max_scroll_y);
            self.mark_interacted();
        }
        if toggle_bookmark {
            self.toggle_bookmark_on_current_page();
        }
        if open_print {
            self.open_print_dialog();
        }
        if let Some(target) = jump_page {
            if target != self.current_page {
                let dir = if target > self.current_page { 1 } else { -1 };
                self.current_page = target;
                self.book_scroll_y = 0.0;
                self.book_turn = if !Theme::reduce_motion() {
                    Some(super::BookTurnAnim {
                        started_at: Instant::now(),
                        direction: dir,
                    })
                } else {
                    None
                };
                self.mark_interacted();
                ctx.request_repaint();
            }
        } else if spread_delta != 0 {
            self.step_book_spread(spread_delta);
            ctx.request_repaint();
        }
        if wheel_step != 0 {
            let ready = self
                .last_book_wheel
                .is_none_or(|last| last.elapsed() >= Duration::from_millis(160));
            if ready {
                self.last_book_wheel = Some(Instant::now());
                self.step_book_spread(wheel_step);
                ctx.request_repaint();
            }
        }
    }

    pub(super) fn fit_current_width(&mut self) {
        let row = self.page_row(self.current_page);
        let (left, right) = self.row_pages(row);
        let Some(ls) = self.page_sizes.get(left) else {
            return;
        };
        let (base_width, gap) = if let Some(rp) = right
            && let Some(rs) = self.page_sizes.get(rp)
        {
            (ls.x + rs.x, SPREAD_GAP)
        } else {
            (ls.x, 0.0)
        };
        let available = (self.viewport_width - 80.0 - gap).max(200.0);
        let zoom = available / base_width.max(1.0);
        self.set_zoom(zoom, None);
    }

    pub(super) fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        if self
            .last_fullscreen_toggle
            .is_some_and(|since| since.elapsed() < Duration::from_millis(220))
        {
            return;
        }
        self.set_fullscreen(ctx, !self.fullscreen);
    }

    pub(super) fn set_fullscreen(&mut self, ctx: &egui::Context, enabled: bool) {
        if self.fullscreen == enabled {
            return;
        }
        self.last_fullscreen_toggle = Some(Instant::now());
        self.hud_last_active = Instant::now();

        if enabled {
            let (outer_rect, inner_rect, maximized, monitor_size, ppp) = ctx.input(|input| {
                let vp = input.viewport();
                (
                    vp.outer_rect,
                    vp.inner_rect,
                    vp.maximized.unwrap_or(false),
                    vp.monitor_size,
                    input.pixels_per_point().max(1.0),
                )
            });

            self.saved_window = Some(SavedWindowState {
                outer_pos: (!maximized).then(|| outer_rect.map(|r| r.min)).flatten(),
                inner_size: (!maximized).then(|| inner_rect.map(|r| r.size())).flatten(),
                maximized,
            });
            self.fullscreen = true;

            // En Windows + OpenGL (WGL), `ViewportCommand::Fullscreen(true)` crea una
            // superficie sin bordes del tamaño exacto del monitor, lo que hace que el
            // driver gráfico conmute a Exclusive Fullscreen / DirectFlip y provoque un
            // parpadeo negro de pantalla. Añadiendo 1 px físico al alto permanecemos
            // en DWM Composed cubriendo el 100 % del monitor y la barra de tareas sin
            // ningún parpadeo.
            if let Some(monitor) = monitor_size
                && monitor.x > 100.0
                && monitor.y > 100.0
            {
                let origin = outer_rect.map_or(egui::Pos2::ZERO, |rect| {
                    let c = rect.center();
                    egui::pos2(
                        (c.x / monitor.x).floor() * monitor.x,
                        (c.y / monitor.y).floor() * monitor.y,
                    )
                });
                let one_physical_px = (1.0 / ppp).max(0.5);
                if maximized {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(origin));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                    monitor.x,
                    monitor.y + one_physical_px,
                )));
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            }
        } else {
            self.fullscreen = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            if let Some(saved) = self.saved_window.take() {
                if let Some(size) = saved.inner_size {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                }
                if let Some(pos) = saved.outer_pos {
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
                }
                if saved.maximized {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
                }
            }
        }
    }

    pub(super) fn toggle_presentation(&mut self, ctx: &egui::Context) {
        if self.presentation_mode {
            self.exit_presentation(ctx);
        } else {
            self.enter_presentation(ctx);
        }
    }

    pub(super) fn enter_presentation(&mut self, ctx: &egui::Context) {
        if self.screen != super::Screen::Reader || self.total_pages == 0 || self.presentation_mode {
            return;
        }
        if self.book_mode {
            self.exit_book_mode();
        }
        self.find.close();
        self.context_menu = None;
        self.scroll_spring.stop();
        self.presentation_started_fullscreen = !self.fullscreen;
        self.presentation_mode = true;
        self.presentation_fit = woffices_ui::PresentationFit::Page;
        self.presentation_scroll_y = 0.0;
        self.presentation_last_page = None;
        self.last_presentation_wheel = None;
        if !self.fullscreen {
            self.set_fullscreen(ctx, true);
        }
        self.invalidate_render_cache();
        self.show_toast(woffices_ui::tr(
            "Presentación · Clic/Espacio/→ avanzar · F ajuste · Esc salir",
            "Presentation · Click/Space/→ next · F fit · Esc exit",
        ));
    }

    pub(super) fn exit_presentation(&mut self, ctx: &egui::Context) {
        if !self.presentation_mode {
            return;
        }
        self.presentation_mode = false;
        self.presentation_scroll_y = 0.0;
        self.presentation_last_page = None;
        self.last_presentation_wheel = None;
        if self.presentation_started_fullscreen && self.fullscreen {
            self.set_fullscreen(ctx, false);
        }
        self.presentation_started_fullscreen = false;
        if self.total_pages > 0 {
            self.desired_scroll_offset =
                Some(egui::vec2(0.0, self.page_top(self.current_page, self.zoom)));
            self.scroll_spring.stop();
            self.invalidate_render_cache();
            self.mark_interacted();
        }
    }

    pub(super) fn step_presentation_page(&mut self, delta: isize) {
        if self.total_pages == 0 {
            return;
        }
        let max_page = self.total_pages - 1;
        let next = if delta >= 0 {
            self.current_page
                .saturating_add(delta.unsigned_abs())
                .min(max_page)
        } else {
            self.current_page.saturating_sub(delta.unsigned_abs())
        };
        if next != self.current_page {
            self.current_page = next;
            self.presentation_scroll_y = 0.0;
            self.mark_interacted();
        }
    }

    pub(super) fn handle_presentation_shortcuts(&mut self, ctx: &egui::Context, max_scroll_y: f32) {
        if self.overlays.any_open() || self.total_pages == 0 {
            return;
        }

        let mut page_delta: isize = 0;
        let mut jump_page: Option<usize> = None;
        let mut toggle_fit = false;
        let mut rotate_view = false;
        let mut scroll_delta_y = 0.0_f32;
        let mut wheel_step: isize = 0;
        let fit = self.presentation_fit;

        ctx.input(|input| {
            if input.key_pressed(egui::Key::ArrowRight)
                || input.key_pressed(egui::Key::ArrowDown)
                || input.key_pressed(egui::Key::PageDown)
                || (input.key_pressed(egui::Key::Space) && !input.modifiers.shift)
            {
                page_delta += 1;
            }
            if input.key_pressed(egui::Key::ArrowLeft)
                || input.key_pressed(egui::Key::ArrowUp)
                || input.key_pressed(egui::Key::PageUp)
                || input.key_pressed(egui::Key::Backspace)
                || (input.key_pressed(egui::Key::Space) && input.modifiers.shift)
            {
                page_delta -= 1;
            }
            if input.key_pressed(egui::Key::Home) {
                jump_page = Some(0);
            }
            if input.key_pressed(egui::Key::End) {
                jump_page = Some(self.total_pages - 1);
            }
            if input.key_pressed(egui::Key::F)
                && !input.modifiers.ctrl
                && !input.modifiers.alt
                && !input.modifiers.shift
            {
                toggle_fit = true;
            }
            if input.modifiers.ctrl
                && input.modifiers.shift
                && !input.modifiers.alt
                && input.key_pressed(egui::Key::R)
            {
                rotate_view = true;
            }

            for event in &input.events {
                if let egui::Event::MouseWheel { unit, delta, .. } = event
                    && delta.y != 0.0
                {
                    match fit {
                        woffices_ui::PresentationFit::Page => {
                            wheel_step = if delta.y < 0.0 { 1 } else { -1 };
                        }
                        woffices_ui::PresentationFit::Width => {
                            let scale = match unit {
                                egui::MouseWheelUnit::Point => 1.0,
                                egui::MouseWheelUnit::Line => 64.0,
                                egui::MouseWheelUnit::Page => 400.0,
                            };
                            scroll_delta_y += delta.y * scale;
                        }
                    }
                }
            }
        });

        if rotate_view {
            self.rotate_view_cw();
            ctx.request_repaint();
        }

        if toggle_fit {
            self.presentation_fit = match self.presentation_fit {
                woffices_ui::PresentationFit::Page => woffices_ui::PresentationFit::Width,
                woffices_ui::PresentationFit::Width => woffices_ui::PresentationFit::Page,
            };
            self.presentation_scroll_y = 0.0;
            self.invalidate_render_cache();
            self.show_toast(match self.presentation_fit {
                woffices_ui::PresentationFit::Page => {
                    woffices_ui::tr("Ajuste: página completa", "Fit: full page")
                }
                woffices_ui::PresentationFit::Width => {
                    woffices_ui::tr("Ajuste: ancho de pantalla", "Fit: screen width")
                }
            });
            ctx.request_repaint();
        }

        if let Some(target) = jump_page {
            if target != self.current_page {
                self.current_page = target;
                self.presentation_scroll_y = 0.0;
                self.mark_interacted();
                ctx.request_repaint();
            }
        } else if page_delta != 0 {
            self.step_presentation_page(page_delta);
            ctx.request_repaint();
        }

        if wheel_step != 0 {
            let ready = self
                .last_presentation_wheel
                .is_none_or(|last| last.elapsed() >= Duration::from_millis(160));
            if ready {
                self.last_presentation_wheel = Some(Instant::now());
                self.step_presentation_page(wheel_step);
                ctx.request_repaint();
            }
        }
        if scroll_delta_y != 0.0 {
            self.presentation_scroll_y =
                (self.presentation_scroll_y - scroll_delta_y).clamp(0.0, max_scroll_y);
        }
    }

    pub(super) fn reader_hud_opacity(&mut self, ctx: &egui::Context, has_document: bool) -> f32 {
        if !has_document {
            return 0.0;
        }
        let page_focused =
            ctx.memory(|memory| memory.focused() == Some(egui::Id::new(PAGE_INPUT_ID)));
        let pointer_active = ctx.input(|input| {
            // Ignora micro-movimientos subpíxel para no reiniciar el temporizador ni
            // despertar el desvanecimiento del HUD cuando el ratón está quieto.
            input.pointer.delta().length_sq() > 4.0
                || input.pointer.any_down()
                || input.pointer.hover_pos().is_some_and(|pos| {
                    pos.y >= self.canvas_rect.bottom() - 84.0 && self.canvas_rect.contains(pos)
                })
        });
        if page_focused || pointer_active || self.find.open {
            self.hud_last_active = Instant::now();
        }
        let timeout = if self.fullscreen {
            Duration::from_millis(2200)
        } else {
            Duration::from_millis(2500)
        };
        let elapsed = self.hud_last_active.elapsed();
        if elapsed < timeout {
            ctx.request_repaint_after(timeout - elapsed);
            1.0
        } else if Theme::reduce_motion() {
            0.0
        } else {
            let fade = (elapsed - timeout).as_secs_f32() / 0.25;
            if fade < 1.0 {
                // 30 Hz mantiene el desvanecimiento fluido y reduce a la mitad
                // los repintados de `wglMakeCurrent` en OpenGL sobre Intel.
                ctx.request_repaint_after(Duration::from_millis(33));
                (1.0 - fade).clamp(0.0, 1.0)
            } else {
                0.0
            }
        }
    }

    pub(super) fn handle_toolbar_action(&mut self, ctx: &egui::Context, action: ToolbarAction) {
        match action {
            ToolbarAction::Back => {
                self.save_reading_state();
                self.exit_reader_to_library();
            }
            ToolbarAction::HistoryBack => self.history_back(),
            ToolbarAction::HistoryForward => self.history_forward(),
            ToolbarAction::ToggleBookmark => self.toggle_bookmark_on_current_page(),
            ToolbarAction::ToggleSidebar => self.sidebar_open = !self.sidebar_open,
            ToolbarAction::ToggleFind => self.toggle_find(),
            ToolbarAction::PrevPage => {
                if self.book_mode {
                    self.step_book_spread(-1);
                } else if self.current_page > 0 {
                    let page = self.current_page - 1;
                    self.goto_page(page);
                }
            }
            ToolbarAction::NextPage => {
                if self.book_mode {
                    self.step_book_spread(1);
                } else if self.current_page + 1 < self.total_pages {
                    let page = self.current_page + 1;
                    self.goto_page(page);
                }
            }
            ToolbarAction::FirstPage => self.goto_page_recorded(0),
            ToolbarAction::LastPage => {
                if self.total_pages > 0 {
                    self.goto_page_recorded(self.total_pages - 1);
                }
            }
            ToolbarAction::SetPage(page) => self.goto_page_recorded(page),
            ToolbarAction::ZoomIn => {
                let zoom = self.zoom + 0.15;
                self.set_zoom(zoom, None);
            }
            ToolbarAction::ZoomOut => {
                let zoom = self.zoom - 0.15;
                self.set_zoom(zoom, None);
            }
            ToolbarAction::ResetZoom => self.set_zoom(1.0, None),
            ToolbarAction::FitWidth => {
                self.fit_current_width();
                self.desired_scroll_offset =
                    Some(egui::vec2(0.0, self.page_top(self.current_page, self.zoom)));
            }
            ToolbarAction::ChangeTheme(theme) => {
                self.page_theme = theme;
                self.config.ui.page_theme = PageTheme::from_reader(theme);
                self.save_config_or_notify();
                self.clear_outline_thumbnails();
                self.invalidate_render_cache();
            }
            ToolbarAction::TogglePreserveImages => {
                if matches!(self.page_theme, ReaderTheme::Sepia) {
                    let next = !self.preserve_images_in_sepia;
                    self.preserve_images_in_sepia = next;
                    self.config.ui.preserve_images_in_sepia = next;
                    self.settings_model.preserve_images_in_sepia = next;
                    self.settings_applied.preserve_images_in_sepia = next;
                } else {
                    let next = !self.preserve_images_in_dark;
                    self.preserve_images_in_dark = next;
                    self.config.ui.preserve_images_in_dark = next;
                    self.settings_model.preserve_images_in_dark = next;
                    self.settings_applied.preserve_images_in_dark = next;
                }
                self.save_config_or_notify();
                self.clear_outline_thumbnails();
                self.invalidate_render_cache();
            }
            ToolbarAction::ToggleFullscreen => self.toggle_fullscreen(ctx),
            ToolbarAction::TogglePresentation => self.toggle_presentation(ctx),
            ToolbarAction::ToggleSplit => self.toggle_split_view(),
            ToolbarAction::ToggleTwoPage => self.toggle_two_page(),
            ToolbarAction::ToggleBookMode => self.toggle_book_mode(),
            ToolbarAction::ToggleBookCover => self.toggle_book_cover(),
            ToolbarAction::ToggleBookFit => self.toggle_book_fit(),
            ToolbarAction::ExportPage => self.export_page_as_image(self.current_page),
            ToolbarAction::CopyPageLink => self.copy_page_link(ctx, self.current_page),
            ToolbarAction::Print => self.open_print_dialog(),
            ToolbarAction::ToggleEditMode => {
                self.edit_mode = !self.edit_mode;
                if self.edit_mode {
                    self.show_content_borders = true;
                    if self.book_mode {
                        self.exit_book_mode();
                    }
                    if self.split.active {
                        self.split.close();
                        self.split.sync_scroll = false;
                    }
                    if self.view_rotation_steps != 0 {
                        self.reset_view_rotation();
                        self.show_toast(woffices_ui::tr(
                            "Vista restablecida a 0° para editar",
                            "View reset to 0° for editing",
                        ));
                    }
                } else {
                    self.edit_tool = EditorTool::Select;
                }
            }
            ToolbarAction::RotateViewCw => self.rotate_view_cw(),
            ToolbarAction::ResetViewRotation => self.reset_view_rotation(),
        }
    }

    /// Rota temporalmente la visualización del lector +90° horarios (`0° → 90° → 180° → 270°`).
    pub(super) fn rotate_view_cw(&mut self) {
        if self.total_pages == 0 {
            return;
        }
        if self.edit_mode {
            self.show_toast(woffices_ui::tr(
                "Sal de Editar para rotar la vista temporalmente",
                "Exit Edit mode to rotate the view temporarily",
            ));
            return;
        }
        let next = (self.view_rotation_steps + 1) % 4;
        self.apply_view_rotation(next);
        let msg = if woffices_ui::is_english() {
            format!("View rotated {}° (temporary)", u16::from(next) * 90)
        } else {
            format!("Vista rotada {}° (temporal)", u16::from(next) * 90)
        };
        self.show_toast(&msg);
    }

    /// Restablece la orientación temporal de vista a `0°`.
    pub(super) fn reset_view_rotation(&mut self) {
        if self.view_rotation_steps == 0 {
            return;
        }
        self.apply_view_rotation(0);
    }

    fn apply_view_rotation(&mut self, steps: u8) {
        let next = steps % 4;
        self.view_rotation_steps = next;
        self.selection = None;
        self.object_selection = None;
        self.object_marquee = None;
        self.open_note_popup = None;
        self.page_sizes = self
            .base_page_sizes
            .iter()
            .copied()
            .map(|size| rotate_page_size(size, next))
            .collect();
        self.row_layout.invalidate();
        self.page_views.clear();
        self.pending.clear();
        self.upload_queue.clear();
        self.bump_generation();
        if self.split.active && self.split.external.is_none() {
            self.split.row_layout.invalidate();
        }
        if self.presentation_mode {
            self.presentation_scroll_y = 0.0;
        } else if self.book_mode {
            self.book_turn = None;
        } else {
            if let Some(size) = self.page_sizes.get(self.current_page) {
                let avail = (self.viewport_width - 56.0).max(160.0);
                if size.x * self.zoom > avail {
                    let fit = (avail / size.x.max(1.0)).clamp(0.25, 4.0);
                    self.zoom = fit;
                }
            }
            self.row_layout
                .ensure(&self.page_sizes, self.total_pages, self.zoom, self.two_page);
            let y = self.page_top(self.current_page, self.zoom);
            self.desired_scroll_offset = Some(egui::vec2(0.0, y));
            self.scroll_spring.stop();
        }
        self.mark_interacted();
    }
}

/// Intercambia ancho y alto cuando la rotación temporal es de 90° o 270°.
pub(super) fn rotate_page_size(size: egui::Vec2, steps: u8) -> egui::Vec2 {
    if steps % 2 == 1 {
        egui::vec2(size.y, size.x)
    } else {
        size
    }
}
