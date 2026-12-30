//! Importación, reconciliación periódica y vigilancia de carpetas en segundo plano.

use std::sync::Arc;
use std::time::Instant;

use eframe::egui;
use woffices_import::{DEFAULT_WATCH_DEBOUNCE, FolderWatcher};
use woffices_ui::{OnboardingStep, messages};

use super::WofficesApp;
use super::library_helpers::{ImportEvent, Worker, import_into, reconcile_into};

impl WofficesApp {
    /// Lanza una pasada de reconciliación en segundo plano.
    pub(super) fn start_reconcile(&mut self) {
        if self.shutting_down || self.worker != Worker::Idle || self.library_roots.is_empty() {
            return;
        }
        let Some(catalog) = self.catalog.as_ref().map(Arc::clone) else {
            return;
        };

        let roots = self.library_roots.clone();
        let options = self.scan_options.clone();
        let sender = self.import_sender.clone();
        let spawned = std::thread::Builder::new()
            .name("woffices-reconcile".to_owned())
            .spawn(move || {
                let outcome = reconcile_into(&catalog, &roots, &options).map_err(Into::into);
                let _ = sender.send(ImportEvent::Reconciled(outcome));
            });

        match spawned {
            Ok(_handle) => {
                self.worker = Worker::Reconciling;
                self.last_reconcile = Instant::now();
                self.import_status = Some(messages::RECONCILING_LIBRARY.to_owned());
            }
            Err(error) => {
                self.import_status = Some(messages::reconcile_start_failed(error));
            }
        }
    }

    /// Repite la reconciliación cada `library.rescan_interval_minutes`.
    pub(super) fn tick_reconcile(&mut self) {
        if self.config.ingest.paused {
            return;
        }
        let Some(interval) = self.rescan_interval else {
            return;
        };
        if self.last_reconcile.elapsed() >= interval {
            self.start_reconcile();
        }
    }

    /// Pausa o reanuda la ingesta automática en segundo plano (`RF-BIB-09`).
    pub(super) fn set_ingest_paused(&mut self, paused: bool) {
        self.config.ingest.paused = paused;
        self.library_view.ingest_paused = paused;
        self.settings_model.ingest_paused = paused;
        self.settings_applied.ingest_paused = paused;
        self.save_config_or_notify();
        self.apply_config_live();
        if !paused {
            self.probe_unresolved();
            if self.watch_pending {
                self.watch_pending = false;
                self.start_reconcile();
            }
            self.show_toast(woffices_ui::tr(
                "Ingesta en segundo plano reanudada.",
                "Background ingestion resumed.",
            ));
        } else {
            self.show_toast(woffices_ui::tr(
                "Ingesta en segundo plano en pausa.",
                "Background ingestion paused.",
            ));
        }
    }

    /// Mantiene el vigilante de carpetas sincronizado con raíces y ajustes.
    pub(super) fn sync_watcher(&mut self, ctx: &egui::Context) {
        if self.shutting_down {
            self.watcher = None;
            self.watch_rx = None;
            return;
        }
        let desired = (
            self.library_roots.clone(),
            self.config.ingest.watch && !self.config.ingest.paused,
            self.config.library.ignore_network_paths,
            self.config.library.exclude.clone(),
        );
        if self.watch_synced.as_ref() == Some(&desired) {
            return;
        }
        self.watcher = None;
        self.watch_rx = None;
        self.watch_pending = false;
        self.watch_synced = Some(desired.clone());

        if !desired.1 || desired.0.is_empty() {
            return;
        }
        let repaint_ctx = ctx.clone();
        match FolderWatcher::start(
            &desired.0,
            desired.2,
            desired.3,
            DEFAULT_WATCH_DEBOUNCE,
            move || {
                repaint_ctx.request_repaint();
            },
        ) {
            Ok((watcher, rx)) => {
                self.watcher = Some(watcher);
                self.watch_rx = Some(rx);
            }
            Err(error) => {
                self.import_status = Some(error.to_string());
            }
        }
    }

