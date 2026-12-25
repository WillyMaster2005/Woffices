//! Vigilancia de carpetas en tiempo real con *debounce* explícito.
//!
//! Usa un único hilo con `std::sync::mpsc` y `notify` (sin runtime async):
//! agrupa ráfagas de cambios del sistema de archivos y emite una sola señal
//! cuando transcurre el periodo de calma configurado.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::error::ImportError;
use crate::scan::is_pdf;

/// Retardo de agrupación recomendado (`03-diseno-detallado.md` §5).
pub const DEFAULT_WATCH_DEBOUNCE: Duration = Duration::from_secs(2);

/// Vigilante activo de una o más raíces de la biblioteca.
///
/// Al soltarlo (`Drop`) se cierra el canal de `notify` y el hilo de *debounce*
/// termina de forma limpia.
pub struct FolderWatcher {
    _watcher: RecommendedWatcher,
    /// Raíces que sí quedaron vigiladas (excluyendo inexistentes o de red).
    pub watched_roots: Vec<PathBuf>,
    /// Número de raíces de red omitidas por `ignore_network_paths`.
    pub skipped_network_roots: usize,
}

impl FolderWatcher {
    /// Inicia la vigilancia recursiva de `roots` y devuelve el vigilante junto
    /// al canal que recibe una señal `()` por cada ráfaga estabilizada.
    ///
    /// `on_change` se ejecuta en el hilo de *debounce* justo después de emitir
    /// cada señal (por ejemplo, para llamar a `egui::Context::request_repaint`).
    pub fn start(
        roots: &[PathBuf],
        ignore_network_paths: bool,
        exclude: Vec<String>,
        debounce: Duration,
        on_change: impl Fn() + Send + 'static,
    ) -> Result<(Self, Receiver<()>), ImportError> {
        let (raw_tx, raw_rx) = mpsc::channel::<notify::Result<Event>>();
        let (signal_tx, signal_rx) = mpsc::channel::<()>();

        let mut watcher = notify::recommended_watcher(move |event| {
            let _ = raw_tx.send(event);
        })
        .map_err(|error| ImportError::Watch(error.to_string()))?;

        let mut watched_roots = Vec::new();
        let mut skipped_network_roots = 0_usize;

        for root in roots {
            if ignore_network_paths && is_network_path(root) {
                skipped_network_roots += 1;
                continue;
            }
            if !root.is_dir() {
                continue;
            }
            if watcher.watch(root, RecursiveMode::Recursive).is_ok() {
                watched_roots.push(root.clone());
            }
        }

        std::thread::Builder::new()
            .name("woffices-watch-debounce".to_owned())
            .spawn(move || {
                debounce_loop(
                    raw_rx,
                    signal_tx,
                    debounce,
                    ignore_network_paths,
                    &exclude,
                    on_change,
                );
            })
            .map_err(|error| ImportError::Watch(error.to_string()))?;

        Ok((
            Self {
                _watcher: watcher,
                watched_roots,
                skipped_network_roots,
            },
            signal_rx,
        ))
    }
}

