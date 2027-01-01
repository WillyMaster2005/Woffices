//! Configuración de usuario tipada (`config.toml`).
//!
//! Se lee una vez al arrancar y nunca queda en un estado inválido: cada sección
//! se valida por separado, así que un valor inválido devuelve *esa* sección a
//! los valores por defecto y deja un aviso, sin arrastrar al resto del archivo.
//! Los valores fuera de rango se acotan y también dejan aviso.
//!
//! El esquema sigue `05-datos-y-configuracion.md` §5. La escritura es atómica
//! desde que existe la pantalla de Ajustes; el archivo se serializa entero, así
//! que los comentarios escritos a mano no sobreviven a un guardado.

use std::path::Path;

use serde::Deserialize;
use serde::Serialize;
use serde::de::DeserializeOwned;
use thiserror::Error;

/// Error al guardar `config.toml` de forma atómica.
#[derive(Debug, Error)]
pub enum ConfigSaveError {
    /// No se pudo crear la carpeta de configuración.
    #[error("No se pudo crear la carpeta de configuración: {0}")]
    CreateDir(#[source] std::io::Error),
    /// No se pudo serializar la configuración a TOML.
    #[error("No se pudo serializar la configuración: {0}")]
    Serialize(#[source] toml::ser::Error),
    /// No se pudo escribir el archivo temporal.
    #[error("No se pudo escribir la configuración: {0}")]
    WriteTemp(#[source] std::io::Error),
    /// No se pudo reemplazar `config.toml` con el archivo temporal.
    #[error("No se pudo guardar la configuración: {0}")]
    Replace(#[source] std::io::Error),
}

/// Versión de formato de `config.toml` que entiende este binario.
pub const CONFIG_VERSION: u32 = 1;

/// Preferencia de tema de la interfaz.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum UiTheme {
    /// Sigue al sistema operativo.
    #[default]
    System,
    /// Siempre oscuro obsidiana.
    Dark,
    /// Siempre oscuro cálido (carbón espresso).
    WarmDark,
    /// Siempre claro papel.
    Light,
}

/// Preferencia de familia tipográfica de la interfaz.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum UiFont {
    /// Fuentes OFL embebidas: Lora + Open Sans + JetBrains Mono.
    Editorial,
    /// Fuentes OFL neo-grotescas embebidas: Inter + JetBrains Mono (predeterminado).
    #[default]
    Modern,
    /// Fuentes del sistema Windows: Georgia + Segoe UI + Cascadia Mono.
    System,
}

/// Preferencia de color de acento de la interfaz.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Accent {
    /// Tinta monocroma editorial (predeterminado).
    #[default]
    Ink,
    /// Cobalto equilibrado.
    Cobalt,
    /// Verde bosque/salvia profundo.
    Sage,
    /// Ámbar/ocre de encuadernación.
    Amber,
}

impl Accent {
    /// Preset de dominio equivalente.
    #[must_use]
    pub const fn accent_preset(self) -> woffices_core::AccentPreset {
        match self {
            Self::Cobalt => woffices_core::AccentPreset::Cobalt,
            Self::Ink => woffices_core::AccentPreset::Ink,
            Self::Sage => woffices_core::AccentPreset::Sage,
            Self::Amber => woffices_core::AccentPreset::Amber,
        }
    }

    /// Preferencia equivalente a un preset de dominio.
    #[must_use]
    pub const fn from_preset(preset: woffices_core::AccentPreset) -> Self {
        match preset {
            woffices_core::AccentPreset::Cobalt => Self::Cobalt,
            woffices_core::AccentPreset::Ink => Self::Ink,
            woffices_core::AccentPreset::Sage => Self::Sage,
            woffices_core::AccentPreset::Amber => Self::Amber,
        }
    }
}

/// Densidad de la interfaz.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Density {
    /// Espaciado normal.
    #[default]
    Comfortable,
    /// Filas y tarjetas más juntas.
    Compact,
}

/// Idioma de la interfaz.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    /// Español.
    Es,
    /// Inglés.
    En,
    /// Sigue al sistema operativo.
    #[default]
    System,
}

/// Tema de la hoja en el lector.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PageTheme {
    /// Hoja original del PDF.
    Original,
    /// Oscuro suave.
    #[default]
    DarkSoft,
    /// Oscuro invertido.
    DarkInverted,
    /// Sepia cálido.
    Sepia,
}

impl PageTheme {
    /// Tema del lector equivalente.
    #[must_use]
    pub const fn reader_theme(self) -> woffices_core::ReaderTheme {
        match self {
            Self::Original => woffices_core::ReaderTheme::Light,
            Self::DarkSoft => woffices_core::ReaderTheme::DarkSoft,
            Self::DarkInverted => woffices_core::ReaderTheme::DarkInverted,
            Self::Sepia => woffices_core::ReaderTheme::Sepia,
        }
    }

