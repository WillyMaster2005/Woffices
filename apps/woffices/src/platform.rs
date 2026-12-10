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
}
