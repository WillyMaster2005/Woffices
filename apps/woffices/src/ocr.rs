//! Planificador local de OCR en segundo plano (`ADR-0022`).
//!
//! Mantiene un único hilo trabajador (`woffices-ocr`) para el reconocimiento
//! de texto sobre buffers `Gray8` mientras reutiliza el pool `--pdf-worker`
//! en segundo plano para rasterizar páginas con caché de documento. El
//! proceso principal conserva en exclusiva la escritura en `redb` y `Tantivy`.

use std::collections::VecDeque;

use rustc_hash::FxHashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use woffices_core::{OcrJobStatus, OcrPageResult, OcrWord};
use woffices_ocr::{OcrCapabilities, OcrConfig, OcrEngineKind, OcrError};
use woffices_pdf::RenderRequest;
use woffices_store::OcrJobRecord;

use crate::config::{Ocr as OcrSettings, OcrEnginePreference};

struct OcrWorkerTask {
    document_id: String,
    page: u32,
    width: u32,
    height: u32,
    gray8: Vec<u8>,
    config: OcrConfig,
}

struct OcrWorkerResult {
    document_id: String,
    page: u32,
    outcome: Result<OcrPageResult, OcrError>,
}

/// Documento pendiente o activo en la cola OCR.
#[derive(Clone, Debug)]
pub(crate) struct ActiveOcrJob {
    pub document_id: String,
    pub path: PathBuf,
    pub total_pages: u32,
    pub next_render_page: u32,
    pub next_commit_page: u32,
    pub dpi: u16,
    pub engine_kind: OcrEngineKind,
    pub effective_engine: String,
    pub language: String,
    pub paused: bool,
    pub awaiting_render: bool,
    pub awaiting_ocr: bool,
}

/// Payload devuelto por PDFium al rasterizar una página para OCR.
pub(crate) struct RenderedOcrPage {
    pub document_id: String,
    pub page: u32,
    pub width: u32,
    pub height: u32,
    pub gray8: Vec<u8>,
    pub native_text: Option<String>,
}

/// Evento devuelto al bucle de `WofficesApp` tras completar una página o documento.
pub(crate) enum OcrTickEvent {
    PageCompleted {
        record: OcrJobRecord,
        page: u32,
        text: String,
        words: Vec<OcrWord>,
    },
    DocumentCompleted {
        document_id: String,
        engine: String,
        language: String,
    },
    DocumentFailed {
        document_id: String,
        reason: String,
    },
}

/// Coordinador no bloqueante del pipeline OCR (1 hilo trabajador + solape con PDFium).
pub(crate) struct OcrScheduler {
    tx: Sender<OcrWorkerTask>,
    rx: Receiver<OcrWorkerResult>,
    pub capabilities: OcrCapabilities,
    pub queue: VecDeque<String>,
    pub jobs: FxHashMap<String, ActiveOcrJob>,
    pub failed: FxHashMap<String, String>,
    pub active_doc: Option<String>,
}