    /// Preferencia equivalente a un tema del lector.
    #[must_use]
    pub const fn from_reader(theme: woffices_core::ReaderTheme) -> Self {
        match theme {
            woffices_core::ReaderTheme::Light => Self::Original,
            woffices_core::ReaderTheme::DarkSoft => Self::DarkSoft,
            woffices_core::ReaderTheme::DarkInverted => Self::DarkInverted,
            woffices_core::ReaderTheme::Sepia => Self::Sepia,
        }
    }
}

/// Vista inicial de la aplicación.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StartView {
    /// Los documentos abiertos hace poco.
    #[default]
    Recent,
    /// Toda la biblioteca.
    All,
    /// Solo favoritos.
    Favorites,
}

/// Cómo se ajusta la página al abrir un documento.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ZoomMode {
    /// Ajustar al ancho.
    #[default]
    FitWidth,
    /// Ajustar a la página completa.
    FitPage,
    /// Porcentaje numérico.
    Numeric,
}

/// Nivel de registro.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    /// Solo errores.
    Error,
    /// Errores y avisos.
    Warn,
    /// Nivel normal.
    #[default]
    Info,
    /// Detalle de desarrollo.
    Debug,
    /// Todo.
    Trace,
}

/// Sección `[library]`.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Library {
    /// Carpetas raíz de la biblioteca.
    pub roots: Vec<std::path::PathBuf>,
    /// Patrones excluidos del recorrido.
    pub exclude: Vec<String>,
    /// Si se siguen enlaces simbólicos.
    pub follow_symlinks: bool,
    /// Si se reconcilia al arrancar.
    pub scan_on_startup: bool,
    /// Minutos entre reconciliaciones; 0 desactiva el barrido periódico.
    pub rescan_interval_minutes: u32,
    /// Si se ignoran rutas de red.
    pub ignore_network_paths: bool,
}

impl Default for Library {
    fn default() -> Self {
        Self {
            roots: Vec::new(),
            exclude: vec![
                "**/.git/**".to_owned(),
                "**/node_modules/**".to_owned(),
                "**/$RECYCLE.BIN/**".to_owned(),
            ],
            follow_symlinks: false,
            scan_on_startup: true,
            rescan_interval_minutes: 360,
            ignore_network_paths: true,
        }
    }
}

/// Sección `[ui]`.
///
/// Los valores por defecto salen de los `#[default]` de cada enum; las
/// imágenes en modo oscuro se preservan por defecto.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Ui {
    /// Tema de la interfaz.
    pub theme: UiTheme,
    /// Densidad.
    pub density: Density,
    /// Idioma.
    pub language: Language,
    /// Tema de la hoja del lector.
    pub page_theme: PageTheme,
    /// Preserva colores originales de fotos y capturas en modos oscuros de hoja.
    pub preserve_images_in_dark: bool,
    /// Preserva colores originales de fotos y capturas en modo sepia.
    pub preserve_images_in_sepia: bool,
    /// Color de acento de la interfaz.
    pub accent: Accent,
    /// Familia tipográfica de la interfaz (`modern`, `editorial` o `system`).
    pub font: UiFont,
    /// Vista inicial.
    pub start_view: StartView,
    /// Reduce animaciones de la interfaz.
    pub reduce_motion: bool,
}

impl Default for Ui {
    fn default() -> Self {
        Self {
            theme: UiTheme::default(),
            density: Density::default(),
            language: Language::default(),
            page_theme: PageTheme::default(),
            preserve_images_in_dark: true,
            preserve_images_in_sepia: false,
            accent: Accent::default(),
            font: UiFont::default(),
            start_view: StartView::default(),
            reduce_motion: false,
        }
    }
}

/// Sección `[search]`.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Search {
    /// Retardo antes de lanzar la búsqueda.
    pub debounce_ms: u32,
    /// Resultados por página.
    pub page_size: u32,
    /// Aciertos de página que se piden al índice.
    pub max_page_hits: u32,
    /// Si los duplicados aparecen en los resultados.
    pub include_duplicates: bool,
}

impl Default for Search {
    fn default() -> Self {
        Self {
            debounce_ms: 120,
            page_size: 200,
            max_page_hits: 1_000,
            include_duplicates: false,
        }
    }
}

