//! Acciones que dependen del sistema operativo.
//!
//! Viven en la capa de aplicación para que `woffices-ui` siga sin conocer el
//! sistema: la vista pide «mostrar en el Explorador» y aquí se resuelve. El
//! objetivo es Windows 10/11 x64.

use std::path::Path;

/// Abre el Explorador con `path` ya seleccionado.
///
/// # Errors
///
/// Devuelve el texto que verá el usuario: uno cuando el archivo ya no está en
/// su ruta y otro cuando el sistema no puede iniciar el Explorador.
#[cfg(target_os = "windows")]
pub(crate) fn reveal_in_explorer(path: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;

    if !path.is_file() {
        return Err("No se pudo mostrar el archivo: ya no está en su ruta.".to_owned());
    }

    // Explorer espera `/select,"C:\ruta con espacios\documento.pdf"` como un
    // solo argumento y sin el entrecomillado de Rust, de ahí `raw_arg`.
    std::process::Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{}\"", path.display()))
        .spawn()
        .map(|_child| ())
        .map_err(|error| format!("No se pudo abrir el Explorador: {error}"))
}

/// Abre el Explorador con `path` ya seleccionado.
///
/// # Errors
///
/// Siempre falla fuera de Windows: el producto solo se distribuye para Windows.
#[cfg(not(target_os = "windows"))]
pub(crate) fn reveal_in_explorer(_path: &Path) -> Result<(), String> {
    Err("Mostrar en el Explorador solo está disponible en Windows.".to_owned())
}

/// Muestra el selector nativo «Abrir con…» de Windows (`RF-LEC-05`).
///
/// Evita `explorer.exe <pdf>` porque, si cualquier copia de Woffices (por
/// ejemplo la instalada mientras se ejecuta un build debug) es el lector
/// predeterminado de `.pdf`, el archivo volvería a abrirse en una pestaña de
/// esta misma ventana.
#[cfg(target_os = "windows")]
pub(crate) fn open_in_external_viewer(path: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;

    if !path.is_file() {
        return Err("No se pudo abrir el archivo: ya no está en su ruta.".to_owned());
    }

    // `OpenAs_RunDLL` lee la ruta literal tras la coma sin comillas, incluso con espacios.
    std::process::Command::new("rundll32.exe")
        .raw_arg(format!("shell32.dll,OpenAs_RunDLL {}", path.display()))
        .spawn()
        .map(|_child| ())
        .map_err(|error| format!("No se pudo abrir el selector del sistema: {error}"))
}

/// Respaldo fuera de Windows.
#[cfg(not(target_os = "windows"))]
pub(crate) fn open_in_external_viewer(_path: &Path) -> Result<(), String> {
    Err("Abrir con otra aplicación solo está disponible en Windows.".to_owned())
}

/// Abre `folder` en el Explorador de Windows.
///
/// # Errors
///
/// Devuelve el texto que verá el usuario si la carpeta no existe o el sistema no
/// puede iniciar el Explorador.
#[cfg(target_os = "windows")]
pub(crate) fn open_folder(folder: &Path) -> Result<(), String> {
    if !folder.is_dir() {
        return Err("No se pudo abrir la carpeta: ya no existe.".to_owned());
    }
    std::process::Command::new("explorer.exe")
        .arg(folder)
        .spawn()
        .map(|_child| ())
        .map_err(|error| format!("No se pudo abrir el Explorador: {error}"))
}

