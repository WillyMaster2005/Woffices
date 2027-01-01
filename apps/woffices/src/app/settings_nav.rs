//! Ajustes en vivo, navegación entre pantallas, onboarding, fuentes y paleta de comandos.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui;
use woffices_core::{DocumentScope, ReaderTheme};
use woffices_import::ScanOptions;
use woffices_ui::{
    OnboardingStats, OnboardingStep, PaletteAction, SearchScope, SettingsSection, ToolbarAction,
    messages,
};

use super::editor_ui;
use super::library_helpers::{
    ImportEvent, ImportSummary, Worker, density_from_preference, import_into,
    language_from_preference, ocr_engine_from_ui_preference, resolve_locale, resolve_ui_surface,
    settings_from_config, start_view_from_preference, suggested_folders, ui_font_from_preference,
    ui_theme_from_preference, ui_theme_preference, zoom_mode,
};
use super::{Screen, WofficesApp};
use crate::config::{Accent, Density, PageTheme, UiTheme};

impl WofficesApp {
    /// Copia el modelo de Ajustes a `config.toml` y aplica lo que ya está vivo.
    pub(super) fn save_settings(&mut self) {
        let roots: Vec<PathBuf> = self
            .settings_model
            .roots
            .iter()
            .map(|root| root.trim())
            .filter(|root| !root.is_empty())
            .map(PathBuf::from)
            .collect();
        let roots_changed = roots != self.config.library.roots;

        let exclude: Vec<String> = self
            .settings_model
            .exclude_patterns
            .iter()
            .map(|pattern| pattern.trim())
            .filter(|pattern| !pattern.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        let exclude_changed = exclude != self.config.library.exclude;

        let was_paused = self.config.ingest.paused;
        self.config.ui.page_theme = PageTheme::from_reader(self.settings_model.page_theme);
        self.config.ui.preserve_images_in_dark = self.settings_model.preserve_images_in_dark;
        self.config.ui.preserve_images_in_sepia = self.settings_model.preserve_images_in_sepia;
        self.config.ui.theme = ui_theme_from_preference(self.settings_model.ui_theme);
        self.config.ui.font = ui_font_from_preference(self.settings_model.ui_font);
        self.config.ui.language = language_from_preference(self.settings_model.language);
        self.config.ui.accent = Accent::from_preset(self.settings_model.accent);
        self.config.ui.density = density_from_preference(self.settings_model.density);
        self.config.ui.start_view = start_view_from_preference(self.settings_model.start_view);
        self.config.reader.default_zoom = zoom_mode(self.settings_model.zoom);
        self.config.library.scan_on_startup = self.settings_model.scan_on_startup;
        self.config.ingest.watch = self.settings_model.watch_folders;
        self.config.ingest.paused = self.settings_model.ingest_paused;
        self.config.ingest.notify_new_pdfs = self.settings_model.notify_new_pdfs;
        self.config.library.rescan_interval_minutes = self.settings_model.rescan_minutes;
        self.config.ui.reduce_motion = self.settings_model.reduce_motion;
        let prev_tess = self.config.ocr.tesseract_path.clone();
        self.config.ocr.engine = ocr_engine_from_ui_preference(self.settings_model.ocr_engine);
        self.config.ocr.language = self.settings_model.ocr_language.trim().to_owned();
        let tess_trimmed = self.settings_model.ocr_tesseract_path.trim();
        self.config.ocr.tesseract_path =
            (!tess_trimmed.is_empty()).then(|| PathBuf::from(tess_trimmed));
        self.config.ocr.dpi = woffices_core::clamp_ocr_dpi(self.settings_model.ocr_dpi);
        self.config.ocr.auto_queue_scanned = self.settings_model.ocr_auto_queue;
        self.config.library.roots = roots;
        self.config.library.exclude = exclude;
        if self.config.ocr.tesseract_path != prev_tess {
            self.ocr_scheduler.refresh_capabilities(&self.config.ocr);
            self.sync_ocr_ui_state();
        }

        match crate::config::save(&self.config_file, &self.config) {
            Ok(()) => self.settings.notice = None,
            Err(error) => self.settings.notice = Some(error.to_string()),
        }
        self.apply_config_live();
        if was_paused && !self.config.ingest.paused {
            self.probe_unresolved();
            if self.watch_pending {
                self.watch_pending = false;
                self.start_reconcile();
            }
        }
        // Añadir una carpeta o cambiar exclusiones debe reflejarse sin obligar a pulsar «Reconciliar».
        if !self.config.ingest.paused && (roots_changed || exclude_changed) {
            self.start_reconcile();
        }
        self.settings_applied = self.settings_model.clone();
        self.settings_changed_at = None;
    }

    /// Guarda sin esperar al debounce; se usa al salir o al cerrar la ventana.
    pub(super) fn flush_settings(&mut self) {
        if self.settings_model != self.settings_applied {
            self.save_settings();
        }
    }

    /// Refleja en el estado vivo lo que acaba de cambiar en la configuración.
    pub(super) const fn preserve_images_for_theme(&self, theme: ReaderTheme) -> bool {
        match theme {
            ReaderTheme::Light => false,
            ReaderTheme::DarkSoft | ReaderTheme::DarkInverted => self.preserve_images_in_dark,
            ReaderTheme::Sepia => self.preserve_images_in_sepia,
        }
    }

    pub(super) fn apply_config_live(&mut self) {
        let next_theme = self.config.ui.page_theme.reader_theme();
        let next_preserve_dark = self.config.ui.preserve_images_in_dark;
        let next_preserve_sepia = self.config.ui.preserve_images_in_sepia;
        if next_theme != self.page_theme
            || next_preserve_dark != self.preserve_images_in_dark
            || next_preserve_sepia != self.preserve_images_in_sepia
        {
            self.page_theme = next_theme;
            self.preserve_images_in_dark = next_preserve_dark;
            self.preserve_images_in_sepia = next_preserve_sepia;
            self.clear_outline_thumbnails();
            self.invalidate_render_cache();
        }
        let (light, warm_dark) = resolve_ui_surface(self.config.ui.theme);
        woffices_ui::Theme::set_light_mode(light);
        woffices_ui::Theme::set_warm_dark(warm_dark);
        woffices_ui::set_locale(resolve_locale(self.config.ui.language));
        woffices_ui::Theme::set_accent_preset(self.config.ui.accent.accent_preset());
        woffices_ui::Theme::set_compact_density(matches!(self.config.ui.density, Density::Compact));
        woffices_ui::Theme::set_reduce_motion(self.config.ui.reduce_motion);
        self.library_view.ingest_paused = self.config.ingest.paused;
        self.library_view.ui_theme = ui_theme_preference(self.config.ui.theme);
        self.library_roots.clone_from(&self.config.library.roots);
        self.scan_options = ScanOptions {
            follow_symlinks: self.config.library.follow_symlinks,
            exclude: self.config.library.exclude.clone(),
            ..ScanOptions::default()
        };
        self.rescan_interval = (self.config.library.rescan_interval_minutes > 0).then(|| {
            Duration::from_secs(u64::from(self.config.library.rescan_interval_minutes) * 60)
        });
    }

    /// Abre los ajustes con el modelo sincronizado con la configuración.
    pub(super) fn open_deep_search(&mut self, query: &str) {
        let trimmed = query.trim();
        if !trimmed.is_empty() {
            self.search_view.query = trimmed.to_owned();
            self.search_view.scope = SearchScope::All;
            self.search_view.active = 0;
            self.remember_search_query();
        }
        self.go_to(Screen::Search);
        self.focus_search = true;
    }

    pub(super) fn open_settings(&mut self) {
        self.open_settings_at(SettingsSection::default());
    }

    pub(super) fn open_settings_at(&mut self, section: SettingsSection) {
        if let Some(cache) = self.thumb_cache.as_ref() {
            cache.request_stats();
        }
        // Si ya está abierta, solo cambia de sección sin pisar lo recién editado.
        if self.screen == Screen::Settings {
            self.settings.section = section;
            return;
        }
        self.settings_model = settings_from_config(&self.config);
        self.settings_applied = self.settings_model.clone();
        self.settings_changed_at = None;
        self.settings.section = section;
        self.settings.association = crate::platform::pdf_association_status().into();
        self.go_to(Screen::Settings);
    }

    /// Sale del lector hacia la biblioteca liberando texturas pesadas y
    /// refrescando el catálogo solo si hubo cambios pendientes.
    pub(super) fn exit_reader_to_library(&mut self) {
        self.screen = Screen::Library;
        self.book_mode = false;
        self.book_turn = None;
        self.last_book_wheel = None;
        // La rotación es temporal de sesión: al volver a Biblioteca se restablece a 0°.
        self.reset_view_rotation();
        self.release_inactive_reader_caches();
        if self.library_dirty {
            self.refresh_library();
        }
    }

    /// Cambia de pantalla guardando antes los ajustes pendientes.
    pub(super) fn go_to(&mut self, screen: Screen) {
        if self.screen == Screen::Settings && screen != Screen::Settings {
            self.flush_settings();
        }
        if self.screen == Screen::Reader && screen == Screen::Library {
            self.exit_reader_to_library();
            return;
        }
        self.screen = screen;
    }

    /// Deja la pantalla actual; los ajustes se guardan antes de salir.
    pub(super) fn leave_screen(&mut self) {
        self.find.close();
        match self.screen {
            Screen::Settings => {
                self.flush_settings();
                self.screen = Screen::Library;
            }
            Screen::Reader => {
                self.exit_reader_to_library();
            }
            Screen::Search | Screen::Onboarding => self.screen = Screen::Library,
            Screen::Library => {}
        }
    }

    /// Cierra el recorrido con las cifras reales que ya tiene el catálogo.
    pub(super) fn finish_onboarding(&mut self) {
        self.onboarding.stats = OnboardingStats {
            documents: self.counts.all,
            pages: self.counts.pages,
            bytes: self.counts.size,
        };
        self.onboarding.step = OnboardingStep::Ready;
        self.onboarding.scanning = false;
        self.onboarding.error = None;
    }

    /// Importa varias carpetas en un solo hilo y avisa al terminar.
    pub(super) fn start_import_folders(&mut self, folders: Vec<PathBuf>) {
        if self.worker != Worker::Idle || folders.is_empty() {
            return;
        }
        let Some(catalog) = self.catalog.as_ref().map(Arc::clone) else {
            self.onboarding.error = Some(messages::CATALOG_UNAVAILABLE.to_owned());
            return;
        };

        let sender = self.import_sender.clone();
        let spawned = std::thread::Builder::new()
            .name("woffices-import".to_owned())
            .spawn(move || {
                let mut total = ImportSummary::default();
                let outcome = folders.into_iter().try_for_each(|folder| {
                    let summary = import_into(&catalog, &folder)?;
                    total.added += summary.added;
                    total.updated += summary.updated;
                    total.duplicates += summary.duplicates;
                    total.unchanged += summary.unchanged;
                    Ok::<(), super::library_helpers::LibraryTaskError>(())
                });
                let result = outcome.map(|()| total);
                let _ = sender.send(ImportEvent::Imported(result));
            });

        match spawned {
            Ok(_handle) => {
                self.worker = Worker::Importing;
                self.import_status = Some(messages::INDEXING_FOLDERS.to_owned());
            }
            Err(error) => {
                self.onboarding.error = Some(messages::import_start_failed(error));
            }
        }
    }

    pub(super) fn apply_ui_font(&mut self, ctx: &egui::Context, font: crate::config::UiFont) {
        if font != self.last_ui_font {
            self.last_ui_font = font;
            self.reinstall_fonts_with_live_pdf(ctx);
        }
    }

    pub(in crate::app) fn reinstall_fonts_with_live_pdf(&self, ctx: &egui::Context) {
        let extra: Vec<(String, Vec<u8>)> = self
            .live_pdf_fonts
            .values()
            .map(|entry| (entry.family_key.clone(), entry.ttf_bytes.clone()))
            .collect();
        let mut definitions = crate::fonts::load_for_with_live_pdf_fonts(self.last_ui_font, &extra);
        woffices_ui::icons::install(&mut definitions);
        woffices_ui::Theme::install_fonts(ctx, definitions);
    }

    pub(super) fn set_ui_theme(&mut self, ctx: &egui::Context, ui_theme: UiTheme) {
        let (light, warm_dark) = resolve_ui_surface(ui_theme);
        woffices_ui::Theme::set_light_mode(light);
        woffices_ui::Theme::set_warm_dark(warm_dark);
        woffices_ui::Theme::apply(ctx);
        // La preferencia sobrevive al cierre, como el resto de ajustes.
        self.config.ui.theme = ui_theme;
        let pref = ui_theme_preference(ui_theme);
        self.settings_model.ui_theme = pref;
        self.settings_applied.ui_theme = pref;
        self.library_view.ui_theme = pref;
        if let Err(error) = crate::config::save(&self.config_file, &self.config) {
            self.library_error = Some(error.to_string());
        }
    }

    pub(super) fn handle_palette_action(&mut self, ctx: &egui::Context, action: PaletteAction) {
        match action {
            PaletteAction::Import => self.import_folder(),
            PaletteAction::Search => {
                self.go_to(Screen::Search);
                self.focus_search = true;
            }
            PaletteAction::Library => self.go_to(Screen::Library),
            PaletteAction::Recent => {
                self.library_view.filter = DocumentScope::Recent;
                self.go_to(Screen::Library);
            }
            PaletteAction::Favorites => {
                self.library_view.filter = DocumentScope::Favorites;
                self.go_to(Screen::Library);
            }
            PaletteAction::Settings => self.open_settings(),
            PaletteAction::Onboarding => {
                if self.onboarding.folders.is_empty() {
                    self.onboarding.folders = suggested_folders();
                }
                self.onboarding.step = OnboardingStep::Folders;
                self.go_to(Screen::Onboarding);
            }
            PaletteAction::Reconcile => self.start_reconcile(),
            PaletteAction::ToggleIngestPaused => self.set_ingest_paused(!self.config.ingest.paused),
            PaletteAction::Shortcuts => self.overlays.show_shortcuts = true,
            PaletteAction::SetUiTheme(pref) => {
                self.set_ui_theme(ctx, ui_theme_from_preference(pref));
            }
            PaletteAction::SetPageTheme(theme) => {
                self.handle_toolbar_action(ctx, ToolbarAction::ChangeTheme(theme));
            }
            PaletteAction::ToggleFullscreen => self.toggle_fullscreen(ctx),
            PaletteAction::TogglePresentation => self.toggle_presentation(ctx),
            PaletteAction::ToggleBookMode => self.toggle_book_mode(),
            PaletteAction::ToggleSplit => self.toggle_split_view(),
            PaletteAction::ToggleSplitSync => self.toggle_split_sync(),
            PaletteAction::SwapSplitPanes => self.swap_split_panes(),
            PaletteAction::OpenSplitFile => self.open_split_file_dialog(),
            PaletteAction::RotateViewCw => self.rotate_view_cw(),
            PaletteAction::ResetViewRotation => self.reset_view_rotation(),
            PaletteAction::CloseTab => self.close_active_tab(),
            PaletteAction::SwitchTab(index) => self.switch_to_tab(index),
            PaletteAction::CloseTabAt(index) => self.close_tab_at(index),
            PaletteAction::CloseAllTabs => self.close_all_tabs(),
            PaletteAction::TogglePinActiveTab => self.toggle_pin_active_tab(),
            PaletteAction::SaveStudySession => self.overlays.study_sessions.open_for_save(),
            PaletteAction::OpenStudySessions => self.overlays.study_sessions.open_manager(),
            PaletteAction::RestoreStudySession(id) => self.restore_study_session(&id, true),
            PaletteAction::ExportPage => self.export_page_as_image(self.current_page),
            PaletteAction::CopyPageLink => self.copy_page_link(ctx, self.current_page),
            PaletteAction::ExportTextMarkdown => {
                let id = self.current_document_id.clone();
                let stem = self
                    .current_path
                    .as_ref()
                    .and_then(|p| p.file_stem())
                    .and_then(|s| s.to_str())
                    .unwrap_or("documento")
                    .to_owned();
                self.export_document_text_dialog(id.as_deref(), &stem, false);
            }
            PaletteAction::ExportTextJson => {
                let id = self.current_document_id.clone();
                let stem = self
                    .current_path
                    .as_ref()
                    .and_then(|p| p.file_stem())
                    .and_then(|s| s.to_str())
                    .unwrap_or("documento")
                    .to_owned();
                self.export_document_text_dialog(id.as_deref(), &stem, true);
            }
            PaletteAction::RunOcr => {
                if let Some(id) = self.current_document_id.clone() {
                    self.enqueue_ocr_doc(&id, false);
                } else {
                    self.show_toast(woffices_ui::tr(
                        "Abre o selecciona un documento para ejecutar OCR.",
                        "Open or select a document to run OCR.",
                    ));
                }
            }
            PaletteAction::ExportSearchableOcrPdf => {
                if let Some(id) = self.current_document_id.clone() {
                    self.export_searchable_ocr_pdf(&id);
                } else {
                    self.show_toast(woffices_ui::tr(
                        "Abre un documento con OCR para exportar una copia buscable.",
                        "Open an OCR document to export a searchable copy.",
                    ));
                }
            }
            PaletteAction::ExportAnnotationsMarkdown => self.export_annotations_dialog(false),
            PaletteAction::ExportAnnotationsJson => self.export_annotations_dialog(true),
            PaletteAction::Print => self.open_print_dialog(),
            PaletteAction::ExtractPages => self.open_extract_pages_dialog(),
            PaletteAction::MergePdfs => self.start_merge_pdfs_dialog(),
            PaletteAction::PdfFromImages => self.start_pdf_from_images_dialog(),
            PaletteAction::WatermarkPdf => {
                self.pdf_utility_dialog = Some(editor_ui::signatures::PdfUtilityDialog::Watermark(
                    woffices_pdf_edit::WatermarkOptions::default(),
                ));
            }
            PaletteAction::PageNumbersPdf => {
                self.pdf_utility_dialog =
                    Some(editor_ui::signatures::PdfUtilityDialog::PageNumbers(
                        woffices_pdf_edit::PageNumberOptions::default(),
                    ));
            }
            PaletteAction::CompressPdfImages => {
                self.pdf_utility_dialog =
                    Some(editor_ui::signatures::PdfUtilityDialog::CompressImages { quality: 72 });
            }
            PaletteAction::ResolveDuplicates => {
                self.screen = Screen::Library;
                self.open_duplicates_dialog();
            }
            PaletteAction::ToggleRead => {
                if let Some(id) = self.current_document_id.clone() {
                    self.toggle_read(&id, true);
                }
            }
            PaletteAction::GotoPage(page) => self.goto_page_recorded(page),
            PaletteAction::Open(id) => self.open_document_by_id(&id),
        }
    }
}
