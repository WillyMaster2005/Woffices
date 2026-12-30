//! Adaptador de `tesseract.exe` externo ejecutado como subproceso aislado.
//!
//! Envía la imagen como PGM binario `P5` por `stdin` y lee texto UTF-8 (o TSV)
//! por `stdout`: no escribe archivos temporales en disco, aplica timeout por
//! página y usa prioridad reducida sin abrir ventana de consola en Windows.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use woffices_core::{OcrPageResult, OcrWord, normalize_page_text};

use crate::encode_pgm_p5;
use crate::error::OcrError;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
#[cfg(target_os = "windows")]
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
const LIST_LANGS_TIMEOUT: Duration = Duration::from_secs(5);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Localiza `tesseract.exe` en la ruta indicada, `PATH` o rutas habituales de Windows.
pub(crate) fn find_executable(override_path: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = override_path.filter(|p| !p.as_os_str().is_empty()) {
        return path.is_file().then(|| path.to_path_buf());
    }

    let exe_name = if cfg!(target_os = "windows") {
        "tesseract.exe"
    } else {
        "tesseract"
    };

    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let candidate = dir.join(exe_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    #[cfg(target_os = "windows")]
    for fallback in [
        r"C:\Program Files\Tesseract-OCR\tesseract.exe",
        r"C:\Program Files (x86)\Tesseract-OCR\tesseract.exe",
    ] {
        let candidate = PathBuf::from(fallback);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    None
}

/// Consulta `tesseract --list-langs` devolviendo una lista ordenada de códigos.
pub(crate) fn list_languages(exe: &Path) -> Vec<String> {
    let mut cmd = Command::new(exe);
    cmd.arg("--list-langs")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    configure_background(&mut cmd);

    let Ok(mut child) = cmd.spawn() else {
        return Vec::new();
    };
    let deadline = Instant::now() + LIST_LANGS_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return Vec::new();
                }
                let mut stdout = String::new();
                if let Some(mut reader) = child.stdout.take() {
                    let _ = reader.read_to_string(&mut stdout);
                }
                return parse_list_langs(&stdout);
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(POLL_INTERVAL),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Vec::new();
            }
        }
    }
}

/// Ejecuta `tesseract stdin stdout` sobre un buffer `Gray8` sin crear archivos temporales.
#[expect(clippy::too_many_arguments)]
pub(crate) fn recognize_gray8(
    exe: &Path,
    page: u32,
    width: u32,
    height: u32,
    gray8: &[u8],
    requested_language: Option<&str>,
    timeout: Duration,
    with_words: bool,
) -> Result<OcrPageResult, OcrError> {
    let installed = list_languages(exe);
    let lang = resolve_tesseract_language(requested_language, &installed)?;

    let pgm = encode_pgm_p5(width, height, gray8);
    let mut cmd = Command::new(exe);
    cmd.args(["stdin", "stdout", "-l", &lang, "--psm", "3"]);
    if with_words {
        cmd.arg("tsv");
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    configure_background(&mut cmd);

    let mut child = cmd
        .spawn()
        .map_err(|error| OcrError::ProcessFailed(error.to_string()))?;

    let stdin_writer = child.stdin.take().map(|mut stdin| {
        std::thread::spawn(move || {
            let _ = stdin.write_all(&pgm);
        })
    });
    let stdout_reader = child.stdout.take().map(|mut stdout| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = stdout.read_to_end(&mut buf);
            buf
        })
    });
    let stderr_reader = child.stderr.take().map(|mut stderr| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = stderr.read_to_end(&mut buf);
            buf
        })
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(POLL_INTERVAL),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(OcrError::Timeout {
                    seconds: timeout.as_secs().max(1),
                });
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(OcrError::ProcessFailed(error.to_string()));
            }
        }
    };

    if let Some(handle) = stdin_writer {
        let _ = handle.join();
    }
    let stdout_bytes = stdout_reader
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let stderr_bytes = stderr_reader
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    if !status.success() {
        let err_msg = String::from_utf8_lossy(&stderr_bytes).trim().to_owned();
        let detail = if err_msg.is_empty() {
            format!("código de salida {:?}", status.code())
        } else {
            err_msg
        };
        return Err(OcrError::ProcessFailed(detail));
    }

    let raw = String::from_utf8_lossy(&stdout_bytes);
    let (raw_text, words) = if with_words {
        parse_tesseract_tsv(&raw, width, height)
    } else {
        (raw.into_owned(), Vec::new())
    };

    Ok(OcrPageResult {
        page,
        text: normalize_page_text(&raw_text),
        words,
        engine: "tesseract".to_owned(),
        language: lang,
    })
}

fn configure_background(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = cmd;
}

pub(crate) fn parse_list_langs(stdout: &str) -> Vec<String> {
    let mut langs = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("List of available languages")
            || trimmed.contains(' ')
        {
            continue;
        }
        langs.push(trimmed.to_owned());
    }
    langs.sort();
    langs.dedup();
    langs
}

