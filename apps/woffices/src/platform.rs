//! Acciones que dependen del sistema operativo.
//!
//! Viven en la capa de aplicación para que `woffices-ui` siga sin conocer el
//! sistema: la vista pide «mostrar en el Explorador» y aquí se resuelve. El
//! objetivo es Windows 10/11 x64.

use std::path::Path;

use thiserror::Error;

/// Error tipado de las acciones dependientes del sistema operativo.
#[derive(Debug, Error)]
pub(crate) enum PlatformError {
    /// Acción disponible únicamente en Windows.
    #[cfg(not(target_os = "windows"))]
    #[error("{0} solo está disponible en Windows.")]
    UnsupportedPlatform(&'static str),
    /// El archivo o carpeta solicitado ya no existe en disco.
    #[cfg(target_os = "windows")]
    #[error("{0}")]
    NotFound(&'static str),
    /// Error de E/S o invocación del shell/registro de Windows.
    #[cfg(target_os = "windows")]
    #[error("{context}: {source}")]
    Io {
        context: &'static str,
        #[source]
        source: std::io::Error,
    },
    /// Fallo sin `std::io::Error` devuelto por una utilidad del sistema.
    #[cfg(target_os = "windows")]
    #[error("{0}")]
    Failed(&'static str),
    /// Enlace de protocolo `woffices-docs://` malformado o no permitido.
    #[error("{0}")]
    InvalidProtocol(String),
}

#[cfg(target_os = "windows")]
impl PlatformError {
    const fn io(context: &'static str, source: std::io::Error) -> Self {
        Self::Io { context, source }
    }
}

/// Abre el Explorador con `path` ya seleccionado.
///
/// # Errors
///
/// Devuelve [`PlatformError`] cuando el archivo ya no está en su ruta o el
/// sistema no puede iniciar el Explorador.
#[cfg(target_os = "windows")]
pub(crate) fn reveal_in_explorer(path: &Path) -> Result<(), PlatformError> {
    use std::os::windows::process::CommandExt;

    if !path.is_file() {
        return Err(PlatformError::NotFound(
            "No se pudo mostrar el archivo: ya no está en su ruta.",
        ));
    }

    // Explorer espera `/select,"C:\ruta con espacios\documento.pdf"` como un
    // solo argumento y sin el entrecomillado de Rust, de ahí `raw_arg`.
    std::process::Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{}\"", path.display()))
        .spawn()
        .map(|_child| ())
        .map_err(|error| PlatformError::io("No se pudo abrir el Explorador", error))
}

/// Abre el Explorador con `path` ya seleccionado.
///
/// # Errors
///
/// Siempre falla fuera de Windows: el producto solo se distribuye para Windows.
#[cfg(not(target_os = "windows"))]
pub(crate) fn reveal_in_explorer(_path: &Path) -> Result<(), PlatformError> {
    Err(PlatformError::UnsupportedPlatform(
        "Mostrar en el Explorador",
    ))
}

/// Muestra el selector nativo «Abrir con…» de Windows (`RF-LEC-05`).
///
/// Evita `explorer.exe <pdf>` porque, si cualquier copia de Woffices (por
/// ejemplo la instalada mientras se ejecuta un build debug) es el lector
/// predeterminado de `.pdf`, el archivo volvería a abrirse en una pestaña de
/// esta misma ventana.
#[cfg(target_os = "windows")]
pub(crate) fn open_in_external_viewer(path: &Path) -> Result<(), PlatformError> {
    use std::os::windows::process::CommandExt;

    if !path.is_file() {
        return Err(PlatformError::NotFound(
            "No se pudo abrir el archivo: ya no está en su ruta.",
        ));
    }

    // `OpenAs_RunDLL` lee la ruta literal tras la coma sin comillas, incluso con espacios.
    std::process::Command::new("rundll32.exe")
        .raw_arg(format!("shell32.dll,OpenAs_RunDLL {}", path.display()))
        .spawn()
        .map(|_child| ())
        .map_err(|error| PlatformError::io("No se pudo abrir el selector del sistema", error))
}

/// Respaldo fuera de Windows.
#[cfg(not(target_os = "windows"))]
pub(crate) fn open_in_external_viewer(_path: &Path) -> Result<(), PlatformError> {
    Err(PlatformError::UnsupportedPlatform(
        "Abrir con otra aplicación",
    ))
}

/// Abre `folder` en el Explorador de Windows.
///
/// # Errors
///
/// Devuelve [`PlatformError`] si la carpeta no existe o el sistema no puede
/// iniciar el Explorador.
#[cfg(target_os = "windows")]
pub(crate) fn open_folder(folder: &Path) -> Result<(), PlatformError> {
    if !folder.is_dir() {
        return Err(PlatformError::NotFound(
            "No se pudo abrir la carpeta: ya no existe.",
        ));
    }
    std::process::Command::new("explorer.exe")
        .arg(folder)
        .spawn()
        .map(|_child| ())
        .map_err(|error| PlatformError::io("No se pudo abrir el Explorador", error))
}

/// Abre `folder` en el Explorador de Windows.
///
/// # Errors
///
/// Siempre falla fuera de Windows: el producto solo se distribuye para Windows.
#[cfg(not(target_os = "windows"))]
pub(crate) fn open_folder(_folder: &Path) -> Result<(), PlatformError> {
    Err(PlatformError::UnsupportedPlatform("Abrir carpetas"))
}

/// Envía un archivo a la Papelera de reciclaje de Windows sin eliminarlo permanentemente.
///
/// Pasa la ruta mediante una variable de entorno para evitar cualquier problema
/// con comillas, espacios o caracteres Unicode en PowerShell.
#[cfg(target_os = "windows")]
pub(crate) fn move_to_recycle_bin(path: &Path) -> Result<(), PlatformError> {
    use std::os::windows::process::CommandExt;

    if !path.is_file() {
        return Err(PlatformError::NotFound("El archivo ya no existe en disco."));
    }
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let status = std::process::Command::new("powershell.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .env("WOFFICES_TRASH_PATH", path)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Add-Type -AssemblyName Microsoft.VisualBasic; [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile($env:WOFFICES_TRASH_PATH, 'OnlyErrorDialogs', 'SendToRecycleBin')",
        ])
        .status()
        .map_err(|error| PlatformError::io("No se pudo invocar la Papelera de Windows", error))?;
    if status.success() {
        Ok(())
    } else {
        Err(PlatformError::Failed(
            "Windows no pudo mover el archivo a la Papelera de reciclaje.",
        ))
    }
}

