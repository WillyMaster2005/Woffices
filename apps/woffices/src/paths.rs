//! Rutas de datos y configuración del usuario.
//!
//! Se resuelven una sola vez al arrancar, respetando los overrides documentados
//! en `05-datos-y-configuracion.md` §1: `WOFFICES_DATA_DIR` y `WOFFICES_CONFIG`.

use std::ffi::OsStr;
use std::path::PathBuf;

use thiserror::Error;

/// Rutas efectivas del perfil.
#[derive(Clone, Debug)]
pub struct Paths {
    /// Directorio de datos.
    pub data_dir: PathBuf,
    /// Archivo de configuración.
    pub config_file: PathBuf,
    /// Catálogo local.
    pub catalog: PathBuf,
    /// Almacén de texto extraído comprimido.
    pub texts: PathBuf,
    /// Directorio del índice Tantivy.
    pub index: PathBuf,
}

/// Fallo al resolver las rutas del perfil.
#[derive(Debug, Error)]
pub enum PathError {
    /// El sistema no expone la variable necesaria y no hay override.
    #[error("la variable de entorno {0} no está definida")]
    MissingEnv(&'static str),
}

impl Paths {
    /// Resuelve las rutas del usuario.
    ///
    /// Los datos viven en `%LOCALAPPDATA%\Woffices\Docs` y la configuración en
    /// `%APPDATA%\Woffices\Docs`; sin `APPDATA` se guarda junto a los datos.
    ///
    /// # Errors
    ///
    /// Devuelve [`PathError::MissingEnv`] si no hay `LOCALAPPDATA` ni
    /// `WOFFICES_DATA_DIR`.
    pub fn resolve() -> Result<Self, PathError> {
        let data_dir = match std::env::var_os("WOFFICES_DATA_DIR") {
            Some(dir) => PathBuf::from(dir),
            None => {
                let base = std::env::var_os("LOCALAPPDATA")
                    .ok_or(PathError::MissingEnv("LOCALAPPDATA"))?;
                profile_dir(&base)
            }
        };

        let config_file = match std::env::var_os("WOFFICES_CONFIG") {
            Some(path) => PathBuf::from(path),
            None => match std::env::var_os("APPDATA") {
                Some(base) => profile_dir(&base).join("config.toml"),
                None => data_dir.join("config.toml"),
            },
        };

        Ok(Self {
            catalog: data_dir.join("catalog.redb"),
            texts: data_dir.join("texts.redb"),
            index: data_dir.join("index"),
            data_dir,
            config_file,
        })
    }
}

/// Carpeta del producto dentro de `base`: `<base>\Woffices\Docs`.
fn profile_dir(base: &OsStr) -> PathBuf {
    PathBuf::from(base).join("Woffices").join("Docs")
}
