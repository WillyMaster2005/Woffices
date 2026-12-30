//! Ejecución y supervisión de PDFium en procesos hijo aislados (`--pdf-worker`).
//!
//! Un fallo de memoria (access violation, corrupción de heap o `abort`) o un
//! bloqueo dentro de la biblioteca C++ de PDFium solo afecta al proceso hijo:
//! la UI, el catálogo `redb`, el índice Tantivy y los borradores permanecen
//! intactos. El supervisor aplica timeouts, recicla el hijo en segundo plano
//! por inactividad, reutiliza buffers IPC y el PDF de vista previa por revisión,
//! y reabre en silencio el documento activo tras un crash aislado.

use std::collections::{HashMap, VecDeque};
use std::io::{BufReader, BufWriter, Stdout};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use woffices_core::{PageObjects, PageText, PdfRect};

use crate::engine::{PdfEngine, RenderRequest, RenderResponse, handle_render_request};
use crate::error::PdfError;
use crate::ipc::{
    IpcRequest, IpcResponse, ShmPool, decode_render_response, encode_render_request,
    encode_render_response, read_request_frame_with_shm, read_response_frame_with_shm,
    write_frame_with_buf, write_frame_with_shm, write_release_shm, write_update_state_compact,
};

/// Bandera de Windows para evitar parpadeos de consola al lanzar `--pdf-worker`.
#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Prioridad reducida para el hijo de indexación/miniaturas en segundo plano.
#[cfg(target_os = "windows")]
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;

/// Intervalo de revisión de watchdog/cancelación/generación con trabajos en vuelo.
const SUPERVISOR_POLL_INTERVAL: Duration = Duration::from_millis(25);
/// Intervalo de revisión de inactividad para reciclar el hijo de segundo plano.
const BG_IDLE_POLL_INTERVAL: Duration = Duration::from_secs(5);
/// Inactividad tras la cual el hijo `background` se cierra para devolver RAM al SO.
const BG_IDLE_SHUTDOWN: Duration = Duration::from_secs(60);
/// Espera tras finalizar un trabajo de impresión antes de cerrar el hijo efímero.
const PRINT_IDLE_SHUTDOWN: Duration = Duration::from_secs(5);
/// Intervalo corto de sondeo de inactividad para el hijo de impresión.
const PRINT_IDLE_POLL_INTERVAL: Duration = Duration::from_secs(1);
/// Espera máxima para apagado ordenado del hijo antes de forzar `kill()`.
const SHUTDOWN_GRACE: Duration = Duration::from_millis(400);
/// Ventana para detectar bucles rápidos de reinicio tras crashes repetidos.
const CRASH_WINDOW: Duration = Duration::from_secs(10);
/// Número de crashes dentro de [`CRASH_WINDOW`] que activa espera defensiva.
const CRASH_BACKOFF_THRESHOLD: usize = 3;
/// Pausa defensiva antes de relanzar si el hijo cae repetidamente.
const CRASH_BACKOFF_DELAY: Duration = Duration::from_millis(500);
/// Máximo de reaperturas silenciosas automáticas consecutivas para el mismo PDF.
const MAX_AUTO_REOPENS_PER_DOC: usize = 2;

const CHILD_CRASHED_MSG: &str =
    "el proceso PDFium se cerró inesperadamente; se reiniciará automáticamente";
const CHILD_TIMEOUT_MSG: &str =
    "el proceso PDFium excedió el tiempo límite y se reinició automáticamente";

/// Metadatos mínimos para sintetizar un error terminal y aplicar timeouts si
/// el proceso hijo muere o se cuelga mientras una petición estaba en vuelo.
#[derive(Clone, Debug)]
enum InFlightMeta {
    Open {
        generation: u64,
    },
    Render {
        generation: u64,
    },
    Probe {
        document_id: String,
    },
    Thumbnail {
        document_id: String,
    },
    PageThumbnail {
        generation: u64,
        page: usize,
    },
    Text {
        generation: u64,
        page: usize,
    },
    PageObjects {
        generation: u64,
        page: usize,
    },
    DocumentAnnotations {
        generation: u64,
    },
    ExtractImage {
        generation: u64,
        page: usize,
        object_index: usize,
    },
    ExportRegion {
        generation: u64,
        page: usize,
        rect: PdfRect,
    },
    ExtractText {
        document_id: String,
    },
    RenderOcrPage {
        document_id: String,
        page: u32,
    },
    RenderPreviewPage {
        generation: u64,
        revision: u64,
        page: usize,
    },
    CloseDocument {
        reply_id: u64,
    },
    PrintDocument {
        job_id: u64,
    },
    Find {
        generation: u64,
        query: String,
    },
}

/// Contadores ligeros en memoria de los supervisores `--pdf-worker` (sin rutas ni datos personales).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PdfWorkerStats {
    pub interactive_crashes: u64,
    pub interactive_timeouts: u64,
    pub interactive_reopens: u64,
    pub bg_crashes: u64,
    pub bg_timeouts: u64,
    pub bg_idle_recycles: u64,
    pub print_crashes: u64,
    pub print_timeouts: u64,
    pub coalesced_requests: u64,
    pub completed_renders: u64,
    pub completed_extractions: u64,
    pub last_render_ms: u64,
    pub p50_render_ms: u64,
    pub p95_render_ms: u64,
    pub max_render_ms: u64,
}

const LATENCY_WINDOW_CAP: usize = 256;

struct LatencyWindow {
    samples: [u64; LATENCY_WINDOW_CAP],
    len: usize,
    cursor: usize,
}

impl LatencyWindow {
    const fn new() -> Self {
        Self {
            samples: [0; LATENCY_WINDOW_CAP],
            len: 0,
            cursor: 0,
        }
    }

    fn record(&mut self, value: u64) {
        self.samples[self.cursor] = value;
        self.cursor = (self.cursor + 1) % LATENCY_WINDOW_CAP;
        if self.len < LATENCY_WINDOW_CAP {
            self.len += 1;
        }
    }

    fn percentiles(&self) -> (u64, u64) {
        if self.len == 0 {
            return (0, 0);
        }
        let mut sorted = self.samples[..self.len].to_vec();
        sorted.sort_unstable();
        let p50_idx = (sorted.len() - 1) / 2;
        let p95_idx = ((sorted.len() - 1) * 95) / 100;
        (sorted[p50_idx], sorted[p95_idx])
    }
}

static STAT_INTERACTIVE_CRASHES: AtomicU64 = AtomicU64::new(0);
static STAT_INTERACTIVE_TIMEOUTS: AtomicU64 = AtomicU64::new(0);
static STAT_INTERACTIVE_REOPENS: AtomicU64 = AtomicU64::new(0);
static STAT_BG_CRASHES: AtomicU64 = AtomicU64::new(0);
static STAT_BG_TIMEOUTS: AtomicU64 = AtomicU64::new(0);
static STAT_BG_IDLE_RECYCLES: AtomicU64 = AtomicU64::new(0);
static STAT_PRINT_CRASHES: AtomicU64 = AtomicU64::new(0);
static STAT_PRINT_TIMEOUTS: AtomicU64 = AtomicU64::new(0);
static STAT_COALESCED: AtomicU64 = AtomicU64::new(0);
static STAT_COMPLETED_RENDERS: AtomicU64 = AtomicU64::new(0);
static STAT_COMPLETED_EXTRACTIONS: AtomicU64 = AtomicU64::new(0);
static STAT_LAST_RENDER_MS: AtomicU64 = AtomicU64::new(0);
static STAT_MAX_RENDER_MS: AtomicU64 = AtomicU64::new(0);
static RENDER_LATENCY_WINDOW: Mutex<LatencyWindow> = Mutex::new(LatencyWindow::new());

/// Instantánea actual de métricas de los procesos hijo PDFium para `--diagnose`.
#[must_use]
pub fn pdf_worker_stats() -> PdfWorkerStats {
    let (p50_render_ms, p95_render_ms) = RENDER_LATENCY_WINDOW
        .lock()
        .map_or((0, 0), |window| window.percentiles());
    PdfWorkerStats {
        interactive_crashes: STAT_INTERACTIVE_CRASHES.load(Ordering::Relaxed),
        interactive_timeouts: STAT_INTERACTIVE_TIMEOUTS.load(Ordering::Relaxed),
        interactive_reopens: STAT_INTERACTIVE_REOPENS.load(Ordering::Relaxed),
        bg_crashes: STAT_BG_CRASHES.load(Ordering::Relaxed),
        bg_timeouts: STAT_BG_TIMEOUTS.load(Ordering::Relaxed),
        bg_idle_recycles: STAT_BG_IDLE_RECYCLES.load(Ordering::Relaxed),
        print_crashes: STAT_PRINT_CRASHES.load(Ordering::Relaxed),
        print_timeouts: STAT_PRINT_TIMEOUTS.load(Ordering::Relaxed),
        coalesced_requests: STAT_COALESCED.load(Ordering::Relaxed),
        completed_renders: STAT_COMPLETED_RENDERS.load(Ordering::Relaxed),
        completed_extractions: STAT_COMPLETED_EXTRACTIONS.load(Ordering::Relaxed),
        last_render_ms: STAT_LAST_RENDER_MS.load(Ordering::Relaxed),
        p50_render_ms,
        p95_render_ms,
        max_render_ms: STAT_MAX_RENDER_MS.load(Ordering::Relaxed),
    }
}