pub(crate) fn resolve_tesseract_language(
    requested: Option<&str>,
    installed: &[String],
) -> Result<String, OcrError> {
    let mapped = requested
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(bcp47_to_tesseract);

    if let Some(code) = mapped {
        if installed.is_empty()
            || code
                .split('+')
                .all(|part| installed.iter().any(|lang| lang.eq_ignore_ascii_case(part)))
        {
            return Ok(code);
        }
        return Err(OcrError::LanguageUnavailable(code));
    }

    if installed.is_empty() {
        return Ok("eng".to_owned());
    }
    for preferred in ["spa", "eng"] {
        if installed.iter().any(|l| l == preferred) {
            return Ok(preferred.to_owned());
        }
    }
    Ok(installed[0].clone())
}

fn bcp47_to_tesseract(tag: &str) -> String {
    if tag.contains('+') {
        return tag
            .split('+')
            .map(bcp47_to_tesseract)
            .collect::<Vec<_>>()
            .join("+");
    }
    let low = tag.to_ascii_lowercase().replace('_', "-");
    let base = low.split('-').next().unwrap_or(&low);
    match base {
        "es" => "spa".to_owned(),
        "en" => "eng".to_owned(),
        "fr" => "fra".to_owned(),
        "de" => "deu".to_owned(),
        "pt" => "por".to_owned(),
        "it" => "ita".to_owned(),
        "nl" => "nld".to_owned(),
        "ca" => "cat".to_owned(),
        "gl" => "glg".to_owned(),
        "eu" => "eus".to_owned(),
        _ => base.to_owned(),
    }
}

pub(crate) fn parse_tesseract_tsv(tsv: &str, width: u32, height: u32) -> (String, Vec<OcrWord>) {
    let inv_w = 1.0_f32 / (width as f32);
    let inv_h = 1.0_f32 / (height as f32);
    let mut text = String::new();
    let mut words = Vec::new();
    let mut prev_block = None;
    let mut prev_par = None;
    let mut prev_line = None;

    for (idx, line) in tsv.lines().enumerate() {
        if idx == 0 {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 12 || cols[0] != "5" {
            continue;
        }
        let word = cols[11].trim();
        if word.is_empty() {
            continue;
        }
        let block = cols[2];
        let par = cols[3];
        let line_no = cols[4];

        if !text.is_empty() {
            if prev_block != Some(block) || prev_par != Some(par) {
                text.push_str("\n\n");
            } else if prev_line != Some(line_no) {
                text.push('\n');
            } else {
                text.push(' ');
            }
        }
        text.push_str(word);
        prev_block = Some(block);
        prev_par = Some(par);
        prev_line = Some(line_no);

        if let (Ok(left), Ok(top), Ok(w), Ok(h)) = (
            cols[6].parse::<f32>(),
            cols[7].parse::<f32>(),
            cols[8].parse::<f32>(),
            cols[9].parse::<f32>(),
        ) {
            words.push(OcrWord {
                text: word.to_owned(),
                x: (left * inv_w).clamp(0.0, 1.0),
                y: (top * inv_h).clamp(0.0, 1.0),
                width: (w * inv_w).clamp(0.0, 1.0),
                height: (h * inv_h).clamp(0.0, 1.0),
            });
        }
    }

    (text, words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_list_langs_and_maps_bcp47_codes() {
        let out = "List of available languages in \"C:\\tessdata\" (3):\r\neng\r\nspa\r\nosd\r\n";
        let langs = parse_list_langs(out);
        assert_eq!(langs, vec!["eng", "osd", "spa"]);
        assert_eq!(
            resolve_tesseract_language(Some("es-ES"), &langs).ok(),
            Some("spa".to_owned())
        );
        assert_eq!(
            resolve_tesseract_language(Some("es+en"), &langs).ok(),
            Some("spa+eng".to_owned())
        );
        assert!(resolve_tesseract_language(Some("ja"), &langs).is_err());
    }

    #[test]
    fn parses_tesseract_tsv_words_and_paragraphs() {
        let tsv = "\
level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext
5\t1\t1\t1\t1\t1\t10\t20\t50\t12\t95\tHola
5\t1\t1\t1\t1\t2\t70\t20\t60\t12\t92\tmundo
5\t1\t1\t2\t1\t1\t10\t60\t40\t12\t90\tFin
";
        let (text, words) = parse_tesseract_tsv(tsv, 200, 100);
        assert_eq!(text, "Hola mundo\n\nFin");
        assert_eq!(words.len(), 3);
        assert!((words[0].x - 0.05).abs() < 1e-4);
        assert!((words[0].y - 0.20).abs() < 1e-4);
    }

    #[test]
    fn missing_override_executable_returns_none() {
        assert_eq!(
            find_executable(Some(Path::new(r"Z:\definitely-missing\tesseract.exe"))),
            None
        );
    }
}