/// Respaldo fuera de Windows.
#[cfg(not(target_os = "windows"))]
pub(crate) fn move_to_recycle_bin(_path: &Path) -> Result<(), PlatformError> {
    Err(PlatformError::UnsupportedPlatform("Enviar a la Papelera"))
}

/// Estado de la asociación opt-in de `.pdf` en el perfil de Windows actual.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PdfAssociation {
    /// Woffices aparece en «Abrir con» apuntando a este ejecutable y es la app predeterminada.
    Default,
    /// Woffices aparece en «Abrir con» apuntando a este ejecutable.
    Registered,
    /// Hay una entrada de Woffices, pero apunta a otra instalación.
    OtherInstallation,
    /// Woffices no está registrado para `.pdf`.
    Missing,
}

/// Lee el estado de la asociación de `.pdf` sin modificar el registro.
#[cfg(target_os = "windows")]
pub(crate) fn pdf_association_status() -> PdfAssociation {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};

    const PROG_ID: &str = "WofficesDocs.pdf";
    const OPEN_WITH: &str = r"Software\Classes\.pdf\OpenWithProgIds";
    const USER_CHOICE: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.pdf\UserChoice";

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(open_with) = hkcu.open_subkey_with_flags(OPEN_WITH, KEY_READ) else {
        return PdfAssociation::Missing;
    };
    if open_with.get_value::<String, _>(PROG_ID).is_err() {
        return PdfAssociation::Missing;
    }

    let Ok(current_exe) = std::env::current_exe() else {
        return PdfAssociation::OtherInstallation;
    };
    let points_here = hkcu
        .open_subkey_with_flags(
            format!(r"Software\Classes\{PROG_ID}\shell\open\command"),
            KEY_READ,
        )
        .ok()
        .and_then(|key| key.get_value::<String, _>("").ok())
        .and_then(|command| command_exe(&command))
        .is_some_and(|exe| same_path(&exe, &current_exe));
    if !points_here {
        return PdfAssociation::OtherInstallation;
    }

    let is_default = hkcu
        .open_subkey_with_flags(USER_CHOICE, KEY_READ)
        .ok()
        .and_then(|key| key.get_value::<String, _>("ProgId").ok())
        .is_some_and(|prog_id| prog_id.eq_ignore_ascii_case(PROG_ID));

    if is_default {
        PdfAssociation::Default
    } else {
        PdfAssociation::Registered
    }
}

/// Lee el estado de la asociación de `.pdf` fuera de Windows.
#[cfg(not(target_os = "windows"))]
pub(crate) fn pdf_association_status() -> PdfAssociation {
    PdfAssociation::Missing
}

/// Extrae la ruta del ejecutable de un comando de shell registrado (`"%1"` incluido).
#[cfg(target_os = "windows")]
fn command_exe(command: &str) -> Option<std::path::PathBuf> {
    let trimmed = command.trim();
    let exe = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split_once('"').map(|(path, _)| path)
    } else {
        trimmed
            .split_once(" \"%1\"")
            .map(|(path, _)| path)
            .or_else(|| trimmed.split_whitespace().next())
    }?;
    if exe.is_empty() {
        None
    } else {
        Some(std::path::PathBuf::from(exe))
    }
}

#[cfg(target_os = "windows")]
fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy()
        .eq_ignore_ascii_case(&b.to_string_lossy())
}