/// Abre `folder` en el Explorador de Windows.
///
/// # Errors
///
/// Siempre falla fuera de Windows: el producto solo se distribuye para Windows.
#[cfg(not(target_os = "windows"))]
pub(crate) fn open_folder(_folder: &Path) -> Result<(), String> {
    Err("Abrir carpetas solo está disponible en Windows.".to_owned())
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
pub(crate) fn register_pdf_association() -> Result<(), String> {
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
        .map_err(|error| format!("No se pudo resolver la ruta de Woffices: {error}"))?;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);

    let create = |key: &RegKey, path: &str, context: &str| {
        key.create_subkey_with_flags(path, KEY_READ | KEY_WRITE)
            .map(|(key, _)| key)
            .map_err(|error| format!("{context}: {error}"))
    };

    let classes = create(&hkcu, CLASSES, "No se pudo abrir el registro de clases")?;
    let prog_id = create(&classes, PROG_ID, "No se pudo crear la entrada de Woffices")?;
    prog_id
        .set_value("", &"Documento PDF (Woffices Docs)")
        .map_err(|error| format!("No se pudo escribir la descripción: {error}"))?;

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
        .map_err(|error| format!("No se pudo registrar el icono: {error}"))?;

    let open = create(
        &prog_id,
        r"shell\open",
        "No se pudo registrar la acción de apertura",
    )?;
    open.set_value("", &"Abrir con Woffices Docs")
        .map_err(|error| format!("No se pudo escribir el nombre de la acción: {error}"))?;
    let command = create(
        &open,
        "command",
        "No se pudo registrar el comando de apertura",
    )?;
    command
        .set_value("", &format!("\"{}\" \"%1\"", exe.display()))
        .map_err(|error| format!("No se pudo escribir el comando de apertura: {error}"))?;

    // Anuncia el ProgID en «Abrir con» sin modificar UserChoice (el predeterminado).
    let open_with = create(
        &classes,
        r".pdf\OpenWithProgIds",
        "No se pudo abrir «Abrir con» para .pdf",
    )?;
    open_with
        .set_value(PROG_ID, &"")
        .map_err(|error| format!("No se pudo añadir Woffices a «Abrir con»: {error}"))?;

    // Entrada Applications\woffices.exe para aparecer en el diálogo «Abrir con».
    let app_key = create(
        &hkcu,
        APP_KEY,
        "No se pudo registrar la aplicación en Windows",
    )?;
    app_key
        .set_value("FriendlyAppName", &APP_NAME)
        .map_err(|error| format!("No se pudo escribir el nombre de la aplicación: {error}"))?;
    let app_icon = create(
        &app_key,
        "DefaultIcon",
        "No se pudo registrar el icono de la aplicación",
    )?;
    app_icon
        .set_value("", &format!("\"{}\",0", exe.display()))
        .map_err(|error| format!("No se pudo registrar el icono de la aplicación: {error}"))?;
    let app_cmd = create(
        &app_key,
        r"shell\open\command",
        "No se pudo registrar el comando de la aplicación",
    )?;
    app_cmd
        .set_value("", &format!("\"{}\" \"%1\"", exe.display()))
        .map_err(|error| format!("No se pudo escribir el comando de la aplicación: {error}"))?;
    let supported = create(
        &app_key,
        "SupportedTypes",
        "No se pudo registrar los tipos admitidos",
    )?;
    supported
        .set_value(".pdf", &"")
        .map_err(|error| format!("No se pudo registrar .pdf como tipo admitido: {error}"))?;

    // Capacidades y RegisteredApplications para aparecer en Configuración > Aplicaciones predeterminadas.
    let caps = create(&hkcu, CAPABILITIES, "No se pudo registrar las capacidades")?;
    caps.set_value("ApplicationName", &APP_NAME)
        .map_err(|error| format!("No se pudo escribir ApplicationName: {error}"))?;
    caps.set_value(
        "ApplicationDescription",
        &"Biblioteca y lector local-first de documentos PDF.",
    )
    .map_err(|error| format!("No se pudo escribir ApplicationDescription: {error}"))?;
    let file_assoc = create(
        &caps,
        "FileAssociations",
        "No se pudo registrar FileAssociations",
    )?;
    file_assoc
        .set_value(".pdf", &PROG_ID)
        .map_err(|error| format!("No se pudo asociar .pdf en capacidades: {error}"))?;
    let registered = create(
        &hkcu,
        REGISTERED_APPS,
        "No se pudo abrir RegisteredApplications",
    )?;
    registered
        .set_value(APP_NAME, &CAPABILITIES)
        .map_err(|error| format!("No se pudo registrar Woffices Docs en Windows: {error}"))?;

    let app_paths = create(&hkcu, APP_PATHS, "No se pudo registrar App Paths")?;
    app_paths
        .set_value("", &exe.display().to_string())
        .map_err(|error| format!("No se pudo escribir App Paths: {error}"))?;

    Ok(())
}

/// Registra Woffices en «Abrir con» para `.pdf` fuera de Windows.
#[cfg(not(target_os = "windows"))]
pub(crate) fn register_pdf_association() -> Result<(), String> {
    Err("La asociación de archivos solo está disponible en Windows.".to_owned())
}