fn record_max_atomic(target: &AtomicU64, value: u64) {
    let mut prev = target.load(Ordering::Relaxed);
    while value > prev {
        match target.compare_exchange_weak(prev, value, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => break,
            Err(actual) => prev = actual,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WorkerRole {
    Interactive,
    Background,
    Print,
}

impl WorkerRole {
    const fn is_lazy(self) -> bool {
        !matches!(self, Self::Interactive)
    }

    const fn low_priority(self) -> bool {
        matches!(self, Self::Background)
    }

    const fn idle_shutdown(self) -> Option<(Duration, Duration)> {
        match self {
            Self::Interactive => None,
            Self::Background => Some((BG_IDLE_SHUTDOWN, BG_IDLE_POLL_INTERVAL)),
            Self::Print => Some((PRINT_IDLE_SHUTDOWN, PRINT_IDLE_POLL_INTERVAL)),
        }
    }

    fn record_crash(self) {
        let counter = match self {
            Self::Interactive => &STAT_INTERACTIVE_CRASHES,
            Self::Background => &STAT_BG_CRASHES,
            Self::Print => &STAT_PRINT_CRASHES,
        };
        counter.fetch_add(1, Ordering::Relaxed);
    }

    fn record_timeout(self) {
        let counter = match self {
            Self::Interactive => &STAT_INTERACTIVE_TIMEOUTS,
            Self::Background => &STAT_BG_TIMEOUTS,
            Self::Print => &STAT_PRINT_TIMEOUTS,
        };
        counter.fetch_add(1, Ordering::Relaxed);
    }
}

struct InFlightEntry {
    meta: InFlightMeta,
    started_at: Instant,
    last_activity: Instant,
}

impl InFlightMeta {
    fn from_request(req: &RenderRequest) -> Self {
        match req {
            RenderRequest::Open { generation, .. } => Self::Open {
                generation: *generation,
            },
            RenderRequest::Render { generation, .. } => Self::Render {
                generation: *generation,
            },
            RenderRequest::Probe { document_id, .. } => Self::Probe {
                document_id: document_id.clone(),
            },
            RenderRequest::Thumbnail { document_id, .. } => Self::Thumbnail {
                document_id: document_id.clone(),
            },
            RenderRequest::PageThumbnail {
                generation, page, ..
            } => Self::PageThumbnail {
                generation: *generation,
                page: *page,
            },
            RenderRequest::Text { generation, page } => Self::Text {
                generation: *generation,
                page: *page,
            },
            RenderRequest::PageObjects { generation, page } => Self::PageObjects {
                generation: *generation,
                page: *page,
            },
            RenderRequest::DocumentAnnotations { generation } => Self::DocumentAnnotations {
                generation: *generation,
            },
            RenderRequest::ExtractImage {
                generation,
                page,
                object_index,
            } => Self::ExtractImage {
                generation: *generation,
                page: *page,
                object_index: *object_index,
            },
            RenderRequest::ExportRegion {
                generation,
                page,
                rect,
                ..
            } => Self::ExportRegion {
                generation: *generation,
                page: *page,
                rect: *rect,
            },
            RenderRequest::ExtractText { document_id, .. } => Self::ExtractText {
                document_id: document_id.clone(),
            },
            RenderRequest::RenderOcrPage {
                document_id, page, ..
            } => Self::RenderOcrPage {
                document_id: document_id.clone(),
                page: *page,
            },
            RenderRequest::RenderPreviewPage {
                generation,
                revision,
                page,
                ..
            } => Self::RenderPreviewPage {
                generation: *generation,
                revision: *revision,
                page: *page,
            },
            RenderRequest::CloseDocument { reply_id } => Self::CloseDocument {
                reply_id: *reply_id,
            },
            RenderRequest::PrintDocument { job_id, .. } => Self::PrintDocument { job_id: *job_id },
            RenderRequest::Find {
                generation, query, ..
            } => Self::Find {
                generation: *generation,
                query: query.clone(),
            },
        }
    }

    /// Timeout máximo sin actividad antes de asumir un bucle infinito o cuelgue en PDFium.
    const fn timeout(&self) -> Duration {
        match self {
            Self::Render { .. }
            | Self::PageThumbnail { .. }
            | Self::Text { .. }
            | Self::PageObjects { .. }
            | Self::ExtractImage { .. }
            | Self::ExportRegion { .. }
            | Self::RenderPreviewPage { .. }
            | Self::CloseDocument { .. } => Duration::from_secs(15),
            Self::Open { .. }
            | Self::Probe { .. }
            | Self::Thumbnail { .. }
            | Self::DocumentAnnotations { .. } => Duration::from_secs(30),
            Self::Find { .. } => Duration::from_secs(60),
            Self::RenderOcrPage { .. } => Duration::from_secs(60),
            Self::ExtractText { .. } | Self::PrintDocument { .. } => Duration::from_secs(120),
        }
    }

    fn into_failure_response(self, message: &str) -> RenderResponse {
        match self {
            Self::Open { generation } | Self::Render { generation } => RenderResponse::Error {
                generation,
                message: message.to_owned(),
            },
            Self::Probe { document_id } => RenderResponse::ProbeFailed {
                document_id,
                message: message.to_owned(),
            },
            Self::Thumbnail { document_id } => RenderResponse::ThumbnailFailed { document_id },
            Self::PageThumbnail { generation, page } => {
                RenderResponse::PageThumbnailFailed { generation, page }
            }
            Self::Text { generation, page } => RenderResponse::Text {
                generation,
                page,
                text: PageText::default(),
            },
            Self::PageObjects { generation, page } => RenderResponse::PageObjects {
                generation,
                page,
                objects: PageObjects::default(),
            },
            Self::DocumentAnnotations { generation } => RenderResponse::DocumentAnnotations {
                generation,
                annotations: Vec::new(),
            },
            Self::ExtractImage {
                generation,
                page,
                object_index,
            } => RenderResponse::ExtractImageFailed {
                generation,
                page,
                object_index,
                message: message.to_owned(),
            },
            Self::ExportRegion {
                generation,
                page,
                rect,
            } => RenderResponse::ExportRegionFailed {
                generation,
                page,
                rect,
                message: message.to_owned(),
            },
            Self::ExtractText { document_id } => RenderResponse::ExtractFailed {
                document_id,
                message: message.to_owned(),
            },
            Self::RenderOcrPage { document_id, page } => RenderResponse::OcrPageFailed {
                document_id,
                page,
                message: message.to_owned(),
            },
            Self::RenderPreviewPage {
                generation,
                revision,
                page,
            } => RenderResponse::PreviewFailed {
                generation,
                revision,
                page,
                message: message.to_owned(),
            },
            Self::CloseDocument { reply_id } => RenderResponse::DocumentClosed { reply_id },
            Self::PrintDocument { job_id } => RenderResponse::PrintFailed {
                job_id,
                message: message.to_owned(),
            },
            Self::Find { generation, query } => RenderResponse::Found {
                generation,
                query,
                hits: Vec::new(),
            },
        }
    }
}

fn is_terminal_response(resp: &RenderResponse) -> bool {
    !matches!(resp, RenderResponse::PrintProgress { .. })
}

/// Tamaño elástico del pool de workers en segundo plano: `2..=min(núcleos/2, 4)`.
fn background_pool_size() -> usize {
    std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(2, 4))
}

#[derive(Default)]
struct BgSlotState {
    pending_and_in_flight: AtomicUsize,
    warm: AtomicBool,
}

/// Elige el worker `background` óptimo: prefiere uno ya caliente e inactivo,
/// luego uno frío (para escalar en ráfagas) y si todos están ocupados, el de
/// menor carga.
fn pick_bg_slot(slots: &[Arc<BgSlotState>]) -> usize {
    if let Some((idx, _)) = slots.iter().enumerate().find(|(_, s)| {
        s.warm.load(Ordering::Relaxed) && s.pending_and_in_flight.load(Ordering::Relaxed) == 0
    }) {
        return idx;
    }
    if let Some((idx, _)) = slots
        .iter()
        .enumerate()
        .find(|(_, s)| s.pending_and_in_flight.load(Ordering::Relaxed) == 0)
    {
        return idx;
    }
    slots
        .iter()
        .enumerate()
        .min_by_key(|(_, s)| s.pending_and_in_flight.load(Ordering::Relaxed))
        .map_or(0, |(idx, _)| idx)
}

/// Arranca los supervisores de procesos hijo PDFium:
/// - **interactivo** (`Open`, `Render`, `Text`, `Find`, `RenderPreviewPage`…)
/// - **pool segundo plano** (`Probe`, `ExtractText`, `Thumbnail`, `2..=4` hijos perezosos de prioridad baja y reciclaje a 60 s)
/// - **impresión** (`PrintDocument`, efímero bajo demanda para no bloquear la lectura).
///
/// # Errors
/// Devuelve [`PdfError::Thread`] si no se pueden crear los hilos supervisores.
pub fn spawn_render_worker_process(
    worker_exe: PathBuf,
    worker_args: Vec<String>,
    requests: Receiver<RenderRequest>,
    responses: Sender<RenderResponse>,
    current_generation: Arc<AtomicU64>,
    visible_range: Arc<AtomicI64>,
    search_generation: Arc<AtomicU64>,
) -> Result<(), PdfError> {
    let pool_size = background_pool_size();
    let (bg_tx, bg_rx) = std::sync::mpsc::channel::<RenderRequest>();
    let mut bg_slots: Vec<(Sender<RenderRequest>, Arc<BgSlotState>)> =
        Vec::with_capacity(pool_size);
    for idx in 0..pool_size {
        let (slot_tx, slot_rx) = std::sync::mpsc::channel::<RenderRequest>();
        let slot_state = Arc::new(BgSlotState::default());
        let worker_state = Arc::clone(&slot_state);
        let bg_exe = worker_exe.clone();
        let bg_args = worker_args.clone();
        let bg_responses = responses.clone();
        let bg_gen = Arc::clone(&current_generation);
        let bg_vis = Arc::clone(&visible_range);
        let bg_search = Arc::clone(&search_generation);
        std::thread::Builder::new()
            .name(format!("pdf-bg-supervisor-{idx}"))
            .spawn(move || {
                run_supervisor_loop(
                    &bg_exe,
                    &bg_args,
                    &slot_rx,
                    &bg_responses,
                    &bg_gen,
                    &bg_vis,
                    &bg_search,
                    None,
                    None,
                    WorkerRole::Background,
                    Some(worker_state),
                );
            })
            .map_err(|error| PdfError::Thread(error.to_string()))?;
        bg_slots.push((slot_tx, slot_state));
    }

    std::thread::Builder::new()
        .name("pdf-bg-pool-router".to_owned())
        .spawn(move || {
            let states: Vec<Arc<BgSlotState>> =
                bg_slots.iter().map(|(_, s)| Arc::clone(s)).collect();
            while let Ok(req) = bg_rx.recv() {
                let idx = pick_bg_slot(&states);
                if let Some((tx, state)) = bg_slots.get(idx) {
                    state.pending_and_in_flight.fetch_add(1, Ordering::Relaxed);
                    let _ = tx.send(req);
                }
            }
        })
        .map_err(|error| PdfError::Thread(error.to_string()))?;

    let (print_tx, print_rx) = std::sync::mpsc::channel::<RenderRequest>();
    let pr_exe = worker_exe.clone();
    let pr_args = worker_args.clone();
    let pr_responses = responses.clone();
    let pr_gen = Arc::clone(&current_generation);
    let pr_vis = Arc::clone(&visible_range);
    let pr_search = Arc::clone(&search_generation);

    std::thread::Builder::new()
        .name("pdf-print-supervisor".to_owned())
        .spawn(move || {
            run_supervisor_loop(
                &pr_exe,
                &pr_args,
                &print_rx,
                &pr_responses,
                &pr_gen,
                &pr_vis,
                &pr_search,
                None,
                None,
                WorkerRole::Print,
                None,
            );
        })
        .map_err(|error| PdfError::Thread(error.to_string()))?;

    std::thread::Builder::new()
        .name("pdf-render-supervisor".to_owned())
        .spawn(move || {
            run_supervisor_loop(
                &worker_exe,
                &worker_args,
                &requests,
                &responses,
                &current_generation,
                &visible_range,
                &search_generation,
                Some(bg_tx),
                Some(print_tx),
                WorkerRole::Interactive,
                None,
            );
        })
        .map_err(|error| PdfError::Thread(error.to_string()))?;

    Ok(())
}

struct ChildProcess {
    child: Child,
    #[cfg(target_os = "windows")]
    _job: Option<job_object::ChildJob>,
    stdin: Option<Arc<Mutex<BufWriter<ChildStdin>>>>,
    outgoing_shm: ShmPool,
    header_buf: Vec<u8>,
    in_flight: Arc<Mutex<VecDeque<InFlightEntry>>>,
    alive: Arc<AtomicBool>,
    reader: Option<JoinHandle<()>>,
    last_state: (u64, i64, u64),
    last_preview_key: Option<(u64, u64)>,
}

impl ChildProcess {
    fn spawn(
        worker_exe: &PathBuf,
        worker_args: &[String],
        responses: Sender<RenderResponse>,
        initial_state: (u64, i64, u64),
        low_priority: bool,
    ) -> Result<Self, PdfError> {
        let mut cmd = Command::new(worker_exe);
        cmd.args(worker_args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            let flags = if low_priority {
                CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS
            } else {
                CREATE_NO_WINDOW
            };
            cmd.creation_flags(flags);
        }
        #[cfg(not(target_os = "windows"))]
        let _ = low_priority;

        let mut child = cmd
            .spawn()
            .map_err(|err| PdfError::Init(format!("no se pudo iniciar --pdf-worker: {err}")))?;
        #[cfg(target_os = "windows")]
        let job = job_object::ChildJob::assign(&child);

        let stdin_raw = child
            .stdin
            .take()
            .ok_or_else(|| PdfError::Init("sin stdin en --pdf-worker".to_owned()))?;
        let stdout_raw = child
            .stdout
            .take()
            .ok_or_else(|| PdfError::Init("sin stdout en --pdf-worker".to_owned()))?;

        let stdin_shared = Arc::new(Mutex::new(BufWriter::new(stdin_raw)));
        let outgoing_shm = ShmPool::default();
        let in_flight: Arc<Mutex<VecDeque<InFlightEntry>>> = Arc::new(Mutex::new(VecDeque::new()));
        let alive = Arc::new(AtomicBool::new(true));
        let reader_queue = Arc::clone(&in_flight);
        let reader_alive = Arc::clone(&alive);
        let reader_stdin = Arc::clone(&stdin_shared);
        let reader_shm = outgoing_shm.clone();

        let reader =
            std::thread::Builder::new()
                .name("pdf-ipc-reader".to_owned())
                .spawn(move || {
                    let mut reader = BufReader::new(stdout_raw);
                    let mut read_buf = Vec::new();
                    while let Ok(Some((header, payload))) =
                        read_response_frame_with_shm::<_, IpcResponse>(
                            &mut reader,
                            &mut read_buf,
                            &reader_shm,
                            |shm_id| {
                                if let Ok(mut out) = reader_stdin.lock() {
                                    let _ = write_release_shm(&mut *out, shm_id);
                                }
                            },
                        )
                    {
                        let Ok(response) = decode_render_response(header, payload) else {
                            break;
                        };
                        if let Ok(mut queue) = reader_queue.lock() {
                            if is_terminal_response(&response) {
                                if let Some(done) = queue.pop_front() {
                                    let elapsed_ms =
                                        u64::try_from(done.started_at.elapsed().as_millis())
                                            .unwrap_or(u64::MAX);
                                    match &response {
                                        RenderResponse::Rendered { .. }
                                        | RenderResponse::PreviewRendered { .. } => {
                                            STAT_COMPLETED_RENDERS.fetch_add(1, Ordering::Relaxed);
                                            STAT_LAST_RENDER_MS
                                                .store(elapsed_ms, Ordering::Relaxed);
                                            record_max_atomic(&STAT_MAX_RENDER_MS, elapsed_ms);
                                            if let Ok(mut window) = RENDER_LATENCY_WINDOW.lock() {
                                                window.record(elapsed_ms);
                                            }
                                        }
                                        RenderResponse::ExtractedText { .. } => {
                                            STAT_COMPLETED_EXTRACTIONS
                                                .fetch_add(1, Ordering::Relaxed);
                                        }
                                        _ => {}
                                    }
                                }
                            } else if let Some(front) = queue.front_mut() {
                                front.last_activity = Instant::now();
                            }
                        }
                        if responses.send(response).is_err() {
                            break;
                        }
                    }
                    reader_alive.store(false, Ordering::Release);
                    drain_in_flight_with_error(&reader_queue, &responses, CHILD_CRASHED_MSG);
                })
                .map_err(|error| PdfError::Thread(error.to_string()))?;

        let mut proc_handle = Self {
            child,
            #[cfg(target_os = "windows")]
            _job: job,
            stdin: Some(stdin_shared),
            outgoing_shm,
            header_buf: Vec::with_capacity(512),
            in_flight,
            alive,
            reader: Some(reader),
            last_state: (u64::MAX, i64::MIN, u64::MAX),
            last_preview_key: None,
        };
        let _ = proc_handle.sync_state(initial_state);
        Ok(proc_handle)
    }

    fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    fn has_in_flight(&self) -> bool {
        self.in_flight.lock().is_ok_and(|q| !q.is_empty())
    }

    fn is_timed_out(&self, now: Instant) -> bool {
        self.in_flight.lock().ok().is_some_and(|q| {
            q.front()
                .is_some_and(|entry| now.duration_since(entry.last_activity) > entry.meta.timeout())
        })
    }

    fn sync_state(&mut self, state: (u64, i64, u64)) -> bool {
        if state == self.last_state {
            return true;
        }
        if state.0 != self.last_state.0 {
            self.last_preview_key = None;
        }
        let written = self.stdin.as_ref().is_some_and(|stdin| {
            stdin.lock().is_ok_and(|mut out| {
                write_update_state_compact(&mut *out, state.0, state.1, state.2).is_ok()
            })
        });
        if written {
            self.last_state = state;
            true
        } else {
            self.alive.store(false, Ordering::Release);
            false
        }
    }

    fn send_control(&mut self, msg: &IpcRequest) -> bool {
        let written = self.stdin.as_ref().is_some_and(|stdin| {
            stdin.lock().is_ok_and(|mut out| {
                write_frame_with_buf(&mut *out, msg, &[], &mut self.header_buf).is_ok()
            })
        });
        if written {
            true
        } else {
            self.alive.store(false, Ordering::Release);
            false
        }
    }

    fn send_request(&mut self, req: RenderRequest, responses: &Sender<RenderResponse>) -> bool {
        match &req {
            RenderRequest::Open { .. } | RenderRequest::CloseDocument { .. } => {
                self.last_preview_key = None;
            }
            _ => {}
        }
        let meta = InFlightMeta::from_request(&req);
        let now = Instant::now();
        if let Ok(mut queue) = self.in_flight.lock() {
            queue.push_back(InFlightEntry {
                meta,
                started_at: now,
                last_activity: now,
            });
        }
        let (header, payload, next_preview_key) = match req {
            RenderRequest::RenderPreviewPage {
                pdf_bytes,
                page,
                zoom,
                pixels_per_point,
                theme,
                preserve_images,
                quality,
                generation,
                revision,
            } => {
                let key = (generation, revision);
                let reuse_cached = self.last_preview_key == Some(key);
                let payload = if reuse_cached { Vec::new() } else { pdf_bytes };
                (
                    IpcRequest::RenderPreviewPage {
                        has_pdf_bytes: !reuse_cached,
                        page,
                        zoom,
                        pixels_per_point,
                        theme,
                        preserve_images,
                        quality,
                        generation,
                        revision,
                    },
                    payload,
                    Some(key),
                )
            }
            other => {
                let (h, p) = encode_render_request(other);
                (h, p, self.last_preview_key)
            }
        };
        let written = self.stdin.as_ref().is_some_and(|stdin| {
            stdin.lock().is_ok_and(|mut out| {
                write_frame_with_shm(
                    &mut *out,
                    &header,
                    &payload,
                    &mut self.header_buf,
                    &self.outgoing_shm,
                )
                .is_ok()
            })
        });
        if written {
            self.last_preview_key = next_preview_key;
            true
        } else {
            self.alive.store(false, Ordering::Release);
            drain_in_flight_with_error(&self.in_flight, responses, CHILD_CRASHED_MSG);
            false
        }
    }

    fn kill_on_timeout(mut self, responses: &Sender<RenderResponse>) {
        self.alive.store(false, Ordering::Release);
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = self.stdin.take();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
        self.outgoing_shm.clear();
        drain_in_flight_with_error(&self.in_flight, responses, CHILD_TIMEOUT_MSG);
    }

    fn shutdown(mut self) {
        if self.is_alive()
            && let Some(stdin) = self.stdin.as_ref()
            && let Ok(mut out) = stdin.lock()
        {
            let _ =
                write_frame_with_buf(&mut *out, &IpcRequest::Shutdown, &[], &mut self.header_buf);
        }
        let _ = self.stdin.take();
        let deadline = Instant::now() + SHUTDOWN_GRACE;
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                _ => {
                    let _ = self.child.kill();
                    let _ = self.child.wait();
                    break;
                }
            }
        }
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
        self.outgoing_shm.clear();
    }
}