/// Registra Woffices en «Abrir con» para `.pdf` en `HKCU`, sin tocar el valor predeterminado.
///
/// # Errors
///
/// Devuelve el texto que verá el usuario si no se puede escribir en el registro
/// o resolver la ruta del ejecutable.
#[cfg(target_os = "windows")]
pub(crate) fn register_pdf_association() -> Result<(), PlatformError> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};

    const PROG_ID: &str = "WofficesDocs.pdf";
    const CLASSES: &str = r"Software\Classes";
    const APP_KEY: &str = r"Software\Classes\Applications\woffices.exe";
    const CAPABILITIES: &str = r"Software\Woffices\Docs\Capabilities";
    const REGISTERED_APPS: &str = r"Software\RegisteredApplications";
    const APP_NAME: &str = "Woffices Docs";
    const APP_PATHS: &str = r"Software\Microsoft\Windows\CurrentVersion\App Paths\woffices.exe";

    let exe = std::env::current_exe()
        .map_err(|error| PlatformError::io("No se pudo resolver la ruta de Woffices", error))?;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);

    let create = |key: &RegKey, path: &str, context: &'static str| {
        key.create_subkey_with_flags(path, KEY_READ | KEY_WRITE)
            .map(|(key, _)| key)
            .map_err(|error| PlatformError::io(context, error))
    };

    let classes = create(&hkcu, CLASSES, "No se pudo abrir el registro de clases")?;
    let prog_id = create(&classes, PROG_ID, "No se pudo crear la entrada de Woffices")?;
    prog_id
        .set_value("", &"Documento PDF (Woffices Docs)")
        .map_err(|error| PlatformError::io("No se pudo escribir la descripción", error))?;

    let doc_icon = exe
        .parent()
        .map(|dir| dir.join("pdf-document.ico"))
        .filter(|path| path.is_file())
        .map_or_else(
            || format!("\"{}\",0", exe.display()),
            |path| format!("\"{}\",0", path.display()),
        );
    let icon = create(&prog_id, "DefaultIcon", "No se pudo registrar el icono")?;
    icon.set_value("", &doc_icon)
        .map_err(|error| PlatformError::io("No se pudo registrar el icono", error))?;

    let open = create(
        &prog_id,
        r"shell\open",
        "No se pudo registrar la acción de apertura",
    )?;
    open.set_value("", &"Abrir con Woffices Docs")
        .map_err(|error| PlatformError::io("No se pudo escribir el nombre de la acción", error))?;
    let command = create(
        &open,
        "command",
        "No se pudo registrar el comando de apertura",
    )?;
    command
        .set_value("", &format!("\"{}\" \"%1\"", exe.display()))
        .map_err(|error| PlatformError::io("No se pudo escribir el comando de apertura", error))?;

    // Anuncia el ProgID en «Abrir con» sin modificar UserChoice (el predeterminado).
    let open_with = create(
        &classes,
        r".pdf\OpenWithProgIds",
        "No se pudo abrir «Abrir con» para .pdf",
    )?;
    open_with
        .set_value(PROG_ID, &"")
        .map_err(|error| PlatformError::io("No se pudo añadir Woffices a «Abrir con»", error))?;

    // Entrada Applications\woffices.exe para aparecer en el diálogo «Abrir con».
    let app_key = create(
        &hkcu,
        APP_KEY,
        "No se pudo registrar la aplicación en Windows",
    )?;
    app_key
        .set_value("FriendlyAppName", &APP_NAME)
        .map_err(|error| {
            PlatformError::io("No se pudo escribir el nombre de la aplicación", error)
        })?;
    let app_icon = create(
        &app_key,
        "DefaultIcon",
        "No se pudo registrar el icono de la aplicación",
    )?;
    app_icon
        .set_value("", &format!("\"{}\",0", exe.display()))
        .map_err(|error| {
            PlatformError::io("No se pudo registrar el icono de la aplicación", error)
        })?;
    let app_cmd = create(
        &app_key,
        r"shell\open\command",
        "No se pudo registrar el comando de la aplicación",
    )?;
    app_cmd
        .set_value("", &format!("\"{}\" \"%1\"", exe.display()))
        .map_err(|error| {
            PlatformError::io("No se pudo escribir el comando de la aplicación", error)
        })?;
    let supported = create(
        &app_key,
        "SupportedTypes",
        "No se pudo registrar los tipos admitidos",
    )?;
    supported.set_value(".pdf", &"").map_err(|error| {
        PlatformError::io("No se pudo registrar .pdf como tipo admitido", error)
    })?;

    // Capacidades y RegisteredApplications para aparecer en Configuración > Aplicaciones predeterminadas.
    let caps = create(&hkcu, CAPABILITIES, "No se pudo registrar las capacidades")?;
    caps.set_value("ApplicationName", &APP_NAME)
        .map_err(|error| PlatformError::io("No se pudo escribir ApplicationName", error))?;
    caps.set_value(
        "ApplicationDescription",
        &"Biblioteca y lector local-first de documentos PDF.",
    )
    .map_err(|error| PlatformError::io("No se pudo escribir ApplicationDescription", error))?;
    let file_assoc = create(
        &caps,
        "FileAssociations",
        "No se pudo registrar FileAssociations",
    )?;
    file_assoc
        .set_value(".pdf", &PROG_ID)
        .map_err(|error| PlatformError::io("No se pudo asociar .pdf en capacidades", error))?;
    let registered = create(
        &hkcu,
        REGISTERED_APPS,
        "No se pudo abrir RegisteredApplications",
    )?;
    registered
        .set_value(APP_NAME, &CAPABILITIES)
        .map_err(|error| {
            PlatformError::io("No se pudo registrar Woffices Docs en Windows", error)
        })?;

    let app_paths = create(&hkcu, APP_PATHS, "No se pudo registrar App Paths")?;
    app_paths
        .set_value("", &exe.display().to_string())
        .map_err(|error| PlatformError::io("No se pudo escribir App Paths", error))?;

    Ok(())
}

/// Registra Woffices en «Abrir con» para `.pdf` fuera de Windows.
#[cfg(not(target_os = "windows"))]
pub(crate) fn register_pdf_association() -> Result<(), PlatformError> {
    Err(PlatformError::UnsupportedPlatform(
        "La asociación de archivos",
    ))
}

