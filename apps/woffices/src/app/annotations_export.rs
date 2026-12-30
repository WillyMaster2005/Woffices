//! Exportación portable de texto completo, notas, marcados y marcadores personales a Markdown o JSON.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use rustc_hash::FxHashMap;

use serde::Serialize;
use woffices_core::{AnnotationKind, PageAnnotation, PageText, PdfRect, UserBookmark};

/// Metadatos básicos del documento para la cabecera de exportación.
#[derive(Clone, Copy, Debug)]
pub(super) struct ExportDocMeta<'a> {
    pub(super) title: &'a str,
    pub(super) author: Option<&'a str>,
    pub(super) page_count: usize,
    pub(super) exported_at: &'a str,
}

#[derive(Serialize)]
struct JsonExport<'a> {
    title: &'a str,
    author: Option<&'a str>,
    page_count: usize,
    exported_at: &'a str,
    annotations: Vec<JsonAnnotation<'a>>,
    bookmarks: Vec<JsonBookmark<'a>>,
}

#[derive(Serialize)]
struct JsonAnnotation<'a> {
    page: usize,
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    quote: Option<&'a str>,
    contents: &'a str,
    color_rgb: Option<[f32; 3]>,
}

#[derive(Serialize)]
struct JsonBookmark<'a> {
    id: &'a str,
    page: u32,
    scroll_y: f32,
    label: &'a str,
    created_at: &'a str,
}

#[derive(Serialize)]
struct JsonTextExport<'a> {
    title: &'a str,
    author: Option<&'a str>,
    page_count: usize,
    exported_at: &'a str,
    pages: Vec<JsonTextPage<'a>>,
}

#[derive(Serialize)]
struct JsonTextPage<'a> {
    page: u32,
    text: &'a str,
}

fn kind_key(kind: AnnotationKind) -> &'static str {
    match kind {
        AnnotationKind::Note => "note",
        AnnotationKind::Highlight => "highlight",
        AnnotationKind::Underline => "underline",
        AnnotationKind::StrikeOut => "strikeout",
    }
}

fn kind_label(kind: AnnotationKind, english: bool) -> &'static str {
    match (kind, english) {
        (AnnotationKind::Note, false) => "Nota",
        (AnnotationKind::Note, true) => "Note",
        (AnnotationKind::Highlight, false) => "Resaltado",
        (AnnotationKind::Highlight, true) => "Highlight",
        (AnnotationKind::Underline, false) => "Subrayado",
        (AnnotationKind::Underline, true) => "Underline",
        (AnnotationKind::StrikeOut, false) => "Tachado",
        (AnnotationKind::StrikeOut, true) => "Strikeout",
    }
}

/// Extrae el texto del PDF ubicado bajo la caja `bounds` de una anotación de marcado.
///
/// Devuelve `None` si no hay caracteres dentro del área (p. ej. página sin capa
/// de texto o anotación vacía).
#[must_use]
pub(super) fn extract_quoted_text(page_text: &PageText, bounds: PdfRect) -> Option<String> {
    if !bounds.is_visible() || page_text.chars.is_empty() {
        return None;
    }
    let x0 = bounds.x - 1.0;
    let y0 = bounds.y - 1.5;
    let x1 = bounds.x + bounds.width + 1.0;
    let y1 = bounds.y + bounds.height + 1.5;

    let mut out = String::new();
    let mut prev: Option<(f32, f32, f32, f32)> = None;
    for ch in &page_text.chars {
        let cx = ch.x + ch.width.max(0.0) * 0.5;
        let cy = ch.y + ch.height.max(0.0) * 0.5;
        if cx < x0 || cx > x1 || cy < y0 || cy > y1 {
            continue;
        }
        if let Some((px_right, py, pw, ph)) = prev {
            let line_h = ph.max(ch.height).max(4.0);
            if (ch.y - py).abs() > line_h * 0.55 {
                if !out.ends_with('\n') && !out.is_empty() {
                    out.push(' ');
                }
            } else if ch.x - px_right > pw.max(ch.width).max(2.0) * 0.28
                && !out.ends_with(' ')
                && !ch.ch.is_whitespace()
            {
                out.push(' ');
            }
        }
        if ch.ch == '\r' || ch.ch == '\n' {
            if !out.ends_with(' ') && !out.is_empty() {
                out.push(' ');
            }
        } else {
            out.push(ch.ch);
        }
        prev = Some((
            ch.x + ch.width.max(0.0),
            ch.y,
            ch.width.max(0.0),
            ch.height.max(0.0),
        ));
    }

    let cleaned = out.split_whitespace().collect::<Vec<_>>().join(" ");
    (!cleaned.is_empty()).then_some(cleaned)
}