/// Sección `[ingest]`.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Ingest {
    /// Tamaño máximo de PDF admitido.
    pub max_file_mb: u32,
    /// Páginas máximas que se extraen.
    pub max_pages: u32,
    /// Si se guarda el texto extraído.
    pub store_text: bool,
    /// Si se generan miniaturas.
    pub thumbnails: bool,
    /// Si se vigilan las carpetas raíz.
    pub watch: bool,
    /// Si la ingesta automática en segundo plano está en pausa (`RF-BIB-09`).
    pub paused: bool,
    /// Si se muestran notificaciones nativas de Windows al detectar nuevos PDFs.
    pub notify_new_pdfs: bool,
}

impl Default for Ingest {
    fn default() -> Self {
        Self {
            max_file_mb: 2_048,
            max_pages: 10_000,
            store_text: true,
            thumbnails: true,
            watch: true,
            paused: false,
            notify_new_pdfs: true,
        }
    }
}

/// Motor OCR preferido en `[ocr]`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OcrEnginePreference {
    /// Usa `Windows.Media.Ocr` si está disponible; si no, `tesseract.exe`.
    #[default]
    Auto,
    /// Usa `Windows.Media.Ocr` nativo de Windows 10/11.
    Windows,
    /// Usa `tesseract.exe` externo.
    Tesseract,
}

/// Sección `[ocr]` (`ADR-0022`).
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Ocr {
    /// Motor preferido.
    pub engine: OcrEnginePreference,
    /// Código de idioma (`es-ES`, `en-US`, `spa`, `eng` o vacío = auto).
    pub language: String,
    /// Ruta opcional a `tesseract.exe`.
    pub tesseract_path: Option<std::path::PathBuf>,
    /// Resolución de rasterizado en DPI (`150`, `200` o `300`).
    pub dpi: u16,
    /// Si se encolan automáticamente nuevos PDFs escaneados.
    pub auto_queue_scanned: bool,
}

impl Default for Ocr {
    fn default() -> Self {
        Self {
            engine: OcrEnginePreference::Auto,
            language: String::new(),
            tesseract_path: None,
            dpi: woffices_core::OCR_DEFAULT_DPI,
            auto_queue_scanned: false,
        }
    }
}

/// Sección `[reader]`.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Reader {
    /// Ajuste inicial de la página.
    pub default_zoom: ZoomMode,
    /// Si se restaura la última página leída.
    pub restore_position: bool,
    /// Pestañas abiertas al cerrar la app. Las rutas ausentes se descartan y
    /// una lista larga se recorta.
    pub open_tabs: Vec<std::path::PathBuf>,
    /// Subconjunto de `open_tabs` fijado al inicio de la barra en formato compacto.
    pub pinned_tabs: Vec<std::path::PathBuf>,
    /// Índice de la pestaña activa dentro de `open_tabs`.
    pub active_tab: usize,
}

impl Default for Reader {
    fn default() -> Self {
        Self {
            default_zoom: ZoomMode::FitWidth,
            restore_position: true,
            open_tabs: Vec::new(),
            pinned_tabs: Vec::new(),
            active_tab: 0,
        }
    }
}

/// Sección `[print]` con la última configuración usada en el diálogo de impresión.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct PrintSettings {
    /// Última impresora seleccionada (vacío = predeterminada del sistema).
    pub last_printer: String,
    /// Orientación preferida (`auto`, `portrait`, `landscape`).
    pub orientation: PrintOrientationSetting,
    /// Escalado preferido (`fit-to-page`, `actual-size`).
    pub scale: PrintScaleSetting,
    /// Doble cara preferida (`simplex`, `long-edge`, `short-edge`).
    pub duplex: PrintDuplexSetting,
    /// Respaldo «Imprimir como imagen (300 DPI)».
    pub as_image: bool,
}

/// Orientación serializable para `[print].orientation`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PrintOrientationSetting {
    #[default]
    Auto,
    Portrait,
    Landscape,
}

impl PrintOrientationSetting {
    #[must_use]
    pub const fn to_core(self) -> woffices_core::PrintOrientation {
        match self {
            Self::Auto => woffices_core::PrintOrientation::Auto,
            Self::Portrait => woffices_core::PrintOrientation::Portrait,
            Self::Landscape => woffices_core::PrintOrientation::Landscape,
        }
    }

    #[must_use]
    pub const fn from_core(value: woffices_core::PrintOrientation) -> Self {
        match value {
            woffices_core::PrintOrientation::Auto => Self::Auto,
            woffices_core::PrintOrientation::Portrait => Self::Portrait,
            woffices_core::PrintOrientation::Landscape => Self::Landscape,
        }
    }
}

/// Escalado serializable para `[print].scale`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PrintScaleSetting {
    #[default]
    FitToPage,
    ActualSize,
}