/// Quita solo las entradas propias de Woffices, sin cambiar la app predeterminada.
///
/// # Errors
///
/// Devuelve el texto que verá el usuario si no se puede acceder al registro.
#[cfg(target_os = "windows")]
pub(crate) fn unregister_pdf_association() -> Result<(), String> {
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
pub(crate) fn unregister_pdf_association() -> Result<(), String> {
    Err("La asociación de archivos solo está disponible en Windows.".to_owned())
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
/// Devuelve el texto que verá el usuario si el sistema no puede iniciar la configuración.
#[cfg(target_os = "windows")]
pub(crate) fn open_default_apps_settings() -> Result<(), String> {
    std::process::Command::new("explorer.exe")
        .arg("ms-settings:defaultapps")
        .spawn()
        .map(|_child| ())
        .map_err(|error| format!("No se pudo abrir la configuración de Windows: {error}"))
}

/// Abre la pantalla de aplicaciones predeterminadas fuera de Windows.
#[cfg(not(target_os = "windows"))]
pub(crate) fn open_default_apps_settings() -> Result<(), String> {
    Err(
        "La configuración de aplicaciones predeterminadas solo está disponible en Windows."
            .to_owned(),
    )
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

/// Envía una notificación nativa de Windows cuando se detectan nuevos PDFs en
/// carpetas vigiladas. Usa WinRT `ToastNotificationManager` vía PowerShell oculto
/// (`CREATE_NO_WINDOW`) sin añadir dependencias ni código `unsafe`.
#[cfg(target_os = "windows")]
pub(crate) fn notify_new_pdfs(paths: &[std::path::PathBuf]) -> Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    let is_en = woffices_ui::is_english();
    let (title, body) = build_pdf_notification_payload(paths, is_en);
    show_windows_toast(&title, &body)
}

/// Envía una notificación nativa de prueba para confirmar que Windows las muestra.
#[cfg(target_os = "windows")]
pub(crate) fn notify_test_pdf() -> Result<(), String> {
    let (title, body) = if woffices_ui::is_english() {
        (
            "Woffices Docs · Test notification",
            "Native Windows notifications for new PDFs are active.",
        )
    } else {
        (
            "Woffices Docs · Notificación de prueba",
            "Las notificaciones nativas de Windows para PDFs nuevos están activas.",
        )
    };
    show_windows_toast(title, body)
}

#[cfg(target_os = "windows")]
fn show_windows_toast(title: &str, body: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let xml = format!(
        "<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual></toast>",
        xml_escape(title),
        xml_escape(body),
    );

    // Nota: Windows PowerShell 5.1 no admite `Register-ObjectEvent` sobre eventos
    // WinRT (`INVALID_REGISTRATION`), así que evitamos suscripciones para que
    // `Show($toast)` se ejecute siempre sin error y sin ventana de consola.
    const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] > $null
[Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] > $null
$xml = New-Object Windows.Data.Xml.Dom.XmlDocument
$xml.LoadXml($env:WOFFICES_TOAST_XML)
$toast = [Windows.UI.Notifications.ToastNotification]::new($xml)
$appId = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe'
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($appId).Show($toast)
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
        .spawn()
        .map(|_child| ())
        .map_err(|error| format!("No se pudo lanzar la notificación de Windows: {error}"))
}

/// Respaldo fuera de Windows.
#[cfg(not(target_os = "windows"))]
pub(crate) fn notify_new_pdfs(_paths: &[std::path::PathBuf]) -> Result<(), String> {
    Ok(())
}

/// Respaldo fuera de Windows.
#[cfg(not(target_os = "windows"))]
pub(crate) fn notify_test_pdf() -> Result<(), String> {
    Err("Las notificaciones nativas solo están disponibles en Windows.".to_owned())
}

fn build_pdf_notification_payload(paths: &[std::path::PathBuf], is_en: bool) -> (String, String) {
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
        let title = if is_en {
            "Woffices Docs · New PDF detected"
        } else {
            "Woffices Docs · Nuevo PDF detectado"
        };
        (title.to_owned(), body)
    } else {
        let count = paths.len();
        let preview: Vec<String> = paths.iter().take(2).map(|p| file_name(p)).collect();
        let mut body = preview.join(", ");
        if count > 2 {
            body.push('…');
        }
        let title = if is_en {
            format!("Woffices Docs · {count} new PDFs detected")
        } else {
            format!("Woffices Docs · {count} PDFs nuevos detectados")
        };
        (title, body)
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
            error.contains("ya no está en su ruta"),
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
        let (title, body) = build_pdf_notification_payload(&single, false);
        assert_eq!(title, "Woffices Docs · Nuevo PDF detectado");
        assert_eq!(body, "tesis.pdf (Desktop)");

        let many = [
            std::path::PathBuf::from(r"C:\Docs\uno.pdf"),
            std::path::PathBuf::from(r"C:\Docs\dos.pdf"),
            std::path::PathBuf::from(r"C:\Docs\tres.pdf"),
        ];
        let (title_en, body_en) = build_pdf_notification_payload(&many, true);
        assert_eq!(title_en, "Woffices Docs · 3 new PDFs detected");
        assert_eq!(body_en, "uno.pdf, dos.pdf…");
    }
}