fn write_markdown_header(out: &mut String, meta: ExportDocMeta<'_>, english: bool) {
    let _ = writeln!(out, "# {}", meta.title);
    out.push('\n');
    if let Some(author) = meta.author.filter(|a| !a.trim().is_empty()) {
        let label = if english { "Author" } else { "Autor" };
        let _ = writeln!(out, "- **{label}:** {author}");
    }
    let pages_label = if english { "Pages" } else { "Páginas" };
    let exported_label = if english { "Exported" } else { "Exportado" };
    let _ = writeln!(out, "- **{pages_label}:** {}", meta.page_count);
    let _ = writeln!(out, "- **{exported_label}:** {}", meta.exported_at);
    out.push('\n');
}

/// Genera un documento Markdown legible con notas, citas marcadas y marcadores agrupados por página.
#[must_use]
pub(super) fn export_annotations_markdown(
    meta: ExportDocMeta<'_>,
    annotations: &[PageAnnotation],
    bookmarks: &[UserBookmark],
    quotes: &FxHashMap<(usize, usize), String>,
    english: bool,
) -> String {
    let mut out = String::new();
    write_markdown_header(&mut out, meta, english);

    let mut by_page: BTreeMap<usize, (Vec<&UserBookmark>, Vec<&PageAnnotation>)> = BTreeMap::new();
    for bm in bookmarks {
        by_page.entry(bm.page as usize).or_default().0.push(bm);
    }
    for annot in annotations {
        by_page.entry(annot.page).or_default().1.push(annot);
    }

    if by_page.is_empty() {
        out.push_str(if english {
            "_No annotations or bookmarks._\n"
        } else {
            "_Sin anotaciones ni marcadores._\n"
        });
        return out;
    }

    for (page, (page_bms, page_annots)) in by_page {
        let heading = if english { "Page" } else { "Página" };
        let _ = writeln!(out, "## {heading} {}", page + 1);
        out.push('\n');
        for bm in page_bms {
            let label = if english { "Bookmark" } else { "Marcador" };
            let _ = writeln!(out, "- **{label}:** {}", bm.label.trim());
        }
        for annot in page_annots {
            let kind = kind_label(annot.kind, english);
            let body = annot.contents.trim();
            let quote = quotes
                .get(&(annot.page, annot.annot_index))
                .map(String::as_str)
                .filter(|q| !q.is_empty());
            match (quote, !body.is_empty()) {
                (Some(q), true) => {
                    let note_label = if english { "Note" } else { "Nota" };
                    let single_line = body.replace('\r', "");
                    let formatted = single_line.replace('\n', "\n    > ");
                    let _ = writeln!(
                        out,
                        "- **{kind}:**\n  > {q}\n  - **{note_label}:**\n    > {formatted}"
                    );
                }
                (Some(q), false) => {
                    let _ = writeln!(out, "- **{kind}:**\n  > {q}");
                }
                (None, true) => {
                    let single_line = body.replace('\r', "");
                    let formatted = single_line.replace('\n', "\n  > ");
                    let _ = writeln!(out, "- **{kind}:**\n  > {formatted}");
                }
                (None, false) => {
                    let _ = writeln!(out, "- **{kind}**");
                }
            }
        }
        out.push('\n');
    }

    out
}

/// Genera una representación JSON estructurada de anotaciones (con citas) y marcadores.
///
/// # Errors
///
/// Devuelve [`serde_json::Error`] si la serialización falla.
pub(super) fn export_annotations_json(
    meta: ExportDocMeta<'_>,
    annotations: &[PageAnnotation],
    bookmarks: &[UserBookmark],
    quotes: &FxHashMap<(usize, usize), String>,
) -> Result<String, serde_json::Error> {
    let payload = JsonExport {
        title: meta.title,
        author: meta.author.filter(|a| !a.trim().is_empty()),
        page_count: meta.page_count,
        exported_at: meta.exported_at,
        annotations: annotations
            .iter()
            .map(|a| JsonAnnotation {
                page: a.page + 1,
                kind: kind_key(a.kind),
                quote: quotes
                    .get(&(a.page, a.annot_index))
                    .map(String::as_str)
                    .filter(|q| !q.is_empty()),
                contents: a.contents.trim(),
                color_rgb: a.color.map(|c| [c.r, c.g, c.b]),
            })
            .collect(),
        bookmarks: bookmarks
            .iter()
            .map(|b| JsonBookmark {
                id: &b.id,
                page: b.page + 1,
                scroll_y: b.scroll_y,
                label: b.label.trim(),
                created_at: &b.created_at,
            })
            .collect(),
    };
    serde_json::to_string_pretty(&payload)
}

