//! Subcomandos de línea de comandos: `--import`, `--search` y `--diagnose`.
//!
//! Son la puerta sin interfaz de la misma aplicación: abren el mismo catálogo y
//! no añaden red, hilos ni estado global. La salida va a la salida estándar y
//! los fallos a la de error, con código distinto de cero.

use std::io::Write;
use std::path::{Path, PathBuf};

use thiserror::Error;
use woffices_core::{DocumentFilter, DocumentStatus};
use woffices_search::{SearchIndex, parse_query};
use woffices_store::{CatalogStore, SCHEMA_VERSION, StoreError};
use woffices_ui::library::status_label;

use crate::app::{ImportSummary, import_into};
use crate::config;
use crate::paths::{PathError, Paths};

/// Texto de ayuda de la línea de comandos.
pub const USAGE: &str = "\
Woffices Docs

Uso:
  woffices                  Abre la biblioteca.
  woffices <archivo.pdf>    Abre la biblioteca y el documento.
  woffices --import <dir>   Importa una carpeta sin abrir la interfaz.
  woffices --search <texto> Busca por título o autor en el catálogo.
  woffices --diagnose       Imprime un diagnóstico sin datos personales.
  woffices --diagnose --out <archivo.txt>
                            Guarda el diagnóstico redactado en un archivo .txt.
  woffices --register-pdf   Añade Woffices a «Abrir con» para .pdf (sin cambiar el predeterminado).
  woffices --unregister-pdf Quita la asociación propia de Woffices para .pdf.
  woffices --help           Muestra esta ayuda.

Variables de entorno:
  WOFFICES_DATA_DIR  Sustituye el directorio de datos.
  WOFFICES_CONFIG    Sustituye la ruta de config.toml.";

/// Orden pedida en la línea de comandos.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Abre la interfaz, opcionalmente con un documento y página (base 0).
    OpenGui {
        /// Documento a abrir al arrancar.
        path: Option<PathBuf>,
        /// Página inicial opcional (base 0) desde enlaces `woffices-docs://`.
        page: Option<usize>,
    },
    /// Importa una carpeta sin abrir la interfaz.
    Import(PathBuf),
    /// Busca por título o autor.
    Search(String),
    /// Imprime un diagnóstico redactado (y opcionalmente lo guarda en `.txt`).
    Diagnose {
        /// Archivo de salida opcional (`.txt`).
        out: Option<PathBuf>,
    },
    /// Muestra la ayuda.
    Help,
    /// Registra Woffices en «Abrir con» para `.pdf` sin cambiar el predeterminado.
    RegisterPdf,
    /// Quita la entrada propia de Woffices de «Abrir con» para `.pdf`.
    UnregisterPdf,
    /// Modo interno: ejecuta PDFium aislado en un proceso hijo hablando por stdin/stdout.
    PdfWorker,
}

