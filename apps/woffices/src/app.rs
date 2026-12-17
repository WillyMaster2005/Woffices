use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use eframe::egui::{self, Vec2};
use woffices_core::{
    DocumentFilter, DocumentId, DocumentMetadata, DocumentScope, DocumentStatus, OutlineItem,
    PageText, RasterImage, ReaderTheme, RenderQuality, TextHit, TextPoint, TextSelection,
};
use woffices_import::{
    ImportAction, KnownDocument, ReconcileAction, ScanOptions, canonical_path,
    document_id_for_hash, plan_import, plan_reconcile, scan_pdf_files,
};
use woffices_pdf::{PdfEngine, RenderRequest, RenderResponse, spawn_render_worker};
use woffices_search::{SearchIndex, parse_query};
use woffices_store::{CatalogStore, DocumentRecord, ReadingStateRecord, StoreError, TextStore};

use crate::config::{Config, LoadedConfig, PageTheme, UiTheme, ZoomMode};
use crate::paths::Paths;
use crate::stats::{ReadingSession, summarize_stats};
use crate::tabs::{Tab, TabPosition, Tabs};
use woffices_ui::reader::{
    CANVAS_BOTTOM_MARGIN, CANVAS_TOP_MARGIN, CanvasOutput, FIND_INPUT_ID, FindAction, FindState,
    OutlineAction, OutlineState, PAGE_GAP, PAGE_INPUT_ID, PageBand, PageView, RecentTabItem,
    SPREAD_GAP, TabAction, TabView, TextClick, TextClickKind, TextDrag, ToolbarAction,
    render_canvas, render_empty_state, render_find_bar, render_outline_panel, render_reader_hud,
    render_tabs, render_toolbar,
};
use woffices_ui::{
    LibraryAction, LibraryCounts, LibraryDocument, LibraryMode, LibraryView, OnboardingAction,
    OnboardingFolder, OnboardingState, OnboardingStats, OnboardingStep, PALETTE_INPUT_ID,
    PaletteAction, PaletteContext, PaletteState, SEARCH_INPUT_ID, SearchAction, SearchResultItem,
    SearchScope, SearchView, SettingsAction, SettingsModel, SettingsSection, SettingsState, Theme,
    ZoomPreference, render_library, render_onboarding, render_palette, render_search,
    render_settings, render_shortcuts_dialog,
};

/// Presupuesto de pÃ­xeles en cachÃ© (4 bytes por pÃ­xel: ~192 MB en GPU).
///
/// Se cuentan los pÃ­xeles y no las pÃ¡ginas porque una hoja nÃ­tida con zoom alto
/// ocupa mucho mÃ¡s que una vista previa.
const CACHE_PIXEL_BUDGET: usize = 32_000_000;
/// PÃ¡ginas que se conservan siempre alrededor de la vista, aunque el
/// presupuesto ya estÃ© agotado.
const MIN_CACHED_PAGES: usize = 4;
/// Espera antes de sustituir la pasada rÃ¡pida por la nÃ­tida.
const SHARP_DELAY: Duration = Duration::from_millis(160);
/// Espera antes de buscar en el documento: escribir rÃ¡pido no lanza una
/// bÃºsqueda por tecla, y en documentos largas cada una recorre todas las hojas.
const FIND_DEBOUNCE: Duration = Duration::from_millis(220);
/// Los ajustes se guardan cuando el usuario deja de mover un control.
const SETTINGS_DEBOUNCE: Duration = Duration::from_millis(400);
/// PÃ­xeles por franja de subida: unos 12 MB por fotograma como mucho.
const BAND_PIXELS: usize = 3_000_000;
/// Franjas mÃ¡ximas por hoja: una hoja enorme llega en trozos pequeÃ±os.
const MAX_BANDS: usize = 8;
/// Peticiones de texto en vuelo a la vez. Con `Ctrl+A` en un documento de
/// miles de hojas, pedirlas todas de golpe dejaba al lector sin turno.
const TEXT_IN_FLIGHT: usize = 8;
/// Tiempo que se ve el aviso de Â«Texto copiadoÂ».
const TOAST_DURATION: Duration = Duration::from_millis(2200);
/// Constante de tiempo del suavizado de la rueda, en segundos.
const WHEEL_SMOOTH_TAU: f32 = 0.09;
/// Distancia (px) a la que el suavizado de la rueda se da por terminado.
const WHEEL_SMOOTH_EPSILON: f32 = 0.5;

/// Aviso breve en la parte de abajo del lector.
struct Toast {
    text: String,
    since: Instant,
}

/// Hoja renderizada que espera turno para subirse a la GPU.
///
/// Se sube por franjas, una por fotograma: una textura de 12 M pÃ­xeles en un
/// solo fotograma costaba mÃ¡s de 15 ms y se notaba como un tirÃ³n al deslizar.
struct PendingUpload {
    page: usize,
    quality: RenderQuality,
    generation: u64,
    data: RasterImage,
    display_width: f32,
    display_height: f32,
    /// Franjas en las que se divide la hoja.
    bands: usize,
    /// Siguiente franja por subir.
    next: usize,
    /// Franjas ya subidas; se publican cuando la pasada estÃ¡ completa.
    uploaded: Vec<PageBand>,
}

/// Empaqueta `(primera, Ãºltima)` pÃ¡gina visible en un `AtomicI64`.
fn pack_range(first: usize, last: usize) -> i64 {
    ((first as i64) << 32) | (last as i64 & 0xffff_ffff)
}

/// Ajusta una posiciÃ³n guardada al documento que se acaba de abrir.
///
/// Descarta valores imposibles (pÃ¡gina fuera del documento, zoom no finito)
/// para que un catÃ¡logo editado a mano no rompa el lector. El desplazamiento
/// se valida despuÃ©s, porque depende del zoom ya corregido.
fn clamp_position(
    page: usize,
    zoom: f32,
    scroll: f32,
    total_pages: usize,
) -> Option<(usize, f32, f32)> {
    if total_pages == 0 {
        return None;
    }
    let page = page.min(total_pages - 1);
    let zoom = if zoom.is_finite() {
        zoom.clamp(0.25, 4.0)
    } else {
        1.0
    };
    let scroll = if scroll.is_finite() && scroll >= 0.0 {
        scroll
    } else {
        0.0
    };
    Some((page, zoom, scroll))
}

/// Geometría previa de la ventana para restaurarla al salir de `F11`.
#[derive(Clone, Copy, Debug)]
struct SavedWindowState {
    outer_pos: Option<egui::Pos2>,
    inner_size: Option<egui::Vec2>,
    maximized: bool,
}

/// Vista activa de la aplicaciÃ³n.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Screen {
    Library,
    Search,
    Settings,
    Onboarding,
    Reader,
}

pub struct WofficesApp {
    requests: Sender<RenderRequest>,
    responses: Receiver<RenderResponse>,
    /// Espejos de los Ã¡tomos compartidos con el hilo de render.
    current_generation: Arc<AtomicU64>,
    visible_range: Arc<AtomicI64>,
    init_error: Option<String>,
    error_message: Option<String>,
    current_path: Option<PathBuf>,
    /// PestaÃ±as del lector; solo la activa tiene documento abierto.
    tabs: Tabs,
    current_page: usize,
    total_pages: usize,
    page_sizes: Vec<Vec2>,
    outline: Vec<OutlineItem>,
    outline_state: OutlineState,
    zoom: f32,
    page_theme: ReaderTheme,
    sidebar_open: bool,
    show_minimap: bool,
    two_page: bool,
    page_views: HashMap<usize, PageView>,
    /// Capa de texto por pÃ¡gina, para seleccionar y copiar.
    page_texts: HashMap<usize, PageText>,
    /// PÃ¡ginas cuyo texto se pidiÃ³ y aÃºn no llegÃ³.
    texts_pending: HashSet<usize>,
    /// Texto seleccionado con el puntero, si hay.
    selection: Option<TextSelection>,
    /// Copia pedida que espera el texto de alguna hoja.
    pending_copy: Option<TextSelection>,
    /// Hojas cuyo texto falta por pedir, en orden.
    text_queue: VecDeque<usize>,
    /// PosiciÃ³n del menÃº del clic derecho, si estÃ¡ abierto.
    context_menu: Option<egui::Pos2>,
    /// Aviso breve de la Ãºltima acciÃ³n.
    toast: Option<Toast>,
    /// Calidad pendiente por pÃ¡gina (solo una a la vez para evitar carreras).
    pending: HashMap<usize, RenderQuality>,
    /// Hojas listas que esperan su turno de subida, franja a franja.
    upload_queue: VecDeque<PendingUpload>,
    /// Consulta escrita y aÃºn no buscada; se lanza al dejar de escribir.
    find_due: Option<(String, Instant)>,
    /// Identificador de la Ãºltima bÃºsqueda pedida; cancela las anteriores.
    search_generation: Arc<AtomicU64>,
    page_input: String,
    generation: u64,
    is_loading: bool,
    scroll_offset: egui::Vec2,
    prev_scroll_offset: egui::Vec2,
    viewport_height: f32,
    viewport_width: f32,
    /// Factor HiDPI de la pantalla (`ctx.pixels_per_point()`).
    pixels_per_point: f32,
    canvas_rect: egui::Rect,
    desired_scroll_offset: Option<egui::Vec2>,
    /// Objetivo del desplazamiento suavizado con la rueda; `None` sin animación.
    wheel_target: Option<egui::Vec2>,
    /// Velocidad vertical de desplazamiento en px/s para el efecto de motion blur.
    scroll_velocity: f32,
    /// Instante en que el zoom se considera estabilizado para re-renderizar.
    zoom_settle_deadline: Option<Instant>,
    last_interaction: Instant,
    reading_session: ReadingSession,
    last_stats_flush: Instant,
    fullscreen: bool,
    saved_window: Option<SavedWindowState>,
    last_fullscreen_toggle: Option<Instant>,
    hud_last_active: Instant,
    screen: Screen,
    catalog: Option<Arc<CatalogStore>>,
    texts: Option<Arc<TextStore>>,
    search_index: Option<Arc<SearchIndex>>,
    catalog_error: Option<String>,
    /// Avisos de `config.toml`, ya juntos para mostrarlos una vez.
    config_warnings: Option<String>,
    /// Fallo de una acciÃ³n pedida desde la biblioteca.
    library_error: Option<String>,
    records: Vec<DocumentRecord>,
    /// PÃ¡gina guardada por documento, para Â«Continuar en la pÃ¡gina nÂ».
    reading_pages: HashMap<String, u32>,
    /// Lo que muestra la biblioteca: ya filtrado y ordenado por el catÃ¡logo.
    visible: Vec<LibraryDocument>,
    counts: LibraryCounts,
    /// Consulta con la que se calculÃ³ `visible`; si cambia, se vuelve a pedir.
    active_filter: DocumentFilter,
    library_view: LibraryView,
    import_status: Option<String>,
    import_sender: Sender<ImportEvent>,
    import_receiver: Receiver<ImportEvent>,
    worker: Worker,
    /// RaÃ­ces de la biblioteca, tomadas de `[library]`.
    library_roots: Vec<PathBuf>,
    scan_options: ScanOptions,
    /// Intervalo entre reconciliaciones; `None` cuando estÃ¡ desactivado.
    rescan_interval: Option<Duration>,
    last_reconcile: Instant,
    current_document_id: Option<String>,
    /// Documentos con una sonda de metadatos en vuelo; evita peticiones dobles.
    probing: HashSet<String>,
    /// Miniaturas ya subidas a GPU para biblioteca y bÃºsqueda.
    thumbnails: HashMap<String, egui::TextureHandle>,
    /// Miniaturas actualmente en cola o renderizÃ¡ndose.
    pending_thumbnails: HashSet<String>,
    /// Documentos cuya miniatura fallÃ³ para no reintentar en bucle.
    failed_thumbnails: HashSet<String>,
    /// ConfiguraciÃ³n efectiva; la pantalla de Ajustes la edita y guarda.
    config: Config,
    config_file: PathBuf,
    data_dir: PathBuf,
    /// Biblioteca completa, sin filtrar: la usa la paleta de comandos.
    all_documents: Vec<LibraryDocument>,
    search_view: SearchView,
    search_results: Vec<SearchResultItem>,
    extracting_text: HashSet<String>,
    indexed_docs: HashSet<String>,
    /// Consulta con la que se calcularon los resultados de bÃºsqueda; `None`
    /// fuerza una consulta nueva tras cualquier cambio en el catÃ¡logo.
    search_filter: Option<DocumentFilter>,
    palette: PaletteState,
    show_shortcuts: bool,
    onboarding: OnboardingState,
    settings: SettingsState,
    settings_model: SettingsModel,
    /// Ãšltimo modelo guardado; si difiere, hay cambios pendientes.
    settings_applied: SettingsModel,
    settings_changed_at: Option<Instant>,
    /// Pide el foco del campo de bÃºsqueda en el siguiente frame.
    focus_search: bool,
    /// El zoom inicial se aplica cuando el lienzo ya midiÃ³ su viewport.
    default_zoom_pending: bool,
    /// PosiciÃ³n guardada (pÃ¡gina, zoom, desplazamiento) que se aplica cuando
    /// llega `Opened`, porque antes no se conoce el total de pÃ¡ginas.
    pending_restore: Option<(usize, f32, f32)>,
    /// La ventana se estÃ¡ cerrando: no se lanzan tareas nuevas.
    shutting_down: bool,
    /// Barra de bÃºsqueda dentro del documento.
    find: FindState,
    /// Consulta enviada al worker; si el texto difiere, se pide otra bÃºsqueda.
    find_requested: Option<String>,
    /// Coincidencias del documento abierto, en orden de pÃ¡gina.
    find_hits: Vec<TextHit>,
}

impl WofficesApp {
    /// Crea la aplicaciÃ³n con la configuraciÃ³n ya validada.
    ///
    /// `paths` trae las rutas del perfil y `loaded` la configuraciÃ³n efectiva
    /// con sus avisos; el arranque no vuelve a leer ni a validar el archivo.
    pub fn new(paths: &Paths, loaded: LoadedConfig) -> Self {
        let (requests, request_receiver) = channel();
        let (response_sender, responses) = channel();

        let current_generation = Arc::new(AtomicU64::new(0));
        let visible_range = Arc::new(AtomicI64::new(0));
        let search_generation = Arc::new(AtomicU64::new(0));

        let mut init_error = None;
        let engine = match PdfEngine::init() {
            Ok(engine) => Some(engine),
            Err(error) => {
                init_error = Some(error.to_string());
                None
            }
        };
        if let Err(error) = spawn_render_worker(
            engine,
            request_receiver,
            response_sender,
            Arc::clone(&current_generation),
            Arc::clone(&visible_range),
            Arc::clone(&search_generation),
        ) && init_error.is_none()
        {
            init_error = Some(error.to_string());
        }

        let (catalog, catalog_error) = open_catalog(&paths.catalog);
        let texts = TextStore::open(&paths.texts).ok().map(Arc::new);
        let search_index = SearchIndex::open(&paths.index).ok().map(Arc::new);
        let indexed_docs = texts
            .as_ref()
            .and_then(|store| store.indexed_document_ids().ok())
            .unwrap_or_default();
        let (import_sender, import_receiver) = channel();

        let LoadedConfig { config, warnings } = loaded;
        let library = &config.library;
        let library_roots = library.roots.clone();
        let scan_options = ScanOptions {
            follow_symlinks: library.follow_symlinks,
            ..ScanOptions::default()
        };
        let rescan_interval = (library.rescan_interval_minutes > 0)
            .then(|| Duration::from_secs(u64::from(library.rescan_interval_minutes) * 60));
        let scan_on_startup = library.scan_on_startup;
        let page_theme = config.ui.page_theme.reader_theme();

        let settings_model = settings_from_config(&config);
        woffices_ui::Theme::set_reduce_motion(config.ui.reduce_motion);
        let mut onboarding = OnboardingState::default();
        let mut screen = Screen::Library;
        if library.roots.is_empty() {
            // Primera ejecuciÃ³n: el recorrido explica el producto antes de pedir
            // permiso para leer carpetas.
            onboarding.folders = suggested_folders();
            screen = Screen::Onboarding;
        }

        let mut app = Self {
            requests,
            responses,
            current_generation,
            visible_range,
            init_error,
            error_message: None,
            current_path: None,
            tabs: Tabs::default(),
            current_page: 0,
            total_pages: 0,
            page_sizes: Vec::new(),
            outline: Vec::new(),
            outline_state: OutlineState::default(),
            zoom: 1.0,
            page_theme,
            sidebar_open: false,
            show_minimap: false,
            two_page: false,
            page_views: HashMap::new(),
            page_texts: HashMap::new(),
            texts_pending: HashSet::new(),
            selection: None,
            pending_copy: None,
            text_queue: VecDeque::new(),
            context_menu: None,
            toast: None,
            pending: HashMap::new(),
            upload_queue: VecDeque::new(),
            find_due: None,
            search_generation,
            page_input: "1".to_string(),
            generation: 0,
            is_loading: false,
            scroll_offset: egui::Vec2::ZERO,
            prev_scroll_offset: egui::Vec2::ZERO,
            viewport_height: 700.0,
            viewport_width: 1000.0,
            pixels_per_point: 1.0,
            canvas_rect: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0)),
            desired_scroll_offset: None,
            wheel_target: None,
            scroll_velocity: 0.0,
            zoom_settle_deadline: None,
            last_interaction: Instant::now(),
            reading_session: ReadingSession::default(),
            last_stats_flush: Instant::now(),
            fullscreen: false,
            saved_window: None,
            last_fullscreen_toggle: None,
            hud_last_active: Instant::now(),
            screen,
            catalog,
            texts,
            search_index,
            catalog_error,
            config_warnings: (!warnings.is_empty()).then(|| warnings.join(" Â· ")),
            library_error: None,
            records: Vec::new(),
            reading_pages: HashMap::new(),
            visible: Vec::new(),
            counts: LibraryCounts::default(),
            active_filter: DocumentFilter::new(),
            library_view: LibraryView::default(),
            import_status: None,
            import_sender,
            import_receiver,
            worker: Worker::Idle,
            library_roots,
            scan_options,
            rescan_interval,
            last_reconcile: Instant::now(),
            current_document_id: None,
            probing: HashSet::new(),
            thumbnails: HashMap::new(),
            pending_thumbnails: HashSet::new(),
            failed_thumbnails: HashSet::new(),
            config,
            config_file: paths.config_file.clone(),
            data_dir: paths.data_dir.clone(),
            all_documents: Vec::new(),
            search_view: SearchView::default(),
            search_results: Vec::new(),
            extracting_text: HashSet::new(),
            indexed_docs,
            search_filter: None,
            palette: PaletteState::default(),
            show_shortcuts: false,
            onboarding,
            settings: SettingsState::default(),
            settings_applied: settings_model.clone(),
            settings_model,
            settings_changed_at: None,
            focus_search: false,
            default_zoom_pending: false,
            pending_restore: None,
            shutting_down: false,
            find: FindState::default(),
            find_requested: None,
            find_hits: Vec::new(),
        };
        app.refresh_library();
        app.restore_tabs();
        if scan_on_startup {
            app.start_reconcile();
        }
        app
    }
}

/// Atajos que atiende la biblioteca.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LibraryShortcut {
    Import,
    Grid,
    List,
    OpenSelected,
    ShowDetails,
    CloseDetails,
}

