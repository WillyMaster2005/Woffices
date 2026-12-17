//! Parser de consultas para la búsqueda local (`03-diseno-detallado.md` §7.4).

use crate::error::QueryError;

/// Longitud máxima permitida para una consulta en caracteres.
pub const MAX_QUERY_CHARS: usize = 256;

/// Número máximo de términos o filtros por consulta.
pub const MAX_QUERY_TERMS: usize = 16;

/// Filtro `is:` soportado por la gramática.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IsFilter {
    Favorite,
    Unread,
    Read,
    Missing,
    Failed,
    Scanned,
}

/// Consulta ya validada y descompuesta en términos, frases y filtros.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedQuery {
    /// Palabras sueltas.
    pub words: Vec<String>,
    /// Frases exactas entre comillas.
    pub phrases: Vec<String>,
    /// Filtros `tag:<valor>`.
    pub tags: Vec<String>,
    /// Filtros `is:<estado>`.
    pub is_filters: Vec<IsFilter>,
    /// Filtro `after:AAAA-MM-DD`.
    pub after: Option<String>,
    /// Filtro `before:AAAA-MM-DD`.
    pub before: Option<String>,
    /// Filtros `path:<subcadena>`.
    pub paths: Vec<String>,
}

impl ParsedQuery {
    /// `true` si no hay palabras, frases ni filtros.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
            && self.phrases.is_empty()
            && self.tags.is_empty()
            && self.is_filters.is_empty()
            && self.after.is_none()
            && self.before.is_none()
            && self.paths.is_empty()
    }

    /// Términos textuales (palabras y frases) para construir extractos.
    #[must_use]
    pub fn text_terms(&self) -> Vec<String> {
        let mut out = Vec::with_capacity(self.words.len() + self.phrases.len());
        out.extend(self.phrases.iter().cloned());
        out.extend(self.words.iter().cloned());
        out
    }

    /// `true` si hay al menos una palabra o frase textual que buscar en Tantivy.
    #[must_use]
    pub fn has_text_terms(&self) -> bool {
        !self.words.is_empty() || !self.phrases.is_empty()
    }
}

/// Interpreta una consulta escrita por el usuario.
///
/// # Errors
///
/// Devuelve [`QueryError`] si supera los límites de longitud/términos o si un
/// filtro tiene sintaxis o fecha inválida.
pub fn parse_query(input: &str) -> Result<ParsedQuery, QueryError> {
    let char_len = input.chars().count();
    if char_len > MAX_QUERY_CHARS {
        return Err(QueryError::TooLong {
            found: char_len,
            max: MAX_QUERY_CHARS,
        });
    }

    let mut parsed = ParsedQuery::default();
    let mut term_count = 0_usize;
    let bytes = input.as_bytes();
    let mut i = 0_usize;

    while i < bytes.len() {
        while i < bytes.len() && input[i..].chars().next().is_some_and(char::is_whitespace) {
            i += input[i..].chars().next().map_or(1, char::len_utf8);
        }
        if i >= bytes.len() {
            break;
        }

        let start_pos = i;
        term_count += 1;
        if term_count > MAX_QUERY_TERMS {
            return Err(QueryError::TooManyTerms {
                max: MAX_QUERY_TERMS,
                position: start_pos,
            });
        }

        if bytes[i] == b'"' {
            if let Some(rel_end) = input[i + 1..].find('"') {
                let phrase = input[i + 1..i + 1 + rel_end].trim();
                if !phrase.is_empty() {
                    parsed.phrases.push(phrase.to_owned());
                }
                i = i + 1 + rel_end + 1;
            } else {
                // Comilla sin cerrar: tratar como palabra literal (`03-diseno-detallado.md` §7.4).
                let word = input[i + 1..].trim();
                if !word.is_empty() {
                    parsed.words.push(word.to_owned());
                }
                break;
            }
            continue;
        }

        let token_end = find_token_end(input, i);
        let token = &input[i..token_end];
        i = token_end;

        if let Some((prefix, rest)) = token.split_once(':') {
            let filter_name = prefix.to_ascii_lowercase();
            if matches!(
                filter_name.as_str(),
                "tag" | "is" | "after" | "before" | "path"
            ) {
                let value = if let Some(stripped) = rest.strip_prefix('"') {
                    if let Some(end_quote) = stripped.find('"') {
                        stripped[..end_quote].to_owned()
                    } else {
                        stripped.to_owned()
                    }
                } else {
                    rest.to_owned()
                };

                if value.trim().is_empty() {
                    return Err(QueryError::EmptyFilterValue {
                        filter: filter_name,
                        position: start_pos,
                    });
                }

                match filter_name.as_str() {
                    "tag" => parsed.tags.push(value),
                    "path" => parsed.paths.push(value),
                    "is" => {
                        let flag = match value.to_ascii_lowercase().as_str() {
                            "favorite" | "favorito" => IsFilter::Favorite,
                            "unread" | "sin_leer" => IsFilter::Unread,
                            "read" | "leido" | "leído" => IsFilter::Read,
                            "missing" | "faltante" => IsFilter::Missing,
                            "failed" | "fallido" => IsFilter::Failed,
                            "scanned" | "sin_texto" => IsFilter::Scanned,
                            _ => {
                                return Err(QueryError::UnknownIsValue {
                                    value,
                                    position: start_pos,
                                });
                            }
                        };
                        parsed.is_filters.push(flag);
                    }
                    "after" => {
                        validate_iso_date(&value, start_pos)?;
                        parsed.after = Some(value);
                    }
                    "before" => {
                        validate_iso_date(&value, start_pos)?;
                        parsed.before = Some(value);
                    }
                    _ => {}
                }
                continue;
            }
        }

        parsed.words.push(token.to_owned());
    }

    Ok(parsed)
}

