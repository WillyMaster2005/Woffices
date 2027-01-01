//! Control de instancia única y reenvío local de comandos entre procesos.
//!
//! Usa un bloqueo exclusivo de archivo (`std::fs::File::try_lock`) y un buzón
//! de archivos `.cmd` atómicos (`.tmp` → `.cmd`) dentro de `data_dir`. Sin red,
//! sin `unsafe` y sin dependencias externas: si la instancia principal muere, el
//! sistema operativo libera el bloqueo automáticamente.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use eframe::egui;

const LOCK_FILE_NAME: &str = "instance.lock";
const INBOX_DIR_NAME: &str = "instance-inbox";
const POLL_INTERVAL: Duration = Duration::from_millis(250);

/// Comando enviado por una segunda instancia hacia la instancia principal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstanceCommand {
    /// Trae la ventana existente al frente.
    Focus,
    /// Trae la ventana al frente y abre el PDF indicado en una pestaña nueva (y página opcional base 0).
    Open { path: PathBuf, page: Option<usize> },
}

/// Resultado de intentar tomar el bloqueo de instancia única.
pub enum AcquireOutcome {
    /// Esta es la instancia principal; debe conservar el guardia vivo.
    Primary(InstanceGuard),
    /// Ya había una instancia abierta y se le reenvió el comando.
    Forwarded,
}

/// Guardia que mantiene vivo el bloqueo exclusivo y controla el hilo lector.
pub struct InstanceGuard {
    _lock: File,
    inbox_dir: PathBuf,
    stop: Arc<AtomicBool>,
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl InstanceGuard {
    /// Inicia un hilo ligero que vigila el buzón y despierta la UI solo cuando
    /// llega un comando real (cero repintados en reposo).
    pub fn spawn_watcher(&self, ctx: egui::Context) -> io::Result<Receiver<InstanceCommand>> {
        let (tx, rx) = mpsc::channel();
        let inbox_dir = self.inbox_dir.clone();
        let stop = Arc::clone(&self.stop);
        thread::Builder::new()
            .name("instance-inbox-watcher".to_owned())
            .spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    let commands = drain_inbox(&inbox_dir);
                    if !commands.is_empty() {
                        let mut disconnected = false;
                        for command in commands {
                            if tx.send(command).is_err() {
                                disconnected = true;
                                break;
                            }
                        }
                        if disconnected {
                            break;
                        }
                        ctx.request_repaint();
                    }
                    thread::sleep(POLL_INTERVAL);
                }
            })?;
        Ok(rx)
    }
}

/// Intenta tomar el rol de instancia principal; si ya existe una, le reenvía
/// `Focus` o `Open(path)` de forma atómica.
pub fn acquire(
    data_dir: &Path,
    open: Option<&Path>,
    page: Option<usize>,
) -> io::Result<AcquireOutcome> {
    fs::create_dir_all(data_dir)?;
    let lock_path = data_dir.join(LOCK_FILE_NAME);
    let inbox_dir = data_dir.join(INBOX_DIR_NAME);

    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)?;

    match lock.try_lock() {
        Ok(()) => {
            // Descarta comandos huérfanos de una sesión anterior caída.
            let _ = fs::remove_dir_all(&inbox_dir);
            fs::create_dir_all(&inbox_dir)?;
            Ok(AcquireOutcome::Primary(InstanceGuard {
                _lock: lock,
                inbox_dir,
                stop: Arc::new(AtomicBool::new(false)),
            }))
        }
        Err(TryLockError::WouldBlock) => {
            let command = match open {
                Some(path) => InstanceCommand::Open {
                    path: resolve_path(path),
                    page,
                },
                None => InstanceCommand::Focus,
            };
            send_command(&inbox_dir, &command)?;
            Ok(AcquireOutcome::Forwarded)
        }
        Err(TryLockError::Error(error)) => Err(error),
    }
}