/// Traduce una tecla pulsada a una acciÃ³n de la biblioteca.
///
/// Con el foco en un campo de texto, `Enter` y `Esc` son del campo: no producen
/// acciÃ³n. Las combinaciones con `Ctrl` siguen activas mientras se escribe.
#[must_use]
pub(crate) fn library_shortcut(
    key: egui::Key,
    modifiers: egui::Modifiers,
    editing: bool,
) -> Option<LibraryShortcut> {
    if modifiers.ctrl {
        return match key {
            egui::Key::O => Some(LibraryShortcut::Import),
            egui::Key::Num1 => Some(LibraryShortcut::Grid),
            egui::Key::Num2 => Some(LibraryShortcut::List),
            _ => None,
        };
    }
    if editing {
        return None;
    }
    match key {
        egui::Key::Enter => Some(LibraryShortcut::OpenSelected),
        egui::Key::Space => Some(LibraryShortcut::ShowDetails),
        egui::Key::Escape => Some(LibraryShortcut::CloseDetails),
        _ => None,
    }
}

/// Trabajo de fondo en curso.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Worker {
    Idle,
    Importing,
    Reconciling,
}

/// Evento que envÃ­an los hilos de importaciÃ³n y de reconciliaciÃ³n.
enum ImportEvent {
    Imported(Result<ImportSummary, String>),
    Reconciled(Result<ReconcileSummary, String>),
}

/// Resumen de una pasada de importaciÃ³n para la barra de estado.
#[derive(Default)]
pub(crate) struct ImportSummary {
    added: usize,
    updated: usize,
    duplicates: usize,
    unchanged: usize,
}

impl ImportSummary {
    pub(crate) fn message(&self) -> String {
        let mut parts = Vec::new();
        if self.added > 0 {
            parts.push(format!("{} nuevos", self.added));
        }
        if self.updated > 0 {
            parts.push(format!("{} actualizados", self.updated));
        }
        if self.duplicates > 0 {
            parts.push(format!("{} duplicados", self.duplicates));
        }
        if self.unchanged > 0 {
            parts.push(format!("{} sin cambios", self.unchanged));
        }
        if parts.is_empty() {
            "No se encontraron PDFs en la carpeta.".to_owned()
        } else {
            format!("ImportaciÃ³n completada: {}.", parts.join(", "))
        }
    }
}

/// Resumen de una pasada de reconciliaciÃ³n para la barra de estado.
#[derive(Default)]
pub(crate) struct ReconcileSummary {
    added: usize,
    updated: usize,
    missing: usize,
    moved: usize,
    stale: usize,
}

impl ReconcileSummary {
    pub(crate) fn message(&self) -> String {
        let mut parts = Vec::new();
        if self.added > 0 {
            parts.push(format!("{} nuevos", self.added));
        }
        if self.updated > 0 {
            parts.push(format!("{} actualizados", self.updated));
        }
        if self.moved > 0 {
            parts.push(format!("{} reenlazados", self.moved));
        }
        if self.missing > 0 {
            parts.push(format!("{} faltantes", self.missing));
        }
        if self.stale > 0 {
            parts.push(format!("{} obsoletos", self.stale));
        }
        if parts.is_empty() {
            "ReconciliaciÃ³n completada: sin cambios.".to_owned()
        } else {
            format!("ReconciliaciÃ³n completada: {}.", parts.join(", "))
        }
    }
}

fn open_catalog(path: &Path) -> (Option<Arc<CatalogStore>>, Option<String>) {
    match CatalogStore::open(path) {
        Ok(store) => (Some(Arc::new(store)), None),
        Err(error) => (None, Some(error.to_string())),
    }
}

/// Proyecta la configuraciÃ³n a lo que la pantalla de Ajustes puede editar.
fn settings_from_config(config: &Config) -> SettingsModel {
    SettingsModel {
        page_theme: config.ui.page_theme.reader_theme(),
        zoom: match config.reader.default_zoom {
            ZoomMode::FitWidth => ZoomPreference::FitWidth,
            ZoomMode::FitPage => ZoomPreference::FitPage,
            ZoomMode::Numeric => ZoomPreference::ActualSize,
        },
        scan_on_startup: config.library.scan_on_startup,
        rescan_minutes: config.library.rescan_interval_minutes,
        roots: config
            .library
            .roots
            .iter()
            .map(|root| root.display().to_string())
            .collect(),
        reduce_motion: config.ui.reduce_motion,
    }
}

const fn zoom_mode(preference: ZoomPreference) -> ZoomMode {
    match preference {
        ZoomPreference::FitWidth => ZoomMode::FitWidth,
        ZoomPreference::FitPage => ZoomMode::FitPage,
        ZoomPreference::ActualSize => ZoomMode::Numeric,
    }
}

/// Carpetas habituales del perfil, solo las que existen en este equipo.
///
/// No se inventa un recuento de PDF: la vista de primeros pasos dice que las
/// cifras aparecerÃ¡n al indexar y el resumen final sale del catÃ¡logo real.
fn suggested_folders() -> Vec<OnboardingFolder> {
    let Some(profile) = std::env::var_os("USERPROFILE").map(PathBuf::from) else {
        return Vec::new();
    };

    let mut candidates = vec![
        ("Documentos", profile.join("Documents")),
        ("Escritorio", profile.join("Desktop")),
        ("Descargas", profile.join("Downloads")),
    ];
    if let Some(onedrive) = std::env::var_os("OneDrive") {
        candidates.push(("OneDrive", PathBuf::from(onedrive)));
    }

    candidates
        .into_iter()
        .filter(|(_, path)| path.is_dir())
        .map(|(label, path)| OnboardingFolder {
            label: label.to_owned(),
            path: path.display().to_string(),
            selected: false,
        })
        .collect()
}

/// Recuentos de la biblioteca completa, en una sola pasada.
fn library_counts(records: &[DocumentRecord]) -> LibraryCounts {
    let mut counts = LibraryCounts::default();
    // Una etiqueta se agrupa sin distinguir mayÃºsculas; se muestra la primera
    // grafÃ­a encontrada para no reescribir lo que escribiÃ³ el usuario.
    let mut tags: std::collections::BTreeMap<String, (String, usize)> =
        std::collections::BTreeMap::new();
    for record in records {
        counts.all += 1;
        if record.favorite {
            counts.favorites += 1;
        }
        if record.scanned {
            counts.scanned += 1;
        }
        if record.last_opened_at.is_some() {
            counts.recent += 1;
        } else {
            counts.unread += 1;
        }
        match record.status {
            DocumentStatus::Failed => counts.failed += 1,
            DocumentStatus::Missing => counts.missing += 1,
            _ => {}
        }
        counts.pages += u64::from(record.page_count);
        counts.size += record.size_bytes;
        for tag in &record.tags {
            let entry = tags
                .entry(tag.to_lowercase())
                .or_insert_with(|| (tag.clone(), 0));
            entry.1 += 1;
        }
    }
    counts.tags = tags.into_values().collect();
    counts
}

/// Fabrica el mapa de pÃ¡ginas guardadas a partir de los estados de lectura.
///
/// La pÃ¡gina 1 no es una continuaciÃ³n Ãºtil, asÃ­ que no entra en el mapa.
fn reading_pages(states: Vec<ReadingStateRecord>) -> HashMap<String, u32> {
    states
        .into_iter()
        .filter(|state| state.page > 0)
        .map(|state| (state.document_id, state.page + 1))
        .collect()
}

fn to_library_document(record: &DocumentRecord, reading_page: Option<u32>) -> LibraryDocument {
    LibraryDocument {
        id: record.id.clone(),
        title: record.title.clone(),
        author: record.author.clone(),
        path: record.display_path.clone(),
        page_count: record.page_count,
        size_bytes: record.size_bytes,
        status: record.status,
        favorite: record.favorite,
        last_opened_at: record.last_opened_at.clone(),
        added_at: record.added_at.clone(),
        tags: record.tags.clone(),
        reading_page,
        scanned: record.scanned,
    }
}

/// Si el documento aÃºn necesita una sonda de metadatos.
///
/// `Stale` se incluye: el archivo existe pero cambiÃ³, asÃ­ que hay que releerlo
/// para volver a `Ready`. `Missing` se reintenta solo con una reconciliaciÃ³n.
const fn needs_probe(status: DocumentStatus) -> bool {
    matches!(status, DocumentStatus::Pending | DocumentStatus::Stale)
}

/// ProyecciÃ³n del registro que necesita el planificador de importaciÃ³n.
fn known_document(record: &DocumentRecord) -> KnownDocument {
    KnownDocument {
        id: record.id.clone(),
        path: record.path.clone(),
        content_hash: record.content_hash.clone(),
        size_bytes: record.size_bytes,
        mtime_unix: record.mtime_unix,
    }
}

/// Cruza las raÃ­ces configuradas con el catÃ¡logo y aplica el resultado.
///
/// Una raÃ­z que no se puede recorrer se omite: una carpeta desconectada no debe
/// marcar como faltantes los documentos de las demÃ¡s. Si el archivo se moviÃ³, la
/// ficha conserva su identificador, sus etiquetas y su progreso: solo cambia la
/// ruta. Los PDF que aparecieron desde la Ãºltima pasada se indexan y los que
/// cambiaron de contenido quedan pendientes de releer (RF-BIB-06).
///
/// # Errors
///
/// Devuelve [`StoreError`] si no se puede leer o escribir el catÃ¡logo.
pub(crate) fn reconcile_into(
    catalog: &CatalogStore,
    roots: &[PathBuf],
    options: &ScanOptions,
) -> Result<ReconcileSummary, StoreError> {
    let mut candidates = Vec::new();
    for root in roots {
        if let Ok(mut found) = scan_pdf_files(root, options) {
            candidates.append(&mut found);
        }
    }

    let records = catalog.list_documents()?;
    let known: Vec<KnownDocument> = records.iter().map(known_document).collect();
    let plan = plan_reconcile(&candidates, &known);
    // Las altas y los cambios de contenido se resuelven con el mismo plan que
    // una importaciÃ³n; la reconciliaciÃ³n se queda con faltantes, reenlaces y
    // obsoletos. Ambos planes se calculan sobre la misma foto del catÃ¡logo.
    let import_plan = plan_import(&candidates, &known);
    let now = crate::clock::now_rfc3339();
    let mut summary = ReconcileSummary::default();

    for action in plan.actions {
        match action {
            ReconcileAction::Missing { document_id } => {
                if let Some(mut record) = catalog.get_document(&document_id)?
                    && record.status != DocumentStatus::Missing
                {
                    record.status = DocumentStatus::Missing;
                    record.failure = Some("El archivo ya no estÃ¡ en su ruta.".to_owned());
                    record.updated_at = now.clone();
                    catalog.upsert_document(&record)?;
                    summary.missing += 1;
                }
            }
            ReconcileAction::Moved {
                document_id,
                candidate,
            } => {
                if let Some(mut record) = catalog.get_document(&document_id)? {
                    record.path = canonical_path(&candidate.path);
                    record.display_path.clone_from(&record.path);
                    record.size_bytes = candidate.size_bytes;
                    record.mtime_unix = candidate.mtime_unix;
                    // El hash no cambiÃ³: lo que ya estaba listo sigue listo.
                    if matches!(
                        record.status,
                        DocumentStatus::Missing | DocumentStatus::Stale
                    ) {
                        record.status = DocumentStatus::Ready;
                    }
                    record.failure = None;
                    record.updated_at = now.clone();
                    catalog.upsert_document(&record)?;
                    summary.moved += 1;
                }
            }
            ReconcileAction::Stale { document_id } => {
                if let Some(mut record) = catalog.get_document(&document_id)?
                    && record.status != DocumentStatus::Stale
                {
                    record.status = DocumentStatus::Stale;
                    record.updated_at = now.clone();
                    catalog.upsert_document(&record)?;
                    summary.stale += 1;
                }
            }
        }
    }

    // DespuÃ©s de reenlazar, una importaciÃ³n normal aÃ±ade los PDF nuevos y
    // refresca los que cambiaron de contenido.
    let imported = apply_import_plan(catalog, import_plan, &now)?;
    summary.added = imported.added;
    summary.updated = imported.updated;

    Ok(summary)
}

/// Escribe en el catÃ¡logo el resultado de un plan de importaciÃ³n.
fn apply_import_plan(
    catalog: &CatalogStore,
    actions: Vec<ImportAction>,
    now: &str,
) -> Result<ImportSummary, StoreError> {
    let mut summary = ImportSummary::default();

    for action in actions {
        match action {
            ImportAction::New(candidate) => {
                let id = document_id_for_hash(&candidate.content_hash);
                let record = DocumentRecord::new_pending(
                    DocumentId::new(id),
                    PathBuf::from(canonical_path(&candidate.path)),
                    candidate.content_hash,
                    candidate.size_bytes,
                    candidate.mtime_unix,
                    now.to_owned(),
                );
                catalog.upsert_document(&record)?;
                summary.added += 1;
            }
            ImportAction::Changed {
                candidate,
                document_id,
            } => {
                if let Some(mut record) = catalog.get_document(&document_id)? {
                    record.path = canonical_path(&candidate.path);
                    record.display_path = record.path.clone();
                    record.content_hash = candidate.content_hash;
                    record.size_bytes = candidate.size_bytes;
                    record.mtime_unix = candidate.mtime_unix;
                    record.status = DocumentStatus::Pending;
                    record.pages_done = 0;
                    record.failure = None;
                    record.updated_at = now.to_owned();
                    catalog.upsert_document(&record)?;
                    summary.updated += 1;
                }
            }
            ImportAction::Duplicate { .. } => summary.duplicates += 1,
            ImportAction::Unchanged { .. } => summary.unchanged += 1,
        }
    }

    Ok(summary)
}

/// Escanea `folder`, decide quÃ© hacer y escribe el resultado en el catÃ¡logo.
pub(crate) fn import_into(catalog: &CatalogStore, folder: &Path) -> Result<ImportSummary, String> {
    let candidates =
        scan_pdf_files(folder, &ScanOptions::default()).map_err(|error| error.to_string())?;
    let existing = catalog
        .list_documents()
        .map_err(|error| error.to_string())?;
    let known: Vec<KnownDocument> = existing.iter().map(known_document).collect();

    let actions = plan_import(&candidates, &known);
    let now = crate::clock::now_rfc3339();
    apply_import_plan(catalog, actions, &now).map_err(|error| error.to_string())
}

impl WofficesApp {
    fn bump_generation(&mut self) {
        self.generation += 1;
        self.current_generation
            .store(self.generation, Ordering::Relaxed);
        self.mark_interacted();
    }

    fn mark_interacted(&mut self) {
        self.last_interaction = Instant::now();
    }

    /// Abre un documento en la pestaÃ±a activa; si no hay pestaÃ±as, crea una.
    pub fn open_file<P: AsRef<Path>>(&mut self, path: P) {
        let path = path.as_ref().to_path_buf();
        if self.screen == Screen::Reader {
            self.save_reading_state();
        }
        if self.screen == Screen::Settings {
            self.flush_settings();
        }
        self.remember_position();
        self.tabs.replace_active(Tab::new(path.clone()));
        self.persist_tabs();
        self.load_active(&path, None);
    }

    /// Limpia el documento anterior y pide abrir el de la pestaÃ±a activa.
    ///
    /// El texto, las texturas y la bÃºsqueda se tiran: solo la pestaÃ±a activa
    /// tiene documento cargado, asÃ­ que nada de eso sirve para la siguiente.
    fn load_active(&mut self, path: &Path, restore: Option<(usize, f32, f32)>) {
        self.screen = Screen::Reader;
        self.bump_generation();
        self.page_views.clear();
        self.page_texts.clear();
        self.texts_pending.clear();
        self.selection = None;
        self.pending_copy = None;
        self.text_queue.clear();
        self.context_menu = None;
        self.toast = None;
        self.pending.clear();
        self.upload_queue.clear();
        self.find_due = None;
        self.search_generation.fetch_add(1, Ordering::Relaxed);
        self.visible_range
            .store(pack_range(0, 0), Ordering::Relaxed);
        self.total_pages = 0;
        self.page_sizes.clear();
        self.outline.clear();
        self.outline_state = OutlineState::default();
        self.current_page = 0;
        self.page_input = "1".to_string();
        self.scroll_offset = egui::Vec2::ZERO;
        self.prev_scroll_offset = egui::Vec2::ZERO;
        self.desired_scroll_offset = Some(egui::Vec2::ZERO);
        self.wheel_target = None;
        self.scroll_velocity = 0.0;
        self.is_loading = true;
        self.error_message = None;
        self.default_zoom_pending = true;
        self.current_path = Some(path.to_path_buf());
        self.current_document_id = self
            .records
            .iter()
            .find(|record| record.path == canonical_path(path))
            .map(|record| record.id.clone());
        self.reading_session
            .reset_for(self.current_document_id.clone());
        self.last_stats_flush = Instant::now();
        // La posiciÃ³n de la pestaÃ±a manda; si no hay, la Ãºltima lectura del
        // catÃ¡logo. El ajuste `restore_position` desactiva las dos.
        self.pending_restore = if self.config.reader.restore_position {
            restore.or_else(|| self.saved_position())
        } else {
            None
        };
        self.find.close();
        self.find_requested = None;
        self.find_hits.clear();

        let _ = self.requests.send(RenderRequest::Open {
            path: path.to_path_buf(),
            generation: self.generation,
        });
    }

    /// Guarda la posiciÃ³n de la pestaÃ±a activa.
    fn remember_position(&mut self) {
        if self.total_pages == 0 {
            return;
        }
        let position = TabPosition {
            page: self.current_page,
            zoom: self.zoom,
            scroll: self.scroll_offset.y,
        };
        if let Some(tab) = self.tabs.active_mut() {
            tab.position = Some(position);
        }
    }

    /// Guarda la lista de pestaÃ±as en `config.toml`.
    fn persist_tabs(&mut self) {
        self.config.reader.open_tabs = self.tabs.paths();
        self.config.reader.active_tab = self.tabs.active_index();
        let _ = crate::config::save(&self.config_file, &self.config);
    }

    /// Recupera las pestaÃ±as guardadas que aÃºn existen en disco.
    ///
    /// No abre ningÃºn documento: el arranque sigue en la biblioteca y la
    /// pestaÃ±a activa se abre al cambiar a ella.
    fn restore_tabs(&mut self) {
        let paths: Vec<PathBuf> = self
            .config
            .reader
            .open_tabs
            .iter()
            .filter(|path| path.is_file())
            .cloned()
            .collect();
        if paths.is_empty() {
            return;
        }
        self.tabs = Tabs::from_paths(paths);
        let active = self.config.reader.active_tab.min(self.tabs.len() - 1);
        self.tabs.set_active(active);
    }

    /// Vuelve al lector. Si la pestaÃ±a activa aÃºn no se cargÃ³ (arranque en
    /// biblioteca), la abre; si ya estÃ¡ cargada, solo cambia de pantalla.
    fn continue_reading(&mut self) {
        let Some(tab) = self.tabs.active() else {
            return;
        };
        let path = tab.path.clone();
        let already_loaded = self.current_path.as_ref() == Some(&path) && self.total_pages > 0;
        if already_loaded {
            self.go_to(Screen::Reader);
            return;
        }

        let restore = tab.position.map(|pos| (pos.page, pos.zoom, pos.scroll));
        self.load_active(&path, restore);
    }