fn drain_in_flight_with_error(
    queue: &Arc<Mutex<VecDeque<InFlightEntry>>>,
    responses: &Sender<RenderResponse>,
    message: &str,
) {
    let pending: Vec<InFlightEntry> = queue
        .lock()
        .map(|mut q| q.drain(..).collect())
        .unwrap_or_default();
    for entry in pending {
        let _ = responses.send(entry.meta.into_failure_response(message));
    }
}

#[derive(Default)]
struct ReopenTracker {
    last_opened: Option<(PathBuf, u64)>,
    crash_path: Option<PathBuf>,
    crash_count: usize,
}

impl ReopenTracker {
    fn on_open(&mut self, path: &Path, generation: u64) {
        self.last_opened = Some((path.to_path_buf(), generation));
        if self.crash_path.as_deref() != Some(path) {
            self.crash_path = Some(path.to_path_buf());
            self.crash_count = 0;
        }
    }

    fn on_close(&mut self) {
        self.last_opened = None;
    }

    fn on_crash(&mut self) {
        if let Some((path, _)) = &self.last_opened {
            if self.crash_path.as_ref() == Some(path) {
                self.crash_count = self.crash_count.saturating_add(1);
            } else {
                self.crash_path = Some(path.clone());
                self.crash_count = 1;
            }
        }
    }