fn find_token_end(input: &str, start: usize) -> usize {
    let mut i = start;
    let mut in_quotes = false;
    while i < input.len() {
        let Some(ch) = input[i..].chars().next() else {
            break;
        };
        if ch == '"' {
            in_quotes = !in_quotes;
        } else if ch.is_whitespace() && !in_quotes {
            break;
        }
        i += ch.len_utf8();
    }
    i
}

fn validate_iso_date(value: &str, position: usize) -> Result<(), QueryError> {
    let bytes = value.as_bytes();
    let valid_len = bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[0..4].iter().all(u8::is_ascii_digit)
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[8..10].iter().all(u8::is_ascii_digit);
    if !valid_len {
        return Err(QueryError::InvalidDate {
            value: value.to_owned(),
            position,
        });
    }
    let month: u8 = value[5..7].parse().unwrap_or(0);
    let day: u8 = value[8..10].parse().unwrap_or(0);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return Err(QueryError::InvalidDate {
            value: value.to_owned(),
            position,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_words_phrases_and_filters() {
        let q = parse_query(
            r#"contrato "cláusula de confidencialidad" tag:Legal is:favorite after:2026-01-15"#,
        )
        .expect("valid query");
        assert_eq!(q.words, ["contrato"]);
        assert_eq!(q.phrases, ["cláusula de confidencialidad"]);
        assert_eq!(q.tags, ["Legal"]);
        assert_eq!(q.is_filters, [IsFilter::Favorite]);
        assert_eq!(q.after.as_deref(), Some("2026-01-15"));
    }

    #[test]
    fn rejects_invalid_dates_and_empty_filters() {
        assert!(matches!(
            parse_query("after:2026-99-01"),
            Err(QueryError::InvalidDate { .. })
        ));
        assert!(matches!(
            parse_query("tag:"),
            Err(QueryError::EmptyFilterValue { .. })
        ));
        assert!(matches!(
            parse_query("is:unknown"),
            Err(QueryError::UnknownIsValue { .. })
        ));
    }

    #[test]
    fn enforces_length_and_term_limits() {
        let long = "a".repeat(MAX_QUERY_CHARS + 1);
        assert!(matches!(
            parse_query(&long),
            Err(QueryError::TooLong { .. })
        ));

        let many = (0..=MAX_QUERY_TERMS)
            .map(|i| format!("t{i}"))
            .collect::<Vec<_>>()
            .join(" ");
        assert!(matches!(
            parse_query(&many),
            Err(QueryError::TooManyTerms { .. })
        ));
    }
}