    /// Cambia de pestaÃ±a: guarda la posiciÃ³n actual, limpia el lienzo y abre
    /// el documento de la pestaÃ±a destino.
    fn switch_to_tab(&mut self, index: usize) {
        if index >= self.tabs.len() || index == self.tabs.active_index() {
            return;
        }
        self.save_reading_state();
        self.remember_position();
        if !self.tabs.set_active(index) {
            return;
        }
        let Some(tab) = self.tabs.active() else {
            return;
        };
        let path = tab.path.clone();
        let restore = tab.position.map(|pos| (pos.page, pos.zoom, pos.scroll));
        self.persist_tabs();
        self.load_active(&path, restore);
    }

    /// Cierra la pestaÃ±a activa; si era la Ãºltima, vuelve a la biblioteca.
    fn close_active_tab(&mut self) {
        if self.tabs.is_empty() {
            return;
        }
        self.save_reading_state();
        let index = self.tabs.active_index();
        if self.tabs.close(index).is_none() {
            self.screen = Screen::Library;
            self.current_path = None;
            self.current_document_id = None;
            self.total_pages = 0;
            self.page_views.clear();
            self.page_texts.clear();
            self.selection = None;
            self.refresh_library();
            self.persist_tabs();
            return;
        }
        let Some(tab) = self.tabs.active() else {
            return;
        };
        let path = tab.path.clone();
        let restore = tab.position.map(|pos| (pos.page, pos.zoom, pos.scroll));
        self.persist_tabs();
        self.load_active(&path, restore);
    }

    /// Pasa a la pestaÃ±a siguiente; con una sola no hace nada.
    fn next_tab(&mut self) {
        if self.tabs.len() < 2 {
            return;
        }
        let next = (self.tabs.active_index() + 1) % self.tabs.len();
        self.switch_to_tab(next);
    }

    pub fn open_file_dialog(&mut self) {
        let file = rfd::FileDialog::new()
            .add_filter("Documento PDF (*.pdf)", &["pdf"])
            .set_title("Seleccionar documento PDF")
            .pick_file();

        if let Some(path) = file {
            self.open_file(path);
        }
    }

    /// Abre un documento en una pestaÃ±a nueva y la activa.
    ///
    /// Si el documento ya estÃ¡ abierto, solo se activa su pestaÃ±a.
    pub fn open_in_new_tab<P: AsRef<Path>>(&mut self, path: P) {
        let path = path.as_ref().to_path_buf();
        if let Some(index) = self.tabs.paths().iter().position(|open| *open == path) {
            self.switch_to_tab(index);
            return;
        }
        if self.screen == Screen::Reader {
            self.save_reading_state();
        }
        if self.screen == Screen::Settings {
            self.flush_settings();
        }
        self.remember_position();
        if self.tabs.push(Tab::new(path.clone())).is_none() {
            self.error_message = Some(format!(
                "No caben mÃ¡s pestaÃ±as: el mÃ¡ximo es {}.",
                crate::tabs::MAX_TABS
            ));
            return;
        }
        self.persist_tabs();
        self.load_active(&path, None);
    }

    /// Pide un PDF y lo abre en una pestaÃ±a nueva.
    fn open_in_new_tab_dialog(&mut self) {
        let file = rfd::FileDialog::new()
            .add_filter("Documento PDF (*.pdf)", &["pdf"])
            .set_title("Abrir documento en una pestaÃ±a nueva")
            .pick_file();
        if let Some(path) = file {
            self.open_in_new_tab(path);
        }
    }

    /// Cierra una pestaÃ±a concreta de la barra.
    fn close_tab_at(&mut self, index: usize) {
        if index == self.tabs.active_index() {
            self.close_active_tab();
            return;
        }
        if self.tabs.close(index).is_some() {
            self.persist_tabs();
        }
    }

    fn refresh_library(&mut self) {
        let Some(catalog) = self.catalog.as_ref().map(Arc::clone) else {
            self.visible.clear();
            return;
        };
        // La pÃ¡gina donde se quedÃ³ cada lectura se pide una vez por refresco.
        self.reading_pages = catalog
            .list_reading_states()
            .map(reading_pages)
            .unwrap_or_default();
        match catalog.list_documents() {
            Ok(records) => {
                let mut counts = library_counts(&records);
                for record in &records {
                    if record.status == DocumentStatus::Ready {
                        counts.indexing_total += 1;
                        if self.indexed_docs.contains(&record.id) {
                            counts.indexing_done += 1;
                        }
                    }
                }
                if let Ok(stats_list) = catalog.list_reading_stats() {
                    let summary = summarize_stats(&stats_list);
                    counts.reading_pages_total = summary.total_pages_read;
                    counts.reading_seconds_total = summary.total_seconds;
                }
                self.counts = counts;
                self.all_documents = records
                    .iter()
                    .map(|record| to_library_document(record, self.page_for(&record.id)))
                    .collect();
                self.records = records;
                self.catalog_error = None;
            }
            Err(error) => {
                self.catalog_error = Some(error.to_string());
                return;
            }
        }
        self.refresh_visible();
        // Cualquier cambio del catÃ¡logo invalida los resultados de bÃºsqueda.
        self.search_filter = None;
    }

    /// Pide al catÃ¡logo lo que pide la vista; no filtra registros en memoria.
    fn refresh_visible(&mut self) {
        let query = self.document_filter();
        let Some(catalog) = self.catalog.as_ref().map(Arc::clone) else {
            return;
        };
        match catalog.query(&query) {
            Ok(records) => {
                self.visible = records
                    .iter()
                    .map(|record| to_library_document(record, self.page_for(&record.id)))
                    .collect();
                self.active_filter = query;
            }
            Err(error) => self.catalog_error = Some(error.to_string()),
        }
    }

    /// Repite la consulta de la vista de bÃºsqueda cuando cambia el filtro.
    fn refresh_search(&mut self) {
        let query = DocumentFilter::new()
            .with_search(self.search_view.query.trim())
            .with_search_field(self.search_view.scope.field());
        if self.search_filter.as_ref() == Some(&query) {
            return;
        }

        let raw_query = self.search_view.query.trim();
        let parsed = match parse_query(raw_query) {
            Ok(parsed) => {
                self.search_view.query_error = None;
                parsed
            }
            Err(error) => {
                self.search_view.query_error = Some(error.to_string());
                self.search_results.clear();
                self.search_filter = Some(query);
                return;
            }
        };

        let use_full_text = matches!(
            self.search_view.scope,
            SearchScope::All | SearchScope::Content
        ) && parsed.has_text_terms();
        if use_full_text
            && let Some(index) = self.search_index.as_ref()
            && let Ok(hits) = index.search(&parsed, 200)
        {
            let mut items = Vec::with_capacity(hits.len());
            for hit in hits {
                let Some(record) = self.records.iter().find(|r| r.id == hit.doc_id) else {
                    continue;
                };
                let snippet = self
                    .texts
                    .as_ref()
                    .and_then(|store| store.get_page(&hit.doc_id, hit.page).ok().flatten())
                    .and_then(|text| {
                        woffices_core::build_snippet(
                            &text,
                            &hit.matched_terms,
                            woffices_core::DEFAULT_SNIPPET_CHARS,
                        )
                    });
                items.push(SearchResultItem {
                    doc: to_library_document(record, self.page_for(&record.id)),
                    matched_page: Some(hit.page),
                    snippet,
                });
            }
            self.search_results = items;
            self.search_filter = Some(query);
            if self.search_view.active >= self.search_results.len() {
                self.search_view.active = self.search_results.len().saturating_sub(1);
            }
            return;
        }

        let Some(catalog) = self.catalog.as_ref().map(Arc::clone) else {
            return;
        };
        match catalog.query(&query) {
            Ok(records) => {
                self.search_results = records
                    .iter()
                    .map(|record| SearchResultItem {
                        doc: to_library_document(record, self.page_for(&record.id)),
                        matched_page: None,
                        snippet: None,
                    })
                    .collect();
                self.search_filter = Some(query);
                if self.search_view.active >= self.search_results.len() {
                    self.search_view.active = self.search_results.len().saturating_sub(1);
                }
            }
            Err(error) => self.catalog_error = Some(error.to_string()),
        }
    }

    /// Copia el modelo de Ajustes a `config.toml` y aplica lo que ya estÃ¡ vivo.
    fn save_settings(&mut self) {
        let roots: Vec<PathBuf> = self
            .settings_model
            .roots
            .iter()
            .map(|root| root.trim())
            .filter(|root| !root.is_empty())
            .map(PathBuf::from)
            .collect();
        let roots_changed = roots != self.config.library.roots;

        self.config.ui.page_theme = PageTheme::from_reader(self.settings_model.page_theme);
        self.config.reader.default_zoom = zoom_mode(self.settings_model.zoom);
        self.config.library.scan_on_startup = self.settings_model.scan_on_startup;
        self.config.library.rescan_interval_minutes = self.settings_model.rescan_minutes;
        self.config.ui.reduce_motion = self.settings_model.reduce_motion;
        self.config.library.roots = roots;

        match crate::config::save(&self.config_file, &self.config) {
            Ok(()) => self.settings.notice = None,
            Err(error) => self.settings.notice = Some(error),
        }
        self.apply_config_live();
        // AÃ±adir una carpeta debe indexarla sin obligar a pulsar Â«ReconciliarÂ».
        if roots_changed {
            self.start_reconcile();
        }
        self.settings_applied = self.settings_model.clone();
        self.settings_changed_at = None;
    }

    /// Guarda sin esperar al debounce; se usa al salir o al cerrar la ventana.
    fn flush_settings(&mut self) {
        if self.settings_model != self.settings_applied {
            self.save_settings();
        }
    }

    /// Refleja en el estado vivo lo que acaba de cambiar en la configuraciÃ³n.
    fn apply_config_live(&mut self) {
        self.page_theme = self.config.ui.page_theme.reader_theme();
        woffices_ui::Theme::set_reduce_motion(self.config.ui.reduce_motion);
        self.library_roots.clone_from(&self.config.library.roots);
        self.scan_options = ScanOptions {
            follow_symlinks: self.config.library.follow_symlinks,
            ..ScanOptions::default()
        };
        self.rescan_interval = (self.config.library.rescan_interval_minutes > 0).then(|| {
            Duration::from_secs(u64::from(self.config.library.rescan_interval_minutes) * 60)
        });
    }

    /// Abre los ajustes con el modelo sincronizado con la configuraciÃ³n.
    fn open_settings(&mut self) {
        // Si ya estÃ¡ abierta, no se pisa lo que el usuario acaba de cambiar.
        if self.screen == Screen::Settings {
            return;
        }
        self.settings_model = settings_from_config(&self.config);
        self.settings_applied = self.settings_model.clone();
        self.settings_changed_at = None;
        self.settings.section = SettingsSection::default();
        self.go_to(Screen::Settings);
    }

    /// Cambia de pantalla guardando antes los ajustes pendientes.
    fn go_to(&mut self, screen: Screen) {
        if self.screen == Screen::Settings && screen != Screen::Settings {
            self.flush_settings();
        }
        self.screen = screen;
    }

    /// Deja la pantalla actual; los ajustes se guardan antes de salir.
    fn leave_screen(&mut self) {
        self.find.close();
        match self.screen {
            Screen::Settings => {
                self.flush_settings();
                self.screen = Screen::Library;
            }
            Screen::Reader => {
                self.screen = Screen::Library;
                self.refresh_library();
            }
            Screen::Search | Screen::Onboarding => self.screen = Screen::Library,
            Screen::Library => {}
        }
    }

    /// Cierra el recorrido con las cifras reales que ya tiene el catÃ¡logo.
    fn finish_onboarding(&mut self) {
        self.onboarding.stats = OnboardingStats {
            documents: self.counts.all,
            pages: self.counts.pages,
            bytes: self.counts.size,
        };
        self.onboarding.step = OnboardingStep::Ready;
        self.onboarding.scanning = false;
        self.onboarding.error = None;
    }

    /// Importa varias carpetas en un solo hilo y avisa al terminar.
    fn start_import_folders(&mut self, folders: Vec<PathBuf>) {
        if self.worker != Worker::Idle || folders.is_empty() {
            return;
        }
        let Some(catalog) = self.catalog.as_ref().map(Arc::clone) else {
            self.onboarding.error = Some("El catÃ¡logo no estÃ¡ disponible.".to_owned());
            return;
        };

        let sender = self.import_sender.clone();
        let spawned = std::thread::Builder::new()
            .name("woffices-import".to_owned())
            .spawn(move || {
                let mut total = ImportSummary::default();
                let outcome = folders.into_iter().try_for_each(|folder| {
                    let summary = import_into(&catalog, &folder)?;
                    total.added += summary.added;
                    total.updated += summary.updated;
                    total.duplicates += summary.duplicates;
                    total.unchanged += summary.unchanged;
                    Ok::<(), String>(())
                });
                let result = outcome.map(|()| total);
                let _ = sender.send(ImportEvent::Imported(result));
            });

        match spawned {
            Ok(_handle) => {
                self.worker = Worker::Importing;
                self.import_status = Some("Indexando carpetasâ€¦".to_owned());
            }
            Err(error) => {
                self.onboarding.error =
                    Some(format!("No se pudo iniciar la importaciÃ³n: {error}"));
            }
        }
    }

    fn toggle_ui_theme(&mut self, ctx: &egui::Context) {
        let next = !woffices_ui::Theme::is_light_mode();
        woffices_ui::Theme::set_light_mode(next);
        woffices_ui::Theme::apply(ctx);
        // La preferencia sobrevive al cierre, como el resto de ajustes.
        self.config.ui.theme = if next { UiTheme::Light } else { UiTheme::Dark };
        if let Err(error) = crate::config::save(&self.config_file, &self.config) {
            self.library_error = Some(error);
        }
    }

    fn handle_palette_action(&mut self, ctx: &egui::Context, action: PaletteAction) {
        match action {
            PaletteAction::Import => self.import_folder(),
            PaletteAction::Search => {
                self.go_to(Screen::Search);
                self.focus_search = true;
            }
            PaletteAction::Library => self.go_to(Screen::Library),
            PaletteAction::Recent => {
                self.library_view.filter = DocumentScope::Recent;
                self.go_to(Screen::Library);
            }
            PaletteAction::Favorites => {
                self.library_view.filter = DocumentScope::Favorites;
                self.go_to(Screen::Library);
            }
            PaletteAction::Settings => self.open_settings(),
            PaletteAction::Onboarding => {
                if self.onboarding.folders.is_empty() {
                    self.onboarding.folders = suggested_folders();
                }
                self.onboarding.step = OnboardingStep::Folders;
                self.go_to(Screen::Onboarding);
            }
            PaletteAction::Reconcile => self.start_reconcile(),
            PaletteAction::Shortcuts => self.show_shortcuts = true,
            PaletteAction::ToggleUiTheme => self.toggle_ui_theme(ctx),
            PaletteAction::SetPageTheme(theme) => {
                self.handle_toolbar_action(ctx, ToolbarAction::ChangeTheme(theme));
            }
            PaletteAction::ToggleFullscreen => self.toggle_fullscreen(ctx),
            PaletteAction::CloseTab => self.close_active_tab(),
            PaletteAction::GotoPage(page) => self.goto_page(page),
            PaletteAction::Open(id) => self.open_document_by_id(&id),
        }
    }

    /// Aplica el zoom inicial cuando el lienzo ya conoce su viewport real.
    fn apply_default_zoom(&mut self) {
        self.default_zoom_pending = false;
        let Some(size) = self.page_sizes.get(self.current_page) else {
            return;
        };
        if self.viewport_width <= 1.0 {
            return;
        }

        let available_width = (self.viewport_width - 80.0).max(120.0);
        let available_height = (self.viewport_height - 40.0).max(120.0);
        let target = match self.config.reader.default_zoom {
            ZoomMode::FitWidth => available_width / size.x.max(1.0),
            ZoomMode::FitPage => {
                (available_width / size.x.max(1.0)).min(available_height / size.y.max(1.0))
            }
            ZoomMode::Numeric => 1.0,
        };
        self.set_zoom(target, None);
        self.desired_scroll_offset =
            Some(egui::vec2(0.0, self.page_top(self.current_page, self.zoom)));
    }

    /// PÃ¡gina guardada de un documento, si Â«Recordar posiciÃ³nÂ» estÃ¡ activo.
    fn page_for(&self, id: &str) -> Option<u32> {
        if !self.config.reader.restore_position {
            return None;
        }
        self.reading_pages.get(id).copied()
    }

    /// Devuelve la posiciÃ³n guardada del documento que se acaba de abrir.
    ///
    /// Solo se usa con Â«Recordar posiciÃ³nÂ» activo (RF-LEC-03). La pÃ¡gina y el
    /// zoom se corrigen al aplicarlos, cuando ya se conoce el total de pÃ¡ginas.
    fn saved_position(&self) -> Option<(usize, f32, f32)> {
        if !self.config.reader.restore_position {
            return None;
        }
        let id = self.current_document_id.as_deref()?;
        let catalog = self.catalog.as_ref()?;
        let state = catalog.get_reading_state(id).ok().flatten()?;
        Some((
            usize::try_from(state.page).ok()?,
            state.zoom,
            state.scroll_offset,
        ))
    }

    /// Guarda página, desplazamiento, zoom y estadísticas del documento abierto.
    fn save_reading_state(&mut self) {
        self.flush_reading_stats();
        if !self.config.reader.restore_position || self.total_pages == 0 {
            return;
        }
        let Some(id) = self.current_document_id.as_deref() else {
            return;
        };
        let Some(catalog) = self.catalog.as_ref() else {
            return;
        };
        let state = ReadingStateRecord {
            document_id: id.to_owned(),
            page: u32::try_from(self.current_page).unwrap_or(u32::MAX),
            scroll_offset: self.scroll_offset.y,
            zoom: self.zoom,
            updated_at: crate::clock::now_rfc3339(),
        };
        let _ = catalog.save_reading_state(&state);
    }

    fn flush_reading_stats(&mut self) {
        if !self.reading_session.dirty {
            return;
        }
        let Some(id) = self.reading_session.document_id.as_deref() else {
            return;
        };
        let Some(catalog) = self.catalog.as_ref() else {
            return;
        };
        let existing = match catalog.get_reading_stats(id) {
            Ok(val) => val,
            Err(error) => {
                self.error_message = Some(error.to_string());
                return;
            }
        };
        if let Some(merged) = self.reading_session.merge_into_record(existing) {
            if let Err(error) = catalog.save_reading_stats(&merged) {
                self.error_message = Some(error.to_string());
                return;
            }
            self.reading_session.mark_flushed();
            self.last_stats_flush = Instant::now();
        }
    }

    fn tick_reading_stats(&mut self, ctx: &egui::Context, has_document: bool) {
        if !has_document {
            return;
        }
        let (dt, focused) =
            ctx.input(|input| (input.stable_dt, input.viewport().focused.unwrap_or(true)));
        let recently_active = self.last_interaction.elapsed() < Duration::from_secs(60);
        let right_page = if self.two_page && self.current_page + 1 < self.total_pages {
            Some(self.current_page + 1)
        } else {
            None
        };
        self.reading_session
            .tick(dt, focused, recently_active, self.current_page, right_page);
        if self.reading_session.dirty && self.last_stats_flush.elapsed() >= Duration::from_secs(60)
        {
            self.flush_reading_stats();
        }
    }