impl OcrScheduler {
    /// Arranca el hilo trabajador dedicado e inspecciona capacidades OCR locales.
    pub fn new(settings: &OcrSettings) -> Self {
        let (task_tx, task_rx) = mpsc::channel::<OcrWorkerTask>();
        let (res_tx, res_rx) = mpsc::channel::<OcrWorkerResult>();
        let _ = std::thread::Builder::new()
            .name("woffices-ocr".to_owned())
            .spawn(move || {
                while let Ok(task) = task_rx.recv() {
                    let outcome = woffices_ocr::recognize_gray8(
                        &task.config,
                        task.page,
                        task.width,
                        task.height,
                        &task.gray8,
                    );
                    if res_tx
                        .send(OcrWorkerResult {
                            document_id: task.document_id,
                            page: task.page,
                            outcome,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            });

        let capabilities = woffices_ocr::probe_capabilities(settings.tesseract_path.as_deref());
        Self {
            tx: task_tx,
            rx: res_rx,
            capabilities,
            queue: VecDeque::new(),
            jobs: FxHashMap::default(),
            failed: FxHashMap::default(),
            active_doc: None,
        }
    }

    /// Re-inspecciona los motores OCR instalados localmente.
    pub fn refresh_capabilities(&mut self, settings: &OcrSettings) {
        self.capabilities = woffices_ocr::probe_capabilities(settings.tesseract_path.as_deref());
    }

    /// Convierte el estado interno a estados visibles para `woffices-ui`.
    pub fn ui_jobs(&self) -> FxHashMap<String, OcrJobStatus> {
        let mut out = FxHashMap::with_capacity_and_hasher(
            self.jobs.len() + self.failed.len(),
            Default::default(),
        );
        for (doc_id, reason) in &self.failed {
            out.insert(
                doc_id.clone(),
                OcrJobStatus::Failed {
                    reason: reason.clone(),
                },
            );
        }
        for (doc_id, job) in &self.jobs {
            let status = if job.paused {
                OcrJobStatus::Paused {
                    done: job.next_commit_page,
                    total: job.total_pages,
                }
            } else if self.active_doc.as_deref() == Some(doc_id.as_str()) {
                OcrJobStatus::Running {
                    done: job.next_commit_page,
                    total: job.total_pages,
                }
            } else {
                OcrJobStatus::Queued
            };
            out.insert(doc_id.clone(), status);
        }
        out
    }

    /// Encola un documento respetando un checkpoint previo si existe en `texts.redb`.
    pub fn enqueue(
        &mut self,
        document_id: String,
        path: PathBuf,
        total_pages: u32,
        checkpoint: Option<OcrJobRecord>,
        settings: &OcrSettings,
        start_paused: bool,
    ) {
        if total_pages == 0 {
            return;
        }
        self.failed.remove(&document_id);
        if let Some(existing) = self.jobs.get_mut(&document_id) {
            if !start_paused {
                existing.paused = false;
                if !self.queue.iter().any(|id| id == &document_id)
                    && self.active_doc.as_deref() != Some(document_id.as_str())
                {
                    self.queue.push_back(document_id);
                }
            }
            return;
        }

        let engine_kind = engine_kind_from_pref(settings.engine);
        let (next_page, dpi, language, effective_engine) = match checkpoint {
            Some(cp) if cp.total_pages == total_pages && cp.next_page < total_pages => (
                cp.next_page,
                woffices_core::clamp_ocr_dpi(cp.dpi),
                cp.language,
                cp.engine,
            ),
            _ => (
                0,
                woffices_core::clamp_ocr_dpi(settings.dpi),
                settings.language.trim().to_owned(),
                engine_kind.as_str().to_owned(),
            ),
        };

        self.jobs.insert(
            document_id.clone(),
            ActiveOcrJob {
                document_id: document_id.clone(),
                path,
                total_pages,
                next_render_page: next_page,
                next_commit_page: next_page,
                dpi,
                engine_kind,
                effective_engine,
                language,
                paused: start_paused,
                awaiting_render: false,
                awaiting_ocr: false,
            },
        );
        if !start_paused {
            self.queue.push_back(document_id);
        }
    }

    /// Marca un trabajo como pausado y devuelve su checkpoint para guardarlo en disco.
    pub fn pause(&mut self, document_id: &str, now_rfc3339: &str) -> Option<OcrJobRecord> {
        let job = self.jobs.get_mut(document_id)?;
        job.paused = true;
        self.queue.retain(|id| id != document_id);
        if self.active_doc.as_deref() == Some(document_id) {
            self.active_doc = None;
        }
        Some(checkpoint_from_job(job, now_rfc3339))
    }

    /// Reanuda un trabajo pausado volviéndolo a insertar en la cola.
    pub fn resume(&mut self, document_id: &str, now_rfc3339: &str) -> Option<OcrJobRecord> {
        let job = self.jobs.get_mut(document_id)?;
        job.paused = false;
        job.next_render_page = job.next_commit_page;
        job.awaiting_render = false;
        job.awaiting_ocr = false;
        if self.active_doc.as_deref() != Some(document_id)
            && !self.queue.iter().any(|id| id == document_id)
        {
            self.queue.push_back(document_id.to_owned());
        }
        Some(checkpoint_from_job(job, now_rfc3339))
    }

    /// Cancela y elimina un trabajo en memoria.
    pub fn cancel(&mut self, document_id: &str) {
        self.jobs.remove(document_id);
        self.failed.remove(document_id);
        self.queue.retain(|id| id != document_id);
        if self.active_doc.as_deref() == Some(document_id) {
            self.active_doc = None;
        }
    }

    /// Cancela todos los trabajos activos y en cola devolviendo sus IDs.
    pub fn clear_all(&mut self) -> Vec<String> {
        let ids: Vec<String> = self.jobs.keys().cloned().collect();
        self.jobs.clear();
        self.failed.clear();
        self.queue.clear();
        self.active_doc = None;
        ids
    }

    /// Recoge respuestas listas del hilo OCR y decide si el documento terminó.
    pub fn poll_worker(&mut self, now_rfc3339: &str) -> Vec<OcrTickEvent> {
        let mut events = Vec::new();
        while let Ok(msg) = self.rx.try_recv() {
            let Some(job) = self.jobs.get_mut(&msg.document_id) else {
                continue;
            };
            job.awaiting_ocr = false;
            match msg.outcome {
                Ok(result) => {
                    job.effective_engine.clone_from(&result.engine);
                    job.language.clone_from(&result.language);
                    if msg.page >= job.next_commit_page {
                        job.next_commit_page = msg.page.saturating_add(1);
                    }
                    let record = checkpoint_from_job(job, now_rfc3339);
                    let completed = job.next_commit_page >= job.total_pages;
                    let doc_id = msg.document_id.clone();
                    let engine = job.effective_engine.clone();
                    let lang = job.language.clone();
                    events.push(OcrTickEvent::PageCompleted {
                        record,
                        page: msg.page,
                        text: result.text,
                        words: result.words,
                    });
                    if completed {
                        self.jobs.remove(&doc_id);
                        if self.active_doc.as_deref() == Some(doc_id.as_str()) {
                            self.active_doc = None;
                        }
                        events.push(OcrTickEvent::DocumentCompleted {
                            document_id: doc_id,
                            engine,
                            language: lang,
                        });
                    }
                }
                Err(error) => {
                    let reason = error.to_string();
                    self.jobs.remove(&msg.document_id);
                    self.queue.retain(|id| id != &msg.document_id);
                    if self.active_doc.as_deref() == Some(msg.document_id.as_str()) {
                        self.active_doc = None;
                    }
                    self.failed.insert(msg.document_id.clone(), reason.clone());
                    events.push(OcrTickEvent::DocumentFailed {
                        document_id: msg.document_id,
                        reason,
                    });
                }
            }
        }
        events
    }

    /// Procesa la página recién devuelta por PDFium (`RenderResponse::OcrPageRendered`).
    pub fn handle_rendered_page(
        &mut self,
        rendered: RenderedOcrPage,
        settings: &OcrSettings,
        now_rfc3339: &str,
    ) -> Vec<OcrTickEvent> {
        let RenderedOcrPage {
            document_id,
            page,
            width,
            height,
            gray8,
            native_text,
        } = rendered;
        let mut events = Vec::new();
        let Some(job) = self.jobs.get_mut(&document_id) else {
            return events;
        };
        job.awaiting_render = false;
        if job.paused {
            return events;
        }
        if let Some(native) = native_text {
            if page >= job.next_commit_page {
                job.next_commit_page = page.saturating_add(1);
            }
            let record = checkpoint_from_job(job, now_rfc3339);
            let completed = job.next_commit_page >= job.total_pages;
            let engine = job.effective_engine.clone();
            let lang = job.language.clone();
            events.push(OcrTickEvent::PageCompleted {
                record,
                page,
                text: native,
                words: Vec::new(),
            });
            if completed {
                self.jobs.remove(&document_id);
                if self.active_doc.as_deref() == Some(document_id.as_str()) {
                    self.active_doc = None;
                }
                events.push(OcrTickEvent::DocumentCompleted {
                    document_id,
                    engine,
                    language: lang,
                });
            }
            return events;
        }

        let config = OcrConfig {
            engine: job.engine_kind,
            language: (!job.language.trim().is_empty()).then(|| job.language.clone()),
            tesseract_path: settings.tesseract_path.clone(),
            page_timeout: Duration::from_secs(45),
            with_words: true,
        };
        if self
            .tx
            .send(OcrWorkerTask {
                document_id: document_id.clone(),
                page,
                width,
                height,
                gray8,
                config,
            })
            .is_ok()
        {
            job.awaiting_ocr = true;
        } else {
            let reason = "el hilo trabajador OCR no está disponible".to_owned();
            self.jobs.remove(&document_id);
            if self.active_doc.as_deref() == Some(document_id.as_str()) {
                self.active_doc = None;
            }
            self.failed.insert(document_id.clone(), reason.clone());
            events.push(OcrTickEvent::DocumentFailed {
                document_id,
                reason,
            });
        }
        events
    }

    /// Registra un fallo de rasterizado OCR desde PDFium.
    pub fn handle_render_failed(&mut self, document_id: &str, reason: String) -> OcrTickEvent {
        self.jobs.remove(document_id);
        self.queue.retain(|id| id != document_id);
        if self.active_doc.as_deref() == Some(document_id) {
            self.active_doc = None;
        }
        self.failed.insert(document_id.to_owned(), reason.clone());
        OcrTickEvent::DocumentFailed {
            document_id: document_id.to_owned(),
            reason,
        }
    }

    /// Activa el siguiente trabajo en cola y despacha como máximo 1 `RenderOcrPage` en vuelo.
    pub fn dispatch_next(&mut self, requests: &Sender<RenderRequest>) -> bool {
        if self.active_doc.is_none() {
            while let Some(next_id) = self.queue.pop_front() {
                if self.jobs.get(&next_id).is_some_and(|j| !j.paused) {
                    self.active_doc = Some(next_id);
                    break;
                }
            }
        }
        let Some(active_id) = self.active_doc.clone() else {
            return false;
        };
        let Some(job) = self.jobs.get_mut(&active_id) else {
            self.active_doc = None;
            return false;
        };
        if job.paused || job.awaiting_render || job.awaiting_ocr {
            return true;
        }
        if job.next_render_page >= job.total_pages {
            return true;
        }
        let page = job.next_render_page;
        let max_dimension = woffices_ocr::max_image_dimension(job.engine_kind);
        let req = RenderRequest::RenderOcrPage {
            document_id: job.document_id.clone(),
            path: job.path.clone(),
            page,
            dpi: job.dpi,
            max_dimension,
        };
        if requests.send(req).is_ok() {
            job.awaiting_render = true;
            job.next_render_page = page.saturating_add(1);
        }
        true
    }

    /// Recuento `(activos, pausados)` para mostrar en **Ajustes → Índice**.
    #[must_use]
    pub fn queue_counts(&self) -> (usize, usize) {
        let paused = self.jobs.values().filter(|j| j.paused).count();
        let active = self.jobs.len().saturating_sub(paused);
        (active, paused)
    }
}

/// Convierte la preferencia serializable de `config.toml` al enum del adaptador OCR.
#[must_use]
pub const fn engine_kind_from_pref(pref: OcrEnginePreference) -> OcrEngineKind {
    match pref {
        OcrEnginePreference::Auto => OcrEngineKind::Auto,
        OcrEnginePreference::Windows => OcrEngineKind::Windows,
        OcrEnginePreference::Tesseract => OcrEngineKind::Tesseract,
    }
}

fn checkpoint_from_job(job: &ActiveOcrJob, now_rfc3339: &str) -> OcrJobRecord {
    OcrJobRecord {
        document_id: job.document_id.clone(),
        total_pages: job.total_pages,
        next_page: job.next_commit_page,
        dpi: job.dpi,
        engine: job.effective_engine.clone(),
        language: job.language.clone(),
        paused: job.paused,
        updated_at: now_rfc3339.to_owned(),
    }
}