    fn path_to_reopen(&self, current_generation: u64, next_req: &RenderRequest) -> Option<PathBuf> {
        if matches!(
            next_req,
            RenderRequest::Open { .. } | RenderRequest::CloseDocument { .. }
        ) {
            return None;
        }
        let (path, open_gen) = self.last_opened.as_ref()?;
        if *open_gen != current_generation {
            return None;
        }
        if self.crash_path.as_ref() == Some(path) && self.crash_count >= MAX_AUTO_REOPENS_PER_DOC {
            return None;
        }
        Some(path.clone())
    }
}

fn request_priority(req: &RenderRequest) -> u8 {
    match req {
        RenderRequest::CloseDocument { .. } | RenderRequest::Open { .. } => 0,
        RenderRequest::Render {
            quality: woffices_core::RenderQuality::Fast,
            ..
        } => 1,
        RenderRequest::RenderPreviewPage { .. }
        | RenderRequest::Render {
            quality: woffices_core::RenderQuality::Sharp,
            ..
        } => 2,
        RenderRequest::Text { .. }
        | RenderRequest::PageObjects { .. }
        | RenderRequest::ExtractImage { .. }
        | RenderRequest::ExportRegion { .. }
        | RenderRequest::PageThumbnail { .. } => 3,
        RenderRequest::DocumentAnnotations { .. }
        | RenderRequest::Find { .. }
        | RenderRequest::PrintDocument { .. }
        | RenderRequest::Probe { .. }
        | RenderRequest::Thumbnail { .. }
        | RenderRequest::ExtractText { .. }
        | RenderRequest::RenderOcrPage { .. } => 4,
    }
}

/// Encola una petición descartando duplicados obsoletos en espera para evitar trabajo inútil.
fn enqueue_coalesced(
    pending: &mut VecDeque<RenderRequest>,
    req: RenderRequest,
    responses: &Sender<RenderResponse>,
) {
    match &req {
        RenderRequest::RenderPreviewPage {
            generation, page, ..
        } => {
            let before = pending.len();
            pending.retain(|item| {
                !matches!(
                    item,
                    RenderRequest::RenderPreviewPage {
                        generation: g,
                        page: p,
                        ..
                    } if g == generation && p == page
                )
            });
            let dropped = before.saturating_sub(pending.len());
            if dropped > 0 {
                STAT_COALESCED.fetch_add(dropped as u64, Ordering::Relaxed);
            }
        }
        RenderRequest::Render {
            generation,
            page,
            quality,
            ..
        } => {
            let mut idx = 0;
            while idx < pending.len() {
                let matches_dup = matches!(
                    &pending[idx],
                    RenderRequest::Render {
                        generation: g,
                        page: p,
                        quality: q,
                        ..
                    } if g == generation && p == page && q == quality
                );
                if matches_dup {
                    let _ = pending.remove(idx);
                    STAT_COALESCED.fetch_add(1, Ordering::Relaxed);
                    let _ = responses.send(RenderResponse::Cancelled {
                        generation: *generation,
                        page: *page,
                        quality: *quality,
                    });
                } else {
                    idx += 1;
                }
            }
        }
        RenderRequest::Find { generation, .. } => {
            let before = pending.len();
            pending.retain(|item| !matches!(item, RenderRequest::Find { generation: g, .. } if g == generation));
            let dropped = before.saturating_sub(pending.len());
            if dropped > 0 {
                STAT_COALESCED.fetch_add(dropped as u64, Ordering::Relaxed);
            }
        }
        _ => {}
    }
    pending.push_back(req);
}

fn pop_next_prioritized(pending: &mut VecDeque<RenderRequest>) -> Option<RenderRequest> {
    if pending.len() <= 1 {
        return pending.pop_front();
    }
    let best_idx = pending
        .iter()
        .enumerate()
        .min_by_key(|(idx, req)| (request_priority(req), *idx))
        .map(|(idx, _)| idx)?;
    pending.remove(best_idx)
}