    /// Aplica la posiciÃ³n guardada; el zoom guardado manda sobre el inicial.
    fn restore_position(&mut self, saved: (usize, f32, f32)) {
        let Some((page, zoom, scroll)) =
            clamp_position(saved.0, saved.1, saved.2, self.total_pages)
        else {
            return;
        };
        self.default_zoom_pending = false;
        self.zoom = zoom;
        for (&index, view) in &mut self.page_views {
            if let Some(size) = self.page_sizes.get(index) {
                view.display_size = *size * zoom;
            }
        }
        let top = self.page_top(page, zoom);
        let scroll_y = if scroll >= top { scroll } else { top };
        self.current_page = page;
        self.page_input = (page + 1).to_string();
        let scroll = egui::vec2(0.0, scroll_y);
        self.scroll_offset = scroll;
        self.prev_scroll_offset = scroll;
        self.desired_scroll_offset = Some(scroll);
    }

    /// Traduce el estado efÃ­mero de la vista a una consulta del dominio.
    fn document_filter(&self) -> DocumentFilter {
        DocumentFilter::new()
            .with_scope(self.library_view.filter)
            .with_search(self.library_view.search.trim())
            .with_sort(self.library_view.sort)
            .with_status(self.library_view.status)
            .with_tag(self.library_view.tag.clone())
            .with_scanned(self.library_view.only_scanned.then_some(true))
    }

    fn open_document_by_id(&mut self, id: &str) {
        let path = {
            let Some(record) = self.records.iter().find(|record| record.id == id) else {
                return;
            };
            PathBuf::from(&record.path)
        };
        self.open_file(path);
        self.touch_opened(id);
    }

    fn open_document_in_new_tab(&mut self, id: &str) {
        let path = {
            let Some(record) = self.records.iter().find(|record| record.id == id) else {
                return;
            };
            PathBuf::from(&record.path)
        };
        self.open_in_new_tab(path);
        self.touch_opened(id);
    }

    /// Muestra el archivo del catÃ¡logo en el Explorador.
    ///
    /// Un fallo se queda en [`Self::library_error`] y la biblioteca lo enseÃ±a
    /// en rojo, con el texto que devuelve la capa de plataforma.
    fn reveal_document(&mut self, id: &str) {
        let Some(path) = self
            .records
            .iter()
            .find(|record| record.id == id)
            .map(|record| PathBuf::from(&record.path))
        else {
            self.library_error =
                Some("No se pudo mostrar el archivo: ya no estÃ¡ en la biblioteca.".to_owned());
            return;
        };
        self.library_error = crate::platform::reveal_in_explorer(&path).err();
    }

    /// Marca o desmarca un documento como favorito y refresca la lista.
    fn toggle_favorite(&mut self, id: &str) {
        let now = crate::clock::now_rfc3339();
        {
            let Some(catalog) = self.catalog.as_ref() else {
                return;
            };
            if let Ok(Some(mut record)) = catalog.get_document(id) {
                record.favorite = !record.favorite;
                record.updated_at = now;
                let _ = catalog.upsert_document(&record);
            }
        }
        self.refresh_library();
    }

    /// Sustituye las etiquetas de un documento y refresca la lista.
    ///
    /// Normaliza la entrada: recorta espacios, descarta vacÃ­as y evita
    /// repetidas sin distinguir mayÃºsculas.
    fn set_tags(&mut self, id: &str, tags: Vec<String>) {
        let mut clean: Vec<String> = Vec::new();
        for tag in tags {
            let tag = tag.trim();
            if tag.is_empty() || clean.iter().any(|known| known.eq_ignore_ascii_case(tag)) {
                continue;
            }
            clean.push(tag.to_owned());
        }

        let now = crate::clock::now_rfc3339();
        {
            let Some(catalog) = self.catalog.as_ref() else {
                return;
            };
            let _ = catalog.set_tags(id, &clean, &now);
        }
        self.refresh_library();
    }

    fn touch_opened(&mut self, id: &str) {
        let now = crate::clock::now_rfc3339();
        {
            let Some(catalog) = self.catalog.as_ref() else {
                return;
            };
            if let Ok(Some(mut record)) = catalog.get_document(id) {
                record.last_opened_at = Some(now.clone());
                record.updated_at = now;
                let _ = catalog.upsert_document(&record);
            }
        }
        self.refresh_library();
    }

    /// Refleja en el catÃ¡logo que el documento abierto tiene `total_pages`.
    fn note_opened(&mut self, total_pages: u32) {
        let Some(id) = self.current_document_id.clone() else {
            return;
        };
        let now = crate::clock::now_rfc3339();
        {
            let Some(catalog) = self.catalog.as_ref() else {
                return;
            };
            if let Ok(Some(mut record)) = catalog.get_document(&id) {
                record.page_count = total_pages;
                record.pages_done = total_pages;
                record.status = DocumentStatus::Ready;
                record.failure = None;
                record.last_opened_at = Some(now.clone());
                record.updated_at = now;
                let _ = catalog.upsert_document(&record);
            }
        }
        self.refresh_library();
    }

    /// Lanza una pasada de reconciliaciÃ³n en segundo plano.
    fn start_reconcile(&mut self) {
        if self.shutting_down || self.worker != Worker::Idle || self.library_roots.is_empty() {
            return;
        }
        let Some(catalog) = self.catalog.as_ref().map(Arc::clone) else {
            return;
        };

        let roots = self.library_roots.clone();
        let options = self.scan_options;
        let sender = self.import_sender.clone();
        let spawned = std::thread::Builder::new()
            .name("woffices-reconcile".to_owned())
            .spawn(move || {
                let outcome =
                    reconcile_into(&catalog, &roots, &options).map_err(|error| error.to_string());
                let _ = sender.send(ImportEvent::Reconciled(outcome));
            });

        match spawned {
            Ok(_handle) => {
                self.worker = Worker::Reconciling;
                self.last_reconcile = Instant::now();
                self.import_status = Some("Reconciliando bibliotecaâ€¦".to_owned());
            }
            Err(error) => {
                self.import_status =
                    Some(format!("No se pudo iniciar la reconciliaciÃ³n: {error}"));
            }
        }
    }

    /// Repite la reconciliaciÃ³n cada `library.rescan_interval_minutes`.
    fn tick_reconcile(&mut self) {
        let Some(interval) = self.rescan_interval else {
            return;
        };
        if self.last_reconcile.elapsed() >= interval {
            self.start_reconcile();
        }
    }

    fn import_folder(&mut self) {
        if self.worker != Worker::Idle {
            return;
        }

        let Some(folder) = rfd::FileDialog::new()
            .set_title("Importar carpeta con PDFs")
            .pick_folder()
        else {
            return;
        };

        let Some(catalog) = self.catalog.as_ref().map(Arc::clone) else {
            self.import_status = Some("El catÃ¡logo no estÃ¡ disponible.".to_owned());
            return;
        };

        let sender = self.import_sender.clone();
        let spawned = std::thread::Builder::new()
            .name("woffices-import".to_string())
            .spawn(move || {
                let outcome = import_into(&catalog, &folder);
                let _ = sender.send(ImportEvent::Imported(outcome));
            });

        match spawned {
            Ok(_handle) => {
                self.worker = Worker::Importing;
                self.import_status = Some("Importando carpetaâ€¦".to_owned());
            }
            Err(error) => {
                self.import_status = Some(format!("No se pudo iniciar la importaciÃ³n: {error}"));
            }
        }
    }

    /// Recoge el resultado de la importaciÃ³n en segundo plano.
    fn drain_import_events(&mut self) {
        loop {
            match self.import_receiver.try_recv() {
                Ok(ImportEvent::Imported(Ok(summary))) => {
                    self.worker = Worker::Idle;
                    self.import_status = Some(summary.message());
                    self.refresh_library();
                    self.probe_unresolved();
                    if self.onboarding.scanning {
                        self.finish_onboarding();
                    }
                }
                Ok(ImportEvent::Reconciled(Ok(summary))) => {
                    self.worker = Worker::Idle;
                    self.import_status = Some(summary.message());
                    self.refresh_library();
                    self.probe_unresolved();
                }
                Ok(ImportEvent::Imported(Err(error)) | ImportEvent::Reconciled(Err(error))) => {
                    self.worker = Worker::Idle;
                    if self.onboarding.scanning {
                        self.onboarding.scanning = false;
                        self.onboarding.error = Some(error.clone());
                        self.onboarding.step = OnboardingStep::Folders;
                    }
                    self.import_status = Some(error);
                    self.refresh_library();
                }
                Err(std::sync::mpsc::TryRecvError::Empty)
                | Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
            }
        }
    }

    /// Encola una sonda de metadatos por cada documento sin resolver.
    ///
    /// La sonda corre en el hilo de PDFium, asÃ­ que la UI nunca toca FFI. Una
    /// ficha obsoleta vuelve a sondearse para salir de `Stale` en cuanto se lee
    /// el archivo cambiado.
    fn probe_unresolved(&mut self) {
        let mut pending = Vec::new();
        let mut to_extract = Vec::new();
        for record in &self.records {
            if needs_probe(record.status) {
                if !self.probing.contains(&record.id) {
                    pending.push((record.id.clone(), PathBuf::from(&record.path)));
                }
            } else if record.status == DocumentStatus::Ready
                && !self.indexed_docs.contains(&record.id)
                && !self.extracting_text.contains(&record.id)
            {
                to_extract.push((record.id.clone(), PathBuf::from(&record.path)));
            }
        }

        for (document_id, path) in pending {
            if self
                .requests
                .send(RenderRequest::Probe {
                    document_id: document_id.clone(),
                    path,
                })
                .is_ok()
            {
                self.probing.insert(document_id);
            }
        }

        for (document_id, path) in to_extract.into_iter().take(4) {
            if self
                .requests
                .send(RenderRequest::ExtractText {
                    document_id: document_id.clone(),
                    path,
                })
                .is_ok()
            {
                self.extracting_text.insert(document_id);
            }
        }
    }

    fn apply_metadata(&self, document_id: &str, metadata: &DocumentMetadata) {
        let Some(catalog) = self.catalog.as_ref() else {
            return;
        };
        let Ok(Some(mut record)) = catalog.get_document(document_id) else {
            return;
        };

        record.page_count = metadata.page_count;
        record.pages_done = metadata.page_count;
        if let Some(title) = metadata.title.as_ref() {
            record.title.clone_from(title);
        }
        if let Some(author) = metadata.author.as_ref() {
            record.author = Some(author.clone());
        }
        record.status = DocumentStatus::Ready;
        record.failure = None;
        record.updated_at = crate::clock::now_rfc3339();
        let _ = catalog.upsert_document(&record);
    }

    fn mark_probe_failed(&self, document_id: &str, message: &str) {
        let Some(catalog) = self.catalog.as_ref() else {
            return;
        };
        let Ok(Some(mut record)) = catalog.get_document(document_id) else {
            return;
        };

        // Una sonda que falla despuÃ©s de una reconciliaciÃ³n no debe borrar el
        // estado `Missing`: el archivo ya no estÃ¡, no es un PDF ilegible.
        if record.status == DocumentStatus::Missing {
            return;
        }

        record.status = DocumentStatus::Failed;
        record.failure = Some(message.to_owned());
        record.updated_at = crate::clock::now_rfc3339();
        let _ = catalog.upsert_document(&record);
    }

    fn handle_library_shortcuts(&mut self, ctx: &egui::Context) {
        // La paleta y el diÃ¡logo consumen sus propias teclas.
        if self.palette.open || self.show_shortcuts {
            return;
        }
        // Con el foco en un campo de texto, Â«EnterÂ» y Â«EscÂ» son de ese campo.
        let editing = ctx.memory(|memory| memory.focused()).is_some();
        let mut actions = Vec::new();
        ctx.input(|input| {
            for event in &input.events {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                    && let Some(action) = library_shortcut(*key, *modifiers, editing)
                {
                    actions.push(action);
                }
            }
        });

        for action in actions {
            match action {
                LibraryShortcut::Import => self.import_folder(),
                LibraryShortcut::Grid => self.library_view.mode = LibraryMode::Grid,
                LibraryShortcut::List => self.library_view.mode = LibraryMode::List,
                LibraryShortcut::OpenSelected => {
                    let id = self
                        .library_view
                        .selection
                        .first()
                        .cloned()
                        .or_else(|| self.library_view.hovered.clone());
                    if let Some(id) = id {
                        self.open_document_by_id(&id);
                    }
                }
                LibraryShortcut::ShowDetails => {
                    if self.library_view.selection.is_empty()
                        && let Some(id) = self.library_view.hovered.clone()
                    {
                        self.library_view.selection.push(id);
                    }
                }
                // Â«EscÂ» cierra los detalles; sin panel abierto no hace nada.
                LibraryShortcut::CloseDetails => self.library_view.selection.clear(),
            }
        }
    }

    /// Las texturas siguen en pantalla como marcador de posiciÃ³n, pero se
    /// marcan como obsoletas para que se vuelvan a renderizar progresivamente.
    fn invalidate_render_cache(&mut self) {
        self.bump_generation();
        self.pending.clear();
        self.upload_queue.clear();
        for view in self.page_views.values_mut() {
            view.generation = 0;
        }
    }

    fn set_zoom(&mut self, next_zoom: f32, anchor_screen: Option<egui::Pos2>) {
        let next_zoom = next_zoom.clamp(0.25, 4.0);
        let old_zoom = self.zoom;
        if (next_zoom - old_zoom).abs() < 0.001 {
            return;
        }

        let ratio = next_zoom / old_zoom.max(0.001);
        let (local_x, local_y) = if let Some(pos) = anchor_screen {
            let local = pos - self.canvas_rect.min;
            (
                local.x.clamp(0.0, self.viewport_width.max(1.0)),
                local.y.clamp(0.0, self.viewport_height.max(1.0)),
            )
        } else {
            (self.viewport_width * 0.5, self.viewport_height * 0.5)
        };
        let doc_x = (self.scroll_offset.x + local_x) / old_zoom.max(0.001);
        let doc_y = (self.scroll_offset.y + local_y) / old_zoom.max(0.001);
        self.desired_scroll_offset = Some(egui::vec2(
            (doc_x * next_zoom - local_x).max(0.0),
            (doc_y * next_zoom - local_y).max(0.0),
        ));

        self.zoom = next_zoom;
        // Actualizamos el tamaÃ±o lÃ³gico ya para que el layout no salte; la
        // textura antigua se estira unos milisegundos hasta la pasada rÃ¡pida.
        for (&page, view) in &mut self.page_views {
            if let Some(size) = self.page_sizes.get(page) {
                view.display_size = *size * next_zoom;
            }
            for band in &mut view.bands {
                band.height *= ratio;
            }
        }
        self.zoom_settle_deadline = Some(Instant::now() + Duration::from_millis(140));
    }

    fn row_count(&self) -> usize {
        if self.two_page {
            self.total_pages.div_ceil(2)
        } else {
            self.total_pages
        }
    }

    fn row_pages(&self, row: usize) -> (usize, Option<usize>) {
        if self.two_page {
            let left = row * 2;
            let right = (left + 1 < self.total_pages).then_some(left + 1);
            (left, right)
        } else {
            (row, None)
        }
    }

    fn page_row(&self, page: usize) -> usize {
        if self.two_page { page / 2 } else { page }
    }

    fn row_size(&self, row: usize, zoom: f32) -> Vec2 {
        let (left, right) = self.row_pages(row);
        let ls = self.page_sizes.get(left).copied().unwrap_or(Vec2::ZERO) * zoom;
        if let Some(rp) = right {
            let rs = self.page_sizes.get(rp).copied().unwrap_or(Vec2::ZERO) * zoom;
            Vec2::new(ls.x + SPREAD_GAP + rs.x, ls.y.max(rs.y))
        } else {
            ls
        }
    }

    fn total_content_height(&self, zoom: f32) -> f32 {
        let rows_h: f32 = (0..self.row_count())
            .map(|row| self.row_size(row, zoom).y + PAGE_GAP)
            .sum();
        CANVAS_TOP_MARGIN + rows_h + CANVAS_BOTTOM_MARGIN
    }

    /// Recorta un desplazamiento a los límites del documento en el zoom actual.
    fn clamp_scroll_offset(&self, offset: egui::Vec2) -> egui::Vec2 {
        let total = self.total_content_height(self.zoom);
        let max_y = (total - self.viewport_height).max(0.0);
        let max_width = (0..self.row_count())
            .map(|row| self.row_size(row, self.zoom).x)
            .fold(0.0_f32, f32::max);
        let max_x = (max_width + 36.0 - self.viewport_width).max(0.0);
        egui::vec2(offset.x.clamp(0.0, max_x), offset.y.clamp(0.0, max_y))
    }

    /// Avanza el desplazamiento suavizado hacia su objetivo y actualiza la velocidad.
    fn step_wheel_scroll(&mut self, ctx: &egui::Context) -> Option<egui::Vec2> {
        let dt = ctx.input(|input| input.stable_dt).clamp(0.001, 0.05);
        let Some(target) = self.wheel_target else {
            self.scroll_velocity *= (-dt / 0.06).exp();
            if self.scroll_velocity.abs() < 10.0 {
                self.scroll_velocity = 0.0;
            } else {
                ctx.request_repaint();
            }
            return None;
        };
        let target = self.clamp_scroll_offset(target);
        let factor = if Theme::reduce_motion() {
            1.0
        } else {
            1.0 - (-dt / WHEEL_SMOOTH_TAU).exp()
        };
        let next = self.scroll_offset + (target - self.scroll_offset) * factor;
        self.scroll_velocity = (next.y - self.scroll_offset.y) / dt;
        if factor >= 1.0 || (target - next).length() <= WHEEL_SMOOTH_EPSILON {
            self.wheel_target = None;
            Some(target)
        } else {
            self.wheel_target = Some(target);
            ctx.request_repaint();
            Some(next)
        }
    }

    fn page_top(&self, page: usize, zoom: f32) -> f32 {
        let target_row = self.page_row(page);
        if target_row == 0 {
            return 0.0;
        }
        let sum: f32 = (0..target_row)
            .map(|row| self.row_size(row, zoom).y + PAGE_GAP)
            .sum();
        (CANVAS_TOP_MARGIN + sum - 12.0).max(0.0)
    }

    fn goto_page(&mut self, page: usize) {
        if page >= self.total_pages {
            return;
        }
        self.current_page = page;
        self.page_input = (page + 1).to_string();
        self.desired_scroll_offset = Some(egui::vec2(0.0, self.page_top(page, self.zoom)));
        self.mark_interacted();
    }

    /// Abre la barra de bÃºsqueda o la cierra si ya estaba abierta.
    fn toggle_find(&mut self) {
        if self.find.open {
            self.find.close();
        } else {
            self.find.open = true;
            self.find.focus = true;
        }
    }