/// Genera un archivo Markdown con el texto completo del documento agrupado por página.
#[must_use]
pub(super) fn export_document_text_markdown(
    meta: ExportDocMeta<'_>,
    pages: &[(u32, String)],
    english: bool,
) -> String {
    let mut out = String::new();
    write_markdown_header(&mut out, meta, english);

    if pages.is_empty() {
        out.push_str(if english {
            "_No extracted text available._\n"
        } else {
            "_No hay texto extraído disponible._\n"
        });
        return out;
    }

    let heading = if english { "Page" } else { "Página" };
    for (page_num, text) in pages {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            continue;
        }
        let _ = writeln!(out, "## {heading} {}\n", page_num + 1);
        out.push_str(trimmed);
        out.push_str("\n\n");
    }

    out
}

/// Genera una representación JSON estructurada con el texto completo por página.
///
/// # Errors
///
/// Devuelve [`serde_json::Error`] si la serialización falla.
pub(super) fn export_document_text_json(
    meta: ExportDocMeta<'_>,
    pages: &[(u32, String)],
) -> Result<String, serde_json::Error> {
    let payload = JsonTextExport {
        title: meta.title,
        author: meta.author.filter(|a| !a.trim().is_empty()),
        page_count: meta.page_count,
        exported_at: meta.exported_at,
        pages: pages
            .iter()
            .map(|(page_num, text)| JsonTextPage {
                page: page_num + 1,
                text: text.trim(),
            })
            .collect(),
    };
    serde_json::to_string_pretty(&payload)
}