#[allow(clippy::too_many_arguments)]
fn run_supervisor_loop(
    worker_exe: &PathBuf,
    worker_args: &[String],
    requests: &Receiver<RenderRequest>,
    responses: &Sender<RenderResponse>,
    current_generation: &AtomicU64,
    visible_range: &AtomicI64,
    search_generation: &AtomicU64,
    bg_forward: Option<Sender<RenderRequest>>,
    print_forward: Option<Sender<RenderRequest>>,
    role: WorkerRole,
    slot_state: Option<Arc<BgSlotState>>,
) {
    let read_state = || {
        (
            current_generation.load(Ordering::Relaxed),
            visible_range.load(Ordering::Relaxed),
            search_generation.load(Ordering::Relaxed),
        )
    };

    let mut child: Option<ChildProcess> = if role.is_lazy() {
        None
    } else {
        ChildProcess::spawn(
            worker_exe,
            worker_args,
            responses.clone(),
            read_state(),
            role.low_priority(),
        )
        .ok()
    };
    let mut recent_crashes: Vec<Instant> = Vec::new();
    let mut active_prints: Vec<(u64, Arc<AtomicBool>, bool)> = Vec::new();
    let mut pending = VecDeque::new();
    let mut reopen = ReopenTracker::default();
    let mut idle_since: Option<Instant> = None;

    let forward_or_enqueue = |req: RenderRequest, pending: &mut VecDeque<RenderRequest>| {
        if let Some(bg) = &bg_forward
            && is_background_request(&req)
        {
            let _ = bg.send(req);
        } else if let Some(pr) = &print_forward
            && matches!(req, RenderRequest::PrintDocument { .. })
        {
            let _ = pr.send(req);
        } else {
            enqueue_coalesced(pending, req, responses);
        }
    };

    loop {
        while let Ok(req) = requests.try_recv() {
            forward_or_enqueue(req, &mut pending);
        }

        let now = Instant::now();
        if let Some(proc_ref) = &mut child {
            if !proc_ref.is_alive() {
                if let Some(dead) = child.take() {
                    dead.shutdown();
                }
                active_prints.clear();
                idle_since = None;
                reopen.on_crash();
                role.record_crash();
                record_crash(&mut recent_crashes);
            } else if proc_ref.is_timed_out(now) {
                if let Some(hung) = child.take() {
                    hung.kill_on_timeout(responses);
                }
                active_prints.clear();
                idle_since = None;
                reopen.on_crash();
                role.record_timeout();
                record_crash(&mut recent_crashes);
            } else {
                let state = read_state();
                let _ = proc_ref.sync_state(state);
                for (job_id, cancel_flag, sent) in &mut active_prints {
                    if !*sent && cancel_flag.load(Ordering::Relaxed) {
                        let _ = proc_ref.send_control(&IpcRequest::CancelPrint { job_id: *job_id });
                        *sent = true;
                    }
                }
                if !proc_ref.has_in_flight() {
                    active_prints.clear();
                    if let Some((idle_limit, _)) = role.idle_shutdown()
                        && pending.is_empty()
                    {
                        let since = *idle_since.get_or_insert(now);
                        if now.duration_since(since) >= idle_limit {
                            if let Some(idle_child) = child.take() {
                                idle_child.shutdown();
                            }
                            if role == WorkerRole::Background {
                                STAT_BG_IDLE_RECYCLES.fetch_add(1, Ordering::Relaxed);
                            }
                            idle_since = None;
                        }
                    }
                } else {
                    idle_since = None;
                }
            }
        }

        if let Some(state) = &slot_state {
            let in_flight = child
                .as_ref()
                .map_or(0, |c| c.in_flight.lock().map_or(0, |q| q.len()));
            state
                .pending_and_in_flight
                .store(pending.len().saturating_add(in_flight), Ordering::Relaxed);
            state.warm.store(child.is_some(), Ordering::Relaxed);
        }

        let next_req = if let Some(req) = pop_next_prioritized(&mut pending) {
            req
        } else {
            let poll_interval = if child
                .as_ref()
                .is_some_and(|c| c.is_alive() && c.has_in_flight())
            {
                Some(SUPERVISOR_POLL_INTERVAL)
            } else if child.is_some() {
                role.idle_shutdown().map(|(_, poll)| poll)
            } else {
                None
            };
            let received = match poll_interval {
                Some(timeout) => match requests.recv_timeout(timeout) {
                    Ok(req) => Some(req),
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => break,
                },
                None => match requests.recv() {
                    Ok(req) => Some(req),
                    Err(_) => break,
                },
            };
            let Some(req) = received else { continue };
            if let Some(bg) = &bg_forward
                && is_background_request(&req)
            {
                let _ = bg.send(req);
                continue;
            }
            if let Some(pr) = &print_forward
                && matches!(req, RenderRequest::PrintDocument { .. })
            {
                let _ = pr.send(req);
                continue;
            }
            req
        };

        // Descarta peticiones obsoletas antes de cruzar el pipe IPC.
        let state = read_state();
        if let Some(early) = check_stale_before_dispatch(&next_req, state.0, state.1) {
            if let Some(resp) = early {
                let _ = responses.send(resp);
            }
            continue;
        }

        if role == WorkerRole::Interactive {
            match &next_req {
                RenderRequest::Open { path, generation } => reopen.on_open(path, *generation),
                RenderRequest::CloseDocument { .. } => reopen.on_close(),
                _ => {}
            }
        }

        if child.is_none() {
            if let RenderRequest::CloseDocument { reply_id } = next_req {
                let _ = responses.send(RenderResponse::DocumentClosed { reply_id });
                continue;
            }
            if should_backoff(&mut recent_crashes) {
                std::thread::sleep(CRASH_BACKOFF_DELAY);
            }
            match ChildProcess::spawn(
                worker_exe,
                worker_args,
                responses.clone(),
                state,
                role.low_priority(),
            ) {
                Ok(mut spawned) => {
                    if role == WorkerRole::Interactive
                        && let Some(path) = reopen.path_to_reopen(state.0, &next_req)
                    {
                        let _ = spawned.send_control(&IpcRequest::SilentReopen { path });
                        STAT_INTERACTIVE_REOPENS.fetch_add(1, Ordering::Relaxed);
                    }
                    child = Some(spawned);
                }
                Err(error) => {
                    let meta = InFlightMeta::from_request(&next_req);
                    let _ = responses.send(meta.into_failure_response(&error.to_string()));
                    continue;
                }
            }
        }

        idle_since = None;
        let print_track = match &next_req {
            RenderRequest::PrintDocument { cancel, job_id, .. } => {
                Some((*job_id, Arc::clone(cancel), false))
            }
            _ => None,
        };

        if let Some(proc_ref) = &mut child {
            let _ = proc_ref.sync_state(state);
            if !proc_ref.send_request(next_req, responses) {
                if let Some(dead) = child.take() {
                    dead.shutdown();
                }
                active_prints.clear();
                reopen.on_crash();
                record_crash(&mut recent_crashes);
            } else if let Some(track) = print_track {
                active_prints.push(track);
            }
        }
        if let Some(state) = &slot_state {
            let in_flight = child
                .as_ref()
                .map_or(0, |c| c.in_flight.lock().map_or(0, |q| q.len()));
            state
                .pending_and_in_flight
                .store(pending.len().saturating_add(in_flight), Ordering::Relaxed);
            state.warm.store(child.is_some(), Ordering::Relaxed);
        }
    }

    if let Some(active) = child {
        active.shutdown();
    }
}

fn is_background_request(req: &RenderRequest) -> bool {
    matches!(
        req,
        RenderRequest::Probe { .. }
            | RenderRequest::ExtractText { .. }
            | RenderRequest::RenderOcrPage { .. }
            | RenderRequest::Thumbnail { .. }
    )
}

fn check_stale_before_dispatch(
    req: &RenderRequest,
    current_generation: u64,
    packed_visible: i64,
) -> Option<Option<RenderResponse>> {
    match req {
        RenderRequest::Render {
            generation,
            page,
            quality,
            ..
        } => {
            let first = packed_visible >> 32;
            let last = packed_visible & 0xffff_ffff;
            let stale = *generation != current_generation
                || (*page as i64) < first
                || (*page as i64) > last;
            stale.then_some(Some(RenderResponse::Cancelled {
                generation: *generation,
                page: *page,
                quality: *quality,
            }))
        }
        RenderRequest::PageThumbnail {
            generation, page, ..
        } => (*generation != current_generation).then_some(Some(
            RenderResponse::PageThumbnailFailed {
                generation: *generation,
                page: *page,
            },
        )),
        RenderRequest::DocumentAnnotations { generation } => (*generation != current_generation)
            .then_some(Some(RenderResponse::DocumentAnnotations {
                generation: *generation,
                annotations: Vec::new(),
            })),
        RenderRequest::RenderPreviewPage { generation, .. } => {
            (*generation != current_generation).then_some(None)
        }
        _ => None,
    }
}

fn record_crash(recent: &mut Vec<Instant>) {
    let now = Instant::now();
    recent.retain(|ts| now.duration_since(*ts) <= CRASH_WINDOW);
    recent.push(now);
}

fn should_backoff(recent: &mut Vec<Instant>) -> bool {
    let now = Instant::now();
    recent.retain(|ts| now.duration_since(*ts) <= CRASH_WINDOW);
    recent.len() >= CRASH_BACKOFF_THRESHOLD
}

enum ChildWork {
    Request(RenderRequest),
    SilentReopen(PathBuf),
}

