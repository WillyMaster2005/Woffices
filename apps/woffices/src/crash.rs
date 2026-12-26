//! Registro local y redactado de pánicos en `<data_dir>/crashes/`.
//!
//! Nunca envía datos por red, enmascara `%USERPROFILE%`/`%HOME%` como `<home>`
//! y conserva como máximo los últimos [`MAX_CRASH_REPORTS`] informes para no
//! acumular espacio en disco.

use std::backtrace::Backtrace;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const CRASH_DIR_NAME: &str = "crashes";
const MAX_CRASH_REPORTS: usize = 10;
const MAX_MESSAGE_BYTES: usize = 1024;
const MAX_BACKTRACE_BYTES: usize = 16_384;

static CRASH_SEQ: AtomicU64 = AtomicU64::new(1);

/// Instala un `panic` hook local que escribe un informe redactado y encadena
/// el hook previo para mantener la salida estándar de diagnóstico.
pub(crate) fn install(data_dir: PathBuf) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let report = build_panic_report(info);
        let _ = write_report(&data_dir, &report);
        previous(info);
    }));
}

/// Cuenta los informes de fallo locales `crash-*.log` existentes.
pub(crate) fn count_reports(data_dir: &Path) -> usize {
    let dir = data_dir.join(CRASH_DIR_NAME);
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| is_crash_log(&entry.path()))
        .count()
}

fn build_panic_report(info: &std::panic::PanicHookInfo<'_>) -> String {
    let thread = std::thread::current();
    let thread_name = thread.name().unwrap_or("unnamed");
    let location = info.location().map_or_else(
        || "desconocida".to_owned(),
        |loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()),
    );
    let message = panic_payload_message(info);
    let backtrace = Backtrace::capture();
    let backtrace_text = match backtrace.status() {
        std::backtrace::BacktraceStatus::Captured => backtrace.to_string(),
        _ => "no capturado (define RUST_BACKTRACE=1 para incluirlo)".to_owned(),
    };
    format_report(
        &crate::clock::now_rfc3339(),
        thread_name,
        &location,
        &message,
        &backtrace_text,
    )
}

fn panic_payload_message(info: &std::panic::PanicHookInfo<'_>) -> String {
    let payload = info.payload();
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_owned()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "pánico sin mensaje de texto".to_owned()
    }
}

fn format_report(
    timestamp: &str,
    thread_name: &str,
    location: &str,
    message: &str,
    backtrace: &str,
) -> String {
    let safe_location = crate::cli::redact_text(location);
    let redacted_message = crate::cli::redact_text(message);
    let safe_message = truncate_utf8(&redacted_message, MAX_MESSAGE_BYTES);
    let redacted_backtrace = crate::cli::redact_text(backtrace);
    let safe_backtrace = truncate_utf8(&redacted_backtrace, MAX_BACKTRACE_BYTES);
    format!(
        "Woffices Docs {}\nsistema: {} · {}\nfecha_utc: {timestamp}\nhilo: {thread_name}\nubicación: {safe_location}\nmensaje: {safe_message}\ntraza:\n{safe_backtrace}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
}

fn write_report(data_dir: &Path, report: &str) -> std::io::Result<PathBuf> {
    let dir = data_dir.join(CRASH_DIR_NAME);
    fs::create_dir_all(&dir)?;
    let epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let seq = CRASH_SEQ.fetch_add(1, Ordering::Relaxed);
    let stem = format!("crash-{epoch:032}-{}-{seq:04}", std::process::id());
    let tmp = dir.join(format!("{stem}.tmp"));
    let final_path = dir.join(format!("{stem}.log"));
    fs::write(&tmp, report.as_bytes())?;
    if fs::rename(&tmp, &final_path).is_err() {
        let _ = fs::remove_file(&tmp);
        fs::write(&final_path, report.as_bytes())?;
    }
    prune_old_reports(&dir);
    Ok(final_path)
}

fn prune_old_reports(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| is_crash_log(path))
        .collect();
    if files.len() <= MAX_CRASH_REPORTS {
        return;
    }
    files.sort();
    let excess = files.len().saturating_sub(MAX_CRASH_REPORTS);
    for old in files.into_iter().take(excess) {
        let _ = fs::remove_file(old);
    }
}

fn is_crash_log(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    name.starts_with("crash-") && name.ends_with(".log")
}

fn truncate_utf8(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_nanos());
            let path =
                std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
            fs::create_dir_all(&path).expect("crear carpeta temporal");
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn format_report_redacts_home_and_truncates_utf8_payload() {
        let home = std::env::var("USERPROFILE").unwrap_or_else(|_| r"C:\Users\Demo".to_owned());
        let loc = format!(r"{home}\src\main.rs:12:3");
        let long_msg = format!(r"falló en {home}\archivo.pdf {}", "á".repeat(800));
        let report = format_report("2026-12-25T22:00:00Z", "worker", &loc, &long_msg, "ok");
        if std::env::var_os("USERPROFILE").is_some() {
            assert!(report.contains("ubicación: <home>\\src\\main.rs:12:3"));
            assert!(
                !report.contains(&home),
                "no debe filtrar USERPROFILE: {report}"
            );
        }
        let msg_line = report
            .lines()
            .find(|line| line.starts_with("mensaje: "))
            .expect("línea de mensaje");
        assert!(msg_line.len() <= MAX_MESSAGE_BYTES + "mensaje: ".len());
    }

    #[test]
    fn write_report_rotates_beyond_max_reports_and_counts() {
        let temp = TempDir::new("woffices-crash-test");
        for i in 0..(MAX_CRASH_REPORTS + 4) {
            let _ = write_report(&temp.0, &format!("reporte {i}")).expect("escribir informe");
        }
        assert_eq!(count_reports(&temp.0), MAX_CRASH_REPORTS);
    }
}