    /// Pide las coincidencias cuando cambia la consulta.
    ///
    /// El worker recibe una peticiÃ³n por texto distinto; las respuestas de una
    /// consulta vieja se ignoran al comparar el texto.
    fn sync_find(&mut self, ctx: &egui::Context) {
        let visible = self.find.open && self.total_pages > 0 && self.screen == Screen::Reader;
        let query = if visible {
            self.find.query.trim().to_owned()
        } else {
            String::new()
        };

        // Cerrar la barra o borrar la consulta cancela la bÃºsqueda en curso.
        if query.is_empty() {
            self.find_due = None;
            if self.find_requested.take().is_some() {
                self.search_generation.fetch_add(1, Ordering::Relaxed);
                self.find_hits.clear();
                self.find.hits = 0;
                self.find.active = 0;
                self.find.searching = false;
            }
            return;
        }

        if self.find_requested.as_deref() == Some(query.as_str()) {
            self.find_due = None;
            return;
        }

        // Se espera a que el usuario deje de escribir: una bÃºsqueda en un PDF
        // largo recorre cientos de hojas y taparÃ­a el render.
        match &self.find_due {
            Some((pending, since)) if pending == &query => {
                let elapsed = since.elapsed();
                if elapsed < FIND_DEBOUNCE {
                    ctx.request_repaint_after(FIND_DEBOUNCE - elapsed);
                    return;
                }
            }
            _ => {
                self.find_due = Some((query, Instant::now()));
                self.find_hits.clear();
                self.find.hits = 0;
                self.find.active = 0;
                self.find.searching = true;
                ctx.request_repaint_after(FIND_DEBOUNCE);
                return;
            }
        }

        self.find_due = None;
        self.find_requested = Some(query.clone());
        let search_id = self.search_generation.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = self.requests.send(RenderRequest::Find {
            query,
            generation: self.generation,
            search_id,
        });
    }

    /// Salta a la coincidencia anterior o siguiente, con vuelta al extremo.
    fn step_find(&mut self, delta: isize) {
        if self.find_hits.is_empty() {
            return;
        }
        let total = self.find_hits.len() as isize;
        let next = (self.find.active as isize + delta).rem_euclid(total) as usize;
        self.find.active = next;
        self.goto_find_hit(next);
    }

    /// Lleva la vista a la coincidencia: pÃ¡gina, desplazamiento y pÃ­ldora.
    fn goto_find_hit(&mut self, index: usize) {
        let Some(hit) = self.find_hits.get(index).copied() else {
            return;
        };
        if hit.page >= self.total_pages {
            return;
        }

        self.current_page = hit.page;
        self.page_input = (hit.page + 1).to_string();
        let top = self.page_top(hit.page, self.zoom);
        let whole = self.total_content_height(self.zoom);
        let max_offset = (whole - self.viewport_height).max(0.0);
        // La coincidencia queda a un tercio de la ventana, no pegada al borde.
        let target = top + hit.y * self.zoom - self.viewport_height * 0.3;
        self.desired_scroll_offset = Some(egui::vec2(
            self.scroll_offset.x,
            target.clamp(0.0, max_offset),
        ));
        self.mark_interacted();
    }

    fn drain_responses(&mut self, ctx: &egui::Context) {
        while let Ok(response) = self.responses.try_recv() {
            match response {
                RenderResponse::Opened { generation, info } if generation == self.generation => {
                    self.total_pages = info.total_pages;
                    self.page_sizes = info
                        .page_sizes
                        .into_iter()
                        .map(|size| Vec2::new(size.width, size.height))
                        .collect();
                    self.outline = info.outline;
                    self.outline_state = OutlineState::default();
                    self.current_page = 0;
                    self.page_input = "1".to_string();
                    self.scroll_offset = egui::Vec2::ZERO;
                    self.prev_scroll_offset = egui::Vec2::ZERO;
                    self.desired_scroll_offset = Some(egui::Vec2::ZERO);
                    self.wheel_target = None;
                    self.scroll_velocity = 0.0;
                    self.is_loading = false;
                    self.error_message = None;
                    self.note_opened(u32::try_from(self.total_pages).unwrap_or(u32::MAX));
                    if let Some(saved) = self.pending_restore.take() {
                        self.restore_position(saved);
                    }
                }
                RenderResponse::Rendered {
                    generation,
                    page,
                    quality,
                    data,
                } if generation == self.generation => {
                    // Una pasada rÃ¡pida nunca debe pisar una nÃ­tida ya lista.
                    if quality == RenderQuality::Fast
                        && let Some(view) = self.page_views.get(&page)
                        && view.generation == generation
                        && view.quality == RenderQuality::Sharp
                    {
                        if self.pending.get(&page) == Some(&quality) {
                            self.pending.remove(&page);
                        }
                        continue;
                    }

                    // La subida se reparte en franjas para no parar el hilo de
                    // interfaz mientras el usuario desliza.
                    let pixels = data.image.width * data.image.height;
                    let bands = pixels.div_ceil(BAND_PIXELS).clamp(1, MAX_BANDS);
                    self.upload_queue.push_back(PendingUpload {
                        page,
                        quality,
                        generation,
                        data: data.image,
                        display_width: data.display_width,
                        display_height: data.display_height,
                        bands,
                        next: 0,
                        uploaded: Vec::new(),
                    });
                    ctx.request_repaint();
                }
                RenderResponse::Text {
                    generation,
                    page,
                    text,
                } => {
                    // La pÃ¡gina sale de pendientes siempre: si no, una respuesta
                    // vieja la dejaba marcada y su texto no se volvÃ­a a pedir.
                    self.texts_pending.remove(&page);
                    if generation == self.generation {
                        self.page_texts.insert(page, text);
                        // Una copia en espera se completa al llegar la Ãºltima
                        // hoja que le faltaba.
                        if let Some(selection) = self.pending_copy
                            && !self.request_missing_text(selection)
                        {
                            self.pending_copy = None;
                            self.write_selection(ctx, selection);
                        }
                    } else if page < self.total_pages {
                        // Documento o generaciÃ³n anteriores: se pide otra vez con
                        // la generaciÃ³n actual.
                        self.texts_pending.insert(page);
                        let _ = self.requests.send(RenderRequest::Text {
                            page,
                            generation: self.generation,
                        });
                    }
                    // Al quedar un hueco, entra la siguiente hoja de la cola.
                    self.pump_text_requests();
                }
                RenderResponse::Found {
                    generation,
                    query,
                    hits,
                } if generation == self.generation => {
                    if self.find.open && self.find_requested.as_deref() == Some(query.as_str()) {
                        self.find.searching = false;
                        self.find.hits = hits.len();
                        self.find.active = 0;
                        // Primera coincidencia desde la pÃ¡gina visible; si no
                        // hay, se empieza por el principio.
                        let start = hits
                            .iter()
                            .position(|hit| hit.page >= self.current_page)
                            .unwrap_or(0);
                        self.find_hits = hits;
                        if !self.find_hits.is_empty() {
                            self.find.active = start;
                            self.goto_find_hit(start);
                        }
                    }
                }
                RenderResponse::Cancelled {
                    generation,
                    page,
                    quality,
                } if generation == self.generation => {
                    // El worker la descartÃ³ por estar fuera de pantalla.
                    if self.pending.get(&page) == Some(&quality) {
                        self.pending.remove(&page);
                    }
                }
                RenderResponse::Error {
                    generation,
                    message,
                } if generation == self.generation => {
                    self.error_message = Some(message);
                    self.is_loading = false;
                }
                RenderResponse::Probed {
                    document_id,
                    metadata,
                } => {
                    self.probing.remove(&document_id);
                    self.apply_metadata(&document_id, &metadata);
                    self.refresh_library();
                }
                RenderResponse::ProbeFailed {
                    document_id,
                    message,
                } => {
                    self.probing.remove(&document_id);
                    self.mark_probe_failed(&document_id, &message);
                    self.refresh_library();
                }
                RenderResponse::ExtractedText {
                    document_id,
                    extracted,
                } => {
                    self.extracting_text.remove(&document_id);
                    self.indexed_docs.insert(document_id.clone());
                    let now = crate::clock::now_rfc3339();
                    if let Some(texts) = self.texts.as_ref() {
                        let _ = texts.put_document(
                            &document_id,
                            &extracted.pages,
                            extracted.scanned,
                            &now,
                        );
                    }
                    if let Some(catalog) = self.catalog.as_ref()
                        && let Ok(Some(mut record)) = catalog.get_document(&document_id)
                    {
                        record.text_chars = extracted.total_chars;
                        record.scanned = extracted.scanned;
                        record.updated_at = now;
                        let _ = catalog.upsert_document(&record);
                        if let Some(index) = self.search_index.as_ref() {
                            let pages = extracted.pages.iter().map(|p| (p.page, p.text.as_str()));
                            let _ = index.index_document(
                                &record.id,
                                &record.title,
                                &record.tags,
                                pages,
                                true,
                            );
                        }
                    }
                    self.refresh_library();
                }
                RenderResponse::ExtractFailed { document_id, .. } => {
                    self.extracting_text.remove(&document_id);
                    self.indexed_docs.insert(document_id);
                    self.refresh_library();
                }
                RenderResponse::Thumbnail { document_id, image } => {
                    self.pending_thumbnails.remove(&document_id);
                    let color_image = egui::ColorImage::from_rgba_unmultiplied(
                        [image.width, image.height],
                        &image.rgba,
                    );
                    let texture = ctx.load_texture(
                        format!("thumb_{document_id}"),
                        color_image,
                        egui::TextureOptions::LINEAR,
                    );
                    self.thumbnails.insert(document_id, texture);
                    ctx.request_repaint();
                }
                RenderResponse::ThumbnailFailed { document_id } => {
                    self.pending_thumbnails.remove(&document_id);
                    self.failed_thumbnails.insert(document_id);
                }
                // Respuesta de una generaciÃ³n ya descartada: se ignora.
                _ => {}
            }
        }
    }

    fn thumbnail_ids(&self) -> HashMap<String, egui::TextureId> {
        self.thumbnails
            .iter()
            .map(|(id, handle)| (id.clone(), handle.id()))
            .collect()
    }

    fn request_missing_thumbnails(&mut self, from_library: bool) {
        const MAX_IN_FLIGHT: usize = 8;
        const MAX_PER_FRAME: usize = 4;

        if self.pending_thumbnails.len() >= MAX_IN_FLIGHT {
            return;
        }

        let docs: Vec<&LibraryDocument> = if from_library {
            self.visible.iter().collect()
        } else {
            self.search_results.iter().map(|item| &item.doc).collect()
        };

        let mut sent = 0;
        for doc in docs {
            if self.pending_thumbnails.len() >= MAX_IN_FLIGHT || sent >= MAX_PER_FRAME {
                break;
            }
            if !matches!(doc.status, woffices_core::DocumentStatus::Ready) {
                continue;
            }
            if self.thumbnails.contains_key(&doc.id)
                || self.pending_thumbnails.contains(&doc.id)
                || self.failed_thumbnails.contains(&doc.id)
            {
                continue;
            }

            if self
                .requests
                .send(RenderRequest::Thumbnail {
                    document_id: doc.id.clone(),
                    path: std::path::PathBuf::from(&doc.path),
                    max_width: 240,
                    max_height: 312,
                    theme: woffices_core::ReaderTheme::Light,
                })
                .is_ok()
            {
                self.pending_thumbnails.insert(doc.id.clone());
                sent += 1;
            }
        }
    }

    /// PÃ­xeles de las texturas de una hoja, para el presupuesto de la cachÃ©.
    fn view_pixels(view: &PageView) -> usize {
        view.bands
            .iter()
            .map(|band| band.texture.size()[0] * band.texture.size()[1])
            .sum()
    }

    /// Convierte el arrastre del puntero en una selecciÃ³n de texto.
    ///
    /// Solo trabaja con el texto ya extraÃ­do de esa hoja; si aÃºn no llegÃ³, el
    /// arrastre no selecciona nada y la selecciÃ³n se descarta.
    fn handle_text_drag(&mut self, drag: TextDrag) {
        let Some(index) = self
            .page_texts
            .get(&drag.page)
            .and_then(|text| text.char_at(drag.position.x, drag.position.y))
        else {
            return;
        };

        let point = TextPoint::new(drag.page, index);
        // El ancla se queda donde empezÃ³ el gesto aunque el arrastre siga en
        // otra hoja; solo se reinicia cuando empieza un gesto nuevo.
        if drag.started || self.selection.is_none() {
            self.selection = Some(TextSelection {
                anchor: point,
                focus: point,
            });
        } else if let Some(selection) = &mut self.selection {
            selection.focus = point;
        }
    }

    /// Selecciona la palabra o el renglÃ³n de un doble o triple clic.
    fn handle_text_click(&mut self, click: TextClick) {
        let Some(text) = self.page_texts.get(&click.page) else {
            return;
        };
        let Some(index) = text.char_at(click.position.x, click.position.y) else {
            return;
        };
        let range = match click.kind {
            TextClickKind::Word => text.word_at(index),
            TextClickKind::Line => text.line_at(index),
        };
        let Some((from, to)) = range else {
            return;
        };
        self.selection = Some(TextSelection {
            anchor: TextPoint::new(click.page, from),
            focus: TextPoint::new(click.page, to),
        });
    }

    /// Selecciona todo el documento.
    fn select_all_text(&mut self) {
        if self.total_pages == 0 {
            return;
        }
        // El Ãºltimo Ã­ndice no se conoce hasta tener el texto de esa hoja; el
        // rango se recorta al copiar, asÃ­ que basta con un valor alto.
        self.selection = Some(TextSelection {
            anchor: TextPoint::new(0, 0),
            focus: TextPoint::new(self.total_pages - 1, usize::MAX),
        });
    }

    /// Copia al portapapeles el texto seleccionado.
    ///
    /// Si falta el texto de alguna hoja, lo pide y deja la copia en espera: se
    /// hace sola cuando llega la Ãºltima hoja del rango.
    fn copy_selection(&mut self, ctx: &egui::Context) {
        let Some(selection) = self.selection else {
            return;
        };
        if self.request_missing_text(selection) {
            self.pending_copy = Some(selection);
            return;
        }
        self.write_selection(ctx, selection);
    }

    /// Pide el texto de las hojas del rango que aÃºn no estÃ© cargado.
    ///
    /// Devuelve `true` si falta alguna, es decir, si la copia debe esperar.
    /// Las hojas se encolan y se piden por tandas, nunca todas de golpe.
    fn request_missing_text(&mut self, selection: TextSelection) -> bool {
        let (start, end) = selection.ordered();
        let mut missing = false;
        for page in start.page..=end.page {
            if self.page_texts.contains_key(&page) {
                continue;
            }
            missing = true;
            self.queue_text(page);
        }
        self.pump_text_requests();
        missing
    }

    /// Apunta una hoja para pedir su texto, sin repetirla.
    fn queue_text(&mut self, page: usize) {
        if self.page_texts.contains_key(&page)
            || self.texts_pending.contains(&page)
            || self.text_queue.contains(&page)
        {
            return;
        }
        self.text_queue.push_back(page);
    }

    /// EnvÃ­a peticiones de texto hasta llenar el cupo en vuelo.
    fn pump_text_requests(&mut self) {
        while self.texts_pending.len() < TEXT_IN_FLIGHT {
            let Some(page) = self.text_queue.pop_front() else {
                break;
            };
            if self.page_texts.contains_key(&page) {
                continue;
            }
            self.texts_pending.insert(page);
            let _ = self.requests.send(RenderRequest::Text {
                page,
                generation: self.generation,
            });
        }
    }

    /// Extrae el texto actualmente seleccionado (si ya está cargado y no está vacío).
    fn selected_text_snippet(&self) -> Option<String> {
        let selection = self.selection?;
        let (start, end) = selection.ordered();
        let mut parts: Vec<String> = Vec::new();
        for page in start.page..=end.page {
            let Some(text) = self.page_texts.get(&page) else {
                continue;
            };
            let Some((from, to)) = selection.range_in(page, text.chars.len()) else {
                continue;
            };
            let part = text.text_between(from, to);
            let trimmed = part.trim();
            if !trimmed.is_empty() {
                parts.push(trimmed.to_owned());
            }
            if parts.iter().map(String::len).sum::<usize>() >= 80 {
                break;
            }
        }
        let joined = parts.join(" ");
        let clean: String = joined.split_whitespace().collect::<Vec<_>>().join(" ");
        if clean.is_empty() {
            None
        } else {
            Some(clean.chars().take(80).collect())
        }
    }

