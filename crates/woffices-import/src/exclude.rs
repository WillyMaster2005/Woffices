//! Evaluación ligera de patrones glob de exclusión (`[library].exclude`).
//!
//! Soporta `**` (cero o más segmentos), `*` (cualquier carácter salvo `/`) y
//! `?` (un carácter salvo `/`). Normaliza `\` a `/` y compara sin distinguir
//! mayúsculas en ASCII para encajar con rutas de Windows sin dependencias extra.

use std::path::Path;

/// Patrones glob de exclusión precompilados para reutilizarlos en recorridos grandes.
#[derive(Clone, Debug, Default)]
pub struct CompiledExclude {
    patterns: Vec<Vec<char>>,
}

impl CompiledExclude {
    /// Normaliza y compila `patterns` una sola vez.
    #[must_use]
    pub fn compile(patterns: &[String]) -> Self {
        let patterns = patterns
            .iter()
            .map(|pattern| {
                pattern
                    .trim()
                    .replace('\\', "/")
                    .to_ascii_lowercase()
                    .chars()
                    .collect::<Vec<char>>()
            })
            .filter(|pat| !pat.is_empty())
            .collect();
        Self { patterns }
    }

    /// `true` si no hay patrones activos.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.patterns.is_empty()
    }

    /// Comprueba `path` reutilizando buffers externos (cero asignaciones en régimen estable).
    pub fn is_excluded_with_buf(
        &self,
        path: &Path,
        is_dir: bool,
        norm_buf: &mut String,
        text_chars: &mut Vec<char>,
    ) -> bool {
        if self.patterns.is_empty() {
            return false;
        }
        normalize_path_into(path, norm_buf);
        text_chars.clear();
        text_chars.extend(norm_buf.chars());
        let base_len = text_chars.len();
        if self
            .patterns
            .iter()
            .any(|pat| glob_match_chars(pat, text_chars))
        {
            return true;
        }
        if is_dir {
            text_chars.push('/');
            let matched = self
                .patterns
                .iter()
                .any(|pat| glob_match_chars(pat, text_chars));
            text_chars.truncate(base_len);
            return matched;
        }
        false
    }
}

/// Indica si `path` (archivo o carpeta) coincide con alguno de `patterns`.
#[must_use]
pub fn is_excluded(path: &Path, is_dir: bool, patterns: &[String]) -> bool {
    if patterns.is_empty() {
        return false;
    }
    let compiled = CompiledExclude::compile(patterns);
    let mut norm_buf = String::new();
    let mut text_chars = Vec::new();
    compiled.is_excluded_with_buf(path, is_dir, &mut norm_buf, &mut text_chars)
}

fn normalize_path_into(path: &Path, out: &mut String) {
    let raw = path.to_string_lossy();
    let stripped = woffices_core::strip_verbatim_prefix(&raw);
    out.clear();
    out.reserve(stripped.len());
    for ch in stripped.chars() {
        let mapped = if ch == '\\' {
            '/'
        } else {
            ch.to_ascii_lowercase()
        };
        out.push(mapped);
    }
    while out.ends_with('/') {
        out.pop();
    }
}

/// Coincidencia glob sobre slices de caracteres (sin regex ni backtracking exponencial).
fn glob_match_chars(pat: &[char], txt: &[char]) -> bool {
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