impl PrintScaleSetting {
    #[must_use]
    pub const fn to_core(self) -> woffices_core::PrintScale {
        match self {
            Self::FitToPage => woffices_core::PrintScale::FitToPage,
            Self::ActualSize => woffices_core::PrintScale::ActualSize,
        }
    }

    #[must_use]
    pub const fn from_core(value: woffices_core::PrintScale) -> Self {
        match value {
            woffices_core::PrintScale::FitToPage => Self::FitToPage,
            woffices_core::PrintScale::ActualSize => Self::ActualSize,
        }
    }
}

/// Modo de doble cara serializable para `[print].duplex`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PrintDuplexSetting {
    #[default]
    Simplex,
    LongEdge,
    ShortEdge,
}

impl PrintDuplexSetting {
    #[must_use]
    pub const fn to_core(self) -> woffices_core::PrintDuplex {
        match self {
            Self::Simplex => woffices_core::PrintDuplex::Simplex,
            Self::LongEdge => woffices_core::PrintDuplex::LongEdge,
            Self::ShortEdge => woffices_core::PrintDuplex::ShortEdge,
        }
    }

    #[must_use]
    pub const fn from_core(value: woffices_core::PrintDuplex) -> Self {
        match value {
            woffices_core::PrintDuplex::Simplex => Self::Simplex,
            woffices_core::PrintDuplex::LongEdge => Self::LongEdge,
            woffices_core::PrintDuplex::ShortEdge => Self::ShortEdge,
        }
    }
}

/// Sección `[privacy]`.
///
/// Las dos claves se conservan por compatibilidad con el archivo documentado y
/// siempre quedan en `false`: el producto no envía telemetría ni comprueba
/// actualizaciones.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Privacy {
    /// Sin telemetría.
    pub telemetry: bool,
    /// Sin comprobación de actualizaciones.
    pub update_check: bool,
}

/// Sección `[advanced]`.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Advanced {
    /// Nivel de registro.
    pub log_level: LogLevel,
    /// Ruta a `pdfium.dll`; vacío significa junto al ejecutable.
    pub pdfium_path: String,
}

/// Configuración completa del usuario.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {
    /// Versión de formato del archivo.
    pub version: u32,
    /// Biblioteca y recorrido.
    pub library: Library,
    /// Apariencia.
    pub ui: Ui,
    /// Búsqueda.
    pub search: Search,
    /// Ingesta.
    pub ingest: Ingest,
    /// OCR local opcional (`ADR-0022`).
    pub ocr: Ocr,
    /// Lector.
    pub reader: Reader,
    /// Última configuración de impresión.
    pub print: PrintSettings,
    /// Privacidad.
    pub privacy: Privacy,
    /// Opciones avanzadas.
    pub advanced: Advanced,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            library: Library::default(),
            ui: Ui::default(),
            search: Search::default(),
            ingest: Ingest::default(),
            ocr: Ocr::default(),
            reader: Reader::default(),
            print: PrintSettings::default(),
            privacy: Privacy::default(),
            advanced: Advanced::default(),
        }
    }
}

impl Config {
    /// Acota los valores fuera de rango y devuelve los avisos correspondientes.
    fn normalize(&mut self, warnings: &mut Vec<String>) {
        clamp(
            &mut self.search.page_size,
            1,
            1_000,
            "search.page_size",
            warnings,
        );
        clamp(
            &mut self.search.debounce_ms,
            0,
            2_000,
            "search.debounce_ms",
            warnings,
        );
        clamp(
            &mut self.search.max_page_hits,
            1,
            10_000,
            "search.max_page_hits",
            warnings,
        );
        clamp(
            &mut self.ingest.max_file_mb,
            1,
            65_536,
            "ingest.max_file_mb",
            warnings,
        );
        clamp(
            &mut self.ingest.max_pages,
            1,
            100_000,
            "ingest.max_pages",
            warnings,
        );
        let normalized_dpi = woffices_core::clamp_ocr_dpi(self.ocr.dpi);
        if self.ocr.dpi != normalized_dpi {
            warnings.push(format!(
                "«ocr.dpi»={} fuera de los perfiles admitidos; se ajusta a {normalized_dpi}.",
                self.ocr.dpi
            ));
            self.ocr.dpi = normalized_dpi;
        }
        clamp(
            &mut self.library.rescan_interval_minutes,
            0,
            10_080,
            "library.rescan_interval_minutes",
            warnings,
        );

        if self.reader.open_tabs.len() > crate::tabs::MAX_TABS {
            warnings.push(format!(
                "«reader.open_tabs» tiene {} rutas y el máximo es {}; se recorta.",
                self.reader.open_tabs.len(),
                crate::tabs::MAX_TABS
            ));
            self.reader.open_tabs.truncate(crate::tabs::MAX_TABS);
        }
        let mut deduped_pins = Vec::with_capacity(self.reader.pinned_tabs.len());
        for pin in self.reader.pinned_tabs.drain(..) {
            if deduped_pins.len() >= crate::tabs::MAX_TABS {
                warnings.push(format!(
                    "«reader.pinned_tabs» supera el máximo de {}; se recorta.",
                    crate::tabs::MAX_TABS
                ));
                break;
            }
            if !deduped_pins.contains(&pin) && self.reader.open_tabs.contains(&pin) {
                deduped_pins.push(pin);
            }
        }
        self.reader.pinned_tabs = deduped_pins;
        if !self.reader.open_tabs.is_empty()
            && self.reader.active_tab >= self.reader.open_tabs.len()
        {
            warnings.push(
                "«reader.active_tab» apunta fuera de la lista; se abre la primera pestaña."
                    .to_owned(),
            );
            self.reader.active_tab = 0;
        }

        for (enabled, key) in [
            (&mut self.privacy.telemetry, "privacy.telemetry"),
            (&mut self.privacy.update_check, "privacy.update_check"),
        ] {
            if *enabled {
                *enabled = false;
                warnings.push(format!(
                    "{key} no se puede activar: Woffices Docs no envía datos ni consulta la red."
                ));
            }
        }
    }
}