fn resolve_path(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

fn send_command(inbox_dir: &Path, command: &InstanceCommand) -> io::Result<()> {
    fs::create_dir_all(inbox_dir)?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    let stem = format!("cmd-{nanos:032}-{:010}", std::process::id());
    let tmp_path = inbox_dir.join(format!("{stem}.tmp"));
    let cmd_path = inbox_dir.join(format!("{stem}.cmd"));

    let payload = match command {
        InstanceCommand::Focus => "FOCUS\n".to_owned(),
        InstanceCommand::Open { path, page: None } => format!("OPEN\n{}", path.display()),
        InstanceCommand::Open {
            path,
            page: Some(page),
        } => format!("OPEN_PAGE\n{}\n{}", page.saturating_add(1), path.display()),
    };
    fs::write(&tmp_path, payload.as_bytes())?;
    fs::rename(&tmp_path, &cmd_path)?;
    Ok(())
}

fn drain_inbox(inbox_dir: &Path) -> Vec<InstanceCommand> {
    let Ok(entries) = fs::read_dir(inbox_dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("cmd"))
        .collect();
    files.sort();

    let mut commands = Vec::new();
    for path in files {
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        let _ = fs::remove_file(&path);
        if let Some(command) = parse_command(&content) {
            commands.push(command);
        }
    }
    commands
}

fn parse_command(content: &str) -> Option<InstanceCommand> {
    let trimmed = content.trim_end_matches(['\r', '\n']);
    if trimmed == "FOCUS" {
        return Some(InstanceCommand::Focus);
    }
    if let Some(rest) = trimmed.strip_prefix("OPEN_PAGE\n") {
        let (raw_page, raw_path) = rest.split_once('\n')?;
        let one_based = raw_page.trim().parse::<usize>().ok()?;
        let path = raw_path.trim();
        if one_based == 0 || path.is_empty() {
            return None;
        }
        return Some(InstanceCommand::Open {
            path: PathBuf::from(path),
            page: Some(one_based - 1),
        });
    }
    let rest = trimmed.strip_prefix("OPEN\n")?;
    let path = rest.trim();
    (!path.is_empty()).then(|| InstanceCommand::Open {
        path: PathBuf::from(path),
        page: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or(0);
            let path =
                std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
            fs::create_dir_all(&path).expect("debe crear carpeta temporal");
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn second_acquire_forwards_focus_and_open_to_primary() {
        let temp = TempDir::new("woffices-single-instance");
        let AcquireOutcome::Primary(guard) =
            acquire(&temp.0, None, None).expect("primera instancia")
        else {
            panic!("se esperaba la instancia principal");
        };

        assert!(matches!(
            acquire(&temp.0, None, None).expect("reenvío de foco"),
            AcquireOutcome::Forwarded
        ));
        let pdf = temp.0.join("guía.pdf");
        assert!(matches!(
            acquire(&temp.0, Some(&pdf), None).expect("reenvío de apertura"),
            AcquireOutcome::Forwarded
        ));
        assert!(matches!(
            acquire(&temp.0, Some(&pdf), Some(14)).expect("reenvío con página"),
            AcquireOutcome::Forwarded
        ));

        let commands = drain_inbox(&guard.inbox_dir);
        assert_eq!(
            commands,
            vec![
                InstanceCommand::Focus,
                InstanceCommand::Open {
                    path: pdf.clone(),
                    page: None,
                },
                InstanceCommand::Open {
                    path: pdf,
                    page: Some(14),
                },
            ]
        );
        assert!(drain_inbox(&guard.inbox_dir).is_empty());

        drop(guard);
        assert!(matches!(
            acquire(&temp.0, None, None).expect("reapertura tras liberar"),
            AcquireOutcome::Primary(_)
        ));
    }

    #[test]
    fn malformed_command_file_is_discarded_safely() {
        let temp = TempDir::new("woffices-single-instance-bad");
        let AcquireOutcome::Primary(guard) =
            acquire(&temp.0, None, None).expect("primera instancia")
        else {
            panic!("se esperaba la instancia principal");
        };
        fs::write(guard.inbox_dir.join("cmd-0.cmd"), "BASURA\n").expect("escribe comando inválido");
        fs::write(guard.inbox_dir.join("cmd-1.cmd"), "OPEN_PAGE\n0\nC:\\a.pdf")
            .expect("escribe página inválida");
        assert!(drain_inbox(&guard.inbox_dir).is_empty());
        assert!(
            !guard.inbox_dir.join("cmd-0.cmd").exists(),
            "el archivo inválido debe limpiarse"
        );
    }
}