    /// Menú contextual estilizado del clic derecho sobre una hoja.
    fn render_context_menu(&mut self, ctx: &egui::Context) {
        let Some(pos) = self.context_menu else {
            return;
        };
        let mut close = false;
        let has_selection = self.selection.is_some();
        let selection_query = self.selected_text_snippet();
        let area = egui::Area::new(egui::Id::new("reader_context_menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                woffices_ui::context_menu_frame().show(ui, |ui| {
                    ui.set_min_width(228.0);
                    if woffices_ui::context_menu_item(
                        ui,
                        woffices_ui::icons::CLIPBOARD,
                        "Copiar",
                        Some("Ctrl C"),
                        has_selection,
                    ) {
                        self.copy_selection(ctx);
                        close = true;
                    }
                    if woffices_ui::context_menu_item(
                        ui,
                        woffices_ui::icons::MAGNIFYING_GLASS,
                        "Buscar en biblioteca",
                        None,
                        selection_query.is_some(),
                    ) && let Some(query) = selection_query
                    {
                        self.search_view.query = query;
                        self.search_filter = None;
                        self.go_to(Screen::Search);
                        self.focus_search = true;
                        close = true;
                    }
                    if woffices_ui::context_menu_item(
                        ui,
                        woffices_ui::icons::CHECK,
                        "Seleccionar todo",
                        Some("Ctrl A"),
                        self.total_pages > 0,
                    ) {
                        self.select_all_text();
                        close = true;
                    }
                    ui.separator();
                    if woffices_ui::context_menu_item(
                        ui,
                        woffices_ui::icons::ARROWS_HORIZONTAL,
                        "Ajustar al ancho",
                        None,
                        self.total_pages > 0,
                    ) {
                        self.handle_toolbar_action(ctx, ToolbarAction::FitWidth);
                        close = true;
                    }
                });
            });

        let escape = ctx.input(|input| input.key_pressed(egui::Key::Escape));
        if close || escape || area.response.clicked_elsewhere() {
            self.context_menu = None;
        }
    }

    /// Aviso breve abajo, centrado, que se va solo.
    fn render_minimap(&mut self, ctx: &egui::Context) {
        if !self.show_minimap
            || self.total_pages == 0
            || self.page_sizes.is_empty()
            || self.screen != Screen::Reader
        {
            return;
        }
        let total_h: f32 = self
            .page_sizes
            .iter()
            .map(|s| s.y * self.zoom + PAGE_GAP)
            .sum::<f32>()
            .max(1.0);
        let max_w = self
            .page_sizes
            .iter()
            .map(|s| s.x * self.zoom)
            .fold(1.0_f32, f32::max);

        let map_w = 112.0_f32;
        let map_h = 160.0_f32.clamp(90.0, self.viewport_height * 0.35);
        let scale = (map_w / max_w).min(map_h / total_h).min(0.25);
        let draw_w = (max_w * scale).max(40.0);
        let draw_h = (total_h * scale).max(40.0);

        let canvas = self.canvas_rect;
        if canvas.width() < 200.0 || canvas.height() < 200.0 {
            return;
        }
        let margin = 14.0;
        let origin = egui::pos2(
            canvas.right() - draw_w - margin - 10.0,
            canvas.bottom() - draw_h - margin - 64.0,
        );

        let area_id = egui::Id::new("reader_minimap");
        let area_rect = egui::Rect::from_min_size(origin, egui::vec2(draw_w + 10.0, draw_h + 10.0));
        let resp = egui::Area::new(area_id)
            .order(egui::Order::Foreground)
            .fixed_pos(area_rect.min)
            .show(ctx, |ui| {
                let (rect, response) =
                    ui.allocate_exact_size(area_rect.size(), egui::Sense::click_and_drag());
                let inner = rect.shrink(5.0);
                let painter = ui.painter();
                painter.rect_filled(
                    rect,
                    egui::Rounding::same(woffices_ui::theme::RADIUS_CARD),
                    Theme::bg_surface(),
                );
                painter.rect_stroke(
                    rect,
                    egui::Rounding::same(woffices_ui::theme::RADIUS_CARD),
                    egui::Stroke::new(1.0_f32, Theme::border_card()),
                );

                // Páginas (pista proporcional si el documento supera 80 páginas).
                if self.total_pages <= 80 {
                    let mut y = 0.0_f32;
                    for (i, size) in self.page_sizes.iter().enumerate() {
                        let ph = size.y * self.zoom * scale;
                        let pw = size.x * self.zoom * scale;
                        let px = inner.left() + ((inner.width() - pw) / 2.0).max(0.0);
                        let page_rect = egui::Rect::from_min_size(
                            egui::pos2(px, inner.top() + y),
                            egui::vec2(pw, ph.max(1.0)),
                        );
                        let fill = if i == self.current_page {
                            Theme::bg_subtle()
                        } else {
                            Theme::bg_card()
                        };
                        painter.rect_filled(
                            page_rect,
                            egui::Rounding::same(woffices_ui::theme::RADIUS_XS),
                            fill,
                        );
                        painter.rect_stroke(
                            page_rect,
                            egui::Rounding::same(woffices_ui::theme::RADIUS_XS),
                            egui::Stroke::new(0.5_f32, Theme::border_subtle()),
                        );
                        y += ph + PAGE_GAP * scale;
                    }
                } else {
                    painter.rect_filled(
                        inner.shrink2(egui::vec2(4.0, 0.0)),
                        egui::Rounding::same(woffices_ui::theme::RADIUS_XS),
                        Theme::bg_card(),
                    );
                }

                // Viewport.
                let vx = inner.left() + (self.scroll_offset.x * scale).clamp(0.0, inner.width());
                let vy = inner.top() + (self.scroll_offset.y * scale).clamp(0.0, inner.height());
                let vw = (self.viewport_width * scale).min(inner.width());
                let vh = (self.viewport_height * scale).min(inner.height());
                let view_rect = egui::Rect::from_min_size(
                    egui::pos2(vx, vy),
                    egui::vec2(vw.max(10.0), vh.max(10.0)),
                )
                .intersect(inner);
                painter.rect_filled(
                    view_rect,
                    egui::Rounding::same(woffices_ui::theme::RADIUS_XS),
                    egui::Color32::from_rgba_unmultiplied(59, 130, 246, 35),
                );
                painter.rect_stroke(
                    view_rect,
                    egui::Rounding::same(woffices_ui::theme::RADIUS_XS),
                    egui::Stroke::new(1.0_f32, Theme::accent()),
                );

                (response, inner, scale)
            });

        let (response, inner, scale) = resp.inner;
        let pointer = response.interact_pointer_pos();
        if (response.clicked() || response.dragged())
            && let Some(pos) = pointer
        {
            let local_y = (pos.y - inner.top()).clamp(0.0, inner.height());
            let local_x = (pos.x - inner.left()).clamp(0.0, inner.width());
            let target_y = (local_y / scale - self.viewport_height * 0.5).max(0.0);
            let target_x = (local_x / scale - self.viewport_width * 0.5).max(0.0);
            self.desired_scroll_offset = Some(egui::vec2(target_x, target_y));
            self.mark_interacted();
        }
    }

    fn render_toast(&mut self, ctx: &egui::Context) {
        let Some(toast) = &self.toast else {
            return;
        };
        let elapsed = toast.since.elapsed();
        if elapsed >= TOAST_DURATION {
            self.toast = None;
            return;
        }
        let text = toast.text.clone();

        egui::Area::new(egui::Id::new("reader_toast"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -56.0))
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(Theme::bg_card())
                    .stroke(egui::Stroke::new(1.0_f32, Theme::border_subtle()))
                    .rounding(egui::Rounding::same(18.0))
                    .inner_margin(egui::Margin::symmetric(16.0, 8.0))
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(text)
                                .size(12.0)
                                .color(Theme::text_primary()),
                        );
                    });
            });

        ctx.request_repaint_after(TOAST_DURATION - elapsed);
    }

    /// Escribe en el portapapeles el texto de una selecciÃ³n ya cargada.
    fn write_selection(&mut self, ctx: &egui::Context, selection: TextSelection) {
        let (start, end) = selection.ordered();
        let mut parts: Vec<String> = Vec::new();
        for page in start.page..=end.page {
            let Some(text) = self.page_texts.get(&page) else {
                continue;
            };
            let Some((from, to)) = selection.range_in(page, text.chars.len()) else {
                continue;
            };
            let part = text.text_between(from, to);
            if !part.trim().is_empty() {
                parts.push(part);
            }
        }
        if parts.is_empty() {
            return;
        }
        ctx.copy_text(parts.join("\n"));
        self.toast = Some(Toast {
            text: "Texto copiado".to_string(),
            since: Instant::now(),
        });
    }

    /// Sube una sola franja por fotograma.
    ///
    /// Una textura de hoja completa bloqueaba el hilo de interfaz decenas de
    /// milisegundos y se sentÃ­a como un tirÃ³n al deslizar. Al trocearla, el
    /// peor fotograma cuesta una fracciÃ³n y la hoja aparece mientras llega.
    fn upload_pending_bands(&mut self, ctx: &egui::Context) {
        // Descartar lo que llegÃ³ de una generaciÃ³n anterior (zoom o tema nuevos).
        loop {
            let stale = self
                .upload_queue
                .front()
                .is_some_and(|job| job.generation != self.generation);
            if !stale {
                break;
            }
            if let Some(job) = self.upload_queue.pop_front()
                && self.pending.get(&job.page) == Some(&job.quality)
            {
                self.pending.remove(&job.page);
            }
        }

        let mut finished = false;
        let mut more = false;
        if let Some(job) = self.upload_queue.front_mut() {
            // Una pasada rÃ¡pida que llegÃ³ tarde no debe pisar la nÃ­tida.
            let superseded = job.quality == RenderQuality::Fast
                && self.page_views.get(&job.page).is_some_and(|view| {
                    view.generation == self.generation && view.quality == RenderQuality::Sharp
                });

            let width = job.data.width;
            let total_rows = job.data.height;
            if superseded || width == 0 || total_rows == 0 {
                finished = true;
            } else {
                let display_size = self.page_sizes.get(job.page).map_or_else(
                    || Vec2::new(job.display_width, job.display_height),
                    |s| *s * self.zoom,
                );
                let rows = total_rows.div_ceil(job.bands).max(1);
                let start = job.next * rows;
                let end = (start + rows).min(total_rows);
                let band_height = display_size.y * (end - start) as f32 / total_rows as f32;
                let slice = &job.data.rgba[start * width * 4..end * width * 4];
                let image = egui::ColorImage::from_rgba_unmultiplied([width, end - start], slice);
                let texture = ctx.load_texture(
                    format!("pdf_page_{}_b{}", job.page, job.next),
                    image,
                    egui::TextureOptions::LINEAR,
                );
                // La hoja anterior sigue en pantalla hasta que la pasada nueva
                // estÃ¡ completa. Antes la primera franja la borraba y la hoja
                // quedaba en blanco unos fotogramas: eso era el parpadeo.
                let has_view = self.page_views.contains_key(&job.page);
                job.uploaded.push(PageBand {
                    texture,
                    height: band_height,
                });
                job.next += 1;

                if job.next >= job.bands {
                    finished = true;
                    let bands = std::mem::take(&mut job.uploaded);
                    self.page_views.insert(
                        job.page,
                        PageView {
                            bands,
                            display_size,
                            quality: job.quality,
                            generation: job.generation,
                            complete: true,
                        },
                    );
                } else if !has_view {
                    // Primera vez que se ve esta hoja: se muestra ya la primera
                    // franja en vez de esperar a tenerla entera.
                    self.page_views.insert(
                        job.page,
                        PageView {
                            bands: job.uploaded.clone(),
                            display_size,
                            quality: job.quality,
                            generation: job.generation,
                            complete: false,
                        },
                    );
                    more = true;
                } else {
                    more = true;
                }
            }
        }

        if finished
            && let Some(job) = self.upload_queue.pop_front()
            && self.pending.get(&job.page) == Some(&job.quality)
        {
            self.pending.remove(&job.page);
        }
        if more {
            ctx.request_repaint();
        }
    }

    /// Pasada rÃ¡pida para lo visible ya; pasada nÃ­tida cuando el usuario se detiene.
    fn request_visible_pages(&mut self) {
        if self.total_pages == 0 || self.page_sizes.len() != self.total_pages {
            return;
        }

        let viewport = self.viewport_height.max(200.0);
        let offset = self.scroll_offset.y.max(0.0);
        let rows = self.row_count();
        let mut first_row = None;
        let mut last_row = 0usize;
        let mut y = CANVAS_TOP_MARGIN;

        for row in 0..rows {
            let height = self.row_size(row, self.zoom).y;
            if first_row.is_none() && y + height >= offset {
                first_row = Some(row);
            }
            if y <= offset + viewport {
                last_row = row;
            }
            y += height + PAGE_GAP;
        }

        let first_row = first_row.unwrap_or(rows.saturating_sub(1)).min(rows - 1);
        let first = self.row_pages(first_row).0;
        let (last_left, last_right) = self.row_pages(last_row);
        let last = last_right.unwrap_or(last_left);
        let keep_min = first.saturating_sub(3);
        let keep_max = (last + 3).min(self.total_pages - 1);
        let from = first.saturating_sub(1);
        let to = (last + 1).min(self.total_pages - 1);

        // Publicar el rango ANTES de encolar: el worker lo usa para descartar.
        self.visible_range
            .store(pack_range(from, to), Ordering::Relaxed);

        self.page_views
            .retain(|&page, _| (keep_min..=keep_max).contains(&page));
        self.pending
            .retain(|&page, _| (keep_min..=keep_max).contains(&page));

        // El texto de las hojas visibles se pide tambiÃ©n: hace falta para
        // seleccionar y copiar en cuanto el usuario arrastra.
        for page in from..=to {
            self.queue_text(page);
        }

        // Se descartan las pÃ¡ginas mÃ¡s lejanas hasta caber en el presupuesto.
        // Las visibles se quedan: son las que el usuario estÃ¡ mirando.
        let mut used: usize = self.page_views.values().map(Self::view_pixels).sum();
        if used > CACHE_PIXEL_BUDGET && self.page_views.len() > MIN_CACHED_PAGES {
            let center = (first + last) / 2;
            let mut keys: Vec<usize> = self.page_views.keys().copied().collect();
            keys.sort_by_key(|page| page.abs_diff(center));
            for page in keys {
                if used <= CACHE_PIXEL_BUDGET || self.page_views.len() <= MIN_CACHED_PAGES {
                    break;
                }
                if (first..=last).contains(&page) {
                    continue;
                }
                if let Some(view) = self.page_views.remove(&page) {
                    used -= Self::view_pixels(&view);
                }
            }
        }

        let idle = self.last_interaction.elapsed() >= SHARP_DELAY;
        let generation = self.generation;
        let mut wanted: Vec<(usize, usize, RenderQuality)> = Vec::new(); // (prioridad, pÃ¡gina, calidad)
        let queued: HashSet<usize> = self.upload_queue.iter().map(|job| job.page).collect();

        for page in from..=to {
            let view_state = self.page_views.get(&page);

            let needs_fast = match view_state {
                None => true,
                Some(view) => view.generation != generation || !view.complete,
            };

            if needs_fast {
                if self.pending.get(&page) != Some(&RenderQuality::Fast) && !queued.contains(&page)
                {
                    wanted.push((page.abs_diff(self.current_page), page, RenderQuality::Fast));
                }
                continue;
            }

            let is_fast = view_state.is_some_and(|view| view.quality == RenderQuality::Fast);
            if is_fast && idle && !self.pending.contains_key(&page) && !queued.contains(&page) {
                wanted.push((page.abs_diff(self.current_page), page, RenderQuality::Sharp));
            }
        }

        // La pÃ¡gina actual primero: es la que el usuario estÃ¡ leyendo.
        wanted.sort_by_key(|(priority, _, _)| *priority);

        for (_, page, quality) in wanted {
            let _ = self.requests.send(RenderRequest::Render {
                page,
                zoom: self.zoom,
                pixels_per_point: self.pixels_per_point,
                theme: self.page_theme,
                quality,
                generation,
            });
            self.pending.insert(page, quality);
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.palette.open || self.show_shortcuts {
            return;
        }
        let editing_page =
            ctx.memory(|memory| memory.focused() == Some(egui::Id::new(PAGE_INPUT_ID)));
        // Con un campo de texto enfocado, egui ya atiende el copiar.
        let editing_text = ctx.memory(|memory| memory.focused().is_some());
        let mut consume_wheel = false;
        let mut copy_selection = false;
        let mut select_all = false;
        let mut close_tab = false;
        let mut next_tab = false;

        let mut toggle_two_page = false;

        ctx.input(|input| {
            if self.total_pages == 0 {
                return;
            }

            if input.modifiers.ctrl && input.raw_scroll_delta.y != 0.0 {
                let delta = input.raw_scroll_delta.y.clamp(-300.0, 300.0);
                let next = self.zoom * (delta * 0.0015).exp();
                let anchor = input.pointer.hover_pos();
                self.set_zoom(next, anchor);
                consume_wheel = true;
            }

            if input.modifiers.ctrl
                && (input.key_pressed(egui::Key::Plus) || input.key_pressed(egui::Key::Equals))
            {
                let zoom = self.zoom + 0.15;
                self.set_zoom(zoom, None);
            }
            if input.modifiers.ctrl && input.key_pressed(egui::Key::Minus) {
                let zoom = self.zoom - 0.15;
                self.set_zoom(zoom, None);
            }
            if input.modifiers.ctrl && input.key_pressed(egui::Key::Num0) {
                self.set_zoom(1.0, None);
            }

            if editing_page || editing_text {
                return;
            }

            if input.modifiers.ctrl && input.key_pressed(egui::Key::F) {
                self.find.open = true;
                self.find.focus = true;
            }

            // `Ctrl+C` llega como `Event::Copy`, no como tecla: lo traduce asÃ­
            // la capa de ventana. Con un campo de texto enfocado, no se toca.
            let copy_command = input
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::Copy));
            if copy_command && !editing_text {
                copy_selection = true;
            }

            if input.modifiers.ctrl && input.key_pressed(egui::Key::A) && !editing_text {
                select_all = true;
            }

            // PestaÃ±as: `Ctrl+W` cierra la activa y `Ctrl+Tab` pasa a la
            // siguiente. La barra visible llega en la fase 2.
            if input.modifiers.ctrl && input.key_pressed(egui::Key::W) && !editing_text {
                close_tab = true;
            }
            if input.modifiers.ctrl && input.key_pressed(egui::Key::Tab) {
                next_tab = true;
            }

            if input.key_pressed(egui::Key::I) && !input.modifiers.ctrl {
                self.sidebar_open = !self.sidebar_open;
            }
            if input.key_pressed(egui::Key::M) && !input.modifiers.ctrl {
                self.show_minimap = !self.show_minimap;
            }
            if input.key_pressed(egui::Key::D) && !input.modifiers.ctrl {
                toggle_two_page = true;
            }

            if input.key_pressed(egui::Key::Space) {
                let total = self.total_content_height(self.zoom);
                let max_offset = (total - self.viewport_height).max(0.0);
                let direction = if input.modifiers.shift { -1.0 } else { 1.0 };
                let target = (self.scroll_offset.y + direction * self.viewport_height * 0.85)
                    .clamp(0.0, max_offset);
                self.desired_scroll_offset = Some(egui::vec2(self.scroll_offset.x, target));
                self.mark_interacted();
            }

            if (input.key_pressed(egui::Key::ArrowRight) || input.key_pressed(egui::Key::PageDown))
                && self.current_page + 1 < self.total_pages
            {
                let page = self.current_page + 1;
                self.goto_page(page);
            }
            if (input.key_pressed(egui::Key::ArrowLeft) || input.key_pressed(egui::Key::PageUp))
                && self.current_page > 0
            {
                let page = self.current_page - 1;
                self.goto_page(page);
            }
            if input.key_pressed(egui::Key::Home) && self.current_page > 0 {
                self.goto_page(0);
            }
            if input.key_pressed(egui::Key::End) && self.current_page + 1 < self.total_pages {
                let page = self.total_pages - 1;
                self.goto_page(page);
            }
        });

        if select_all {
            self.select_all_text();
        }
        if copy_selection {
            self.copy_selection(ctx);
        }
        if close_tab {
            self.close_active_tab();
        } else if next_tab {
            self.next_tab();
        }

        if toggle_two_page {
            self.toggle_two_page();
        }
        if consume_wheel {
            // Evita que la rueda con Ctrl tambiÃ©n desplace el ScrollArea.
            ctx.input_mut(|input| {
                input.smooth_scroll_delta = Vec2::ZERO;
            });
        }
    }

    fn toggle_two_page(&mut self) {
        self.two_page = !self.two_page;
        let anchor_page = self.current_page;
        self.fit_current_width();
        self.desired_scroll_offset = Some(egui::vec2(0.0, self.page_top(anchor_page, self.zoom)));
        self.mark_interacted();
    }

    fn fit_current_width(&mut self) {
        let row = self.page_row(self.current_page);
        let (left, right) = self.row_pages(row);
        let Some(ls) = self.page_sizes.get(left) else {
            return;
        };
        let (base_width, gap) = if let Some(rp) = right
            && let Some(rs) = self.page_sizes.get(rp)
        {
            (ls.x + rs.x, SPREAD_GAP)
        } else {
            (ls.x, 0.0)
        };
        let available = (self.viewport_width - 80.0 - gap).max(200.0);
        let zoom = available / base_width.max(1.0);
        self.set_zoom(zoom, None);
    }

    fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        if self
            .last_fullscreen_toggle
            .is_some_and(|since| since.elapsed() < Duration::from_millis(220))
        {
            return;
        }
        self.last_fullscreen_toggle = Some(Instant::now());
        self.hud_last_active = Instant::now();

        if !self.fullscreen {
            let (outer_rect, inner_rect, maximized, monitor_size, ppp) = ctx.input(|input| {
                let vp = input.viewport();
                (
                    vp.outer_rect,
                    vp.inner_rect,
                    vp.maximized.unwrap_or(false),
                    vp.monitor_size,
                    input.pixels_per_point().max(1.0),
                )
            });

            self.saved_window = Some(SavedWindowState {
                outer_pos: (!maximized).then(|| outer_rect.map(|r| r.min)).flatten(),
                inner_size: (!maximized).then(|| inner_rect.map(|r| r.size())).flatten(),
                maximized,
            });
            self.fullscreen = true;

            // En Windows + OpenGL (WGL), `ViewportCommand::Fullscreen(true)` crea una
            // superficie sin bordes del tamaño exacto del monitor, lo que hace que el
            // driver gráfico conmute a Exclusive Fullscreen / DirectFlip y provoque un
            // parpadeo negro de pantalla. Añadiendo 1 px físico al alto permanecemos
            // en DWM Composed cubriendo el 100 % del monitor y la barra de tareas sin
            // ningún parpadeo.
            if let Some(monitor) = monitor_size
                && monitor.x > 100.0
                && monitor.y > 100.0
            {
                let origin = outer_rect.map_or(egui::Pos2::ZERO, |rect| {
                    let c = rect.center();
                    egui::pos2(
                        (c.x / monitor.x).floor() * monitor.x,
                        (c.y / monitor.y).floor() * monitor.y,
                    )
                });
                let one_physical_px = (1.0 / ppp).max(0.5);
                if maximized {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(origin));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                    monitor.x,
                    monitor.y + one_physical_px,
                )));
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            }
        } else {
            self.fullscreen = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(true));
            if let Some(saved) = self.saved_window.take() {
                if let Some(size) = saved.inner_size {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                }
                if let Some(pos) = saved.outer_pos {
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
                }
                if saved.maximized {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
                }
            }
        }
    }

    fn reader_hud_opacity(&mut self, ctx: &egui::Context, has_document: bool) -> f32 {
        if !has_document {
            return 0.0;
        }
        let page_focused =
            ctx.memory(|memory| memory.focused() == Some(egui::Id::new(PAGE_INPUT_ID)));
        let pointer_active = ctx.input(|input| {
            input.pointer.delta().length_sq() > 0.5
                || input.pointer.any_down()
                || input.pointer.hover_pos().is_some_and(|pos| {
                    pos.y >= self.canvas_rect.bottom() - 84.0 && self.canvas_rect.contains(pos)
                })
        });
        if page_focused || pointer_active || self.find.open {
            self.hud_last_active = Instant::now();
        }
        let timeout = if self.fullscreen {
            Duration::from_millis(2400)
        } else {
            Duration::from_millis(3800)
        };
        let elapsed = self.hud_last_active.elapsed();
        if elapsed < timeout {
            ctx.request_repaint_after(timeout - elapsed);
            1.0
        } else if Theme::reduce_motion() {
            0.0
        } else {
            let fade = (elapsed - timeout).as_secs_f32() / 0.25;
            if fade < 1.0 {
                ctx.request_repaint();
                (1.0 - fade).clamp(0.0, 1.0)
            } else {
                0.0
            }
        }
    }

    fn handle_toolbar_action(&mut self, ctx: &egui::Context, action: ToolbarAction) {
        match action {
            ToolbarAction::Back => {
                self.save_reading_state();
                self.screen = Screen::Library;
                self.refresh_library();
            }
            ToolbarAction::ToggleSidebar => self.sidebar_open = !self.sidebar_open,
            ToolbarAction::ToggleFind => self.toggle_find(),
            ToolbarAction::PrevPage => {
                if self.current_page > 0 {
                    let page = self.current_page - 1;
                    self.goto_page(page);
                }
            }
            ToolbarAction::NextPage => {
                if self.current_page + 1 < self.total_pages {
                    let page = self.current_page + 1;
                    self.goto_page(page);
                }
            }
            ToolbarAction::FirstPage => self.goto_page(0),
            ToolbarAction::LastPage => {
                if self.total_pages > 0 {
                    self.goto_page(self.total_pages - 1);
                }
            }
            ToolbarAction::SetPage(page) => self.goto_page(page),
            ToolbarAction::ZoomIn => {
                let zoom = self.zoom + 0.15;
                self.set_zoom(zoom, None);
            }
            ToolbarAction::ZoomOut => {
                let zoom = self.zoom - 0.15;
                self.set_zoom(zoom, None);
            }
            ToolbarAction::ResetZoom => self.set_zoom(1.0, None),
            ToolbarAction::FitWidth => {
                self.fit_current_width();
                self.desired_scroll_offset =
                    Some(egui::vec2(0.0, self.page_top(self.current_page, self.zoom)));
            }
            ToolbarAction::ChangeTheme(theme) => {
                self.page_theme = theme;
                self.config.ui.page_theme = PageTheme::from_reader(theme);
                let _ = crate::config::save(&self.config_file, &self.config);
                self.invalidate_render_cache();
            }
            ToolbarAction::ToggleFullscreen => self.toggle_fullscreen(ctx),
            ToolbarAction::ToggleTwoPage => self.toggle_two_page(),
        }
    }
}

