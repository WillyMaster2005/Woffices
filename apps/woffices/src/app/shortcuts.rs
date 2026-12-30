//! Atajos de teclado de biblioteca/lector, barra de herramientas y pantalla completa.

use std::time::{Duration, Instant};

use eframe::egui::{self, Vec2};
use woffices_core::ReaderTheme;
use woffices_ui::reader::{OMEGA_NAV, PAGE_INPUT_ID, SPREAD_GAP, ToolbarAction};
use woffices_ui::{LibraryMode, Theme};

use super::library_helpers::{LibraryShortcut, library_shortcut};
use super::{ARROW_SCROLL_STEP, SavedWindowState, Screen, WofficesApp};
use crate::config::PageTheme;
use crate::editor::EditorTool;

impl WofficesApp {
    pub(super) fn handle_library_shortcuts(&mut self, ctx: &egui::Context) {
        // La paleta y el diálogo consumen sus propias teclas.
        if self.overlays.any_open() {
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
                    modifiers,
                    ..
                } = event
                    && let Some(action) = library_shortcut(*key, *modifiers, editing)
                {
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
                LibraryShortcut::ShowDetails => {
                    if self.library_view.selection.is_empty()
                        && let Some(id) = self.library_view.hovered.clone()
                    {
                        self.library_view.selection.push(id);
                    }
                }
                // «Esc» cierra los detalles; sin panel abierto no hace nada.
                LibraryShortcut::CloseDetails => self.library_view.selection.clear(),
                LibraryShortcut::SelectAll => {
                    self.library_view.selection =
                        self.visible.iter().map(|doc| doc.id.clone()).collect();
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
        let mut open_print = false;
        let mut history_back = false;
        let mut history_forward = false;
        let mut toggle_bookmark = false;

        ctx.input(|input| {
            if self.total_pages == 0 {
                return;
            }

            if input.modifiers.ctrl && input.raw_scroll_delta.y != 0.0 {
                let delta = input.raw_scroll_delta.y.clamp(-300.0, 300.0);
                let next = self.zoom * (delta * 0.0015).exp();
                let anchor = input.pointer.hover_pos();
                self.set_zoom(next, anchor);
                consume_wheel = true;
            }

            if input.modifiers.ctrl
                && (input.key_pressed(egui::Key::Plus) || input.key_pressed(egui::Key::Equals))
            {
                let zoom = self.zoom + 0.15;
                self.set_zoom(zoom, None);
            }
            if input.modifiers.ctrl && input.key_pressed(egui::Key::Minus) {
                let zoom = self.zoom - 0.15;
                self.set_zoom(zoom, None);
            }
            if input.modifiers.ctrl && input.key_pressed(egui::Key::Num0) {
                self.set_zoom(1.0, None);
            }

            if editing_page || editing_text {
                return;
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

            if input.key_pressed(egui::Key::Space) {
                let base_y = self.scroll_spring.target().unwrap_or(self.scroll_offset).y;
                let direction = if input.modifiers.shift { -1.0 } else { 1.0 };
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

            if input.key_pressed(egui::Key::ArrowDown) && !input.modifiers.ctrl {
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
            if input.key_pressed(egui::Key::ArrowUp) && !input.modifiers.ctrl {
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

            if !input.modifiers.alt
                && (input.key_pressed(egui::Key::ArrowRight)
                    || input.key_pressed(egui::Key::PageDown))
                && self.current_page + 1 < self.total_pages
            {
                let page = self.current_page + 1;
                self.goto_page(page);
            }
            if !input.modifiers.alt
                && (input.key_pressed(egui::Key::ArrowLeft) || input.key_pressed(egui::Key::PageUp))
                && self.current_page > 0
            {
                let page = self.current_page - 1;
                self.goto_page(page);
            }
            if input.key_pressed(egui::Key::Home) && self.current_page > 0 {
                self.goto_page_recorded(0);
            }
            if input.key_pressed(egui::Key::End) && self.current_page + 1 < self.total_pages {
                let page = self.total_pages - 1;
                self.goto_page_recorded(page);
            }
        });

        if select_all {
            self.select_all_text();
        }
        if copy_selection {
            self.copy_selection(ctx);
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
        self.two_page = !self.two_page;
        let anchor_page = self.current_page;
        self.fit_current_width();
        self.desired_scroll_offset = Some(egui::vec2(0.0, self.page_top(anchor_page, self.zoom)));
        self.mark_interacted();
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
        self.last_fullscreen_toggle = Some(Instant::now());
        self.hud_last_active = Instant::now();

        if !self.fullscreen {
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
                ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(false));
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
            ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(true));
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

    pub(super) fn reader_hud_opacity(&mut self, ctx: &egui::Context, has_document: bool) -> f32 {
        if !has_document {
            return 0.0;
        }
        let page_focused =
            ctx.memory(|memory| memory.focused() == Some(egui::Id::new(PAGE_INPUT_ID)));
        let pointer_active = ctx.input(|input| {
            input.pointer.delta().length_sq() > 0.5
                || input.pointer.any_down()
                || input.pointer.hover_pos().is_some_and(|pos| {
                    pos.y >= self.canvas_rect.bottom() - 84.0 && self.canvas_rect.contains(pos)
                })
        });
        if page_focused || pointer_active || self.find.open {
            self.hud_last_active = Instant::now();
        }
        let timeout = if self.fullscreen {
            Duration::from_millis(2400)
        } else {
            Duration::from_millis(3800)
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
                ctx.request_repaint();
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
                self.screen = Screen::Library;
                self.refresh_library();
            }
            ToolbarAction::HistoryBack => self.history_back(),
            ToolbarAction::HistoryForward => self.history_forward(),
            ToolbarAction::ToggleBookmark => self.toggle_bookmark_on_current_page(),
            ToolbarAction::ToggleSidebar => self.sidebar_open = !self.sidebar_open,
            ToolbarAction::ToggleFind => self.toggle_find(),
            ToolbarAction::PrevPage => {
                if self.current_page > 0 {
                    let page = self.current_page - 1;
                    self.goto_page(page);
                }
            }
            ToolbarAction::NextPage => {
                if self.current_page + 1 < self.total_pages {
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
            ToolbarAction::ToggleTwoPage => self.toggle_two_page(),
            ToolbarAction::ExportPage => self.export_page_as_image(self.current_page),
            ToolbarAction::Print => self.open_print_dialog(),
            ToolbarAction::ToggleEditMode => {
                self.edit_mode = !self.edit_mode;
                if !self.edit_mode {
                    self.edit_tool = EditorTool::Select;
                }
            }
        }
    }
}