/// Configuración efectiva y los avisos que la UI debe mostrar.
#[derive(Clone, Debug, Default)]
pub struct LoadedConfig {
    /// Valores ya validados.
    pub config: Config,
    /// Avisos en español, listos para mostrar al usuario.
    pub warnings: Vec<String>,
}

impl LoadedConfig {
    /// Valores por defecto con un aviso que explica por qué se usaron.
    fn failed(message: String) -> Self {
        Self {
            config: Config::default(),
            warnings: vec![message],
        }
    }
}

/// Lee `path` y devuelve la configuración efectiva con sus avisos.
///
/// Un archivo ausente no es un error: se usan los valores por defecto. Un
/// archivo ilegible o que no es TOML válido hace lo mismo, con un aviso.
#[must_use]
pub fn load(path: &Path) -> LoadedConfig {
    let mut warnings = Vec::new();
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return LoadedConfig::default();
        }
        Err(error) => {
            return LoadedConfig::failed(format!(
                "No se pudo leer la configuración ({error}); se usan los valores por defecto."
            ));
        }
    };

    let table: toml::Table = match text.parse() {
        Ok(table) => table,
        Err(error) => {
            return LoadedConfig::failed(format!(
                "La configuración no es TOML válido ({}); se usan los valores por defecto.",
                error.message()
            ));
        }
    };

    let mut config = Config::default();
    if let Some(value) = table.get("version") {
        match value
            .as_integer()
            .and_then(|version| u32::try_from(version).ok())
        {
            Some(version) => config.version = version,
            None => warnings.push(
                "El campo «version» no es un entero positivo; se asume la versión 1.".to_owned(),
            ),
        }
    }

    config.library = section(&table, "library", &mut warnings);
    config.ui = section(&table, "ui", &mut warnings);
    config.search = section(&table, "search", &mut warnings);
    config.ingest = section(&table, "ingest", &mut warnings);
    config.reader = section(&table, "reader", &mut warnings);
    config.print = section(&table, "print", &mut warnings);
    config.privacy = section(&table, "privacy", &mut warnings);
    config.advanced = section(&table, "advanced", &mut warnings);
    config.ocr = section(&table, "ocr", &mut warnings);

    let known: [(&str, &[&str]); 10] = [
        ("", TOP_LEVEL_KEYS.as_slice()),
        ("library", LIBRARY_KEYS.as_slice()),
        ("ui", UI_KEYS.as_slice()),
        ("search", SEARCH_KEYS.as_slice()),
        ("ingest", INGEST_KEYS.as_slice()),
        ("ocr", OCR_KEYS.as_slice()),
        ("reader", READER_KEYS.as_slice()),
        ("print", PRINT_KEYS.as_slice()),
        ("privacy", PRIVACY_KEYS.as_slice()),
        ("advanced", ADVANCED_KEYS.as_slice()),
    ];
    for (name, keys) in known {
        warn_unknown_keys(&table, name, keys, &mut warnings);
    }

    config.normalize(&mut warnings);

    if config.version > CONFIG_VERSION {
        warnings.push(format!(
            "La configuración es de la versión {} y esta build entiende la {CONFIG_VERSION}; \
             se ignora lo que no se reconoce.",
            config.version
        ));
    }

    LoadedConfig { config, warnings }
}