impl WofficesApp {
    fn update_reader(&mut self, ctx: &egui::Context) {
        // Detectar movimiento/rueda/ratÃ³n para retractar la pasada nÃ­tida.
        let scroll_moved = (self.scroll_offset - self.prev_scroll_offset).length() > 0.5;
        let pointer_active = ctx.input(|input| {
            input.pointer.any_down()
                || input.smooth_scroll_delta != Vec2::ZERO
                || input.raw_scroll_delta != Vec2::ZERO
        });
        if scroll_moved || pointer_active {
            self.mark_interacted();
        }
        self.prev_scroll_offset = self.scroll_offset;

        let page_input_focused =
            ctx.memory(|memory| memory.focused() == Some(egui::Id::new(PAGE_INPUT_ID)));
        if !page_input_focused && self.total_pages > 0 {
            self.page_input = (self.current_page + 1).to_string();
        }

        self.handle_shortcuts(ctx);
        self.sync_find(ctx);

        let has_document = self.total_pages > 0;
        self.tick_reading_stats(ctx, has_document);
        let doc_name = self
            .current_path
            .as_ref()
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .map(str::to_string);

        if !self.fullscreen {
            let action = egui::TopBottomPanel::top("top_toolbar")
                .frame(
                    egui::Frame::none()
                        .fill(Theme::bg_surface())
                        .inner_margin(egui::Margin::symmetric(14.0, 8.0)),
                )
                .show(ctx, |ui| {
                    woffices_ui::bottom_rule(ui, egui::vec2(14.0, 8.0));
                    render_toolbar(
                        ui,
                        has_document,
                        doc_name.as_deref(),
                        self.current_page,
                        self.total_pages,
                        self.page_theme,
                        self.sidebar_open,
                        self.find.open,
                        self.fullscreen,
                    )
                })
                .inner;

            if let Some(action) = action {
                self.handle_toolbar_action(ctx, action);
            }
        }

        // Barra de pestaÃ±as, debajo de la barra del lector.
        if !self.fullscreen && has_document && !self.tabs.is_empty() {
            let tab_action = egui::TopBottomPanel::top("reader_tabs")
                .frame(
                    egui::Frame::none()
                        .fill(Theme::bg_surface())
                        .inner_margin(egui::Margin::symmetric(14.0, 4.0)),
                )
                .show(ctx, |ui| {
                    woffices_ui::bottom_rule(ui, egui::vec2(14.0, 4.0));
                    let entries: Vec<(String, String)> = self
                        .tabs
                        .items()
                        .iter()
                        .map(|tab| (tab.title(), tab.path.display().to_string()))
                        .collect();
                    let views: Vec<TabView<'_>> = entries
                        .iter()
                        .map(|(title, path)| TabView {
                            title: title.as_str(),
                            path: path.as_str(),
                        })
                        .collect();

                    let mut recent_docs: Vec<&LibraryDocument> = self
                        .all_documents
                        .iter()
                        .filter(|doc| {
                            !self.tabs.items().iter().any(|tab| {
                                tab.path
                                    .display()
                                    .to_string()
                                    .eq_ignore_ascii_case(&doc.path)
                            })
                        })
                        .collect();
                    recent_docs.sort_by(|a, b| {
                        b.last_opened_at
                            .is_some()
                            .cmp(&a.last_opened_at.is_some())
                            .then_with(|| b.last_opened_at.cmp(&a.last_opened_at))
                            .then_with(|| b.added_at.cmp(&a.added_at))
                    });
                    let recent_entries: Vec<(String, String)> = recent_docs
                        .iter()
                        .take(5)
                        .map(|doc| (doc.title.clone(), doc.path.clone()))
                        .collect();
                    let recents: Vec<RecentTabItem<'_>> = recent_entries
                        .iter()
                        .map(|(title, path)| RecentTabItem {
                            title: title.as_str(),
                            path: path.as_str(),
                        })
                        .collect();

                    render_tabs(ui, &views, self.tabs.active_index(), &recents)
                })
                .inner;

            match tab_action {
                Some(TabAction::Select(index)) => self.switch_to_tab(index),
                Some(TabAction::Close(index)) => self.close_tab_at(index),
                Some(TabAction::OpenFile) => self.open_in_new_tab_dialog(),
                Some(TabAction::OpenRecent(index)) => {
                    let mut recent_docs: Vec<&LibraryDocument> = self
                        .all_documents
                        .iter()
                        .filter(|doc| {
                            !self.tabs.items().iter().any(|tab| {
                                tab.path
                                    .display()
                                    .to_string()
                                    .eq_ignore_ascii_case(&doc.path)
                            })
                        })
                        .collect();
                    recent_docs.sort_by(|a, b| {
                        b.last_opened_at
                            .is_some()
                            .cmp(&a.last_opened_at.is_some())
                            .then_with(|| b.last_opened_at.cmp(&a.last_opened_at))
                            .then_with(|| b.added_at.cmp(&a.added_at))
                    });
                    if let Some(doc) = recent_docs.get(index) {
                        let path = doc.path.clone();
                        self.open_in_new_tab(path);
                    }
                }
                Some(TabAction::GoLibrary) => {
                    self.leave_screen();
                }
                None => {}
            }
        }

        if has_document && self.sidebar_open {
            egui::SidePanel::right("reader_outline")
                .resizable(false)
                .exact_width(236.0)
                .frame(
                    egui::Frame::none()
                        .fill(Theme::bg_surface())
                        .inner_margin(egui::Margin::symmetric(12.0, 10.0)),
                )
                .show(ctx, |ui| {
                    woffices_ui::left_rule(ui, egui::vec2(12.0, 10.0));
                    match render_outline_panel(
                        ui,
                        &mut self.outline_state,
                        &self.outline,
                        self.total_pages,
                        self.current_page,
                        &self.page_views,
                    ) {
                        Some(OutlineAction::SelectPage(selected)) => self.goto_page(selected),
                        Some(OutlineAction::Close) => self.sidebar_open = false,
                        None => {}
                    }
                });
        }

        // HiDPI: si cambia la escala (otro monitor o ajuste de Windows), se
        // vuelve a renderizar a resolución nativa para evitar texto borroso.
        let ppp = ctx.pixels_per_point();
        if (ppp - self.pixels_per_point).abs() > 0.01 {
            self.pixels_per_point = ppp;
            self.invalidate_render_cache();
        }

        if let Some(deadline) = self.zoom_settle_deadline {
            let now = Instant::now();
            if now >= deadline {
                self.zoom_settle_deadline = None;
                self.invalidate_render_cache();
            } else {
                ctx.request_repaint_after(deadline.saturating_duration_since(now));
            }
        }

        // Calcular visibilidad con el viewport de la Ãºltima frame; se corrige abajo.
        self.request_visible_pages();
        self.pump_text_requests();

        let scroll_to = self.desired_scroll_offset.take();
        if scroll_to.is_some() {
            self.wheel_target = None;
            self.scroll_velocity = 0.0;
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(Theme::bg_reader()))
            .show(ctx, |ui| {
                // Se vuelve a mirar: una acciÃ³n de esta misma frame (cambiar o
                // cerrar una pestaÃ±a) puede haber dejado el documento a cero.
                if self.total_pages > 0 {
                    let over_canvas = ui.rect_contains_pointer(ui.max_rect())
                        && !self.palette.open
                        && !self.show_shortcuts;
                    if over_canvas {
                        let (ctrl, raw) =
                            ctx.input(|input| (input.modifiers.ctrl, input.raw_scroll_delta));
                        ctx.input_mut(|input| {
                            input.smooth_scroll_delta = Vec2::ZERO;
                        });
                        if ctrl {
                            self.wheel_target = None;
                        } else if raw != Vec2::ZERO && scroll_to.is_none() {
                            let base = self.wheel_target.unwrap_or(self.scroll_offset);
                            let max_lead = (self.viewport_height * 0.9).max(400.0);
                            let raw_target = base - raw;
                            let bounded = egui::vec2(
                                raw_target.x.clamp(
                                    self.scroll_offset.x - max_lead,
                                    self.scroll_offset.x + max_lead,
                                ),
                                raw_target.y.clamp(
                                    self.scroll_offset.y - max_lead,
                                    self.scroll_offset.y + max_lead,
                                ),
                            );
                            let target = self.clamp_scroll_offset(bounded);
                            self.wheel_target = Some(target);
                            self.mark_interacted();
                        }
                    }
                    let animated = self.step_wheel_scroll(ctx);
                    let target_scroll = scroll_to.or(animated);
                    let output: CanvasOutput = render_canvas(
                        ui,
                        &self.page_sizes,
                        self.zoom,
                        &self.page_views,
                        &self.page_texts,
                        self.selection,
                        self.current_page,
                        self.total_pages,
                        self.page_theme,
                        self.two_page,
                        target_scroll,
                        &self.find_hits,
                        (self.find.open && !self.find_hits.is_empty()).then_some(self.find.active),
                        target_scroll.unwrap_or(self.scroll_offset),
                        egui::vec2(self.viewport_width, self.viewport_height),
                        self.scroll_velocity,
                    );
                    self.scroll_offset = output.scroll_offset;
                    self.viewport_height = output.viewport_height;
                    self.viewport_width = output.viewport_width;
                    self.canvas_rect = ui.max_rect();
                    if let Some(drag) = output.text_drag {
                        self.handle_text_drag(drag);
                    }
                    if let Some(click) = output.text_click {
                        self.handle_text_click(click);
                    }
                    if let Some(pos) = output.context_menu {
                        self.context_menu = Some(pos);
                    }
                    // Con el puntero en el borde, el documento se desplaza solo
                    // mientras se arrastra: asÃ­ se selecciona mÃ¡s texto sin
                    // soltar el botÃ³n.
                    if let Some(delta) = output.auto_scroll {
                        let total = self.total_content_height(self.zoom);
                        let max_offset = (total - self.viewport_height).max(0.0);
                        let next = (self.scroll_offset.y + delta).clamp(0.0, max_offset);
                        if (next - self.scroll_offset.y).abs() > 0.01 {
                            self.desired_scroll_offset =
                                Some(egui::vec2(self.scroll_offset.x, next));
                            ctx.request_repaint();
                        }
                    }
                } else if render_empty_state(ui) {
                    self.open_file_dialog();
                }
            });

        if self.find.open {
            match render_find_bar(ctx, self.canvas_rect, &mut self.find) {
                Some(FindAction::Close) => self.find.close(),
                Some(FindAction::Next) => self.step_find(1),
                Some(FindAction::Previous) => self.step_find(-1),
                None => {}
            }
        }

        let hud_opacity = self.reader_hud_opacity(ctx, has_document);
        if let Some(hud_action) = render_reader_hud(
            ctx,
            self.canvas_rect,
            has_document,
            self.is_loading,
            self.init_error.as_deref().or(self.error_message.as_deref()),
            self.current_page,
            self.total_pages,
            self.zoom,
            self.two_page,
            &mut self.page_input,
            hud_opacity,
        ) {
            self.handle_toolbar_action(ctx, hud_action);
        }

        self.render_context_menu(ctx);
        self.render_toast(ctx);
        self.render_minimap(ctx);

        // En modo continuo el indicador sigue a la hoja que encabeza el viewport.
        if has_document && scroll_to.is_none() {
            let mut visible_page = self.current_page;
            let mut y = CANVAS_TOP_MARGIN;
            for row in 0..self.row_count() {
                let height = self.row_size(row, self.zoom).y;
                if y + height > self.scroll_offset.y + 4.0 {
                    visible_page = self.row_pages(row).0;
                    break;
                }
                y += height + PAGE_GAP;
            }
            if visible_page != self.current_page {
                self.current_page = visible_page;
            }
        }

        if self.default_zoom_pending && has_document {
            self.apply_default_zoom();
        }
    }

    fn update_library(&mut self, ctx: &egui::Context) {
        self.handle_library_shortcuts(ctx);
        self.probe_unresolved();

        if self.document_filter() != self.active_filter {
            self.refresh_visible();
        }

        self.request_missing_thumbnails(true);
        let thumb_ids = self.thumbnail_ids();

        let continue_title = self.tabs.active().map(|tab| tab.title());
        let continue_reading = continue_title.as_deref();

        match render_library(
            ctx,
            &mut self.library_view,
            &self.visible,
            &self.counts,
            self.worker == Worker::Importing,
            &thumb_ids,
            continue_reading,
        ) {
            Some(LibraryAction::Open(id)) => self.open_document_by_id(&id),
            Some(LibraryAction::OpenInNewTab(id)) => self.open_document_in_new_tab(&id),
            Some(LibraryAction::Import) => self.import_folder(),
            Some(LibraryAction::ToggleFavorite(id)) => self.toggle_favorite(&id),
            Some(LibraryAction::Reveal(id)) => self.reveal_document(&id),
            Some(LibraryAction::SetTags(id, tags)) => self.set_tags(&id, tags),
            Some(LibraryAction::ToggleUiTheme) => self.toggle_ui_theme(ctx),
            Some(LibraryAction::OpenSettings) => self.open_settings(),
            Some(LibraryAction::ContinueReading) => self.continue_reading(),
            None => {}
        }

        self.render_library_notice(ctx);
    }

    fn update_search(&mut self, ctx: &egui::Context) {
        if self.focus_search {
            ctx.memory_mut(|memory| memory.request_focus(egui::Id::new(SEARCH_INPUT_ID)));
            self.focus_search = false;
        }
        self.refresh_search();
        self.request_missing_thumbnails(false);
        let thumb_ids = self.thumbnail_ids();

        if let Some(action) = render_search(
            ctx,
            &mut self.search_view,
            &self.search_results,
            self.counts.all,
            &thumb_ids,
        ) {
            // Las capas abiertas tienen prioridad: Â«EnterÂ» no abre un documento
            // detrÃ¡s de la paleta.
            if self.palette.open || self.show_shortcuts {
                return;
            }
            match action {
                SearchAction::Open(id) => self.open_document_by_id(&id),
                SearchAction::OpenAtPage(id, page) => {
                    self.open_document_by_id(&id);
                    self.goto_page(page as usize);
                }
                SearchAction::ToggleFavorite(id) => self.toggle_favorite(&id),
                SearchAction::Reveal(id) => self.reveal_document(&id),
                SearchAction::Back => self.screen = Screen::Library,
            }
        }

        self.render_library_notice(ctx);
    }

    fn update_settings(&mut self, ctx: &egui::Context) {
        let action = render_settings(
            ctx,
            &mut self.settings,
            &mut self.settings_model,
            &self.counts,
        );
        // Aplica la preferencia al instante para que el usuario vea el efecto.
        woffices_ui::Theme::set_reduce_motion(self.settings_model.reduce_motion);
        if let Some(action) = action {
            match action {
                SettingsAction::Back => {
                    self.flush_settings();
                    self.screen = Screen::Library;
                }
                SettingsAction::AddRoot => {
                    if let Some(folder) = rfd::FileDialog::new()
                        .set_title("AÃ±adir carpeta a la biblioteca")
                        .pick_folder()
                    {
                        let path = folder.display().to_string();
                        if !self
                            .settings_model
                            .roots
                            .iter()
                            .any(|root| root.eq_ignore_ascii_case(&path))
                        {
                            self.settings_model.roots.push(path);
                        }
                    }
                }
                SettingsAction::Reconcile => self.start_reconcile(),
                SettingsAction::OpenDataFolder => {
                    self.settings.notice = crate::platform::open_folder(&self.data_dir).err();
                }
                SettingsAction::ShowShortcuts => self.show_shortcuts = true,
                SettingsAction::ResetStats => {
                    if let Some(catalog) = self.catalog.as_ref() {
                        match catalog.reset_reading_stats() {
                            Ok(()) => {
                                self.reading_session.mark_flushed();
                                self.refresh_library();
                                self.settings.notice = None;
                            }
                            Err(error) => self.settings.notice = Some(error.to_string()),
                        }
                    }
                }
            }
        }

        if self.settings_model != self.settings_applied {
            let now = Instant::now();
            let since = *self.settings_changed_at.get_or_insert(now);
            if since.elapsed() >= SETTINGS_DEBOUNCE {
                self.save_settings();
            }
        } else {
            self.settings_changed_at = None;
        }
    }