/// Escribe un archivo de texto de forma atómica usando un temporal en el mismo directorio.
///
/// # Errors
///
/// Devuelve [`std::io::Error`] si falla la creación, escritura o renombre.
pub(super) fn write_text_atomic(path: &Path, content: &str) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(".tmp");
    let tmp_path = std::path::PathBuf::from(tmp);
    std::fs::write(&tmp_path, content.as_bytes())?;
    if let Err(err) = std::fs::rename(&tmp_path, path) {
        if path.exists() {
            std::fs::remove_file(path)?;
            std::fs::rename(&tmp_path, path)?;
        } else {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(err);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use woffices_core::{PdfColor, PdfRect, TextChar, TextStyle};

    fn sample_meta() -> ExportDocMeta<'static> {
        ExportDocMeta {
            title: "Manual de Pruebas",
            author: Some("Ana Pérez"),
            page_count: 12,
            exported_at: "2026-12-29T18:00:00Z",
        }
    }

    #[test]
    fn extract_quoted_text_reconstructs_words_inside_bounds() {
        let mk = |ch: char, x: f32| TextChar {
            ch,
            x,
            y: 40.0,
            width: 5.0,
            height: 10.0,
            style: TextStyle::default(),
        };
        let page = PageText {
            chars: vec![
                mk('H', 10.0),
                mk('o', 15.0),
                mk('l', 20.0),
                mk('a', 25.0),
                mk('m', 34.0),
                mk('u', 39.0),
                mk('n', 44.0),
                mk('d', 49.0),
                mk('o', 54.0),
                mk('X', 120.0),
            ],
            font_names: Vec::new(),
        };
        let quote = extract_quoted_text(&page, PdfRect::new(9.0, 39.0, 52.0, 12.0));
        assert_eq!(quote.as_deref(), Some("Hola mundo"));
        assert_eq!(
            extract_quoted_text(&page, PdfRect::new(200.0, 200.0, 20.0, 10.0)),
            None
        );
    }

    #[test]
    fn markdown_export_groups_annotations_quotes_and_bookmarks_by_page() {
        let annotations = vec![
            PageAnnotation {
                page: 3,
                annot_index: 0,
                kind: AnnotationKind::Note,
                bounds: PdfRect::new(0.0, 0.0, 20.0, 20.0),
                contents: "Revisar tabla\nsegunda línea".to_owned(),
                color: Some(PdfColor::rgba(1.0, 0.85, 0.2, 1.0)),
            },
            PageAnnotation {
                page: 1,
                annot_index: 0,
                kind: AnnotationKind::Underline,
                bounds: PdfRect::new(0.0, 0.0, 80.0, 12.0),
                contents: String::new(),
                color: None,
            },
            PageAnnotation {
                page: 1,
                annot_index: 1,
                kind: AnnotationKind::StrikeOut,
                bounds: PdfRect::new(0.0, 20.0, 80.0, 12.0),
                contents: "Obsoleto".to_owned(),
                color: None,
            },
        ];
        let bookmarks = vec![UserBookmark {
            id: "bm-1".to_owned(),
            document_id: "doc-1".to_owned(),
            page: 1,
            scroll_y: 42.0,
            label: "Resumen".to_owned(),
            created_at: "2026-12-29T17:00:00Z".to_owned(),
        }];
        let mut quotes = FxHashMap::default();
        quotes.insert((1, 0), "Frase subrayada".to_owned());
        quotes.insert((1, 1), "Texto anterior".to_owned());

        let md =
            export_annotations_markdown(sample_meta(), &annotations, &bookmarks, &quotes, false);
        assert!(md.contains("# Manual de Pruebas"));
        assert!(md.contains("- **Autor:** Ana Pérez"));
        assert!(md.contains("## Página 2"));
        assert!(md.contains("- **Marcador:** Resumen"));
        assert!(md.contains("- **Subrayado:**\n  > Frase subrayada"));
        assert!(md.contains("- **Tachado:**\n  > Texto anterior\n  - **Nota:**\n    > Obsoleto"));
        assert!(md.contains("## Página 4"));
        assert!(md.contains("- **Nota:**\n  > Revisar tabla\n  > segunda línea"));
        assert!(md.find("## Página 2").unwrap() < md.find("## Página 4").unwrap());
    }

    #[test]
    fn json_export_serializes_expected_fields_and_quotes() {
        let annotations = vec![PageAnnotation {
            page: 0,
            annot_index: 0,
            kind: AnnotationKind::Highlight,
            bounds: PdfRect::new(10.0, 10.0, 50.0, 12.0),
            contents: "Cita importante".to_owned(),
            color: Some(PdfColor::rgba(1.0, 0.9, 0.3, 1.0)),
        }];
        let bookmarks = vec![UserBookmark {
            id: "bm-1".to_owned(),
            document_id: "doc-1".to_owned(),
            page: 2,
            scroll_y: 120.0,
            label: "Anexo".to_owned(),
            created_at: "2026-12-29T17:00:00Z".to_owned(),
        }];
        let mut quotes = FxHashMap::default();
        quotes.insert((0, 0), "Fragmento original".to_owned());

        let raw = export_annotations_json(sample_meta(), &annotations, &bookmarks, &quotes)
            .expect("json");
        let parsed: serde_json::Value = serde_json::from_str(&raw).expect("parse");
        assert_eq!(parsed["title"], "Manual de Pruebas");
        assert_eq!(parsed["page_count"], 12);
        assert_eq!(parsed["annotations"][0]["page"], 1);
        assert_eq!(parsed["annotations"][0]["kind"], "highlight");
        assert_eq!(parsed["annotations"][0]["quote"], "Fragmento original");
        assert_eq!(parsed["bookmarks"][0]["page"], 3);
        assert_eq!(parsed["bookmarks"][0]["label"], "Anexo");
    }

    #[test]
    fn full_document_text_exports_markdown_and_json() {
        let pages = vec![
            (0, "Primer capítulo con contenido.".to_owned()),
            (1, "Segundo capítulo y conclusión.".to_owned()),
        ];
        let md = export_document_text_markdown(sample_meta(), &pages, false);
        assert!(md.contains("# Manual de Pruebas"));
        assert!(md.contains("## Página 1\n\nPrimer capítulo con contenido."));
        assert!(md.contains("## Página 2\n\nSegundo capítulo y conclusión."));

        let raw = export_document_text_json(sample_meta(), &pages).expect("text json");
        let parsed: serde_json::Value = serde_json::from_str(&raw).expect("parse");
        assert_eq!(parsed["pages"][0]["page"], 1);
        assert_eq!(parsed["pages"][0]["text"], "Primer capítulo con contenido.");
        assert_eq!(parsed["pages"][1]["page"], 2);
    }
}