/// Punto de entrada del proceso hijo `--pdf-worker`.
///
/// Suprime diálogos de error del sistema en Windows, lee tramas [`IpcRequest`]
/// de `stdin`, ejecuta PDFium en un único hilo propietario y escribe tramas
/// [`IpcResponse`] en `stdout` reutilizando buffers de cabecera.
///
/// # Errors
/// Devuelve [`PdfError::Thread`] si no se puede crear el hilo propietario de PDFium.
pub fn run_pdf_worker_stdio() -> Result<(), PdfError> {
    #[cfg(target_os = "windows")]
    {
        job_object::suppress_error_dialogs();
        job_object::harden_child_process();
    }

    let current_generation = Arc::new(AtomicU64::new(0));
    let visible_range = Arc::new(AtomicI64::new(0));
    let search_generation = Arc::new(AtomicU64::new(0));
    let print_cancels: Arc<Mutex<HashMap<u64, Arc<AtomicBool>>>> =
        Arc::new(Mutex::new(HashMap::new()));

    let stdout_writer: Arc<Mutex<BufWriter<Stdout>>> =
        Arc::new(Mutex::new(BufWriter::new(std::io::stdout())));
    let outgoing_shm = ShmPool::default();
    let (work_tx, work_rx) = std::sync::mpsc::channel::<ChildWork>();
    let (resp_tx, resp_rx) = std::sync::mpsc::channel::<RenderResponse>();

    let writer_shared = Arc::clone(&stdout_writer);
    let writer_cancels = Arc::clone(&print_cancels);
    let writer_shm = outgoing_shm.clone();
    let writer_thread = std::thread::Builder::new()
        .name("pdf-child-writer".to_owned())
        .spawn(move || {
            let mut header_buf = Vec::with_capacity(512);
            while let Ok(resp) = resp_rx.recv() {
                let done_print_job = match &resp {
                    RenderResponse::PrintFinished { job_id, .. }
                    | RenderResponse::PrintCancelled { job_id }
                    | RenderResponse::PrintFailed { job_id, .. } => Some(*job_id),
                    _ => None,
                };
                if let Some(job_id) = done_print_job
                    && let Ok(mut map) = writer_cancels.lock()
                {
                    map.remove(&job_id);
                }
                let (header, payload) = encode_render_response(resp);
                let Ok(mut out) = writer_shared.lock() else {
                    break;
                };
                if write_frame_with_shm(&mut *out, &header, &payload, &mut header_buf, &writer_shm)
                    .is_err()
                {
                    break;
                }
            }
        })
        .map_err(|error| PdfError::Thread(error.to_string()))?;

    let engine_gen = Arc::clone(&current_generation);
    let engine_vis = Arc::clone(&visible_range);
    let engine_search = Arc::clone(&search_generation);
    let engine_thread = std::thread::Builder::new()
        .name("pdf-child-engine".to_owned())
        .spawn(move || {
            let mut engine = PdfEngine::init().ok();
            while let Ok(work) = work_rx.recv() {
                match work {
                    ChildWork::SilentReopen(path) => {
                        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            if let Some(eng) = engine.as_mut() {
                                let _ = eng.open_file(&path);
                            }
                        }));
                    }
                    ChildWork::Request(req) => {
                        let meta = InFlightMeta::from_request(&req);
                        let resp_tx_panic = resp_tx.clone();
                        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            handle_render_request(
                                &mut engine,
                                req,
                                &resp_tx,
                                &engine_gen,
                                &engine_vis,
                                &engine_search,
                            );
                        }));
                        if res.is_err() {
                            let _ = resp_tx_panic.send(meta.into_failure_response(
                                "pánico interno capturado en el motor PDFium",
                            ));
                            engine = PdfEngine::init().ok();
                        }
                    }
                }
            }
        })
        .map_err(|error| PdfError::Thread(error.to_string()))?;

    let mut stdin_reader = BufReader::new(std::io::stdin());
    let mut read_buf = Vec::with_capacity(512);
    let mut cached_preview: Option<(u64, u64, Vec<u8>)> = None;

    while let Ok(Some((header, payload))) =
        read_request_frame_with_shm(&mut stdin_reader, &mut read_buf, &outgoing_shm, |shm_id| {
            if let Ok(mut out) = stdout_writer.lock() {
                let _ = write_release_shm(&mut *out, shm_id);
            }
        })
    {
        match header {
            IpcRequest::UpdateState {
                generation,
                visible_range: vis,
                search_generation: search_gen,
            } => {
                if current_generation.swap(generation, Ordering::Relaxed) != generation {
                    cached_preview = None;
                }
                visible_range.store(vis, Ordering::Relaxed);
                search_generation.store(search_gen, Ordering::Relaxed);
            }
            IpcRequest::CancelPrint { job_id } => {
                if let Ok(map) = print_cancels.lock()
                    && let Some(flag) = map.get(&job_id)
                {
                    flag.store(true, Ordering::Relaxed);
                }
            }
            IpcRequest::SilentReopen { path } => {
                cached_preview = None;
                if work_tx.send(ChildWork::SilentReopen(path)).is_err() {
                    break;
                }
            }
            IpcRequest::Shutdown => break,
            req => {
                if matches!(
                    req,
                    IpcRequest::Open { .. } | IpcRequest::CloseDocument { .. }
                ) {
                    cached_preview = None;
                }
                let render_req =
                    decode_child_request(req, payload, &print_cancels, &mut cached_preview);
                if work_tx.send(ChildWork::Request(render_req)).is_err() {
                    break;
                }
            }
        }
    }

    drop(work_tx);
    let _ = engine_thread.join();
    let _ = writer_thread.join();
    outgoing_shm.clear();
    Ok(())
}

fn decode_child_request(
    req: IpcRequest,
    payload: Vec<u8>,
    print_cancels: &Arc<Mutex<HashMap<u64, Arc<AtomicBool>>>>,
    cached_preview: &mut Option<(u64, u64, Vec<u8>)>,
) -> RenderRequest {
    match req {
        IpcRequest::Open { path, generation } => RenderRequest::Open { path, generation },
        IpcRequest::Render {
            page,
            zoom,
            pixels_per_point,
            theme,
            preserve_images,
            quality,
            generation,
        } => RenderRequest::Render {
            page,
            zoom,
            pixels_per_point,
            theme,
            preserve_images,
            quality,
            generation,
        },
        IpcRequest::Probe { document_id, path } => RenderRequest::Probe { document_id, path },
        IpcRequest::Thumbnail {
            document_id,
            path,
            max_width,
            max_height,
            theme,
        } => RenderRequest::Thumbnail {
            document_id,
            path,
            max_width,
            max_height,
            theme,
        },
        IpcRequest::PageThumbnail {
            page,
            max_width,
            max_height,
            theme,
            preserve_images,
            generation,
        } => RenderRequest::PageThumbnail {
            page,
            max_width,
            max_height,
            theme,
            preserve_images,
            generation,
        },
        IpcRequest::Text { page, generation } => RenderRequest::Text { page, generation },
        IpcRequest::PageObjects { page, generation } => {
            RenderRequest::PageObjects { page, generation }
        }
        IpcRequest::DocumentAnnotations { generation } => {
            RenderRequest::DocumentAnnotations { generation }
        }
        IpcRequest::ExtractImage {
            page,
            object_index,
            generation,
        } => RenderRequest::ExtractImage {
            page,
            object_index,
            generation,
        },
        IpcRequest::ExportRegion {
            page,
            rect,
            scale,
            theme,
            generation,
        } => RenderRequest::ExportRegion {
            page,
            rect,
            scale,
            theme,
            generation,
        },
        IpcRequest::ExtractText { document_id, path } => {
            RenderRequest::ExtractText { document_id, path }
        }
        IpcRequest::RenderOcrPage {
            document_id,
            path,
            page,
            dpi,
            max_dimension,
        } => RenderRequest::RenderOcrPage {
            document_id,
            path,
            page,
            dpi,
            max_dimension,
        },
        IpcRequest::RenderPreviewPage {
            has_pdf_bytes,
            page,
            zoom,
            pixels_per_point,
            theme,
            preserve_images,
            quality,
            generation,
            revision,
        } => {
            let pdf_bytes = if has_pdf_bytes {
                *cached_preview = Some((generation, revision, payload.clone()));
                payload
            } else {
                match cached_preview.as_ref() {
                    Some((cg, cr, bytes)) if *cg == generation && *cr == revision => bytes.clone(),
                    _ => Vec::new(),
                }
            };
            RenderRequest::RenderPreviewPage {
                pdf_bytes,
                page,
                zoom,
                pixels_per_point,
                theme,
                preserve_images,
                quality,
                generation,
                revision,
            }
        }
        IpcRequest::CloseDocument { reply_id } => RenderRequest::CloseDocument { reply_id },
        IpcRequest::PrintDocument {
            path,
            has_pdf_bytes,
            job,
            job_id,
        } => {
            let cancel = Arc::new(AtomicBool::new(false));
            if let Ok(mut map) = print_cancels.lock() {
                map.insert(job_id, Arc::clone(&cancel));
            }
            RenderRequest::PrintDocument {
                path,
                pdf_bytes: has_pdf_bytes.then_some(payload),
                job,
                cancel,
                job_id,
            }
        }
        IpcRequest::Find {
            query,
            generation,
            search_id,
        } => RenderRequest::Find {
            query,
            generation,
            search_id,
        },
        IpcRequest::UpdateState { .. }
        | IpcRequest::CancelPrint { .. }
        | IpcRequest::SilentReopen { .. }
        | IpcRequest::Shutdown => {
            // Inalcanzable: el bucle de control los filtra antes.
            RenderRequest::CloseDocument { reply_id: 0 }
        }
    }
}