/// Fallo de un subcomando.
#[derive(Debug, Error)]
pub enum CliError {
    /// La línea de comandos no se entiende.
    #[error("{0}")]
    Usage(String),
    /// No se pudieron resolver las rutas del perfil.
    #[error("{0}")]
    Paths(#[from] PathError),
    /// El catálogo no se pudo abrir o leer.
    #[error("{0}")]
    Store(#[from] StoreError),
    /// La importación falló.
    #[error("{0}")]
    Import(String),
    /// La interfaz no pudo arrancar.
    #[error("{0}")]
    Gui(String),
    /// No se pudo escribir la salida.
    #[error("no se pudo escribir en la salida: {0}")]
    Output(#[from] std::io::Error),
    /// No se pudo registrar o quitar la asociación de `.pdf`.
    #[error("{0}")]
    Association(String),
}

/// Interpreta los argumentos, sin el nombre del programa.
///
/// # Errors
///
/// Devuelve [`CliError::Usage`] si falta el valor de una opción, si la opción no
/// se reconoce o si se piden dos subcomandos a la vez.
pub fn parse<I, S>(args: I) -> Result<Command, CliError>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut args = args.into_iter().map(Into::into);
    let mut command: Option<Command> = None;
    let mut diagnose_out: Option<PathBuf> = None;

    while let Some(arg) = args.next() {
        if arg == "--out" {
            let path = PathBuf::from(value(&mut args, "--out")?);
            if diagnose_out.is_some() {
                return Err(CliError::Usage(
                    "la opción --out se indicó más de una vez".to_owned(),
                ));
            }
            diagnose_out = Some(path);
            continue;
        }
        let parsed = match arg.as_str() {
            "--help" | "-h" => Command::Help,
            "--diagnose" => Command::Diagnose { out: None },
            "--register-pdf" => Command::RegisterPdf,
            "--unregister-pdf" => Command::UnregisterPdf,
            "--pdf-worker" => Command::PdfWorker,
            "--import" => Command::Import(PathBuf::from(value(&mut args, "--import")?)),
            "--search" => Command::Search(value(&mut args, "--search")?),
            other if other.starts_with("--") => {
                return Err(CliError::Usage(format!("opción desconocida: {other}")));
            }
            other => match crate::platform::parse_protocol_arg(other) {
                Some(Ok(crate::platform::ProtocolTarget::Library)) => Command::OpenGui {
                    path: None,
                    page: None,
                },
                Some(Ok(crate::platform::ProtocolTarget::OpenPdf { path, page })) => {
                    Command::OpenGui {
                        path: Some(path),
                        page,
                    }
                }
                Some(Err(error)) => return Err(CliError::Usage(error.to_string())),
                None => Command::OpenGui {
                    path: Some(PathBuf::from(other)),
                    page: None,
                },
            },
        };

        if command.is_some() {
            return Err(CliError::Usage(
                "solo se acepta un subcomando por ejecución".to_owned(),
            ));
        }
        command = Some(parsed);
    }

    match (command, diagnose_out) {
        (Some(Command::Diagnose { .. }), out) => Ok(Command::Diagnose { out }),
        (Some(other), None) => Ok(other),
        (None, None) => Ok(Command::OpenGui {
            path: None,
            page: None,
        }),
        (_, Some(_)) => Err(CliError::Usage(
            "la opción --out solo se puede usar junto a --diagnose".to_owned(),
        )),
    }
}

/// Registra o retira la asociación opt-in de `.pdf` en el perfil de Windows.
///
/// # Errors
///
/// Devuelve [`CliError::Association`] si no se puede escribir en el registro.
pub fn run_pdf_association(register: bool) -> Result<(), CliError> {
    if register {
        crate::platform::register_pdf_association()
    } else {
        crate::platform::unregister_pdf_association()
    }
    .map_err(|error| CliError::Association(error.to_string()))
}

/// Escribe la ayuda en la salida estándar.
///
/// # Errors
///
/// Devuelve [`CliError::Output`] si la salida estándar no admite escritura.
pub fn print_usage() -> Result<(), CliError> {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{USAGE}")?;
    Ok(())
}

/// Toma el valor que sigue a `flag`.
fn value<I: Iterator<Item = String>>(args: &mut I, flag: &str) -> Result<String, CliError> {
    args.next()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| CliError::Usage(format!("falta el valor de {flag}")))
}

/// Importa `folder` de forma recursiva y escribe el resumen.
///
/// # Errors
///
/// Devuelve [`CliError::Paths`] si no hay raíces de perfil, [`CliError::Store`]
/// si el catálogo no se abre y [`CliError::Import`] si el recorrido o la
/// escritura de fichas fallan.
pub fn run_import(folder: &Path) -> Result<(), CliError> {
    let paths = Paths::resolve()?;
    let catalog = CatalogStore::open(&paths.catalog)?;
    let summary: ImportSummary =
        import_into(&catalog, folder).map_err(|error| CliError::Import(error.to_string()))?;

    let mut out = std::io::stdout().lock();
    writeln!(out, "{}", summary.message())?;
    Ok(())
}

/// Busca por título, autor o contenido indexado y escribe las coincidencias.
///
/// # Errors
///
/// Devuelve [`CliError::Paths`] si no hay raíces de perfil, [`CliError::Store`]
/// si el catálogo no se puede consultar y [`CliError::Output`] si la salida
/// estándar no admite escritura.
pub fn run_search(query: &str) -> Result<(), CliError> {
    let paths = Paths::resolve()?;
    let catalog = CatalogStore::open(&paths.catalog)?;
    let mut out = std::io::stdout().lock();

    if let Ok(parsed) = parse_query(query.trim())
        && parsed.has_text_terms()
        && let Ok(index) = SearchIndex::open(&paths.index)
        && let Ok(hits) = index.search(&parsed, 50)
        && !hits.is_empty()
    {
        writeln!(out, "{} coincidencia(s) en contenido:", hits.len())?;
        for hit in hits {
            if let Ok(Some(document)) = catalog.get_document(&hit.doc_id) {
                writeln!(
                    out,
                    "  {} · Pág. {} · {} · {}",
                    document.title,
                    hit.page + 1,
                    status_label(document.status),
                    document.display_path
                )?;
            }
        }
        return Ok(());
    }

    let documents = catalog.query(&DocumentFilter::new().with_search(query))?;
    if documents.is_empty() {
        writeln!(out, "Sin coincidencias.")?;
        return Ok(());
    }

    writeln!(out, "{} coincidencia(s):", documents.len())?;
    for document in documents {
        writeln!(
            out,
            "  {} · {} · {} pág. · {}",
            document.title,
            status_label(document.status),
            document.page_count,
            document.display_path
        )?;
    }
    Ok(())
}

/// Imprime versiones, rutas redactadas, configuración y métricas del catálogo.
///
/// No incluye títulos, contenido ni rutas de usuario (`05-datos-y-configuracion.md`
/// §8): la base del perfil se sustituye por `<home>`.
///
/// # Errors
///
/// Devuelve [`CliError::Paths`] si no hay raíces de perfil, [`CliError::Store`]
/// si el catálogo no se puede leer y [`CliError::Output`] si la salida estándar
/// no admite escritura.
pub fn run_diagnose(out_path: Option<&Path>) -> Result<(), CliError> {
    use std::fmt::Write as _;

    let paths = Paths::resolve()?;
    let loaded = config::load(&paths.config_file);
    let catalog = CatalogStore::open(&paths.catalog)?;
    let documents = catalog.list_documents()?;

    let mut report = String::new();
    let _ = writeln!(report, "Woffices Docs {}", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(
        report,
        "sistema: {} · {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    let _ = writeln!(
        report,
        "catálogo: esquema {} (esta build soporta hasta {SCHEMA_VERSION})",
        catalog.schema_version()?
    );
    let _ = writeln!(report, "datos: {}", redact(&paths.data_dir));
    let _ = writeln!(report, "configuración: {}", redact(&paths.config_file));
    let catalog_bytes = std::fs::metadata(&paths.catalog).map_or(0, |metadata| metadata.len());
    let _ = writeln!(report, "catálogo en disco: {catalog_bytes} bytes");
    let texts_bytes = std::fs::metadata(&paths.texts).map_or(0, |metadata| metadata.len());
    let _ = writeln!(report, "textos en disco: {texts_bytes} bytes");
    let index_bytes = dir_size_bytes(&paths.index);
    let _ = writeln!(report, "índice en disco: {index_bytes} bytes");
    let thumb_stats = crate::thumb_cache::cache_stats(&paths.data_dir);
    let _ = writeln!(
        report,
        "caché de portadas: {} archivo(s), {} bytes",
        thumb_stats.files, thumb_stats.bytes
    );
    let crash_count = crate::crash::count_reports(&paths.data_dir);
    let _ = writeln!(report, "informes de fallo locales: {crash_count}");
    let ocr_caps = woffices_ocr::probe_capabilities(loaded.config.ocr.tesseract_path.as_deref());
    let _ = writeln!(
        report,
        "ocr windows: {} ({})",
        if ocr_caps.windows_available {
            "disponible"
        } else {
            "no disponible"
        },
        ocr_caps.windows_languages.join(", ")
    );
    let _ = writeln!(
        report,
        "ocr tesseract: {}",
        if ocr_caps.tesseract_path.is_some() {
            format!("disponible ({})", ocr_caps.tesseract_languages.join(", "))
        } else {
            "no detectado".to_owned()
        }
    );

    let mut pages = 0_u64;
    let mut size = 0_u64;
    for document in &documents {
        pages += u64::from(document.page_count);
        size += document.size_bytes;
    }

    let _ = writeln!(report, "documentos: {}", documents.len());
    for status in ALL_STATUSES {
        let count = documents
            .iter()
            .filter(|document| document.status == status)
            .count();
        if count > 0 {
            let _ = writeln!(report, "  {}: {count}", status_label(status));
        }
    }
    let _ = writeln!(report, "páginas declaradas: {pages}");
    let _ = writeln!(report, "tamaño declarado: {} bytes", size);
    let _ = writeln!(
        report,
        "raíces de biblioteca: {}",
        loaded.config.library.roots.len()
    );
    let _ = writeln!(
        report,
        "lector: page_theme={:?} · zoom={:?}",
        loaded.config.ui.page_theme, loaded.config.reader.default_zoom
    );
    let pdf_stats = woffices_pdf::pdf_worker_stats();
    let _ = writeln!(
        report,
        "pdf-worker: crashes(i/b/p)={}/{}/{} · timeouts={}/{}/{} · reopens={} · bg_recycles={} · coalesced={} · renders={} (last={}ms, p50={}ms, p95={}ms, max={}ms) · extractions={}",
        pdf_stats.interactive_crashes,
        pdf_stats.bg_crashes,
        pdf_stats.print_crashes,
        pdf_stats.interactive_timeouts,
        pdf_stats.bg_timeouts,
        pdf_stats.print_timeouts,
        pdf_stats.interactive_reopens,
        pdf_stats.bg_idle_recycles,
        pdf_stats.coalesced_requests,
        pdf_stats.completed_renders,
        pdf_stats.last_render_ms,
        pdf_stats.p50_render_ms,
        pdf_stats.p95_render_ms,
        pdf_stats.max_render_ms,
        pdf_stats.completed_extractions
    );

    if loaded.warnings.is_empty() {
        let _ = writeln!(report, "configuración: sin avisos");
    } else {
        let _ = writeln!(report, "configuración: {} aviso(s)", loaded.warnings.len());
        for warning in &loaded.warnings {
            let _ = writeln!(report, "  {}", redact_text(warning));
        }
    }

    {
        let mut out = std::io::stdout().lock();
        out.write_all(report.as_bytes())?;
    }

    if let Some(target) = out_path {
        if let Some(parent) = target.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let temp = target.with_extension("txt.tmp");
        std::fs::write(&temp, report.as_bytes())?;
        if let Err(err) = std::fs::rename(&temp, target) {
            let _ = std::fs::remove_file(&temp);
            return Err(CliError::Output(err));
        }
    }

    Ok(())
}

/// Suma el tamaño de los archivos regulares dentro de un directorio (acotado a 2 niveles).
fn dir_size_bytes(dir: &Path) -> u64 {
    fn walk(path: &Path, depth: u8) -> u64 {
        let Ok(entries) = std::fs::read_dir(path) else {
            return 0;
        };
        let mut total = 0_u64;
        for entry in entries.filter_map(Result::ok) {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_file() {
                total = total.saturating_add(meta.len());
            } else if meta.is_dir() && depth < 2 {
                total = total.saturating_add(walk(&entry.path(), depth + 1));
            }
        }
        total
    }
    walk(dir, 0)
}

/// Estados que informa el diagnóstico, en el orden del ciclo de ingesta.
const ALL_STATUSES: [DocumentStatus; 6] = [
    DocumentStatus::Pending,
    DocumentStatus::Extracting,
    DocumentStatus::Ready,
    DocumentStatus::Failed,
    DocumentStatus::Missing,
    DocumentStatus::Stale,
];

/// Directorio del perfil del usuario.
fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

/// Sustituye la raíz del perfil por `<home>`, tolerando prefijos `\\?\` y
/// respetando límites de separador (`C:\Users\Ana` no oculta `C:\Users\Anabel`).
fn redact(path: &Path) -> String {
    let raw = path.display().to_string();
    let text = woffices_core::strip_verbatim_prefix(&raw);
    let Some(home) = home_dir() else {
        return text;
    };
    redact_home_in_str(&text, &home.display().to_string(), true)
}

/// Enmascara apariciones de `%USERPROFILE%`/`%HOME%` dentro de un mensaje de aviso.
pub(crate) fn redact_text(input: &str) -> String {
    let Some(home) = home_dir() else {
        return input.to_owned();
    };
    let home_text = home.display().to_string();
    if home_text.is_empty() {
        return input.to_owned();
    }
    redact_home_in_str(input, &home_text, false)
}

fn redact_home_in_str(text: &str, home: &str, require_start: bool) -> String {
    if home.is_empty() {
        return text.to_owned();
    }
    let norm_home = home.replace('\\', "/").trim_end_matches('/').to_lowercase();
    if norm_home.is_empty() {
        return text.to_owned();
    }
    let text_chars: Vec<char> = text.chars().collect();
    let norm_chars: Vec<char> = text_chars
        .iter()
        .map(|&ch| {
            if ch == '\\' {
                '/'
            } else {
                ch.to_ascii_lowercase()
            }
        })
        .collect();
    let home_chars: Vec<char> = norm_home.chars().collect();

    let mut out = String::with_capacity(text.len());
    let mut i = 0_usize;
    while i < text_chars.len() {
        let can_match = (!require_start || i == 0)
            && i + home_chars.len() <= norm_chars.len()
            && norm_chars[i..i + home_chars.len()] == home_chars[..];
        let boundary_ok = can_match
            && norm_chars
                .get(i + home_chars.len())
                .is_none_or(|&next| next == '/');
        if boundary_ok {
            out.push_str("<home>");
            i += home_chars.len();
        } else {
            out.push(text_chars[i]);
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_args(args: &[&str]) -> Result<Command, CliError> {
        parse(args.iter().copied())
    }

    fn parsed(args: &[&str]) -> Option<Command> {
        parse_args(args).ok()
    }

    #[test]
    fn no_arguments_open_the_library() {
        assert_eq!(
            parsed(&[]),
            Some(Command::OpenGui {
                path: None,
                page: None,
            })
        );
    }

    #[test]
    fn a_plain_argument_is_a_document() {
        assert_eq!(
            parsed(&["C:/docs/uno.pdf"]),
            Some(Command::OpenGui {
                path: Some(PathBuf::from("C:/docs/uno.pdf")),
                page: None,
            })
        );
        assert_eq!(
            parsed(&["woffices-docs://library"]),
            Some(Command::OpenGui {
                path: None,
                page: None,
            })
        );
        assert_eq!(
            parsed(&["woffices-docs://open?path=C%3A%5Cdocs%5Cuno.pdf"]),
            Some(Command::OpenGui {
                path: Some(PathBuf::from(r"C:\docs\uno.pdf")),
                page: None,
            })
        );
        assert_eq!(
            parsed(&["woffices-docs://open?path=C%3A%5Cdocs%5Cuno.pdf&page=12"]),
            Some(Command::OpenGui {
                path: Some(PathBuf::from(r"C:\docs\uno.pdf")),
                page: Some(11),
            })
        );
        assert!(parse_args(&["woffices-docs://open?path=C%3A%5Cmal.exe"]).is_err());
        assert!(parse_args(&["woffices-docs://open?path=C%3A%5Cuno.pdf&page=0"]).is_err());
    }

    #[test]
    fn subcommands_take_their_value() {
        assert_eq!(
            parsed(&["--import", "C:/docs"]),
            Some(Command::Import(PathBuf::from("C:/docs")))
        );
        assert_eq!(
            parsed(&["--search", "presupuesto"]),
            Some(Command::Search("presupuesto".to_owned()))
        );
        assert_eq!(
            parsed(&["--diagnose"]),
            Some(Command::Diagnose { out: None })
        );
        assert_eq!(
            parsed(&["--diagnose", "--out", "informe.txt"]),
            Some(Command::Diagnose {
                out: Some(PathBuf::from("informe.txt")),
            })
        );
        assert_eq!(parsed(&["--help"]), Some(Command::Help));
        assert_eq!(parsed(&["--register-pdf"]), Some(Command::RegisterPdf));
        assert_eq!(parsed(&["--unregister-pdf"]), Some(Command::UnregisterPdf));
        assert_eq!(parsed(&["--pdf-worker"]), Some(Command::PdfWorker));
    }

    #[test]
    fn missing_values_and_unknown_flags_are_errors() {
        assert!(parse_args(&["--import"]).is_err());
        assert!(parse_args(&["--search", "  "]).is_err());
        assert!(parse_args(&["--diagnose", "--out"]).is_err());
        assert!(parse_args(&["--out", "informe.txt"]).is_err());
        assert!(parse_args(&["--borrar"]).is_err());
    }

    #[test]
    fn only_one_subcommand_is_accepted() {
        assert!(parse_args(&["--diagnose", "--search", "x"]).is_err());
    }

    #[test]
    fn redaction_hides_the_home_prefix() {
        let Some(home) = home_dir() else {
            return;
        };
        let path = home.join("Documents").join("uno.pdf");
        let text = redact(&path);
        if text != path.display().to_string() {
            assert!(text.starts_with("<home>"), "{text}");
        }
    }

    #[test]
    fn redaction_ignores_the_separator_style() {
        let Some(home) = home_dir() else {
            return;
        };
        let path = home.join("Documents").join("uno.pdf");
        let mixed = path.display().to_string().replacen('\\', "/", 1);
        assert!(redact(Path::new(&mixed)).starts_with("<home>"), "{mixed}");
    }

    #[test]
    fn redaction_handles_verbatim_prefix_and_separator_boundary() {
        assert_eq!(
            redact_home_in_str(r"C:\Users\Anabel\doc.pdf", r"C:\Users\Ana", true),
            r"C:\Users\Anabel\doc.pdf"
        );
        assert_eq!(
            redact_home_in_str(r"c:/users/ana/doc.pdf", r"C:\Users\Ana\", true),
            "<home>/doc.pdf"
        );
        assert_eq!(
            redact_home_in_str(
                r"Error en C:\Users\Ana\privado.toml",
                r"C:\Users\Ana",
                false
            ),
            "Error en <home>\\privado.toml"
        );
        let verbatim = PathBuf::from(r"\\?\C:\Users\Ana\Docs");
        let stripped = woffices_core::strip_verbatim_prefix(&verbatim.display().to_string());
        assert_eq!(
            redact_home_in_str(&stripped, r"C:\Users\Ana", true),
            r"<home>\Docs"
        );
    }
}