    fn update_onboarding(&mut self, ctx: &egui::Context) {
        if self.onboarding.folders.is_empty() && self.onboarding.step == OnboardingStep::Folders {
            self.onboarding.folders = suggested_folders();
        }

        let Some(action) = render_onboarding(ctx, &mut self.onboarding) else {
            return;
        };
        match action {
            OnboardingAction::Toggle(index) => {
                if let Some(folder) = self.onboarding.folders.get_mut(index) {
                    folder.selected = !folder.selected;
                }
            }
            OnboardingAction::AddFolder => {
                if let Some(folder) = rfd::FileDialog::new()
                    .set_title("AÃ±adir carpeta a la biblioteca")
                    .pick_folder()
                {
                    let path = folder.display().to_string();
                    if !self
                        .onboarding
                        .folders
                        .iter()
                        .any(|candidate| candidate.path.eq_ignore_ascii_case(&path))
                    {
                        let label = folder
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or(&path)
                            .to_owned();
                        self.onboarding.folders.push(OnboardingFolder {
                            label,
                            path,
                            selected: true,
                        });
                    }
                }
            }
            OnboardingAction::Scan => self.start_onboarding_scan(),
            OnboardingAction::Skip | OnboardingAction::Enter => self.screen = Screen::Library,
            OnboardingAction::Restart => {
                self.onboarding.step = OnboardingStep::Folders;
                self.onboarding.error = None;
            }
        }
    }

    /// Persiste las raÃ­ces elegidas y lanza la primera indexaciÃ³n.
    fn start_onboarding_scan(&mut self) {
        let folders: Vec<PathBuf> = self
            .onboarding
            .folders
            .iter()
            .filter(|folder| folder.selected)
            .map(|folder| PathBuf::from(&folder.path))
            .collect();
        if folders.is_empty() {
            self.onboarding.error = Some("Elige al menos una carpeta para indexar.".to_owned());
            return;
        }
        if self.worker != Worker::Idle {
            self.onboarding.error =
                Some("Hay otra tarea en curso. Espera a que termine.".to_owned());
            return;
        }

        self.config.library.roots.clone_from(&folders);
        if let Err(error) = crate::config::save(&self.config_file, &self.config) {
            self.onboarding.error = Some(error);
            return;
        }
        self.apply_config_live();
        self.onboarding.step = OnboardingStep::Indexing;
        self.onboarding.scanning = true;
        self.onboarding.error = None;
        self.start_import_folders(folders);
    }

    /// Atajos globales: no pisan la paleta ni el diÃ¡logo de atajos.
    fn handle_global_shortcuts(&mut self, ctx: &egui::Context) {
        if self.palette.open || self.show_shortcuts {
            return;
        }

        let mut open_palette = false;
        let mut open_search = false;
        let mut open_settings = false;
        let mut import_folder = false;
        let mut reconcile = false;
        let mut shortcuts = false;
        let mut toggle_fullscreen = false;
        let mut leave = false;
        let mut close_find = false;

        ctx.input(|input| {
            if input.modifiers.ctrl && input.key_pressed(egui::Key::K) {
                open_palette = true;
            }
            // En el lector, `Ctrl F` busca dentro del documento.
            if input.modifiers.ctrl
                && input.key_pressed(egui::Key::F)
                && self.screen != Screen::Reader
            {
                open_search = true;
            }
            if input.modifiers.ctrl && input.key_pressed(egui::Key::Comma) {
                open_settings = true;
            }
            if input.key_pressed(egui::Key::F1) {
                shortcuts = true;
            }
            if input.key_pressed(egui::Key::F5) {
                reconcile = true;
            }
            let f11_pressed = input.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Key {
                        key: egui::Key::F11,
                        pressed: true,
                        repeat: false,
                        ..
                    }
                )
            });
            let esc_pressed = input.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Key {
                        key: egui::Key::Escape,
                        pressed: true,
                        repeat: false,
                        ..
                    }
                )
            });

            if f11_pressed {
                toggle_fullscreen = true;
            }
            // `Ctrl O` abre un PDF suelto fuera de la biblioteca; dentro, el
            // atajo importa una carpeta y lo atiende la propia biblioteca.
            if input.modifiers.ctrl
                && input.key_pressed(egui::Key::O)
                && self.screen != Screen::Library
            {
                import_folder = true;
            }
            // `Esc` cierra primero la bÃºsqueda del documento, luego pantalla completa.
            if esc_pressed && self.screen == Screen::Reader && self.find.open {
                close_find = true;
            } else if esc_pressed && self.fullscreen {
                toggle_fullscreen = true;
            } else if esc_pressed && self.screen != Screen::Library {
                leave = true;
            }
        });

        if open_palette {
            self.palette.open = true;
            self.palette.query.clear();
            self.palette.active = 0;
            ctx.memory_mut(|memory| memory.request_focus(egui::Id::new(PALETTE_INPUT_ID)));
        }
        if open_search {
            self.go_to(Screen::Search);
            self.focus_search = true;
        }
        if open_settings {
            self.open_settings();
        }
        if shortcuts {
            self.show_shortcuts = true;
        }
        if toggle_fullscreen {
            self.toggle_fullscreen(ctx);
        }
        if import_folder {
            self.open_file_dialog();
        }
        if reconcile {
            self.start_reconcile();
        }
        if close_find {
            self.find.close();
            // El foco vuelve al documento para que las flechas sigan pasando pÃ¡ginas.
            ctx.memory_mut(|memory| memory.surrender_focus(egui::Id::new(FIND_INPUT_ID)));
        }
        if leave {
            self.leave_screen();
        }
    }

    fn render_layers(&mut self, ctx: &egui::Context) {
        let palette_ctx = PaletteContext {
            in_reader: self.screen == Screen::Reader && self.total_pages > 0,
            total_pages: self.total_pages,
            fullscreen: self.fullscreen,
        };
        if let Some(action) =
            render_palette(ctx, &mut self.palette, &self.all_documents, palette_ctx)
        {
            self.handle_palette_action(ctx, action);
        }
        render_shortcuts_dialog(ctx, &mut self.show_shortcuts);

        let hovering_files = ctx.input(|input| !input.raw.hovered_files.is_empty());
        if hovering_files {
            let screen = ctx.screen_rect();
            egui::Area::new(egui::Id::new("global_drop_overlay"))
                .order(egui::Order::Foreground)
                .fixed_pos(screen.min)
                .interactable(false)
                .show(ctx, |ui| {
                    let painter = ui.painter();
                    painter.rect_filled(
                        screen,
                        egui::Rounding::ZERO,
                        egui::Color32::from_black_alpha(120),
                    );
                    let box_rect =
                        egui::Rect::from_center_size(screen.center(), egui::vec2(340.0, 148.0));
                    painter.rect(
                        box_rect,
                        egui::Rounding::same(woffices_ui::theme::RADIUS_PANEL),
                        Theme::bg_card(),
                        egui::Stroke::new(2.0_f32, Theme::accent()),
                    );
                    painter.text(
                        egui::pos2(box_rect.center().x, box_rect.center().y - 22.0),
                        egui::Align2::CENTER_CENTER,
                        woffices_ui::icons::FOLDER_PLUS,
                        egui::FontId::proportional(28.0),
                        Theme::accent_text(),
                    );
                    painter.text(
                        egui::pos2(box_rect.center().x, box_rect.center().y + 16.0),
                        egui::Align2::CENTER_CENTER,
                        "Suelta archivos o carpetas PDF aquí",
                        egui::FontId::proportional(14.5),
                        Theme::text_primary(),
                    );
                });
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .filter_map(|file| file.path.clone())
                .collect()
        });
        if dropped.is_empty() {
            return;
        }
        let mut folders = Vec::new();
        let mut pdfs = Vec::new();
        for path in dropped {
            if path.is_dir() {
                folders.push(path);
            } else if path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
            {
                pdfs.push(path);
            }
        }
        let had_folders = !folders.is_empty();
        if had_folders {
            self.start_import_folders(folders);
        }
        if let Some(first_pdf) = pdfs.first() {
            if self.screen == Screen::Reader {
                for pdf in pdfs {
                    self.open_in_new_tab(pdf);
                }
            } else {
                self.open_file(first_pdf);
            }
        } else if !had_folders {
            let msg = "El archivo soltado no es un PDF (.pdf) ni una carpeta.".to_owned();
            if self.screen == Screen::Reader {
                self.error_message = Some(msg);
            } else {
                self.library_error = Some(msg);
            }
        }
    }

    fn render_library_notice(&mut self, ctx: &egui::Context) {
        let error = self
            .library_error
            .as_deref()
            .or(self.catalog_error.as_deref());
        let warning = self.config_warnings.as_deref();
        let status = self.import_status.as_deref();

        // Auto-oculta los avisos informativos tras 4 segundos.
        if error.is_none()
            && warning.is_none()
            && let Some(msg) = status
        {
            let notice_id = egui::Id::new("library_notice_timer");
            let now = std::time::Instant::now();
            let expired = ctx.data_mut(|data| {
                let entry = data.get_temp_mut_or_insert_with(notice_id, || (msg.to_owned(), now));
                if entry.0 != msg {
                    *entry = (msg.to_owned(), now);
                }
                entry.1.elapsed() >= std::time::Duration::from_secs(4)
            });
            if expired {
                self.import_status = None;
                return;
            }
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }

        let error = self
            .library_error
            .as_deref()
            .or(self.catalog_error.as_deref());
        let status = self.import_status.as_deref();
        let Some(message) = error.or(status).or(warning) else {
            return;
        };
        let color = if error.is_some() {
            Theme::danger()
        } else if warning.is_some() && status.is_none() {
            Theme::warning()
        } else {
            Theme::text_secondary()
        };

        let mut dismiss = false;
        let fade = ctx.animate_bool_with_time(egui::Id::new("library_notice_visible"), true, 0.18);
        egui::Area::new(egui::Id::new("library_notice"))
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-16.0, -44.0))
            .show(ctx, |ui| {
                ui.set_opacity(fade);
                let resp = egui::Frame::none()
                    .fill(Theme::bg_card())
                    .stroke(egui::Stroke::new(1.0_f32, Theme::border_card()))
                    .rounding(egui::Rounding::same(7.0))
                    .inner_margin(egui::Margin::symmetric(12.0, 8.0))
                    .show(ui, |ui| {
                        ui.label(egui::RichText::new(message).size(11.0).color(color));
                    })
                    .response;
                if resp.interact(egui::Sense::click()).clicked() {
                    dismiss = true;
                }
            });

        if dismiss {
            self.import_status = None;
            self.library_error = None;
            self.config_warnings = None;
        }
    }
}

impl eframe::App for WofficesApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|input| input.viewport().close_requested()) {
            self.shutting_down = true;
            self.flush_settings();
            self.save_reading_state();
            self.remember_position();
            self.persist_tabs();
        }

        self.drain_responses(ctx);
        self.upload_pending_bands(ctx);
        self.drain_import_events();
        self.tick_reconcile();
        self.handle_global_shortcuts(ctx);
        self.handle_dropped_files(ctx);

        match self.screen {
            Screen::Reader => self.update_reader(ctx),
            Screen::Search => self.update_search(ctx),
            Screen::Settings => self.update_settings(ctx),
            Screen::Onboarding => self.update_onboarding(ctx),
            Screen::Library => self.update_library(ctx),
        }

        self.render_layers(ctx);
    }
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    /// Directorio temporal con limpieza RAII, sin dependencias externas.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or(0);
            let path =
                std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
            std::fs::create_dir_all(&path).expect("Should create temp dir");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn restores_a_saved_position_within_the_document() {
        assert_eq!(clamp_position(5, 1.25, 900.0, 10), Some((5, 1.25, 900.0)));
        // PÃ¡gina y zoom fuera de rango se recortan, no rompen el lector.
        assert_eq!(clamp_position(42, 9.0, -3.0, 10), Some((9, 4.0, 0.0)));
        // Un zoom no finito vuelve al 100 %.
        assert_eq!(clamp_position(0, f32::NAN, 10.0, 10), Some((0, 1.0, 10.0)));
        // Sin pÃ¡ginas no hay nada que restaurar.
        assert_eq!(clamp_position(0, 1.0, 0.0, 0), None);
    }

    #[test]
    fn library_shortcuts_follow_the_prototype() {
        let plain = egui::Modifiers::NONE;
        assert_eq!(
            library_shortcut(egui::Key::Enter, plain, false),
            Some(LibraryShortcut::OpenSelected)
        );
        assert_eq!(
            library_shortcut(egui::Key::Escape, plain, false),
            Some(LibraryShortcut::CloseDetails)
        );
        assert_eq!(
            library_shortcut(egui::Key::Space, plain, false),
            Some(LibraryShortcut::ShowDetails)
        );
        assert_eq!(
            library_shortcut(egui::Key::Num1, egui::Modifiers::CTRL, false),
            Some(LibraryShortcut::Grid)
        );
        assert_eq!(
            library_shortcut(egui::Key::Num2, egui::Modifiers::CTRL, false),
            Some(LibraryShortcut::List)
        );
        // Mientras se escribe, Â«EnterÂ» y Â«EscÂ» son del campo de texto.
        assert_eq!(library_shortcut(egui::Key::Enter, plain, true), None);
        assert_eq!(library_shortcut(egui::Key::Escape, plain, true), None);
        // Las combinaciones con Â«CtrlÂ» siguen activas con el foco en el campo.
        assert_eq!(
            library_shortcut(egui::Key::O, egui::Modifiers::CTRL, true),
            Some(LibraryShortcut::Import)
        );
    }

    #[test]
    fn plans_and_applies_a_folder_import() {
        let temp = TempDir::new("woffices-app-import");
        let source = temp.path().join("source");
        std::fs::create_dir_all(&source).expect("Should create source dir");

        std::fs::write(source.join("a.pdf"), b"%PDF-1.4 first").expect("Should write a.pdf");
        std::fs::write(source.join("b.pdf"), b"%PDF-1.4 first").expect("Should write b.pdf");
        std::fs::write(source.join("notes.txt"), b"ignore me").expect("Should write notes.txt");

        let catalog =
            CatalogStore::open(temp.path().join("catalog.redb")).expect("Should open catalog");

        let first = import_into(&catalog, &source).expect("First import should succeed");
        assert_eq!(first.added, 1);
        assert_eq!(first.duplicates, 1);
        assert_eq!(first.unchanged, 0);

        let second = import_into(&catalog, &source).expect("Second import should succeed");
        assert_eq!(second.added, 0);
        assert_eq!(second.duplicates, 1);
        assert_eq!(second.unchanged, 1);

        // Se modifica el documento primario, sea cual sea el orden del escaneo.
        let records = catalog.list_documents().expect("Should list documents");
        assert_eq!(records.len(), 1);
        let primary = PathBuf::from(&records[0].path);
        std::fs::write(&primary, b"%PDF-1.4 second").expect("Should update primary");

        let third = import_into(&catalog, &source).expect("Third import should succeed");
        assert_eq!(third.updated, 1);
        assert_eq!(third.duplicates, 1);
        assert_eq!(third.unchanged, 0);

        let records = catalog.list_documents().expect("Should list documents");
        assert_eq!(records.len(), 1);
    }

    #[test]
    fn reconciliation_marks_missing_and_reattaches_a_moved_file() {
        let temp = TempDir::new("woffices-app-reconcile");
        let source = temp.path().join("source");
        std::fs::create_dir_all(&source).expect("Should create source dir");
        std::fs::write(source.join("a.pdf"), b"%PDF-1.4 a").expect("Should write a.pdf");
        std::fs::write(source.join("b.pdf"), b"%PDF-1.4 b").expect("Should write b.pdf");

        let catalog =
            CatalogStore::open(temp.path().join("catalog.redb")).expect("Should open catalog");
        import_into(&catalog, &source).expect("Import should succeed");

        let roots = [source.clone()];
        let options = ScanOptions::default();
        let quiet = reconcile_into(&catalog, &roots, &options).expect("Reconcile should succeed");
        assert_eq!((quiet.missing, quiet.moved, quiet.stale), (0, 0, 0));

        // Un archivo se borra y el otro se mueve a una subcarpeta.
        std::fs::remove_file(source.join("a.pdf")).expect("Should delete a.pdf");
        let moved = source.join("sub");
        std::fs::create_dir_all(&moved).expect("Should create sub dir");
        std::fs::rename(source.join("b.pdf"), moved.join("b-renombrado.pdf"))
            .expect("Should move b.pdf");

        let summary = reconcile_into(&catalog, &roots, &options).expect("Reconcile should succeed");
        assert_eq!(summary.missing, 1);
        assert_eq!(summary.moved, 1);

        let records = catalog.list_documents().expect("Should list documents");
        assert_eq!(records.len(), 2, "la reconciliaciÃ³n no crea fichas");
        let missing = records
            .iter()
            .find(|record| record.title == "a")
            .expect("Should keep a.pdf");
        assert_eq!(missing.status, DocumentStatus::Missing);

        let reattached = records
            .iter()
            .find(|record| record.title == "b")
            .expect("Should keep b.pdf");
        assert!(
            reattached.path.ends_with("b-renombrado.pdf"),
            "{}",
            reattached.path
        );
        assert!(!reattached.path.contains(r"\\?\"), "{}", reattached.path);
        assert_ne!(reattached.status, DocumentStatus::Missing);

        // Una segunda pasada no repite avisos.
        let again = reconcile_into(&catalog, &roots, &options).expect("Reconcile should succeed");
        assert_eq!((again.missing, again.moved, again.stale), (0, 0, 0));
    }

    #[test]
    fn reconciliation_imports_new_files_and_content_changes() {
        let temp = TempDir::new("woffices-app-reconcile-import");
        let source = temp.path().join("source");
        std::fs::create_dir_all(&source).expect("Should create source dir");
        let catalog =
            CatalogStore::open(temp.path().join("catalog.redb")).expect("Should open catalog");
        let roots = [source.clone()];
        let options = ScanOptions::default();

        // Una raÃ­z configurada sobre un catÃ¡logo vacÃ­o debe indexar sus PDF.
        std::fs::write(source.join("nuevo.pdf"), b"%PDF-1.4 nuevo")
            .expect("Should write nuevo.pdf");
        let first = reconcile_into(&catalog, &roots, &options).expect("Reconcile should succeed");
        assert_eq!(first.added, 1);
        assert_eq!(first.updated, 0);
        let records = catalog.list_documents().expect("Should list documents");
        assert_eq!(records.len(), 1);

        let quiet = reconcile_into(&catalog, &roots, &options).expect("Reconcile should succeed");
        assert_eq!((quiet.added, quiet.updated), (0, 0));

        // Un cambio de contenido deja la ficha pendiente de releer.
        std::fs::write(source.join("nuevo.pdf"), b"%PDF-1.4 cambiado").expect("Should update");
        let changed = reconcile_into(&catalog, &roots, &options).expect("Reconcile should succeed");
        assert_eq!(changed.updated, 1);
        let records = catalog.list_documents().expect("Should list documents");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].status, DocumentStatus::Pending);
    }
}