/// Quita solo las entradas propias de Woffices, sin cambiar la app predeterminada.
///
/// # Errors
///
/// Devuelve [`PlatformError`] si no se puede acceder al registro.
#[cfg(target_os = "windows")]
pub(crate) fn unregister_pdf_association() -> Result<(), PlatformError> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};

    const PROG_ID: &str = "WofficesDocs.pdf";
    const OPEN_WITH: &str = r"Software\Classes\.pdf\OpenWithProgIds";
    const APP_KEY: &str = r"Software\Classes\Applications\woffices.exe";
    const CAPABILITIES: &str = r"Software\Woffices\Docs\Capabilities";
    const REGISTERED_APPS: &str = r"Software\RegisteredApplications";
    const APP_NAME: &str = "Woffices Docs";
    const APP_PATHS: &str = r"Software\Microsoft\Windows\CurrentVersion\App Paths\woffices.exe";

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(open_with) = hkcu.open_subkey_with_flags(OPEN_WITH, KEY_READ | KEY_WRITE) {
        let _ = open_with.delete_value(PROG_ID);
    }
    if let Ok(registered) = hkcu.open_subkey_with_flags(REGISTERED_APPS, KEY_READ | KEY_WRITE) {
        let _ = registered.delete_value(APP_NAME);
    }
    let _ = hkcu.delete_subkey_all(format!(r"Software\Classes\{PROG_ID}"));
    let _ = hkcu.delete_subkey_all(APP_KEY);
    let _ = hkcu.delete_subkey_all(CAPABILITIES);

    if let Ok(exe) = std::env::current_exe()
        && let Ok(app_paths) = hkcu.open_subkey_with_flags(APP_PATHS, KEY_READ | KEY_WRITE)
        && let Ok(value) = app_paths.get_value::<String, _>("")
        && same_path(Path::new(&value), &exe)
    {
        let _ = hkcu.delete_subkey(APP_PATHS);
    }
    Ok(())
}

/// Quita las entradas propias de Woffices fuera de Windows.
#[cfg(not(target_os = "windows"))]
pub(crate) fn unregister_pdf_association() -> Result<(), PlatformError> {
    Err(PlatformError::UnsupportedPlatform(
        "La asociación de archivos",
    ))
}

impl From<PdfAssociation> for woffices_ui::FileAssociationStatus {
    fn from(state: PdfAssociation) -> Self {
        Self {
            registered: matches!(state, PdfAssociation::Registered | PdfAssociation::Default),
            other_installation: state == PdfAssociation::OtherInstallation,
            is_default: state == PdfAssociation::Default,
        }
    }
}

/// Abre la pantalla de aplicaciones predeterminadas de Windows para que el usuario elija.
///
/// # Errors
///
/// Devuelve [`PlatformError`] si el sistema no puede iniciar la configuración.
#[cfg(target_os = "windows")]
pub(crate) fn open_default_apps_settings() -> Result<(), PlatformError> {
    std::process::Command::new("explorer.exe")
        .arg("ms-settings:defaultapps")
        .spawn()
        .map(|_child| ())
        .map_err(|error| PlatformError::io("No se pudo abrir la configuración de Windows", error))
}

/// Abre la pantalla de aplicaciones predeterminadas fuera de Windows.
#[cfg(not(target_os = "windows"))]
pub(crate) fn open_default_apps_settings() -> Result<(), PlatformError> {
    Err(PlatformError::UnsupportedPlatform(
        "La configuración de aplicaciones predeterminadas",
    ))
}

/// Lee `WheelScrollLines` del perfil de Windows (normalmente `3.0`).
#[cfg(target_os = "windows")]
pub(crate) fn wheel_scroll_lines() -> f32 {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(desktop) = hkcu.open_subkey_with_flags(r"Control Panel\Desktop", KEY_READ) else {
        return 3.0;
    };
    let Ok(raw) = desktop.get_value::<String, _>("WheelScrollLines") else {
        return 3.0;
    };
    raw.trim()
        .parse::<f32>()
        .ok()
        .filter(|v| *v > 0.0 && v.is_finite())
        .map_or(3.0, |v| v.clamp(1.0, 10.0))
}

/// Valor por defecto de líneas por muesca fuera de Windows.
#[cfg(not(target_os = "windows"))]
pub(crate) fn wheel_scroll_lines() -> f32 {
    3.0
}

/// Indica si Windows prefiere modo claro para aplicaciones (`AppsUseLightTheme`).
#[cfg(target_os = "windows")]
pub(crate) fn system_prefers_light_theme() -> bool {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(personalize) = hkcu.open_subkey_with_flags(
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        KEY_READ,
    ) else {
        return false;
    };
    personalize
        .get_value::<u32, _>("AppsUseLightTheme")
        .is_ok_and(|value| value != 0)
}

/// Respaldo fuera de Windows: arranca en modo oscuro.
#[cfg(not(target_os = "windows"))]
pub(crate) fn system_prefers_light_theme() -> bool {
    false
}

/// Indica si el idioma preferido de Windows empieza por `en` (`LocaleName`).
#[cfg(target_os = "windows")]
pub(crate) fn system_prefers_english() -> bool {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(intl) = hkcu.open_subkey_with_flags(r"Control Panel\International", KEY_READ) else {
        return false;
    };
    intl.get_value::<String, _>("LocaleName")
        .is_ok_and(|name| name.to_ascii_lowercase().starts_with("en"))
}

