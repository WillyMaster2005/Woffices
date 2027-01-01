//! Apertura de documentos y gestión de pestañas y su persistencia en `config.toml`.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::Instant;

use eframe::egui;
use woffices_import::canonical_path;
use woffices_pdf::RenderRequest;
use woffices_ui::{OutlineState, messages};

use super::{Screen, WofficesApp, pack_range};
use crate::tabs::{Tab, TabPosition, Tabs};

impl WofficesApp {
    pub fn open_file<P: AsRef<Path>>(&mut self, path: P) {
        self.open_file_at(path, None);
    }

    /// Abre un documento y, si se indica `page` (base 0), salta a esa página al cargarse.
    pub fn open_file_at<P: AsRef<Path>>(&mut self, path: P, page: Option<usize>) {
        let path = path.as_ref().to_path_buf();
        if self
            .tabs
            .active()
            .is_some_and(|tab| tab.pinned && tab.path != path)
        {
            self.open_in_new_tab_at(path, page);
            return;
        }
        if self.screen == Screen::Reader {
            self.save_reading_state();
        }
        if self.screen == Screen::Settings {
            self.flush_settings();
        }
        self.remember_position();
        self.tabs.replace_active(Tab::new(path.clone()));
        self.persist_tabs();
        self.load_active(&path, None);
        self.pending_link_page = page;
    }

    /// Limpia el documento anterior y pide abrir el de la pestaña activa.
    ///
    /// El texto, las texturas y la búsqueda se tiran: solo la pestaña activa
    /// tiene documento cargado, así que nada de eso sirve para la siguiente.
    pub(super) fn load_active(&mut self, path: &Path, restore: Option<(usize, f32, f32)>) {
        self.screen = Screen::Reader;
        self.bump_generation();
        self.open_generation += 1;
        self.page_views.clear();
        self.page_color_samples.clear();
        self.page_texts.clear();
        self.page_objects.clear();
        self.page_objects_pending.clear();
        self.open_note_popup = None;
        self.open_note_draft.clear();
        self.document_annotations.clear();
        self.document_annotations_loading = false;
        self.texts_pending.clear();
        self.selection = None;
        self.object_selection = None;
        self.object_marquee = None;
        if let Some(prev_path) = self.current_path.take() {
            let prev_draft = std::mem::take(&mut self.edit_draft);
            self.edit_drafts.store(&prev_path, prev_draft);
            let prev_history = std::mem::take(&mut self.jump_history);
            self.jump_histories.insert(prev_path, prev_history);
        }
        let target_key = path.to_path_buf();
        self.edit_draft = self.edit_drafts.take(&target_key);
        self.jump_history = self.jump_histories.remove(&target_key).unwrap_or_default();
        self.bookmarks.clear();
        self.edit_text = None;
        self.selected_edit_id = None;
        self.selected_edit_ids.clear();
        self.snap_guides.clear();
        self.edit_marquee = None;
        self.overlay_drag = None;
        self.active_text_box = None;
        self.cached_text_blocks.clear();
        self.hovered_block = None;
        self.live_pdf_fonts_loaded_pages.clear();
        self.live_pdf_fonts.clear();
        self.live_pdf_fonts_rev = self.live_pdf_fonts_rev.wrapping_add(1);
        self.live_font_in_flight = false;
        self.live_font_keys_cache.clear();
        self.live_font_keys_cache_stamp = (u64::MAX, u64::MAX);
        self.active_box_approx_font = None;
        self.edit_image_textures.clear();
        self.edit_img_ids_cache.clear();
        self.reset_edit_preview_state();
        self.edit_page_rects.clear();
        self.pending_image_saves.clear();
        self.pending_image_edits.clear();
        self.pending_image_overlap_confirm = None;
        self.image_context_menu = None;
        self.pending_copy = None;
        self.pending_region_export = None;
        self.auto_read_suppressed = false;
        self.text_queue.clear();
        self.context_menu = None;
        self.toast = None;
        self.pending.clear();
        self.upload_queue.clear();
        self.find_due = None;
        self.search_generation.fetch_add(1, Ordering::Relaxed);
        self.visible_range
            .store(pack_range(0, 0), Ordering::Relaxed);
        self.total_pages = 0;
        self.page_sizes.clear();
        self.base_page_sizes.clear();
        self.view_rotation_steps = 0;
        self.outline.clear();
        self.outline_state = OutlineState::default();
        self.clear_outline_thumbnails();
        self.current_page = 0;
        self.page_input = "1".to_string();
        self.scroll_offset = egui::Vec2::ZERO;
        self.prev_scroll_offset = egui::Vec2::ZERO;
        self.desired_scroll_offset = Some(egui::Vec2::ZERO);
        self.scroll_spring.stop();
        self.row_layout.invalidate();
        self.is_loading = true;
        self.error_message = None;
        self.default_zoom_pending = true;
        self.current_path = Some(path.to_path_buf());
        self.page_risk_cache
            .retain(|(cached_path, _), _| cached_path != path);
        self.current_document_id = self
            .records
            .iter()
            .find(|record| record.path == canonical_path(path))
            .map(|record| record.id.clone());
        self.reading_session
            .reset_for(self.current_document_id.clone());
        self.reload_bookmarks();
        self.last_stats_flush = Instant::now();
        // La posición de la pestaña manda; si no hay, la última lectura del
        // catálogo. El ajuste `restore_position` desactiva las dos.
        self.pending_restore = if self.config.reader.restore_position {
            restore.or_else(|| self.saved_position())
        } else {
            None
        };
        self.pending_link_page = None;
        self.find.close();
        self.find_requested = None;
        self.find_hits.clear();

        let _ = self.requests.send(RenderRequest::Open {
            path: path.to_path_buf(),
            generation: self.open_generation,
        });
    }