/// Escribe `config` en `path` de forma atómica.
///
/// El archivo se serializa entero, así que los comentarios que hubiera escrito
/// el usuario se pierden; la pantalla de Ajustes necesita guardar los cambios
/// sin dejar el archivo a medias si el proceso se cierra. Se escribe en un
/// archivo temporal del mismo directorio y se renombra encima del definitivo.
///
/// # Errors
///
/// Devuelve el texto que verá el usuario si no se puede crear el directorio,
/// serializar la configuración o reemplazar el archivo.
pub fn save(path: &Path, config: &Config) -> Result<(), ConfigSaveError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(ConfigSaveError::CreateDir)?;
    }

    let text = toml::to_string_pretty(config).map_err(ConfigSaveError::Serialize)?;

    let temporary = path.with_extension("toml.tmp");
    std::fs::write(&temporary, text).map_err(ConfigSaveError::WriteTemp)?;
    std::fs::rename(&temporary, path).map_err(|error| {
        let _ = std::fs::remove_file(&temporary);
        ConfigSaveError::Replace(error)
    })
}

const TOP_LEVEL_KEYS: [&str; 10] = [
    "version", "library", "ui", "search", "ingest", "ocr", "reader", "print", "privacy", "advanced",
];
const OCR_KEYS: [&str; 5] = [
    "engine",
    "language",
    "tesseract_path",
    "dpi",
    "auto_queue_scanned",
];
const PRINT_KEYS: [&str; 5] = ["last_printer", "orientation", "scale", "duplex", "as_image"];
const LIBRARY_KEYS: [&str; 6] = [
    "roots",
    "exclude",
    "follow_symlinks",
    "scan_on_startup",
    "rescan_interval_minutes",
    "ignore_network_paths",
];
const UI_KEYS: [&str; 10] = [
    "theme",
    "density",
    "language",
    "page_theme",
    "preserve_images_in_dark",
    "preserve_images_in_sepia",
    "accent",
    "font",
    "start_view",
    "reduce_motion",
];
const SEARCH_KEYS: [&str; 4] = [
    "debounce_ms",
    "page_size",
    "max_page_hits",
    "include_duplicates",
];
const INGEST_KEYS: [&str; 7] = [
    "max_file_mb",
    "max_pages",
    "store_text",
    "thumbnails",
    "watch",
    "paused",
    "notify_new_pdfs",
];
const READER_KEYS: [&str; 5] = [
    "default_zoom",
    "restore_position",
    "open_tabs",
    "pinned_tabs",
    "active_tab",
];
const PRIVACY_KEYS: [&str; 2] = ["telemetry", "update_check"];
const ADVANCED_KEYS: [&str; 2] = ["log_level", "pdfium_path"];

/// Deserializa una sección; si no está o no es válida, usa sus valores por defecto.
fn section<T>(table: &toml::Table, name: &str, warnings: &mut Vec<String>) -> T
where
    T: DeserializeOwned + Default,
{
    let Some(value) = table.get(name) else {
        return T::default();
    };
    match value.clone().try_into::<T>() {
        Ok(section) => section,
        Err(error) => {
            warnings.push(format!(
                "La sección [{name}] no es válida ({}); se usan sus valores por defecto.",
                error.message()
            ));
            T::default()
        }
    }
}

/// Avisa de las claves que no reconoce esta versión del binario.
fn warn_unknown_keys(
    table: &toml::Table,
    section: &str,
    known: &[&str],
    warnings: &mut Vec<String>,
) {
    let values = if section.is_empty() {
        table
    } else {
        let Some(values) = table.get(section).and_then(toml::Value::as_table) else {
            return;
        };
        values
    };
    for key in values.keys() {
        if !known.contains(&key.as_str()) {
            if section.is_empty() {
                warnings.push(format!("La clave «{key}» no se reconoce; se ignora."));
            } else {
                warnings.push(format!(
                    "La clave «{key}» de [{section}] no se reconoce; se ignora."
                ));
            }
        }
    }
}