/// Identificador de aplicación (`AUMID`) registrado por el instalador MSI.
pub(crate) const APP_USER_MODEL_ID: &str = "Woffices.Docs";
/// Esquema de protocolo propio usado por las acciones de los toasts nativos.
pub(crate) const PROTOCOL_SCHEME: &str = "woffices-docs";
/// URI que abre o enfoca la biblioteca desde un toast.
const PROTOCOL_LIBRARY_URI: &str = "woffices-docs://library";
/// Límite prudente para la URI de activación embebida en el XML del toast.
const MAX_PROTOCOL_URI_LEN: usize = 1024;
/// Límite prudente para enlaces profundos copiados al portapapeles (p. ej. Obsidian/Notion).
const MAX_DEEP_LINK_URI_LEN: usize = 4096;
/// `AppId` de respaldo cuando no hay `AUMID` instalado (ejecución portátil/debug).
#[cfg(target_os = "windows")]
const POWERSHELL_APP_ID: &str =
    r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe";

/// Destino validado de un enlace `woffices-docs://`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ProtocolTarget {
    /// Abre o trae al frente la biblioteca.
    Library,
    /// Abre un archivo `.pdf` local existente, opcionalmente en una página (base 0).
    OpenPdf {
        path: std::path::PathBuf,
        page: Option<usize>,
    },
}

/// Acción interactiva de un toast nativo de Windows.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ToastAction {
    label: &'static str,
    protocol_uri: String,
}

/// Si `raw` usa el esquema `woffices-docs:`, lo valida y devuelve su destino.
/// Devuelve `None` cuando el argumento no es un enlace de protocolo.
pub(crate) fn parse_protocol_arg(raw: &str) -> Option<Result<ProtocolTarget, PlatformError>> {
    let prefix_len = PROTOCOL_SCHEME.len() + 1;
    let scheme = raw.get(..prefix_len)?;
    if !scheme.eq_ignore_ascii_case("woffices-docs:") {
        return None;
    }

    let Some(rest) = raw
        .get(prefix_len..)
        .and_then(|tail| tail.strip_prefix("//"))
    else {
        return Some(Err(PlatformError::InvalidProtocol(
            "enlace woffices-docs inválido".to_owned(),
        )));
    };

    let (route, query) = match rest.split_once('?') {
        Some((route, query)) => (route.trim_end_matches('/'), Some(query)),
        None => (rest.trim_end_matches('/'), None),
    };

    if route.is_empty()
        || route.eq_ignore_ascii_case("library")
        || route.eq_ignore_ascii_case("focus")
    {
        return Some(Ok(ProtocolTarget::Library));
    }

    if !route.eq_ignore_ascii_case("open") {
        return Some(Err(PlatformError::InvalidProtocol(format!(
            "acción woffices-docs desconocida: {route}"
        ))));
    }

    let Some(query) = query.filter(|q| !q.is_empty()) else {
        return Some(Ok(ProtocolTarget::Library));
    };

    let Some(raw_path) = query.split('&').find_map(|pair| pair.strip_prefix("path=")) else {
        return Some(Err(PlatformError::InvalidProtocol(
            "falta el parámetro path en woffices-docs://open".to_owned(),
        )));
    };
    let page = match query.split('&').find_map(|pair| pair.strip_prefix("page=")) {
        Some(raw_page) => match parse_protocol_page(raw_page) {
            Ok(page) => Some(page),
            Err(error) => return Some(Err(error)),
        },
        None => None,
    };

    Some(validate_protocol_pdf_path(raw_path).map(|path| ProtocolTarget::OpenPdf { path, page }))
}

fn parse_protocol_page(raw_page: &str) -> Result<usize, PlatformError> {
    let one_based = raw_page.parse::<usize>().map_err(|_| {
        PlatformError::InvalidProtocol(format!("número de página inválido: {raw_page}"))
    })?;
    if one_based == 0 {
        return Err(PlatformError::InvalidProtocol(
            "el parámetro page debe ser mayor o igual que 1".to_owned(),
        ));
    }
    Ok(one_based - 1)
}