    /// Guarda la posición de la pestaña activa.
    pub(super) fn remember_position(&mut self) {
        if self.total_pages == 0 {
            return;
        }
        let position = TabPosition {
            page: self.current_page,
            zoom: self.zoom,
            scroll: self.saved_scroll_y(),
        };
        if let Some(tab) = self.tabs.active_mut() {
            tab.position = Some(position);
        }
    }

    /// Guarda `config.toml` y muestra un aviso si falla la escritura en disco.
    pub(in crate::app) fn save_config_or_notify(&mut self) {
        if let Err(error) = crate::config::save(&self.config_file, &self.config) {
            let message = error.to_string();
            self.config_warnings = Some(message.clone());
            self.show_toast(message);
        }
    }

    /// Guarda la lista de pestañas (y cuáles están fijadas) en `config.toml`.
    pub(super) fn persist_tabs(&mut self) {
        self.config.reader.open_tabs = self.tabs.paths();
        self.config.reader.pinned_tabs = self.tabs.pinned_paths();
        self.config.reader.active_tab = self.tabs.active_index();
        self.save_config_or_notify();
    }

    /// Recupera las pestañas guardadas que aún existen en disco.
    ///
    /// No abre ningún documento: el arranque sigue en la biblioteca y la
    /// pestaña activa se abre al cambiar a ella.
    pub(super) fn restore_tabs(&mut self) {
        let paths: Vec<PathBuf> = self
            .config
            .reader
            .open_tabs
            .iter()
            .filter(|path| path.is_file())
            .cloned()
            .collect();
        if paths.is_empty() {
            return;
        }
        let desired_active = self
            .config
            .reader
            .open_tabs
            .get(self.config.reader.active_tab)
            .cloned();
        let pins: Vec<PathBuf> = self
            .config
            .reader
            .pinned_tabs
            .iter()
            .filter(|path| path.is_file())
            .cloned()
            .collect();
        self.tabs = Tabs::from_paths_with_pins(paths, &pins);
        let active = desired_active
            .and_then(|path| self.tabs.paths().iter().position(|open| *open == path))
            .unwrap_or_else(|| self.config.reader.active_tab.min(self.tabs.len() - 1));
        self.tabs.set_active(active);
    }