#[cfg(target_os = "windows")]
#[expect(
    unsafe_code,
    reason = "Excepción documentada en AGENTS.md §4 y ADR-0021: Job Object por hijo y SetErrorMode para contener memoria, subprocesos y diálogos de crash."
)]
mod job_object {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    use std::process::Child;
    use std::ptr::null;

    const JOB_OBJECT_BASIC_UI_RESTRICTIONS_CLASS: i32 = 4;
    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: i32 = 9;
    const JOB_OBJECT_LIMIT_ACTIVE_PROCESS: u32 = 0x0000_0008;
    const JOB_OBJECT_LIMIT_PROCESS_MEMORY: u32 = 0x0000_0100;
    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;
    // Restricciones UI básicas para impedir que un PDF comprometa portapapeles,
    // parámetros del sistema, escritorio o cierre de sesión.
    const JOB_OBJECT_UILIMIT_READCLIPBOARD: u32 = 0x0000_0002;
    const JOB_OBJECT_UILIMIT_WRITECLIPBOARD: u32 = 0x0000_0004;
    const JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS: u32 = 0x0000_0008;
    const JOB_OBJECT_UILIMIT_DISPLAYSETTINGS: u32 = 0x0000_0010;
    const JOB_OBJECT_UILIMIT_GLOBALATOMS: u32 = 0x0000_0020;
    const JOB_OBJECT_UILIMIT_DESKTOP: u32 = 0x0000_0040;
    const JOB_OBJECT_UILIMIT_EXITWINDOWS: u32 = 0x0000_0080;
    const UI_RESTRICTIONS_MASK: u32 = JOB_OBJECT_UILIMIT_READCLIPBOARD
        | JOB_OBJECT_UILIMIT_WRITECLIPBOARD
        | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
        | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
        | JOB_OBJECT_UILIMIT_GLOBALATOMS
        | JOB_OBJECT_UILIMIT_DESKTOP
        | JOB_OBJECT_UILIMIT_EXITWINDOWS;
    const PROCESS_IMAGE_LOAD_POLICY: i32 = 10;
    const MITIGATION_NO_REMOTE_IMAGES: u32 = 0x0000_0001;
    const MITIGATION_NO_LOW_MANDATORY_IMAGES: u32 = 0x0000_0002;
    const TOKEN_ADJUST_PRIVILEGES: u32 = 0x0020;
    /// Tope de memoria por proceso hijo PDFium (2 GiB) para frenar PDFs bomba.
    const MAX_CHILD_MEMORY_BYTES: usize = 2 * 1024 * 1024 * 1024;
    const SEM_FAILCRITICALERRORS: u32 = 0x0001;
    const SEM_NOGPFAULTERRORBOX: u32 = 0x0002;

    #[repr(C)]
    struct BasicUiRestrictions {
        ui_restrictions_class: u32,
    }

    #[repr(C)]
    struct ImageLoadPolicy {
        flags: u32,
    }

    #[repr(C)]
    struct IoCounters {
        read_operation_count: u64,
        write_operation_count: u64,
        other_operation_count: u64,
        read_transfer_count: u64,
        write_transfer_count: u64,
        other_transfer_count: u64,
    }

    #[repr(C)]
    struct BasicLimitInfo {
        per_process_user_time_limit: i64,
        per_job_user_time_limit: i64,
        limit_flags: u32,
        minimum_working_set_size: usize,
        maximum_working_set_size: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }

    #[repr(C)]
    struct ExtendedLimitInfo {
        basic_limit_information: BasicLimitInfo,
        io_info: IoCounters,
        process_memory_limit: usize,
        job_memory_limit: usize,
        peak_process_memory_used: usize,
        peak_job_memory_used: usize,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateJobObjectW(attributes: *const c_void, name: *const u16) -> *mut c_void;
        fn SetInformationJobObject(
            job: *mut c_void,
            info_class: i32,
            info: *const c_void,
            info_len: u32,
        ) -> i32;
        fn AssignProcessToJobObject(job: *mut c_void, process: *mut c_void) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
        fn SetErrorMode(mode: u32) -> u32;
        fn GetCurrentProcess() -> *mut c_void;
        fn SetProcessMitigationPolicy(
            mitigation_policy: i32,
            buffer: *const c_void,
            length: usize,
        ) -> i32;
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn OpenProcessToken(
            process_handle: *mut c_void,
            desired_access: u32,
            token_handle: *mut *mut c_void,
        ) -> i32;
        fn AdjustTokenPrivileges(
            token_handle: *mut c_void,
            disable_all_privileges: i32,
            new_state: *const c_void,
            buffer_length: u32,
            previous_state: *mut c_void,
            return_length: *mut u32,
        ) -> i32;
    }

    /// Job Object dedicado a un único proceso hijo (`ActiveProcessLimit = 1`,
    /// `ProcessMemoryLimit = 2 GiB`, `KILL_ON_JOB_CLOSE`).
    pub(super) struct ChildJob {
        handle: usize,
    }

    impl ChildJob {
        pub(super) fn assign(child: &Child) -> Option<Self> {
            // SAFETY: CreateJobObjectW acepta punteros nulos para crear un Job Object anónimo.
            let handle = unsafe { CreateJobObjectW(null(), null()) };
            if handle.is_null() {
                return None;
            }
            // SAFETY: ExtendedLimitInfo es un struct #[repr(C)] de enteros/tamaños donde cero es válido.
            let mut info: ExtendedLimitInfo = unsafe { std::mem::zeroed() };
            info.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
                | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
                | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
            info.basic_limit_information.active_process_limit = 1;
            info.process_memory_limit = MAX_CHILD_MEMORY_BYTES;

            // SAFETY: `info` vive durante la llamada y su longitud coincide con `size_of::<ExtendedLimitInfo>()`.
            let ok = unsafe {
                SetInformationJobObject(
                    handle,
                    JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
                    (&raw const info).cast(),
                    std::mem::size_of::<ExtendedLimitInfo>() as u32,
                )
            };
            if ok == 0 {
                // SAFETY: `handle` pertenece exclusivamente a esta función y no se usará más.
                unsafe {
                    let _ = CloseHandle(handle);
                }
                return None;
            }
            let ui_limits = BasicUiRestrictions {
                ui_restrictions_class: UI_RESTRICTIONS_MASK,
            };
            // SAFETY: `ui_limits` vive durante la llamada y su tamaño coincide con la clase 4.
            // Si el SO rechaza alguna restricción, conservamos al menos los límites de memoria/proceso.
            unsafe {
                let _ = SetInformationJobObject(
                    handle,
                    JOB_OBJECT_BASIC_UI_RESTRICTIONS_CLASS,
                    (&raw const ui_limits).cast(),
                    std::mem::size_of::<BasicUiRestrictions>() as u32,
                );
            }
            let proc_handle = child.as_raw_handle();
            // SAFETY: `handle` y `proc_handle` son handles Win32 válidos; si falla la asignación
            // (p. ej. un entorno contenedorizado restrictivo) se libera el Job Object sin abortar.
            let assigned = unsafe { AssignProcessToJobObject(handle, proc_handle.cast()) };
            if assigned == 0 {
                // SAFETY: `handle` pertenece exclusivamente a esta función.
                unsafe {
                    let _ = CloseHandle(handle);
                }
                return None;
            }
            Some(Self {
                handle: handle as usize,
            })
        }
    }

    impl Drop for ChildJob {
        fn drop(&mut self) {
            let handle = self.handle as *mut c_void;
            // SAFETY: `self.handle` fue creado por `CreateJobObjectW` y se cierra una sola vez en `Drop`.
            unsafe {
                let _ = CloseHandle(handle);
            }
        }
    }

    pub(super) fn suppress_error_dialogs() {
        // SAFETY: `SetErrorMode` modifica solo la máscara de diálogos de error del proceso actual (`--pdf-worker`).
        unsafe {
            let _ = SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
        }
    }