fn validate_protocol_pdf_path(encoded: &str) -> Result<std::path::PathBuf, PlatformError> {
    let decoded = percent_decode_utf8(encoded)?;
    if decoded.is_empty() {
        return Err(PlatformError::InvalidProtocol(
            "la ruta del enlace woffices-docs está vacía".to_owned(),
        ));
    }
    if decoded.chars().any(char::is_control) {
        return Err(PlatformError::InvalidProtocol(
            "la ruta del enlace woffices-docs contiene caracteres de control".to_owned(),
        ));
    }

    let candidate = decoded.strip_prefix(r"\\?\").unwrap_or(&decoded);
    if is_unc_or_network_path(&decoded, candidate) {
        return Err(PlatformError::InvalidProtocol(
            "el enlace woffices-docs no permite rutas de red".to_owned(),
        ));
    }
    if !is_local_absolute_path(candidate) {
        return Err(PlatformError::InvalidProtocol(
            "el enlace woffices-docs requiere una ruta local absoluta".to_owned(),
        ));
    }

    let path = std::path::PathBuf::from(candidate);
    let is_pdf = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"));
    if !is_pdf {
        return Err(PlatformError::InvalidProtocol(
            "el enlace woffices-docs solo permite archivos .pdf".to_owned(),
        ));
    }

    Ok(path)
}

fn is_unc_or_network_path(raw: &str, stripped: &str) -> bool {
    if raw.starts_with(r"\\") && stripped == raw {
        return true;
    }
    if stripped
        .get(..4)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(r"UNC\"))
    {
        return true;
    }
    raw.starts_with("//") || stripped.starts_with("//")
}

fn is_local_absolute_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    let is_windows_drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    is_windows_drive || (!cfg!(target_os = "windows") && path.starts_with('/'))
}

fn build_open_file_uri(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let mut out = String::with_capacity(PROTOCOL_SCHEME.len() + 14 + raw.len() * 2);
    out.push_str(PROTOCOL_SCHEME);
    out.push_str("://open?path=");
    percent_encode_utf8(&raw, &mut out);
    if out.len() > MAX_PROTOCOL_URI_LEN {
        return PROTOCOL_LIBRARY_URI.to_owned();
    }
    out
}

/// Construye un enlace profundo `woffices-docs://open?path=...&page=N` (base 1).
pub(crate) fn build_deep_link_uri(path: &Path, page_zero_based: usize) -> Option<String> {
    let raw = path.to_string_lossy();
    if raw.is_empty() {
        return None;
    }
    let one_based = page_zero_based.saturating_add(1);
    let mut out = String::with_capacity(PROTOCOL_SCHEME.len() + 24 + raw.len() * 2);
    out.push_str(PROTOCOL_SCHEME);
    out.push_str("://open?path=");
    percent_encode_utf8(&raw, &mut out);
    out.push_str("&page=");
    out.push_str(&one_based.to_string());
    (out.len() <= MAX_DEEP_LINK_URI_LEN).then_some(out)
}

fn percent_encode_utf8(input: &str, out: &mut String) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for &byte in input.as_bytes() {
        let unreserved = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~');
        if unreserved {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 0x0F)]));
        }
    }
}

fn percent_decode_utf8(input: &str) -> Result<String, PlatformError> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let (Some(&hi), Some(&lo)) = (bytes.get(i + 1), bytes.get(i + 2)) else {
                return Err(PlatformError::InvalidProtocol(
                    "codificación porcentual incompleta en enlace woffices-docs".to_owned(),
                ));
            };
            let (Some(hi), Some(lo)) = (hex_value(hi), hex_value(lo)) else {
                return Err(PlatformError::InvalidProtocol(
                    "codificación porcentual inválida en enlace woffices-docs".to_owned(),
                ));
            };
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| {
        PlatformError::InvalidProtocol(
            "la ruta del enlace woffices-docs no es UTF-8 válido".to_owned(),
        )
    })
}

const fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Envía una notificación nativa de Windows cuando se detectan nuevos PDFs en
/// carpetas vigiladas. Si el instalador MSI registró el `AUMID` propio y el
/// protocolo `woffices-docs://`, muestra la identidad de Woffices Docs y el
/// botón «Abrir archivo»; si no, usa el `AppId` de respaldo de PowerShell.
#[cfg(target_os = "windows")]
pub(crate) fn notify_new_pdfs(paths: &[std::path::PathBuf]) -> Result<(), PlatformError> {
    if paths.is_empty() {
        return Ok(());
    }
    let is_en = woffices_ui::is_english();
    let native_identity = has_registered_toast_identity();
    let (title, body, action) = build_pdf_notification_payload(paths, is_en, native_identity);
    show_windows_toast(&title, &body, action.as_ref(), native_identity)
}

/// Envía una notificación nativa de prueba para confirmar que Windows las muestra.
#[cfg(target_os = "windows")]
pub(crate) fn notify_test_pdf() -> Result<(), PlatformError> {
    let is_en = woffices_ui::is_english();
    let native_identity = has_registered_toast_identity();
    let (title, body, action) = build_test_notification_payload(is_en, native_identity);
    show_windows_toast(&title, &body, Some(&action), native_identity)
}

/// Devuelve `true` cuando el `AUMID` propio y el protocolo `woffices-docs://`
/// están registrados en `HKCU\Software\Classes`.
#[cfg(target_os = "windows")]
fn has_registered_toast_identity() -> bool {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let aumid_ok = hkcu
        .open_subkey_with_flags(
            format!(r"Software\Classes\AppUserModelId\{APP_USER_MODEL_ID}"),
            KEY_READ,
        )
        .is_ok();
    let proto_ok = hkcu
        .open_subkey_with_flags(
            format!(r"Software\Classes\{PROTOCOL_SCHEME}\shell\open\command"),
            KEY_READ,
        )
        .is_ok();
    aumid_ok && proto_ok
}

#[cfg(target_os = "windows")]
fn show_windows_toast(
    title: &str,
    body: &str,
    action: Option<&ToastAction>,
    native_identity: bool,
) -> Result<(), PlatformError> {
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let xml = build_toast_xml(title, body, action, native_identity);
    let app_id = if native_identity {
        APP_USER_MODEL_ID
    } else {
        POWERSHELL_APP_ID
    };

    // Nota: Windows PowerShell 5.1 no admite `Register-ObjectEvent` sobre eventos
    // WinRT (`INVALID_REGISTRATION`), así que usamos activación por protocolo y
    // enviamos el toast directamente sin suscripciones ni ventana de consola.
    const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] > $null
[Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] > $null
$xml = New-Object Windows.Data.Xml.Dom.XmlDocument
$xml.LoadXml($env:WOFFICES_TOAST_XML)
$toast = [Windows.UI.Notifications.ToastNotification]::new($xml)
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($env:WOFFICES_TOAST_APP_ID).Show($toast)
"#;

    std::process::Command::new("powershell.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            SCRIPT,
        ])
        .env("WOFFICES_TOAST_XML", xml)
        .env("WOFFICES_TOAST_APP_ID", app_id)
        .spawn()
        .map(|_child| ())
        .map_err(|error| PlatformError::io("No se pudo lanzar la notificación de Windows", error))
}

/// Respaldo fuera de Windows.
#[cfg(not(target_os = "windows"))]
pub(crate) fn notify_new_pdfs(_paths: &[std::path::PathBuf]) -> Result<(), PlatformError> {
    Ok(())
}

/// Respaldo fuera de Windows.
#[cfg(not(target_os = "windows"))]
pub(crate) fn notify_test_pdf() -> Result<(), PlatformError> {
    Err(PlatformError::UnsupportedPlatform(
        "Las notificaciones nativas",
    ))
}

fn build_toast_xml(
    title: &str,
    body: &str,
    action: Option<&ToastAction>,
    native_identity: bool,
) -> String {
    let visual = format!(
        "<visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual>",
        xml_escape(title),
        xml_escape(body),
    );
    if native_identity && let Some(act) = action {
        let uri = xml_escape(&act.protocol_uri);
        format!(
            "<toast launch=\"{uri}\" activationType=\"protocol\">{visual}<actions><action content=\"{}\" arguments=\"{uri}\" activationType=\"protocol\"/></actions></toast>",
            xml_escape(act.label),
        )
    } else {
        format!("<toast>{visual}</toast>")
    }
}

fn build_test_notification_payload(
    is_en: bool,
    native_identity: bool,
) -> (String, String, ToastAction) {
    let title = match (is_en, native_identity) {
        (true, true) => "Test notification",
        (true, false) => "Woffices Docs · Test notification",
        (false, true) => "Notificación de prueba",
        (false, false) => "Woffices Docs · Notificación de prueba",
    };
    let body = if is_en {
        "Native Windows notifications for new PDFs are active."
    } else {
        "Las notificaciones nativas de Windows para PDFs nuevos están activas."
    };
    let label = if is_en {
        "Open Woffices Docs"
    } else {
        "Abrir Woffices Docs"
    };
    (
        title.to_owned(),
        body.to_owned(),
        ToastAction {
            label,
            protocol_uri: PROTOCOL_LIBRARY_URI.to_owned(),
        },
    )
}

fn build_pdf_notification_payload(
    paths: &[std::path::PathBuf],
    is_en: bool,
    native_identity: bool,
) -> (String, String, Option<ToastAction>) {
    let file_name = |p: &Path| {
        p.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("documento.pdf")
            .to_owned()
    };
    if paths.len() == 1 {
        let path = &paths[0];
        let name = file_name(path);
        let folder = path
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str());
        let body = match folder {
            Some(dir) if !dir.is_empty() => format!("{name} ({dir})"),
            _ => name,
        };
        let title = match (is_en, native_identity) {
            (true, true) => "New PDF detected",
            (true, false) => "Woffices Docs · New PDF detected",
            (false, true) => "Nuevo PDF detectado",
            (false, false) => "Woffices Docs · Nuevo PDF detectado",
        };
        let protocol_uri = build_open_file_uri(path);
        let label = if protocol_uri == PROTOCOL_LIBRARY_URI {
            if is_en {
                "Open library"
            } else {
                "Abrir biblioteca"
            }
        } else if is_en {
            "Open file"
        } else {
            "Abrir archivo"
        };
        (
            title.to_owned(),
            body,
            Some(ToastAction {
                label,
                protocol_uri,
            }),
        )
    } else {
        let count = paths.len();
        let preview: Vec<String> = paths.iter().take(2).map(|p| file_name(p)).collect();
        let mut body = preview.join(", ");
        if count > 2 {
            body.push('…');
        }
        let title = match (is_en, native_identity) {
            (true, true) => format!("{count} new PDFs detected"),
            (true, false) => format!("Woffices Docs · {count} new PDFs detected"),
            (false, true) => format!("{count} PDFs nuevos detectados"),
            (false, false) => format!("Woffices Docs · {count} PDFs nuevos detectados"),
        };
        let label = if is_en {
            "Open library"
        } else {
            "Abrir biblioteca"
        };
        (
            title,
            body,
            Some(ToastAction {
                label,
                protocol_uri: PROTOCOL_LIBRARY_URI.to_owned(),
            }),
        )
    }
}

fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Respaldo fuera de Windows: revisa `LC_ALL` y `LANG`.
#[cfg(not(target_os = "windows"))]
pub(crate) fn system_prefers_english() -> bool {
    ["LC_ALL", "LANG"]
        .into_iter()
        .find_map(|key| std::env::var(key).ok())
        .is_some_and(|val| val.to_ascii_lowercase().starts_with("en"))
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    #[test]
    fn a_missing_file_reports_a_clear_message() {
        let path = Path::new("C:/no/existe/documento.pdf");
        let error = reveal_in_explorer(path).expect_err("debe fallar sin archivo");
        assert!(
            error.to_string().contains("ya no está en su ruta"),
            "mensaje poco claro: {error}"
        );
    }

    #[test]
    fn parses_registered_open_command() {
        let parsed = command_exe(r#""C:\Program Files\Woffices\woffices.exe" "%1""#)
            .expect("debe extraer el ejecutable");
        assert_eq!(parsed, Path::new(r"C:\Program Files\Woffices\woffices.exe"));
        assert_eq!(command_exe(""), None);
    }

    #[test]
    fn xml_escape_sanitizes_special_xml_chars() {
        assert_eq!(
            xml_escape("a & <b> \"c\" 'd'"),
            "a &amp; &lt;b&gt; &quot;c&quot; &apos;d&apos;"
        );
    }

    #[test]
    fn pdf_notification_payload_handles_single_and_multiple_files() {
        let single = [std::path::PathBuf::from(r"C:\Users\Ana\Desktop\tesis.pdf")];
        let (title, body, action) = build_pdf_notification_payload(&single, false, false);
        assert_eq!(title, "Woffices Docs · Nuevo PDF detectado");
        assert_eq!(body, "tesis.pdf (Desktop)");
        let action = action.expect("debe incluir acción para abrir");
        assert_eq!(action.label, "Abrir archivo");
        assert_eq!(
            parse_protocol_arg(&action.protocol_uri).and_then(Result::ok),
            Some(ProtocolTarget::OpenPdf {
                path: single[0].clone(),
                page: None,
            })
        );

        let (native_title, _, native_action) = build_pdf_notification_payload(&single, false, true);
        assert_eq!(native_title, "Nuevo PDF detectado");
        let native_xml = build_toast_xml(&native_title, &body, native_action.as_ref(), true);
        assert!(native_xml.contains("activationType=\"protocol\""));
        assert!(native_xml.contains("content=\"Abrir archivo\""));

        let fallback_xml = build_toast_xml(&title, &body, Some(&action), false);
        assert!(!fallback_xml.contains("<actions>"));

        let many = [
            std::path::PathBuf::from(r"C:\Docs\uno.pdf"),
            std::path::PathBuf::from(r"C:\Docs\dos.pdf"),
            std::path::PathBuf::from(r"C:\Docs\tres.pdf"),
        ];
        let (title_en, body_en, action_en) = build_pdf_notification_payload(&many, true, true);
        assert_eq!(title_en, "3 new PDFs detected");
        assert_eq!(body_en, "uno.pdf, dos.pdf…");
        assert_eq!(
            action_en.expect("acción de biblioteca").protocol_uri,
            PROTOCOL_LIBRARY_URI
        );
    }

    #[test]
    fn protocol_uri_round_trips_unicode_and_rejects_unsafe_paths() {
        let pdf = std::path::PathBuf::from(r"C:\Users\Ana\Diseño + 100%\guía ñ.pdf");
        let uri = build_open_file_uri(&pdf);
        assert!(uri.starts_with("woffices-docs://open?path="));
        assert_eq!(
            parse_protocol_arg(&uri).and_then(Result::ok),
            Some(ProtocolTarget::OpenPdf {
                path: pdf.clone(),
                page: None,
            })
        );
        let deep = build_deep_link_uri(&pdf, 41).expect("deep link válido");
        assert!(deep.ends_with("&page=42"));
        assert_eq!(
            parse_protocol_arg(&deep).and_then(Result::ok),
            Some(ProtocolTarget::OpenPdf {
                path: pdf.clone(),
                page: Some(41),
            })
        );
        assert_eq!(
            parse_protocol_arg("woffices-docs://open?page=7&path=C%3A%5Cdocs%5Cuno.pdf")
                .and_then(Result::ok),
            Some(ProtocolTarget::OpenPdf {
                path: std::path::PathBuf::from(r"C:\docs\uno.pdf"),
                page: Some(6),
            })
        );

        assert_eq!(
            parse_protocol_arg("woffices-docs://library").and_then(Result::ok),
            Some(ProtocolTarget::Library)
        );
        assert_eq!(
            parse_protocol_arg("WOFFICES-DOCS://open/").and_then(Result::ok),
            Some(ProtocolTarget::Library)
        );
        assert!(parse_protocol_arg(r"C:\docs\normal.pdf").is_none());

        for invalid in [
            "woffices-docs:open",
            "woffices-docs://unknown",
            "woffices-docs://open?foo=bar",
            "woffices-docs://open?path=C%3A%5Cevil.exe",
            "woffices-docs://open?path=%5C%5Cserver%5Cshare%5Cdoc.pdf",
            "woffices-docs://open?path=%2F%2Fserver%2Fshare%2Fdoc.pdf",
            "woffices-docs://open?path=%5C%5C%3F%5CUNC%5Cserver%5Cshare%5Cdoc.pdf",
            "woffices-docs://open?path=relative%5Cdoc.pdf",
            "woffices-docs://open?path=C%3A%5Cdoc.pdf%00",
            "woffices-docs://open?path=C%3A%5C%ZZ.pdf",
            "woffices-docs://open?path=C%3A%5Cdoc.pdf&page=0",
            "woffices-docs://open?path=C%3A%5Cdoc.pdf&page=abc",
            "woffices-docs://open?path=C%3A%5Cdoc.pdf&page=-2",
        ] {
            assert!(
                matches!(parse_protocol_arg(invalid), Some(Err(_))),
                "debe rechazar {invalid}"
            );
        }
    }
}