/// Detecta rutas de red UNC (`\\servidor\...`, `\\?\UNC\...` o `//servidor/...`).
///
/// Las rutas verbatim locales (`\\?\C:\...`) no se consideran de red.
#[must_use]
pub fn is_network_path(path: &Path) -> bool {
    let raw = path.to_string_lossy();
    if let Some(rest) = raw
        .strip_prefix(r"\\?\")
        .or_else(|| raw.strip_prefix("//?/"))
    {
        return rest.get(..4).is_some_and(|prefix| {
            prefix.eq_ignore_ascii_case(r"UNC\") || prefix.eq_ignore_ascii_case("UNC/")
        });
    }
    raw.starts_with(r"\\") || raw.starts_with("//")
}

/// Indica si un evento del sistema de archivos puede afectar al catálogo de PDFs.
///
/// Acepta cambios sobre archivos `.pdf` y sobre carpetas (por ejemplo, mover o
/// borrar un subárbol entero), y descarta lecturas puras (`Access`) o temporales
/// con extensión ajena.
#[must_use]
pub fn is_relevant_event(event: &Event, ignore_network_paths: bool, exclude: &[String]) -> bool {
    if matches!(event.kind, EventKind::Access(_) | EventKind::Other) {
        return false;
    }
    event.paths.iter().any(|path| {
        if ignore_network_paths && is_network_path(path) {
            return false;
        }
        let is_dir = path.is_dir();
        if crate::exclude::is_excluded(path, is_dir, exclude) {
            return false;
        }
        is_pdf(path) || is_dir || path.extension().is_none()
    })
}

fn debounce_loop(
    raw_rx: Receiver<notify::Result<Event>>,
    signal_tx: mpsc::Sender<()>,
    debounce: Duration,
    ignore_network_paths: bool,
    exclude: &[String],
    on_change: impl Fn(),
) {
    let mut pending = false;
    let mut deadline = Instant::now();

    loop {
        let incoming = if pending {
            let wait = deadline.saturating_duration_since(Instant::now());
            match raw_rx.recv_timeout(wait) {
                Ok(event) => event,
                Err(RecvTimeoutError::Timeout) => {
                    pending = false;
                    if signal_tx.send(()).is_err() {
                        break;
                    }
                    on_change();
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match raw_rx.recv() {
                Ok(event) => event,
                Err(_) => break,
            }
        };

        let Ok(event) = incoming else {
            continue;
        };
        if is_relevant_event(&event, ignore_network_paths, exclude) {
            pending = true;
            deadline = Instant::now() + debounce;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use notify::event::{AccessKind, CreateKind, ModifyKind, RemoveKind, RenameMode};

    use super::*;

    #[test]
    fn detects_unc_network_paths_without_flagging_local_verbatim() {
        assert!(is_network_path(Path::new(r"\\servidor\docs")));
        assert!(is_network_path(Path::new(r"\\?\UNC\servidor\docs")));
        assert!(is_network_path(Path::new("//servidor/docs")));
        assert!(!is_network_path(Path::new(r"\\?\C:\Users\ana\docs")));
        assert!(!is_network_path(Path::new(r"C:\Users\ana\docs")));
    }

    #[test]
    fn relevant_event_accepts_pdf_and_directory_mutations() {
        let exclude = vec!["**/.git/**".to_owned()];

        let pdf_create = Event::new(EventKind::Create(CreateKind::File))
            .add_path(PathBuf::from(r"C:\docs\informe.pdf"));
        assert!(is_relevant_event(&pdf_create, true, &exclude));

        let git_pdf = Event::new(EventKind::Create(CreateKind::File))
            .add_path(PathBuf::from(r"C:\docs\.git\interno.pdf"));
        assert!(!is_relevant_event(&git_pdf, true, &exclude));

        let pdf_rename = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)))
            .add_path(PathBuf::from(r"C:\docs\informe.pdf.crdownload"))
            .add_path(PathBuf::from(r"C:\docs\informe.PDF"));
        assert!(is_relevant_event(&pdf_rename, true, &exclude));

        let dir_remove = Event::new(EventKind::Remove(RemoveKind::Folder))
            .add_path(PathBuf::from(r"C:\docs\archivados"));
        assert!(is_relevant_event(&dir_remove, true, &exclude));

        let txt_write = Event::new(EventKind::Create(CreateKind::File))
            .add_path(PathBuf::from(r"C:\docs\notas.txt"));
        assert!(!is_relevant_event(&txt_write, true, &exclude));

        let pdf_access = Event::new(EventKind::Access(AccessKind::Read))
            .add_path(PathBuf::from(r"C:\docs\informe.pdf"));
        assert!(!is_relevant_event(&pdf_access, true, &exclude));

        let unc_pdf = Event::new(EventKind::Create(CreateKind::File))
            .add_path(PathBuf::from(r"\\nas\docs\informe.pdf"));
        assert!(!is_relevant_event(&unc_pdf, true, &exclude));
        assert!(is_relevant_event(&unc_pdf, false, &exclude));
    }

    #[test]
    fn debounce_batches_rapid_events_into_one_signal() {
        let (raw_tx, raw_rx) = mpsc::channel();
        let (sig_tx, sig_rx) = mpsc::channel();
        let wakes = Arc::new(AtomicUsize::new(0));
        let wakes_bg = Arc::clone(&wakes);

        let handle = std::thread::spawn(move || {
            debounce_loop(
                raw_rx,
                sig_tx,
                Duration::from_millis(60),
                true,
                &[],
                move || {
                    wakes_bg.fetch_add(1, Ordering::Relaxed);
                },
            );
        });

        for idx in 0..5 {
            let event = Event::new(EventKind::Create(CreateKind::File))
                .add_path(PathBuf::from(format!(r"C:\docs\archivo-{idx}.pdf")));
            raw_tx.send(Ok(event)).expect("send event");
            std::thread::sleep(Duration::from_millis(10));
        }

        sig_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("must emit one batched signal");
        assert!(
            sig_rx.recv_timeout(Duration::from_millis(120)).is_err(),
            "no debe emitir señales duplicadas para la misma ráfaga"
        );
        assert_eq!(wakes.load(Ordering::Relaxed), 1);

        drop(raw_tx);
        handle.join().expect("debounce thread must exit cleanly");
    }
}
