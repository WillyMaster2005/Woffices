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
  woffices --register-pdf   Añade Woffices a «Abrir con» para .pdf (sin cambiar el predeterminado).
  woffices --unregister-pdf Quita la asociación propia de Woffices para .pdf.
  woffices --help           Muestra esta ayuda.

Variables de entorno:
  WOFFICES_DATA_DIR  Sustituye el directorio de datos.
  WOFFICES_CONFIG    Sustituye la ruta de config.toml.";

/// Orden pedida en la línea de comandos.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Abre la interfaz, opcionalmente con un documento.
    OpenGui {
        /// Documento a abrir al arrancar.
        path: Option<PathBuf>,
    },
    /// Importa una carpeta sin abrir la interfaz.
    Import(PathBuf),
    /// Busca por título o autor.
    Search(String),
    /// Imprime un diagnóstico redactado.
    Diagnose,
    /// Muestra la ayuda.
    Help,
    /// Registra Woffices en «Abrir con» para `.pdf` sin cambiar el predeterminado.
    RegisterPdf,
    /// Quita la entrada propia de Woffices de «Abrir con» para `.pdf`.
    UnregisterPdf,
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

    while let Some(arg) = args.next() {
        let parsed = match arg.as_str() {
            "--help" | "-h" => Command::Help,
            "--diagnose" => Command::Diagnose,
            "--register-pdf" => Command::RegisterPdf,
            "--unregister-pdf" => Command::UnregisterPdf,
            "--import" => Command::Import(PathBuf::from(value(&mut args, "--import")?)),
            "--search" => Command::Search(value(&mut args, "--search")?),
            other if other.starts_with("--") => {
                return Err(CliError::Usage(format!("opción desconocida: {other}")));
            }
            other => match crate::platform::parse_protocol_arg(other) {
                Some(Ok(crate::platform::ProtocolTarget::Library)) => {
                    Command::OpenGui { path: None }
                }
                Some(Ok(crate::platform::ProtocolTarget::OpenPdf(path))) => {
                    Command::OpenGui { path: Some(path) }
                }
                Some(Err(message)) => return Err(CliError::Usage(message)),
                None => Command::OpenGui {
                    path: Some(PathBuf::from(other)),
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

    Ok(command.unwrap_or(Command::OpenGui { path: None }))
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
    .map_err(CliError::Association)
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
    let summary: ImportSummary = import_into(&catalog, folder).map_err(CliError::Import)?;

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
pub fn run_diagnose() -> Result<(), CliError> {
    let paths = Paths::resolve()?;
    let loaded = config::load(&paths.config_file);
    let catalog = CatalogStore::open(&paths.catalog)?;
    let documents = catalog.list_documents()?;

    let mut out = std::io::stdout().lock();
    writeln!(out, "Woffices Docs {}", env!("CARGO_PKG_VERSION"))?;
    writeln!(
        out,
        "sistema: {} · {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    )?;
    writeln!(
        out,
        "catálogo: esquema {} (esta build soporta hasta {SCHEMA_VERSION})",
        catalog.schema_version()?
    )?;
    writeln!(out, "datos: {}", redact(&paths.data_dir))?;
    writeln!(out, "configuración: {}", redact(&paths.config_file))?;
    let catalog_bytes = std::fs::metadata(&paths.catalog).map_or(0, |metadata| metadata.len());
    writeln!(out, "catálogo en disco: {catalog_bytes} bytes")?;

    let mut pages = 0_u64;
    let mut size = 0_u64;
    for document in &documents {
        pages += u64::from(document.page_count);
        size += document.size_bytes;
    }

    writeln!(out, "documentos: {}", documents.len())?;
    for status in ALL_STATUSES {
        let count = documents
            .iter()
            .filter(|document| document.status == status)
            .count();
        if count > 0 {
            writeln!(out, "  {}: {count}", status_label(status))?;
        }
    }
    writeln!(out, "páginas declaradas: {pages}")?;
    writeln!(out, "tamaño declarado: {} bytes", size)?;
    writeln!(
        out,
        "raíces de biblioteca: {}",
        loaded.config.library.roots.len()
    )?;
    writeln!(
        out,
        "lector: page_theme={:?} · zoom={:?}",
        loaded.config.ui.page_theme, loaded.config.reader.default_zoom
    )?;

    if loaded.warnings.is_empty() {
        writeln!(out, "configuración: sin avisos")?;
    } else {
        writeln!(out, "configuración: {} aviso(s)", loaded.warnings.len())?;
        for warning in &loaded.warnings {
            writeln!(out, "  {warning}")?;
        }
    }
    Ok(())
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

/// Sustituye la raíz del perfil por `<home>`.
///
/// La comparación ignora el estilo de separadores y las mayúsculas: en Windows
/// `%USERPROFILE%` usa `\` y `Path::display` puede mezclar los dos.
fn redact(path: &Path) -> String {
    let text = path.display().to_string();
    let Some(home) = home_dir() else {
        return text;
    };
    let home = home.display().to_string();
    if home.is_empty() {
        return text;
    }

    let normalize = |value: &str| value.replace('\\', "/").to_lowercase();
    if !normalize(&text).starts_with(&normalize(&home)) {
        return text;
    }

    // Se corta por caracteres, no por bytes: nunca parte un nombre no ASCII.
    let prefix = home.chars().count();
    let rest: String = text.chars().skip(prefix).collect();
    format!("<home>{rest}")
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
        assert_eq!(parsed(&[]), Some(Command::OpenGui { path: None }));
    }

    #[test]
    fn a_plain_argument_is_a_document() {
        assert_eq!(
            parsed(&["C:/docs/uno.pdf"]),
            Some(Command::OpenGui {
                path: Some(PathBuf::from("C:/docs/uno.pdf"))
            })
        );
        assert_eq!(
            parsed(&["woffices-docs://library"]),
            Some(Command::OpenGui { path: None })
        );
        assert_eq!(
            parsed(&["woffices-docs://open?path=C%3A%5Cdocs%5Cuno.pdf"]),
            Some(Command::OpenGui {
                path: Some(PathBuf::from(r"C:\docs\uno.pdf"))
            })
        );
        assert!(parse_args(&["woffices-docs://open?path=C%3A%5Cmal.exe"]).is_err());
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
        assert_eq!(parsed(&["--diagnose"]), Some(Command::Diagnose));
        assert_eq!(parsed(&["--help"]), Some(Command::Help));
        assert_eq!(parsed(&["--register-pdf"]), Some(Command::RegisterPdf));
        assert_eq!(parsed(&["--unregister-pdf"]), Some(Command::UnregisterPdf));
    }

    #[test]
    fn missing_values_and_unknown_flags_are_errors() {
        assert!(parse_args(&["--import"]).is_err());
        assert!(parse_args(&["--search", "  "]).is_err());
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
}