/// Acota `value` a `min..=max` y deja un aviso si hubo que tocarlo.
fn clamp(value: &mut u32, min: u32, max: u32, key: &str, warnings: &mut Vec<String>) {
    if *value < min || *value > max {
        warnings.push(format!(
            "«{key}» vale {value} y el rango admitido es {min}..={max}; se ajusta."
        ));
        *value = (*value).clamp(min, max);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Archivo temporal con limpieza RAII, sin dependencias externas.
    struct TempFile {
        path: std::path::PathBuf,
    }

    impl TempFile {
        fn with(contents: &str) -> Self {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let unique = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "woffices-config-{}-{unique}.toml",
                std::process::id()
            ));
            std::fs::write(&path, contents).expect("Should write config");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }

    /// Archivo completo con todas las claves documentadas en `05-datos-y-configuracion.md`.
    const DOCUMENTED: &str = r#"
version = 1

[library]
roots = ["C:\\Users\\ana\\Documents"]
exclude = ["**/.git/**"]
follow_symlinks = false
scan_on_startup = true
rescan_interval_minutes = 360
ignore_network_paths = true

[ui]
theme = "system"
density = "comfortable"
language = "es"
page_theme = "dark-soft"
accent = "ink"
start_view = "recent"
reduce_motion = false

[search]
debounce_ms = 120
page_size = 200
max_page_hits = 1000
include_duplicates = false

[ingest]
max_file_mb = 2048
max_pages = 10000
store_text = true
thumbnails = true
watch = true
paused = false
notify_new_pdfs = true

[reader]
default_zoom = "fit-width"
restore_position = true
open_tabs = ["C:\\Users\\ana\\Documents\\informe.pdf"]
active_tab = 0

[privacy]
telemetry = false
update_check = false

[advanced]
log_level = "info"
pdfium_path = ""
"#;

    #[test]
    fn documented_file_loads_without_warnings() {
        let file = TempFile::with(DOCUMENTED);
        let loaded = load(file.path());

        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        assert_eq!(loaded.config.version, CONFIG_VERSION);
        assert_eq!(loaded.config.ui.page_theme, PageTheme::DarkSoft);
        assert_eq!(loaded.config.search.page_size, 200);
        assert_eq!(loaded.config.library.roots.len(), 1);
        assert_eq!(loaded.config.reader.open_tabs.len(), 1);
        assert_eq!(loaded.config.reader.active_tab, 0);
    }

    #[test]
    fn tab_list_is_capped_and_the_active_index_is_fixed() {
        let mut config = Config::default();
        for index in 0..crate::tabs::MAX_TABS + 3 {
            config
                .reader
                .open_tabs
                .push(std::path::PathBuf::from(format!("C:/docs/{index}.pdf")));
        }
        config.reader.active_tab = 99;

        let mut warnings = Vec::new();
        config.normalize(&mut warnings);

        assert_eq!(config.reader.open_tabs.len(), crate::tabs::MAX_TABS);
        assert_eq!(config.reader.active_tab, 0);
        assert_eq!(warnings.len(), 2);
    }

    #[test]
    fn pinned_tabs_are_deduped_and_restricted_to_open_tabs() {
        let mut config = Config::default();
        let a = std::path::PathBuf::from("C:/docs/a.pdf");
        let b = std::path::PathBuf::from("C:/docs/b.pdf");
        let gone = std::path::PathBuf::from("C:/docs/gone.pdf");
        config.reader.open_tabs = vec![a.clone(), b.clone()];
        config.reader.pinned_tabs = vec![a.clone(), gone, a.clone()];

        let mut warnings = Vec::new();
        config.normalize(&mut warnings);

        assert_eq!(config.reader.pinned_tabs, vec![a]);
        assert!(warnings.is_empty());
    }

    #[test]
    fn missing_file_uses_defaults_silently() {
        let directory = std::env::temp_dir();
        let loaded = load(&directory.join("woffices-no-existe.toml"));
        assert!(loaded.warnings.is_empty());
        assert_eq!(loaded.config.ui.theme, UiTheme::System);
        assert_eq!(loaded.config.library.rescan_interval_minutes, 360);
    }

    #[test]
    fn invalid_section_falls_back_without_touching_the_rest() {
        let file = TempFile::with(
            r#"
[ui]
theme = "neón"

[search]
page_size = 500
"#,
        );
        let loaded = load(file.path());

        assert_eq!(loaded.config.ui.theme, UiTheme::System);
        assert_eq!(loaded.config.search.page_size, 500);
        assert!(
            loaded
                .warnings
                .iter()
                .any(|warning| warning.contains("[ui]"))
        );
    }

    #[test]
    fn out_of_range_values_are_clamped_with_a_warning() {
        let file = TempFile::with(
            r#"
[search]
page_size = 0
debounce_ms = 99999
"#,
        );
        let loaded = load(file.path());

        assert_eq!(loaded.config.search.page_size, 1);
        assert_eq!(loaded.config.search.debounce_ms, 2_000);
        assert_eq!(loaded.warnings.len(), 2);
    }

    #[test]
    fn privacy_can_never_be_enabled() {
        let file = TempFile::with(
            r#"
[privacy]
telemetry = true
"#,
        );
        let loaded = load(file.path());

        assert!(!loaded.config.privacy.telemetry);
        assert!(
            loaded
                .warnings
                .iter()
                .any(|warning| warning.contains("privacy.telemetry"))
        );
    }

    #[test]
    fn unknown_keys_are_reported() {
        let file = TempFile::with(
            r#"
[ui]
theme = "dark"
tema = "oscuro"

[library]
root = ["C:/docs"]
"#,
        );
        let loaded = load(file.path());

        assert_eq!(loaded.config.ui.theme, UiTheme::Dark);
        assert!(
            loaded
                .warnings
                .iter()
                .any(|warning| warning.contains("«tema»"))
        );
        assert!(
            loaded
                .warnings
                .iter()
                .any(|warning| warning.contains("«root»"))
        );
    }

    #[test]
    fn saved_config_loads_back_without_warnings() {
        let file = TempFile::with("");
        let mut config = Config::default();
        config
            .library
            .roots
            .push(std::path::PathBuf::from(r"C:\Users\ana\Documents"));
        config.ui.page_theme = PageTheme::Sepia;
        config.ui.accent = Accent::Sage;
        config.ui.density = Density::Compact;
        config.ui.start_view = StartView::Favorites;
        config.library.scan_on_startup = false;

        save(file.path(), &config).expect("Should save config");
        let loaded = load(file.path());

        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        assert_eq!(loaded.config.library.roots, config.library.roots);
        assert_eq!(loaded.config.ui.page_theme, PageTheme::Sepia);
        assert_eq!(loaded.config.ui.accent, Accent::Sage);
        assert_eq!(loaded.config.ui.density, Density::Compact);
        assert_eq!(loaded.config.ui.start_view, StartView::Favorites);
        assert!(!loaded.config.library.scan_on_startup);
    }

    #[test]
    fn print_settings_round_trip_non_default_values() {
        let file = TempFile::with("");
        let mut config = Config::default();
        config.print.last_printer = "Microsoft Print to PDF".to_owned();
        config.print.orientation = PrintOrientationSetting::Landscape;
        config.print.scale = PrintScaleSetting::ActualSize;
        config.print.duplex = PrintDuplexSetting::LongEdge;
        config.print.as_image = true;

        save(file.path(), &config).expect("Should save config");
        let loaded = load(file.path());

        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        assert_eq!(loaded.config.print.last_printer, "Microsoft Print to PDF");
        assert_eq!(
            loaded.config.print.orientation,
            PrintOrientationSetting::Landscape
        );
        assert_eq!(loaded.config.print.scale, PrintScaleSetting::ActualSize);
        assert_eq!(loaded.config.print.duplex, PrintDuplexSetting::LongEdge);
        assert!(loaded.config.print.as_image);
    }

    #[test]
    fn ui_theme_warm_dark_and_font_round_trip() {
        let file = TempFile::with("");
        let mut config = Config::default();
        config.ui.theme = UiTheme::WarmDark;
        config.ui.font = UiFont::System;

        save(file.path(), &config).expect("Should save config");
        let loaded = load(file.path());

        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        assert_eq!(loaded.config.ui.theme, UiTheme::WarmDark);
        assert_eq!(loaded.config.ui.font, UiFont::System);
    }

    #[test]
    fn ui_font_defaults_to_modern_and_editorial_round_trips() {
        let file = TempFile::with("");
        let mut config = Config::default();
        assert_eq!(config.ui.font, UiFont::Modern);
        assert!(config.ui.preserve_images_in_dark);
        assert!(!config.ui.preserve_images_in_sepia);
        config.ui.font = UiFont::Editorial;
        config.ui.preserve_images_in_dark = false;
        config.ui.preserve_images_in_sepia = true;

        save(file.path(), &config).expect("Should save config");
        let loaded = load(file.path());

        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        assert_eq!(loaded.config.ui.font, UiFont::Editorial);
        assert!(!loaded.config.ui.preserve_images_in_dark);
        assert!(loaded.config.ui.preserve_images_in_sepia);
    }

    #[test]
    fn invalid_toml_warning_omits_source_line_with_user_paths() {
        let file = TempFile::with("roots = ['C:\\Users\\TopSecret\\Contratos'\n");
        let loaded = load(file.path());
        assert!(!loaded.warnings.is_empty());
        let joined = loaded.warnings.join("\n");
        assert!(
            !joined.contains("TopSecret") && !joined.contains("Contratos"),
            "no debe filtrar líneas del archivo de configuración: {joined}"
        );
    }
}
