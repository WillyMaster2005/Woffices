//! Evaluación ligera de patrones glob de exclusión (`[library].exclude`).
//!
//! Soporta `**` (cero o más segmentos), `*` (cualquier carácter salvo `/`) y
//! `?` (un carácter salvo `/`). Normaliza `\` a `/` y compara sin distinguir
//! mayúsculas en ASCII para encajar con rutas de Windows sin dependencias extra.

use std::path::Path;

/// Indica si `path` (archivo o carpeta) coincide con alguno de `patterns`.
#[must_use]
pub fn is_excluded(path: &Path, is_dir: bool, patterns: &[String]) -> bool {
    if patterns.is_empty() {
        return false;
    }
    let normalized = normalize_path(path);
    let dir_candidate = is_dir.then(|| format!("{normalized}/"));
    patterns.iter().any(|pattern| {
        let pat = pattern.trim().replace('\\', "/").to_ascii_lowercase();
        if pat.is_empty() {
            return false;
        }
        glob_match(&pat, &normalized)
            || dir_candidate
                .as_deref()
                .is_some_and(|dir_path| glob_match(&pat, dir_path))
    })
}

fn normalize_path(path: &Path) -> String {
    let raw = woffices_core::strip_verbatim_prefix(&path.to_string_lossy());
    raw.replace('\\', "/")
        .trim_end_matches('/')
        .to_ascii_lowercase()
}

/// Coincidencia glob sobre slices de caracteres (sin regex ni backtracking exponencial).
fn glob_match(pattern: &str, text: &str) -> bool {
    let pat: Vec<char> = pattern.chars().collect();
    let txt: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0_usize, 0_usize);
    let mut star: Option<(usize, usize, bool)> = None;

    while ti < txt.len() {
        if pi + 1 < pat.len() && pat[pi] == '*' && pat[pi + 1] == '*' {
            // `**/` también debe coincidir con cero directorios.
            let next_pi = if pi + 2 < pat.len() && pat[pi + 2] == '/' {
                pi + 3
            } else {
                pi + 2
            };
            star = Some((next_pi, ti, true));
            pi = next_pi;
        } else if pi < pat.len() && pat[pi] == '*' {
            star = Some((pi + 1, ti, false));
            pi += 1;
        } else if pi < pat.len() && (pat[pi] == txt[ti] || (pat[pi] == '?' && txt[ti] != '/')) {
            pi += 1;
            ti += 1;
        } else if let Some((star_pi, star_ti, cross_slash)) = star {
            if !cross_slash && txt[star_ti] == '/' {
                return false;
            }
            let next_ti = star_ti + 1;
            star = Some((star_pi, next_ti, cross_slash));
            pi = star_pi;
            ti = next_ti;
        } else {
            return false;
        }
    }

    while pi < pat.len() {
        if pat[pi] == '*' {
            pi += 1;
        } else if pi + 1 < pat.len() && pat[pi] == '/' && pat[pi + 1] == '*' {
            pi += 2;
        } else {
            break;
        }
    }

    pi == pat.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_exclude_patterns_match_windows_paths() {
        let patterns = vec![
            "**/.git/**".to_owned(),
            "**/node_modules/**".to_owned(),
            "**/$RECYCLE.BIN/**".to_owned(),
        ];

        assert!(is_excluded(
            Path::new(r"C:\docs\.git\config.pdf"),
            false,
            &patterns
        ));
        assert!(is_excluded(Path::new(r"C:\docs\.git"), true, &patterns));
        assert!(is_excluded(
            Path::new(r"C:\proj\node_modules\pkg\manual.pdf"),
            false,
            &patterns
        ));
        assert!(is_excluded(
            Path::new(r"D:\$recycle.bin\S-1-5\viejo.pdf"),
            false,
            &patterns
        ));
        assert!(!is_excluded(
            Path::new(r"C:\docs\proyectos\informe.pdf"),
            false,
            &patterns
        ));
    }

    #[test]
    fn single_star_does_not_cross_directory_separators() {
        let patterns = vec!["C:/docs/*.tmp.pdf".to_owned()];
        assert!(is_excluded(
            Path::new(r"C:\docs\borrador.tmp.pdf"),
            false,
            &patterns
        ));
        assert!(!is_excluded(
            Path::new(r"C:\docs\sub\borrador.tmp.pdf"),
            false,
            &patterns
        ));
    }

    #[test]
    fn question_mark_matches_single_non_separator_char() {
        let patterns = vec!["**/cap-?.pdf".to_owned()];
        assert!(is_excluded(
            Path::new(r"C:\libro\cap-1.pdf"),
            false,
            &patterns
        ));
        assert!(!is_excluded(
            Path::new(r"C:\libro\cap-10.pdf"),
            false,
            &patterns
        ));
    }
}