    /// Endurece el proceso hijo `--pdf-worker` antes de cargar PDFium:
    /// bloquea imágenes/DLL remotas o de baja integridad y desactiva privilegios
    /// opcionales del token sin impedir leer PDFs del usuario ni imprimir.
    pub(super) fn harden_child_process() {
        let policy = ImageLoadPolicy {
            flags: MITIGATION_NO_REMOTE_IMAGES | MITIGATION_NO_LOW_MANDATORY_IMAGES,
        };
        // SAFETY: `policy` es un struct #[repr(C)] válido durante toda la llamada.
        unsafe {
            let _ = SetProcessMitigationPolicy(
                PROCESS_IMAGE_LOAD_POLICY,
                (&raw const policy).cast(),
                std::mem::size_of::<ImageLoadPolicy>(),
            );
        }
        let mut token: *mut c_void = std::ptr::null_mut();
        // SAFETY: `GetCurrentProcess` devuelve el pseudohandle válido del proceso actual;
        // `token` se escribe solo si `OpenProcessToken` devuelve != 0 y se cierra antes de salir.
        unsafe {
            if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &raw mut token) != 0
                && !token.is_null()
            {
                let _ = AdjustTokenPrivileges(
                    token,
                    1,
                    null(),
                    0,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                );
                let _ = CloseHandle(token);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use woffices_core::RenderQuality;

    #[test]
    fn in_flight_failure_responses_preserve_correlation_ids() {
        let open = InFlightMeta::Open { generation: 7 }.into_failure_response("boom");
        assert!(matches!(open, RenderResponse::Error { generation: 7, .. }));

        let probe = InFlightMeta::Probe {
            document_id: "doc-1".to_owned(),
        }
        .into_failure_response("boom");
        assert!(matches!(
            probe,
            RenderResponse::ProbeFailed {
                ref document_id,
                ..
            } if document_id == "doc-1"
        ));

        let preview = InFlightMeta::RenderPreviewPage {
            generation: 3,
            revision: 9,
            page: 1,
        }
        .into_failure_response("boom");
        assert!(matches!(
            preview,
            RenderResponse::PreviewFailed {
                generation: 3,
                revision: 9,
                page: 1,
                ..
            }
        ));

        let print = InFlightMeta::PrintDocument { job_id: 42 }.into_failure_response("boom");
        assert!(matches!(
            print,
            RenderResponse::PrintFailed { job_id: 42, .. }
        ));
    }

    #[test]
    fn latency_window_computes_p50_and_p95() {
        let mut w = LatencyWindow::new();
        assert_eq!(w.percentiles(), (0, 0));
        for v in 1..=100 {
            w.record(v);
        }
        assert_eq!(w.percentiles(), (50, 95));
    }

    #[test]
    fn pick_bg_slot_prefers_warm_idle_then_cold_then_least_busy() {
        let s0 = Arc::new(BgSlotState::default());
        let s1 = Arc::new(BgSlotState::default());
        let s2 = Arc::new(BgSlotState::default());
        let slots = vec![Arc::clone(&s0), Arc::clone(&s1), Arc::clone(&s2)];
        // Todos fríos e inactivos -> slot 0.
        assert_eq!(pick_bg_slot(&slots), 0);
        // Slot 1 caliente e inactivo -> reutilizar slot 1 antes de despertar el 0.
        s1.warm.store(true, Ordering::Relaxed);
        assert_eq!(pick_bg_slot(&slots), 1);
        // Slot 1 ocupado -> escalar a frío slot 0.
        s1.pending_and_in_flight.store(1, Ordering::Relaxed);
        assert_eq!(pick_bg_slot(&slots), 0);
        // Todos ocupados -> elegir el de menor carga.
        s0.pending_and_in_flight.store(3, Ordering::Relaxed);
        s1.pending_and_in_flight.store(2, Ordering::Relaxed);
        s2.pending_and_in_flight.store(1, Ordering::Relaxed);
        assert_eq!(pick_bg_slot(&slots), 2);
    }

    #[test]
    fn stale_check_cancels_outdated_render_and_skips_old_preview() {
        let req = RenderRequest::Render {
            page: 5,
            zoom: 1.0,
            pixels_per_point: 1.0,
            theme: woffices_core::ReaderTheme::Light,
            preserve_images: true,
            quality: RenderQuality::Fast,
            generation: 1,
        };
        assert!(matches!(
            check_stale_before_dispatch(&req, 2, 10),
            Some(Some(RenderResponse::Cancelled {
                generation: 1,
                page: 5,
                ..
            }))
        ));
        assert!(check_stale_before_dispatch(&req, 1, 10).is_none());
        let prev = RenderRequest::RenderPreviewPage {
            pdf_bytes: vec![],
            page: 0,
            zoom: 1.0,
            pixels_per_point: 1.0,
            theme: woffices_core::ReaderTheme::Light,
            preserve_images: true,
            quality: RenderQuality::Sharp,
            generation: 1,
            revision: 2,
        };
        assert!(matches!(
            check_stale_before_dispatch(&prev, 2, 0),
            Some(None)
        ));
    }

    #[test]
    fn reopen_tracker_caps_repeated_crashes_and_resets_on_new_doc() {
        let mut tracker = ReopenTracker::default();
        let doc_a = PathBuf::from(r"C:\docs\a.pdf");
        let doc_b = PathBuf::from(r"C:\docs\b.pdf");
        let render = RenderRequest::Text {
            page: 0,
            generation: 1,
        };

        tracker.on_open(&doc_a, 1);
        tracker.on_crash();
        assert_eq!(tracker.path_to_reopen(1, &render), Some(doc_a.clone()));
        assert_eq!(tracker.path_to_reopen(2, &render), None);

        tracker.on_crash();
        assert_eq!(tracker.path_to_reopen(1, &render), None);

        tracker.on_open(&doc_b, 2);
        let render_b = RenderRequest::Text {
            page: 0,
            generation: 2,
        };
        assert_eq!(tracker.path_to_reopen(2, &render_b), Some(doc_b));
        tracker.on_close();
        assert_eq!(tracker.path_to_reopen(2, &render_b), None);
    }

    #[test]
    fn child_preview_cache_reuses_pdf_bytes_for_same_revision() {
        let cancels = Arc::new(Mutex::new(HashMap::new()));
        let mut cache = None;
        let first = decode_child_request(
            IpcRequest::RenderPreviewPage {
                has_pdf_bytes: true,
                page: 0,
                zoom: 1.0,
                pixels_per_point: 1.0,
                theme: woffices_core::ReaderTheme::Light,
                preserve_images: true,
                quality: RenderQuality::Fast,
                generation: 5,
                revision: 2,
            },
            b"%PDF-1.7".to_vec(),
            &cancels,
            &mut cache,
        );
        let second = decode_child_request(
            IpcRequest::RenderPreviewPage {
                has_pdf_bytes: false,
                page: 0,
                zoom: 2.0,
                pixels_per_point: 1.0,
                theme: woffices_core::ReaderTheme::DarkSoft,
                preserve_images: true,
                quality: RenderQuality::Sharp,
                generation: 5,
                revision: 2,
            },
            Vec::new(),
            &cancels,
            &mut cache,
        );
        for req in [first, second] {
            match req {
                RenderRequest::RenderPreviewPage { pdf_bytes, .. } => {
                    assert_eq!(pdf_bytes, b"%PDF-1.7");
                }
                other => panic!("inesperado: {other:?}"),
            }
        }
    }

    #[test]
    fn timeouts_reflect_request_weight() {
        assert!(
            InFlightMeta::Render { generation: 1 }.timeout()
                < InFlightMeta::Find {
                    generation: 1,
                    query: "q".to_owned(),
                }
                .timeout()
        );
        assert!(
            InFlightMeta::Find {
                generation: 1,
                query: "q".to_owned(),
            }
            .timeout()
                < InFlightMeta::ExtractText {
                    document_id: "d".to_owned(),
                }
                .timeout()
        );
    }

    #[test]
    fn priority_queue_dispatches_open_and_fast_render_before_text_and_find() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut q = VecDeque::new();
        enqueue_coalesced(
            &mut q,
            RenderRequest::Find {
                query: "a".to_owned(),
                generation: 1,
                search_id: 1,
            },
            &tx,
        );
        enqueue_coalesced(
            &mut q,
            RenderRequest::Text {
                page: 0,
                generation: 1,
            },
            &tx,
        );
        enqueue_coalesced(
            &mut q,
            RenderRequest::Render {
                page: 0,
                zoom: 1.0,
                pixels_per_point: 1.0,
                theme: woffices_core::ReaderTheme::Light,
                preserve_images: true,
                quality: RenderQuality::Fast,
                generation: 1,
            },
            &tx,
        );
        enqueue_coalesced(
            &mut q,
            RenderRequest::Open {
                path: PathBuf::from("a.pdf"),
                generation: 2,
            },
            &tx,
        );
        assert!(matches!(
            pop_next_prioritized(&mut q),
            Some(RenderRequest::Open { .. })
        ));
        assert!(matches!(
            pop_next_prioritized(&mut q),
            Some(RenderRequest::Render {
                quality: RenderQuality::Fast,
                ..
            })
        ));
        assert!(matches!(
            pop_next_prioritized(&mut q),
            Some(RenderRequest::Text { .. })
        ));
        assert!(matches!(
            pop_next_prioritized(&mut q),
            Some(RenderRequest::Find { .. })
        ));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn coalescing_keeps_latest_preview_and_cancels_duplicate_render() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut q = VecDeque::new();
        for rev in [1, 2] {
            enqueue_coalesced(
                &mut q,
                RenderRequest::RenderPreviewPage {
                    pdf_bytes: vec![rev as u8],
                    page: 3,
                    zoom: 1.0,
                    pixels_per_point: 1.0,
                    theme: woffices_core::ReaderTheme::Light,
                    preserve_images: true,
                    quality: RenderQuality::Sharp,
                    generation: 1,
                    revision: rev,
                },
                &tx,
            );
        }
        assert_eq!(q.len(), 1);
        assert!(matches!(
            q.front(),
            Some(RenderRequest::RenderPreviewPage { revision: 2, .. })
        ));

        for _ in 0..2 {
            enqueue_coalesced(
                &mut q,
                RenderRequest::Render {
                    page: 1,
                    zoom: 1.0,
                    pixels_per_point: 1.0,
                    theme: woffices_core::ReaderTheme::Light,
                    preserve_images: true,
                    quality: RenderQuality::Sharp,
                    generation: 1,
                },
                &tx,
            );
        }
        assert_eq!(q.len(), 2);
        assert!(matches!(
            rx.try_recv(),
            Ok(RenderResponse::Cancelled {
                generation: 1,
                page: 1,
                quality: RenderQuality::Sharp,
            })
        ));
    }
}