    /// Vuelve al lector. Si la pestaña activa aún no se cargó (arranque en
    /// biblioteca), la abre; si ya está cargada, solo cambia de pantalla.
    pub(super) fn continue_reading(&mut self) {
        let Some(tab) = self.tabs.active() else {
            return;
        };
        let path = tab.path.clone();
        let already_loaded = self.current_path.as_ref() == Some(&path) && self.total_pages > 0;
        if already_loaded {
            self.go_to(Screen::Reader);
            return;
        }

        let restore = tab.position.map(|pos| (pos.page, pos.zoom, pos.scroll));
        self.load_active(&path, restore);
    }

    /// Cambia de pestaña: guarda la posición actual, limpia el lienzo y abre
    /// el documento de la pestaña destino.
    pub(super) fn switch_to_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        if index == self.tabs.active_index() {
            if self.screen != Screen::Reader {
                if self.screen == Screen::Settings {
                    self.flush_settings();
                }
                self.continue_reading();
            }
            return;
        }
        self.save_reading_state();
        self.remember_position();
        if !self.tabs.set_active(index) {
            return;
        }
        let Some(tab) = self.tabs.active() else {
            return;
        };
        let path = tab.path.clone();
        let restore = tab.position.map(|pos| (pos.page, pos.zoom, pos.scroll));
        self.persist_tabs();
        self.load_active(&path, restore);
    }

    /// Cierra la pestaña activa (`Ctrl+W`); protege las pestañas fijadas y pide
    /// confirmación si hay cambios sin guardar.
    pub(super) fn close_active_tab(&mut self) {
        let Some(active) = self.tabs.active() else {
            return;
        };
        if active.pinned {
            self.show_toast(woffices_ui::tr(
                "Pestaña fijada: desfíjala desde el menú contextual para cerrarla.",
                "Pinned tab: unpin it from the context menu to close it.",
            ));
            return;
        }
        if self.edit_draft.is_dirty() {
            self.pending_close_tab = Some(self.tabs.active_index());
            return;
        }
        self.force_close_tab(self.tabs.active_index());
    }

    /// Fija o desfija la pestaña indicada y guarda el cambio en `config.toml`.
    pub(super) fn toggle_pin_tab(&mut self, index: usize) {
        if self.tabs.toggle_pin(index).is_some() {
            self.persist_tabs();
        }
    }

    /// Fija o desfija la pestaña activa.
    pub(super) fn toggle_pin_active_tab(&mut self) {
        if !self.tabs.is_empty() {
            self.toggle_pin_tab(self.tabs.active_index());
        }
    }

    pub(super) fn force_close_tab(&mut self, index: usize) {
        if self.tabs.is_empty() {
            return;
        }
        if index != self.tabs.active_index() {
            let closed_path = self.tabs.items().get(index).map(|tab| tab.path.clone());
            if self.tabs.close(index).is_some() {
                if let Some(path) = closed_path.as_ref() {
                    self.edit_drafts.remove(path);
                    self.jump_histories.remove(path);
                }
                self.clear_stale_max_tabs_error();
                self.persist_tabs();
            }
            return;
        }
        self.save_reading_state();
        self.remember_position();
        if let Some(path) = self.current_path.as_ref() {
            self.edit_drafts.remove(path);
            self.jump_histories.remove(path);
        }
        if self.tabs.close(index).is_none() {
            self.open_generation += 1;
            self.is_loading = false;
            self.screen = Screen::Library;
            self.current_path = None;
            self.current_document_id = None;
            self.jump_history.clear();
            self.bookmarks.clear();
            self.total_pages = 0;
            self.page_views.clear();
            self.page_color_samples.clear();
            self.clear_outline_thumbnails();
            self.page_texts.clear();
            self.page_objects.clear();
            self.page_objects_pending.clear();
            self.open_note_popup = None;
            self.open_note_draft.clear();
            self.document_annotations.clear();
            self.document_annotations_loading = false;
            self.selection = None;
            self.object_selection = None;
            self.object_marquee = None;
            self.edit_draft.clear();
            self.edit_text = None;
            self.selected_edit_id = None;
            self.selected_edit_ids.clear();
            self.snap_guides.clear();
            self.edit_marquee = None;
            self.overlay_drag = None;
            self.active_text_box = None;
            self.cached_text_blocks.clear();
            self.hovered_block = None;
            self.edit_image_textures.clear();
            self.reset_edit_preview_state();
            self.edit_page_rects.clear();
            self.pending_image_edits.clear();
            self.pending_image_overlap_confirm = None;
            self.image_context_menu = None;
            self.refresh_library();
            self.clear_stale_max_tabs_error();
            self.persist_tabs();
            return;
        }
        let Some(tab) = self.tabs.active() else {
            return;
        };
        let path = tab.path.clone();
        let restore = tab.position.map(|pos| (pos.page, pos.zoom, pos.scroll));
        self.persist_tabs();
        self.load_active(&path, restore);
    }

    /// Pasa a la pestaña siguiente; con una sola no hace nada.
    pub(super) fn next_tab(&mut self) {
        if self.tabs.len() < 2 {
            return;
        }
        let next = (self.tabs.active_index() + 1) % self.tabs.len();
        self.switch_to_tab(next);
    }

    pub fn open_file_dialog(&mut self) {
        let file = rfd::FileDialog::new()
            .add_filter(messages::PDF_FILTER, &["pdf"])
            .set_title(messages::SELECT_PDF_TITLE)
            .pick_file();

        if let Some(path) = file {
            self.open_file(path);
        }
    }

    /// Abre un documento en una pestaña nueva y la activa.
    ///
    /// Si el documento ya está abierto, solo se activa su pestaña.
    /// Devuelve `false` si se alcanzó el máximo de pestañas y avisa en la
    /// pantalla activa (`library_error` en Biblioteca/Búsqueda, toast en las demás).
    pub fn open_in_new_tab<P: AsRef<Path>>(&mut self, path: P) -> bool {
        self.open_in_new_tab_at(path, None)
    }

    /// Abre un documento en una pestaña nueva (o activa su pestaña si ya está abierta)
    /// y, cuando se indica `page` (base 0), salta a esa página exacta.
    pub fn open_in_new_tab_at<P: AsRef<Path>>(&mut self, path: P, page: Option<usize>) -> bool {
        let path = path.as_ref().to_path_buf();
        if let Some(index) = self.tabs.paths().iter().position(|open| *open == path) {
            if index == self.tabs.active_index()
                && self.current_path.as_deref() != Some(path.as_path())
            {
                let restore = self
                    .tabs
                    .active()
                    .and_then(|tab| tab.position.map(|pos| (pos.page, pos.zoom, pos.scroll)));
                self.load_active(&path, restore);
                self.pending_link_page = page;
                return true;
            }
            if index == self.tabs.active_index() && self.total_pages > 0 {
                self.screen = Screen::Reader;
                if let Some(target_page) = page {
                    let target = target_page.min(self.total_pages - 1);
                    self.goto_page_recorded(target);
                }
                return true;
            }
            self.switch_to_tab(index);
            if page.is_some() {
                self.pending_link_page = page;
            }
            return true;
        }
        if self.tabs.len() >= crate::tabs::MAX_TABS {
            self.notify_max_tabs_reached();
            return false;
        }
        if self.screen == Screen::Reader {
            self.save_reading_state();
        }
        if self.screen == Screen::Settings {
            self.flush_settings();
        }
        self.remember_position();
        if self.tabs.push(Tab::new(path.clone())).is_none() {
            self.notify_max_tabs_reached();
            return false;
        }
        self.clear_stale_max_tabs_error();
        self.persist_tabs();
        self.load_active(&path, None);
        self.pending_link_page = page;
        true
    }

    fn notify_max_tabs_reached(&mut self) {
        let msg = messages::max_tabs_reached(crate::tabs::MAX_TABS);
        if matches!(self.screen, Screen::Library | Screen::Search) {
            self.library_error = Some(msg);
        } else {
            self.show_toast(msg);
        }
    }

    fn clear_stale_max_tabs_error(&mut self) {
        let max_msg = messages::max_tabs_reached(crate::tabs::MAX_TABS);
        if self.library_error.as_deref() == Some(max_msg.as_str()) {
            self.library_error = None;
        }
    }

    /// Reabre la última pestaña cerrada en esta sesión (`Ctrl+Shift+T`).
    pub(super) fn reopen_closed_tab(&mut self) {
        if !self.tabs.can_reopen_closed() {
            return;
        }
        if self.tabs.len() >= crate::tabs::MAX_TABS {
            self.notify_max_tabs_reached();
            return;
        }
        while let Some(tab) = self.tabs.take_last_closed() {
            if !tab.path.is_file() {
                continue;
            }
            if let Some(index) = self.tabs.paths().iter().position(|open| *open == tab.path) {
                self.switch_to_tab(index);
                return;
            }
            if self.screen == Screen::Reader {
                self.save_reading_state();
            }
            if self.screen == Screen::Settings {
                self.flush_settings();
            }
            self.remember_position();
            let path = tab.path.clone();
            let restore = tab.position.map(|pos| (pos.page, pos.zoom, pos.scroll));
            if self.tabs.push(tab).is_some() {
                self.clear_stale_max_tabs_error();
                self.persist_tabs();
                self.load_active(&path, restore);
            }
            return;
        }
    }

    /// Reordena una pestaña por arrastre horizontal en la barra superior.
    pub(super) fn reorder_tab(&mut self, from: usize, to: usize) {
        if self.tabs.move_tab(from, to) {
            self.persist_tabs();
        }
    }

    /// Cierra todas las pestañas no fijadas, salvo si la activa tiene cambios sin guardar.
    pub(super) fn close_all_tabs(&mut self) {
        if self.tabs.is_empty() {
            return;
        }
        let has_unpinned = self.tabs.items().iter().any(|tab| !tab.pinned);
        if !has_unpinned {
            self.show_toast(woffices_ui::tr(
                "Todas las pestañas abiertas están fijadas.",
                "All open tabs are pinned.",
            ));
            return;
        }
        let active_is_unpinned = self.tabs.active().is_some_and(|tab| !tab.pinned);
        if active_is_unpinned && self.edit_draft.is_dirty() {
            self.show_toast(woffices_ui::tr(
                "Guarda o descarta los cambios de la pestaña activa antes de cerrar.",
                "Save or discard changes in the active tab before closing.",
            ));
            return;
        }
        let mut idx = self.tabs.len();
        while idx > 0 {
            idx -= 1;
            if self.tabs.items().get(idx).is_some_and(|tab| !tab.pinned) {
                if let Some(path) = self.tabs.items().get(idx).map(|tab| tab.path.clone()) {
                    self.edit_drafts.remove(&path);
                    self.jump_histories.remove(&path);
                }
                self.force_close_tab(idx);
            }
        }
    }

    /// Pide un PDF y lo abre en una pestaña nueva.
    pub(super) fn open_in_new_tab_dialog(&mut self) {
        let file = rfd::FileDialog::new()
            .add_filter(messages::PDF_FILTER, &["pdf"])
            .set_title(messages::OPEN_TAB_TITLE)
            .pick_file();
        if let Some(path) = file {
            self.open_in_new_tab(path);
        }
    }

    /// Cierra explícitamente una pestaña concreta de la barra (incluye fijadas).
    pub(super) fn close_tab_at(&mut self, index: usize) {
        if index == self.tabs.active_index() && self.edit_draft.is_dirty() {
            self.pending_close_tab = Some(index);
            return;
        }
        self.force_close_tab(index);
    }

    /// Cierra todas las pestañas no fijadas salvo la indicada.
    pub(super) fn close_other_tabs(&mut self, keep_index: usize) {
        if keep_index >= self.tabs.len() || self.tabs.len() <= 1 {
            return;
        }
        let keep_path = self.tabs.items().get(keep_index).map(|t| t.path.clone());
        if keep_index != self.tabs.active_index() {
            self.switch_to_tab(keep_index);
        }
        let mut idx = self.tabs.len();
        while idx > 0 {
            idx -= 1;
            let should_close = self
                .tabs
                .items()
                .get(idx)
                .is_some_and(|tab| !tab.pinned && Some(&tab.path) != keep_path.as_ref());
            if should_close {
                self.force_close_tab(idx);
            }
        }
    }

    /// Lista de documentos recientes aún no abiertos en pestañas (para el menú `+`).
    pub(super) fn recent_tab_entries(&self) -> Vec<(String, String)> {
        let mut recent_docs: Vec<&woffices_ui::LibraryDocument> = self
            .all_documents
            .iter()
            .filter(|doc| {
                !self.tabs.items().iter().any(|tab| {
                    tab.path
                        .display()
                        .to_string()
                        .eq_ignore_ascii_case(&doc.path)
                })
            })
            .collect();
        recent_docs.sort_by(|a, b| {
            b.last_opened_at
                .is_some()
                .cmp(&a.last_opened_at.is_some())
                .then_with(|| b.last_opened_at.cmp(&a.last_opened_at))
                .then_with(|| b.added_at.cmp(&a.added_at))
        });
        recent_docs
            .iter()
            .take(5)
            .map(|doc| (doc.title.clone(), doc.path.clone()))
            .collect()
    }

    /// Ejecuta una acción proveniente de la barra superior de pestañas.
    pub(super) fn handle_tab_action(
        &mut self,
        ctx: &egui::Context,
        action: woffices_ui::TabAction,
    ) {
        use woffices_ui::TabAction;
        match action {
            TabAction::Select(index) => self.switch_to_tab(index),
            TabAction::Close(index) => self.close_tab_at(index),
            TabAction::CloseOthers(index) => self.close_other_tabs(index),
            TabAction::CloseAll => self.close_all_tabs(),
            TabAction::TogglePin(index) => self.toggle_pin_tab(index),
            TabAction::SaveStudySession => self.overlays.study_sessions.open_for_save(),
            TabAction::OpenStudySessions => self.overlays.study_sessions.open_manager(),
            TabAction::Reorder { from, to } => self.reorder_tab(from, to),
            TabAction::ReopenClosedTab => self.reopen_closed_tab(),
            TabAction::Reveal(index) => self.reveal_tab_at(index),
            TabAction::OpenInSplit(index) => {
                if let Some(tab) = self.tabs.items().get(index) {
                    let path = tab.path.clone();
                    self.open_path_in_split(path, None);
                }
            }
            TabAction::OpenFile => self.open_in_new_tab_dialog(),
            TabAction::OpenRecent(index) => {
                if let Some((_, path)) = self.recent_tab_entries().get(index) {
                    self.open_in_new_tab(path.clone());
                }
            }
            TabAction::GoLibrary => self.leave_screen(),
            TabAction::OpenSearch => {
                self.go_to(Screen::Search);
                self.focus_search = true;
            }
            TabAction::OpenPalette => {
                self.overlays.open_palette();
                ctx.memory_mut(|memory| {
                    memory.request_focus(egui::Id::new(woffices_ui::PALETTE_INPUT_ID));
                });
            }
            TabAction::ImportFolder => self.import_folder(),
            TabAction::ReconcileLibrary => self.start_reconcile(),
            TabAction::ToggleIngestPaused => {
                self.set_ingest_paused(!self.config.ingest.paused);
            }
            TabAction::OpenSettings => self.open_settings(),
            TabAction::ShowShortcuts => self.overlays.show_shortcuts = true,
        }
    }

    /// Abre el Explorador de Windows seleccionando el archivo de la pestaña.
    pub(super) fn reveal_tab_at(&mut self, index: usize) {
        let Some(path) = self.tabs.items().get(index).map(|tab| tab.path.clone()) else {
            return;
        };
        self.library_error = crate::platform::reveal_in_explorer(&path)
            .err()
            .map(|e| e.to_string());
    }
}