    /// Atiende señales debounced del vigilante sin lanzar dos tareas a la vez.
    pub(super) fn drain_watch_events(&mut self) {
        let Some(rx) = self.watch_rx.as_ref() else {
            return;
        };
        let mut disconnected = false;
        loop {
            match rx.try_recv() {
                Ok(()) => self.watch_pending = true,
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }
        if disconnected {
            self.watch_rx = None;
            self.watcher = None;
        }
        if self.watch_pending
            && !self.config.ingest.paused
            && self.worker == Worker::Idle
            && !self.shutting_down
        {
            self.watch_pending = false;
            self.watch_triggered_reconcile = true;
            self.start_reconcile();
        }
    }

    pub(super) fn import_folder(&mut self) {
        if self.worker != Worker::Idle {
            return;
        }

        let Some(folder) = rfd::FileDialog::new()
            .set_title(messages::IMPORT_FOLDER_TITLE)
            .pick_folder()
        else {
            return;
        };

        let Some(catalog) = self.catalog.as_ref().map(Arc::clone) else {
            self.import_status = Some(messages::CATALOG_UNAVAILABLE.to_owned());
            return;
        };

        let sender = self.import_sender.clone();
        let spawned = std::thread::Builder::new()
            .name("woffices-import".to_string())
            .spawn(move || {
                let outcome = import_into(&catalog, &folder);
                let _ = sender.send(ImportEvent::Imported(outcome));
            });

        match spawned {
            Ok(_handle) => {
                self.worker = Worker::Importing;
                self.import_status = Some(messages::IMPORTING_FOLDER.to_owned());
            }
            Err(error) => {
                self.import_status = Some(messages::import_start_failed(error));
            }
        }
    }

    /// Recoge el resultado de la importación en segundo plano.
    pub(super) fn drain_import_events(&mut self) {
        loop {
            match self.import_receiver.try_recv() {
                Ok(ImportEvent::Imported(Ok(summary))) => {
                    self.worker = Worker::Idle;
                    self.invalidate_changed_docs(&summary.changed_ids);
                    self.import_status = Some(summary.message());
                    self.refresh_library();
                    self.prune_thumb_cache_once();
                    self.probe_unresolved();
                    if self.onboarding.scanning {
                        self.finish_onboarding();
                    }
                }
                Ok(ImportEvent::Reconciled(Ok(summary))) => {
                    self.worker = Worker::Idle;
                    self.invalidate_changed_docs(&summary.changed_ids);
                    self.import_status = Some(summary.message());
                    let allow_notify =
                        self.initial_reconcile_done || self.watch_triggered_reconcile;
                    let should_notify = allow_notify
                        && self.config.ingest.notify_new_pdfs
                        && !summary.added_paths.is_empty();
                    self.initial_reconcile_done = true;
                    self.watch_triggered_reconcile = false;
                    if should_notify {
                        let _ = crate::platform::notify_new_pdfs(&summary.added_paths);
                    }
                    self.refresh_library();
                    self.prune_thumb_cache_once();
                    self.probe_unresolved();
                }
                Ok(ImportEvent::Imported(Err(error)) | ImportEvent::Reconciled(Err(error))) => {
                    let message = error.to_string();
                    self.worker = Worker::Idle;
                    if self.onboarding.scanning {
                        self.onboarding.scanning = false;
                        self.onboarding.error = Some(message.clone());
                        self.onboarding.step = OnboardingStep::Folders;
                    }
                    self.import_status = Some(message);
                    self.refresh_library();
                }
                Err(std::sync::mpsc::TryRecvError::Empty)
                | Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
            }
        }
    }

    /// Invalida textos, índice Tantivy y trabajos OCR cuando un PDF cambia en disco.
    pub(super) fn invalidate_changed_docs(&mut self, ids: &[String]) {
        for id in ids {
            self.cancel_ocr_doc(id);
            if let Some(texts) = self.texts.as_ref() {
                let _ = texts.remove_document(id);
            }
            if let Some(index) = self.search_index.as_ref() {
                let _ = index.remove_document(id);
            }
            self.indexed_docs.remove(id);
            self.remove_thumbnail(id);
            self.pending_thumbnail_hashes.remove(id);
            self.missed_disk_thumbnails.remove(id);
            self.failed_thumbnails.remove(id);
        }
    }
}
