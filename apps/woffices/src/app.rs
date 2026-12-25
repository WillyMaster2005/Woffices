use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use eframe::egui::{self, Vec2};
use woffices_core::{
    DocumentFilter, DocumentId, DocumentMetadata, DocumentScope, DocumentStatus, EditDraft,
    EditOperation, EditableTextBlock, OutlineItem, PageObjects, PageText, PdfColor, PdfFontFamily,
    PdfRect, PdfTextAlign, RasterImage, ReaderTheme, RenderQuality, TextBoxEdit, TextHit,
    TextPoint, TextSelection, group_page_text_blocks,
};
use woffices_import::{
    DEFAULT_WATCH_DEBOUNCE, FolderWatcher, ImportAction, KnownDocument, ReconcileAction,
    ScanOptions, canonical_path, document_id_for_hash, plan_import, plan_reconcile, scan_pdf_files,
};
use woffices_pdf::{PdfEngine, RenderRequest, RenderResponse, spawn_render_worker};
use woffices_search::{IsFilter, ParsedQuery, SearchIndex, parse_query};
use woffices_store::{
    CatalogStore, DocumentRecord, ReadingStateRecord, StoreError, TextStore, decode_backup_json,
    encode_backup_json,
};

use crate::config::{
    Accent, Config, Density, Language, LoadedConfig, PageTheme, StartView, UiTheme, ZoomMode,
};
use crate::editor::{
    ActiveTextBox, DraftStore, EditSaveEvent, EditTextDraft, EditorTool, OverlayDrag,
    PendingOverwrite, PendingPageOpDialog, PreviewEvent, PreviewIssueKind, PreviewStatus,
    PreviewWorker, ReplaceMode, StickyNoteDraft, TextBoxDefaults, align_galley_rows, edit_op_page,
    spawn_page_operation, spawn_save_copy, spawn_save_overwrite, textbox_from_detected_block,
    textbox_only_height_changed, transform_edit_operation_with_handle,
};
use crate::paths::Paths;
use crate::stats::{ReadingSession, summarize_stats};
use crate::tabs::{Tab, TabPosition, Tabs};
use woffices_ui::messages;
use woffices_ui::reader::{
    CANVAS_BOTTOM_MARGIN, CANVAS_TOP_MARGIN, CanvasOutput, FIND_INPUT_ID, FindAction, FindState,
    OMEGA_NAV, ObjectDrag, OutlineAction, OutlineState, OutlineTab, PAGE_GAP, PAGE_INPUT_ID,
    PageBand, PageView, ReaderDocMeta, RecentTabItem, RowLayout, SPREAD_GAP, ScrollSpring,
    TabAction, TabView, TextClick, TextClickKind, TextDrag, ToolbarAction, WheelInput,
    box_handle_at, edit_operation_screen_rect, edit_resize_handle_rect, render_canvas,
    render_find_bar, render_outline_panel_with_actions, render_reader_hud, render_tabs,
    render_toolbar,
};
use woffices_ui::{
    DensityPreference, LanguagePreference, LibraryAction, LibraryCounts, LibraryDocument,
    LibraryMode, LibraryView, OnboardingAction, OnboardingFolder, OnboardingState, OnboardingStats,
    OnboardingStep, PALETTE_INPUT_ID, PaletteAction, PaletteContext, PaletteState, SEARCH_INPUT_ID,
    SearchAction, SearchResultItem, SearchScope, SearchView, SettingsAction, SettingsModel,
    SettingsSection, SettingsState, StartViewPreference, Theme, UiThemePreference, ZoomPreference,
    record_search_history, render_library, render_onboarding, render_palette, render_search,
    render_settings, render_shortcuts_dialog,
};

/// Presupuesto de píxeles en caché (4 bytes por píxel: ~192 MB en GPU).
///
/// Se cuentan los píxeles y no las páginas porque una hoja nítida con zoom alto
/// ocupa mucho más que una vista previa.
const CACHE_PIXEL_BUDGET: usize = 32_000_000;
/// Páginas que se conservan siempre alrededor de la vista, aunque el
/// presupuesto ya esté agotado.
const MIN_CACHED_PAGES: usize = 4;
/// Espera antes de sustituir la pasada rápida por la nítida.
const SHARP_DELAY: Duration = Duration::from_millis(160);
/// Espera antes de buscar en el documento: escribir rápido no lanza una
/// búsqueda por tecla, y en documentos largas cada una recorre todas las hojas.
const FIND_DEBOUNCE: Duration = Duration::from_millis(220);
/// Los ajustes se guardan cuando el usuario deja de mover un control.
const SETTINGS_DEBOUNCE: Duration = Duration::from_millis(400);
/// Píxeles por franja de subida: unos 12 MB por fotograma como mucho.
const BAND_PIXELS: usize = 3_000_000;
/// Franjas máximas por hoja: una hoja enorme llega en trozos pequeños.
const MAX_BANDS: usize = 8;
/// Peticiones de texto en vuelo a la vez. Con `Ctrl+A` en un documento de
/// miles de hojas, pedirlas todas de golpe dejaba al lector sin turno.
const TEXT_IN_FLIGHT: usize = 8;
/// Tiempo que se ve el aviso de «Texto copiado».
const TOAST_DURATION: Duration = Duration::from_millis(2200);
/// Paso vertical suave con las flechas Arriba / Abajo del teclado (px lógicos).
const ARROW_SCROLL_STEP: f32 = 88.0;

// TEMP: traza de diagnóstico del scroll (se retira tras medir).
fn trace_enabled() -> bool {
    use std::sync::OnceLock;
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("WOFFICES_TRACE").is_some())
}

fn trace_clock_ms() -> f64 {
    use std::sync::OnceLock;
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
}

fn trace_log(line: &str) {
    use std::io::Write as _;
    use std::sync::{Mutex, OnceLock};
    static TRACE: OnceLock<Option<Mutex<std::io::BufWriter<std::fs::File>>>> = OnceLock::new();
    let Some(mutex) = TRACE.get_or_init(|| {
        let path = std::env::var_os("WOFFICES_TRACE")?;
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .ok()?;
        Some(Mutex::new(std::io::BufWriter::new(file)))
    }) else {
        return;
    };
    if let Ok(mut file) = mutex.lock() {
        let _ = writeln!(file, "{} {line}", trace_clock_ms());
    }
}

/// Páginas que hay que expulsar de la caché para respetar el presupuesto.
///
/// `views` trae `(página, píxeles)` de cada hoja en caché. Nunca se expulsa
/// ninguna página de `protected` (las vistas y sus vecinas pedidas). Entre las
/// demás se empieza por las más lejanas al centro de `visible`, y se para en
/// cuanto el presupuesto cabe o quedan `min_pages` hojas.
fn plan_evictions(
    views: &[(usize, usize)],
    protected: std::ops::RangeInclusive<usize>,
    visible: std::ops::RangeInclusive<usize>,
    budget: usize,
    min_pages: usize,
) -> Vec<usize> {
    let mut used: usize = views.iter().map(|&(_, pixels)| pixels).sum();
    let mut remaining = views.len();
    if used <= budget || remaining <= min_pages {
        return Vec::new();
    }
    let center = (visible.start() + visible.end()) / 2;
    let mut candidates: Vec<(usize, usize)> = views
        .iter()
        .copied()
        .filter(|(page, _)| !protected.contains(page))
        .collect();
    candidates.sort_by_key(|&(page, _)| std::cmp::Reverse(page.abs_diff(center)));
    let mut evicted = Vec::new();
    for (page, pixels) in candidates {
        if used <= budget || remaining <= min_pages {
            break;
        }
        used = used.saturating_sub(pixels);
        remaining -= 1;
        evicted.push(page);
    }
    evicted
}

/// Nuevo objetivo de la rueda tras un evento.
///
/// Parte del objetivo pendiente para que varios eventos seguidos se acumulen
/// aunque la animación aún no haya llegado; solo arranca de la posición visible
/// cuando no hay animación en curso. El recorte a los límites del documento lo
/// hace el llamador.
#[cfg(test)]
fn accumulate_wheel_target(
    current: egui::Vec2,
    pending: Option<egui::Vec2>,
    raw_delta: egui::Vec2,
) -> egui::Vec2 {
    pending.unwrap_or(current) - raw_delta
}

/// Aviso breve en la parte de abajo del lector.
struct Toast {
    text: String,
    since: Instant,
}

#[derive(Clone, Debug)]
struct ObjectSelectionState {
    page: usize,
    objects: Vec<woffices_core::PageObject>,
}

#[derive(Clone, Debug)]
struct PendingImageSave {
    page: usize,
    object_index: usize,
    path: std::path::PathBuf,
}

#[derive(Clone, Debug)]
struct RedactionFallback {
    source: PathBuf,
    target: PathBuf,
    page: usize,
    detail: String,
    is_text_edit: bool,
}

impl ObjectSelectionState {
    fn rects(&self) -> Vec<PdfRect> {
        self.objects.iter().map(|object| object.bounds).collect()
    }
}

/// Hoja renderizada que espera turno para subirse a la GPU.
///
/// Se sube por franjas, una por fotograma: una textura de 12 M píxeles en un
/// solo fotograma costaba más de 15 ms y se notaba como un tirón al deslizar.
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
    /// Franjas ya subidas; se publican cuando la pasada está completa.
    uploaded: Vec<PageBand>,
}

/// Empaqueta `(primera, última)` página visible en un `AtomicI64`.
fn pack_range(first: usize, last: usize) -> i64 {
    ((first as i64) << 32) | (last as i64 & 0xffff_ffff)
}

/// Ajusta una posición guardada al documento que se acaba de abrir.
///
/// Descarta valores imposibles (página fuera del documento, zoom no finito)
/// para que un catálogo editado a mano no rompa el lector. El desplazamiento
/// se valida después, porque depende del zoom ya corregido.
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

/// Vista activa de la aplicación.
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
    /// Espejos de los átomos compartidos con el hilo de render.
    current_generation: Arc<AtomicU64>,
    visible_range: Arc<AtomicI64>,
    init_error: Option<String>,
    error_message: Option<String>,
    current_path: Option<PathBuf>,
    /// Pestañas del lector; solo la activa tiene documento abierto.
    tabs: Tabs,
    current_page: usize,
    total_pages: usize,
    page_sizes: Vec<Vec2>,
    outline: Vec<OutlineItem>,
    outline_state: OutlineState,
    /// Miniaturas de páginas del panel de índice, por página.
    outline_thumbnails: HashMap<usize, egui::TextureHandle>,
    /// Miniaturas de índice en cola o renderizándose.
    outline_thumbnails_pending: HashSet<usize>,
    /// Páginas cuya miniatura de índice falló para no reintentar en bucle.
    outline_thumbnails_failed: HashSet<usize>,
    zoom: f32,
    page_theme: ReaderTheme,
    sidebar_open: bool,
    show_minimap: bool,
    two_page: bool,
    page_views: HashMap<usize, PageView>,
    /// Capa de texto por página, para seleccionar y copiar.
    page_texts: HashMap<usize, PageText>,
    /// Objetos visibles por pagina (imagenes, trazados, XObjects).
    page_objects: HashMap<usize, PageObjects>,
    /// Paginas cuyos objetos se pidieron y aun no llegaron.
    page_objects_pending: HashSet<usize>,
    /// Páginas cuyo texto se pidió y aún no llegó.
    texts_pending: HashSet<usize>,
    /// Texto seleccionado con el puntero, si hay.
    selection: Option<TextSelection>,
    /// Objetos seleccionados (imagenes/trazados) por marquesina Alt+arrastrar.
    object_selection: Option<ObjectSelectionState>,
    /// Marquesina activa de seleccion de objetos, en puntos PDF.
    object_marquee: Option<(usize, PdfRect)>,
    /// Extracciones de imagen pendientes de guardar al recibir el bitmap.
    pending_image_saves: Vec<PendingImageSave>,
    /// Exportación raster pendiente (ruta destino).
    pending_region_export: Option<std::path::PathBuf>,
    /// Borrador de edición overlay (no guardado) del documento activo.
    edit_draft: EditDraft,
    /// Borradores de edición conservados por ruta al cambiar de pestaña.
    edit_drafts: DraftStore,
    /// Canal de resultado del guardado de copia editada en segundo plano.
    edit_save_sender: Sender<EditSaveEvent>,
    edit_save_receiver: Receiver<EditSaveEvent>,
    saving_edit_copy: bool,
    /// Confirmación pendiente al cerrar una pestaña con cambios sin guardar.
    pending_close_tab: Option<usize>,
    /// Respaldo ofrecido cuando no se puede eliminar definitivamente un área.
    pending_redaction_fallback: Option<RedactionFallback>,
    /// Diálogo de texto nuevo, si está abierto.
    edit_text: Option<EditTextDraft>,
    /// Diálogo de nota adhesiva (`/Annot /Text`), si está abierto.
    sticky_note_draft: Option<StickyNoteDraft>,
    /// Confirmación explícita antes de sobrescribir el original con `.bak`.
    pending_overwrite_confirm: bool,
    /// Operación de sobrescritura esperando a que PDFium libere el archivo.
    pending_overwrite: Option<PendingOverwrite>,
    /// Diálogo para confirmar una operación estructural sobre páginas.
    pending_page_op_dialog: Option<PendingPageOpDialog>,
    overwrite_reply_seq: u64,
    /// `true` cuando está visible la barra contextual de edición sobre el lector.
    edit_mode: bool,
    /// Herramienta activa dentro de la barra de edición.
    edit_tool: EditorTool,
    /// Operación de edición seleccionada en el lienzo para mover/redimensionar/borrar.
    selected_edit_id: Option<u64>,
    /// Arrastre activo (mover o redimensionar) sobre un overlay seleccionado.
    overlay_drag: Option<OverlayDrag>,
    /// Cuadro de texto con foco de escritura directa sobre la página.
    active_text_box: Option<ActiveTextBox>,
    /// Mostrar bordes punteados sobre párrafos editables detectados en la página.
    show_content_borders: bool,
    /// Bloques de párrafo agrupados por página (cacheados desde `page_texts`).
    cached_text_blocks: HashMap<usize, Vec<EditableTextBlock>>,
    /// Bloque punteado actualmente bajo el puntero.
    hovered_block: Option<(usize, PdfRect)>,
    /// Estilo por defecto de la cinta de edición.
    text_box_defaults: TextBoxDefaults,
    /// Texturas GPU cacheadas para los overlays `InsertImage` por `op_id`.
    edit_image_textures: HashMap<u64, egui::TextureHandle>,
    /// Worker y estado de sincronización en vivo con PDFium en memoria (Fase 3).
    preview_worker: Option<PreviewWorker>,
    preview_receiver: Receiver<PreviewEvent>,
    preview_status: PreviewStatus,
    preview_revision: u64,
    preview_last_draft_rev: u64,
    preview_last_theme: ReaderTheme,
    preview_last_zoom: f32,
    preview_last_ppp: f32,
    preview_debounce_at: Option<Instant>,
    preview_page_textures: HashMap<usize, egui::TextureHandle>,
    preview_page_ready: HashSet<usize>,
    /// Rectángulos de pantalla de las hojas visibles.
    edit_page_rects: Vec<(usize, egui::Rect)>,
    /// Copia pedida que espera el texto de alguna hoja.
    pending_copy: Option<TextSelection>,
    /// Hojas cuyo texto falta por pedir, en orden.
    text_queue: VecDeque<usize>,
    /// Posición del menú del clic derecho, si está abierto.
    context_menu: Option<egui::Pos2>,
    /// Aviso breve de la última acción.
    toast: Option<Toast>,
    /// Calidad pendiente por página (solo una a la vez para evitar carreras).
    pending: HashMap<usize, RenderQuality>,
    /// Hojas listas que esperan su turno de subida, franja a franja.
    upload_queue: VecDeque<PendingUpload>,
    /// Consulta escrita y aún no buscada; se lanza al dejar de escribir.
    find_due: Option<(String, Instant)>,
    /// Identificador de la última búsqueda pedida; cancela las anteriores.
    search_generation: Arc<AtomicU64>,
    page_input: String,
    generation: u64,
    /// Generación exclusiva de apertura de documento: no se invalida al cambiar
    /// escala HiDPI, zoom o tema de papel mientras `Open` sigue en vuelo.
    open_generation: u64,
    is_loading: bool,
    scroll_offset: egui::Vec2,
    prev_scroll_offset: egui::Vec2,
    viewport_height: f32,
    viewport_width: f32,
    /// Factor HiDPI de la pantalla (`ctx.pixels_per_point()`).
    pixels_per_point: f32,
    canvas_rect: egui::Rect,
    desired_scroll_offset: Option<egui::Vec2>,
    /// Animador de desplazamiento con resorte críticamente amortiguado.
    scroll_spring: ScrollSpring,
    /// Líneas por muesca de rueda leídas de Windows (`WheelScrollLines`).
    wheel_scroll_lines: f32,
    /// Eventos de rueda/touchpad interceptados antes de `egui::InputState::begin_pass`
    /// para evitar que `unprocessed_scroll_delta` fuerce `ControlFlow::Poll` continuo.
    pending_wheel_events: Vec<(egui::MouseWheelUnit, Vec2)>,
    /// Índice espacial cacheado `O(log N)` de filas en el zoom actual.
    row_layout: RowLayout,
    /// Instante en que el zoom se considera estabilizado para re-renderizar.
    zoom_settle_deadline: Option<Instant>,
    last_interaction: Instant,
    trace_prev_start: Option<Instant>,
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
    /// Fallo de una acción pedida desde la biblioteca.
    library_error: Option<String>,
    records: Vec<DocumentRecord>,
    /// Página guardada por documento, para «Continuar en la página n».
    reading_pages: HashMap<String, u32>,
    /// Lo que muestra la biblioteca: ya filtrado y ordenado por el catálogo.
    visible: Vec<LibraryDocument>,
    counts: LibraryCounts,
    /// Consulta con la que se calculó `visible`; si cambia, se vuelve a pedir.
    active_filter: DocumentFilter,
    library_view: LibraryView,
    import_status: Option<String>,
    import_sender: Sender<ImportEvent>,
    import_receiver: Receiver<ImportEvent>,
    worker: Worker,
    /// Raíces de la biblioteca, tomadas de `[library]`.
    library_roots: Vec<PathBuf>,
    scan_options: ScanOptions,
    /// Intervalo entre reconciliaciones; `None` cuando está desactivado.
    rescan_interval: Option<Duration>,
    last_reconcile: Instant,
    current_document_id: Option<String>,
    /// Evita volver a marcar como leído el documento abierto si el usuario lo desmarcó en la última página.
    auto_read_suppressed: bool,
    /// Documentos con una sonda de metadatos en vuelo; evita peticiones dobles.
    probing: HashSet<String>,
    /// Miniaturas ya subidas a GPU para biblioteca y búsqueda.
    thumbnails: HashMap<String, egui::TextureHandle>,
    /// Miniaturas actualmente en cola o renderizándose.
    pending_thumbnails: HashSet<String>,
    /// Documentos cuya miniatura falló para no reintentar en bucle.
    failed_thumbnails: HashSet<String>,
    /// Configuración efectiva; la pantalla de Ajustes la edita y guarda.
    config: Config,
    config_file: PathBuf,
    data_dir: PathBuf,
    /// Biblioteca completa, sin filtrar: la usa la paleta de comandos.
    all_documents: Vec<LibraryDocument>,
    search_view: SearchView,
    search_results: Vec<SearchResultItem>,
    extracting_text: HashSet<String>,
    indexed_docs: HashSet<String>,
    /// Consulta con la que se calcularon los resultados de búsqueda; `None`
    /// fuerza una consulta nueva tras cualquier cambio en el catálogo.
    search_filter: Option<DocumentFilter>,
    palette: PaletteState,
    show_shortcuts: bool,
    onboarding: OnboardingState,
    settings: SettingsState,
    settings_model: SettingsModel,
    /// Último modelo guardado; si difiere, hay cambios pendientes.
    settings_applied: SettingsModel,
    settings_changed_at: Option<Instant>,
    /// Pide el foco del campo de búsqueda en el siguiente frame.
    focus_search: bool,
    /// El zoom inicial se aplica cuando el lienzo ya midió su viewport.
    default_zoom_pending: bool,
    /// Posición guardada (página, zoom, desplazamiento) que se aplica cuando
    /// llega `Opened`, porque antes no se conoce el total de páginas.
    pending_restore: Option<(usize, f32, f32)>,
    /// La ventana se está cerrando: no se lanzan tareas nuevas.
    shutting_down: bool,
    /// Barra de búsqueda dentro del documento.
    find: FindState,
    /// Consulta enviada al worker; si el texto difiere, se pide otra búsqueda.
    find_requested: Option<String>,
    /// Coincidencias del documento abierto, en orden de página.
    find_hits: Vec<TextHit>,
    /// Guardia de instancia única y cola de comandos de procesos secundarios.
    instance_guard: Option<crate::single_instance::InstanceGuard>,
    instance_commands: Option<Receiver<crate::single_instance::InstanceCommand>>,
    /// Vigilante de carpetas en tiempo real y señal debounced de cambios.
    watcher: Option<FolderWatcher>,
    watch_rx: Option<Receiver<()>>,
    watch_pending: bool,
    watch_synced: Option<(Vec<PathBuf>, bool, bool, Vec<String>)>,
    /// Último estado de foco de la ventana para refrescar el tema del sistema.
    was_focused: bool,
}

impl WofficesApp {
    /// Crea la aplicación con la configuración ya validada.
    ///
    /// `paths` trae las rutas del perfil y `loaded` la configuración efectiva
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
        let (edit_save_sender, edit_save_receiver) = channel();
        let (preview_sender, preview_receiver) = channel();
        let preview_worker = PreviewWorker::spawn(preview_sender).ok();

        let LoadedConfig { config, warnings } = loaded;
        let library = &config.library;
        let library_roots = library.roots.clone();
        let scan_options = ScanOptions {
            follow_symlinks: library.follow_symlinks,
            exclude: library.exclude.clone(),
            ..ScanOptions::default()
        };
        let rescan_interval = (library.rescan_interval_minutes > 0)
            .then(|| Duration::from_secs(u64::from(library.rescan_interval_minutes) * 60));
        let scan_on_startup = library.scan_on_startup;
        let page_theme = config.ui.page_theme.reader_theme();

        let settings_model = settings_from_config(&config);
        let start_view = config.ui.start_view;
        woffices_ui::Theme::set_accent_preset(config.ui.accent.accent_preset());
        woffices_ui::Theme::set_compact_density(matches!(config.ui.density, Density::Compact));
        woffices_ui::set_locale(resolve_locale(config.ui.language));
        woffices_ui::Theme::set_reduce_motion(config.ui.reduce_motion);
        let mut onboarding = OnboardingState::default();
        let mut screen = Screen::Library;
        if library.roots.is_empty() {
            // Primera ejecución: el recorrido explica el producto antes de pedir
            // permiso para leer carpetas.
            onboarding.folders = suggested_folders();
            screen = Screen::Onboarding;
        }

        let saved_searches = load_saved_searches(&paths.data_dir);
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
            outline_thumbnails: HashMap::new(),
            outline_thumbnails_pending: HashSet::new(),
            outline_thumbnails_failed: HashSet::new(),
            zoom: 1.0,
            page_theme,
            sidebar_open: false,
            show_minimap: false,
            two_page: false,
            page_views: HashMap::new(),
            page_texts: HashMap::new(),
            page_objects: HashMap::new(),
            page_objects_pending: HashSet::new(),
            texts_pending: HashSet::new(),
            selection: None,
            object_selection: None,
            object_marquee: None,
            pending_image_saves: Vec::new(),
            pending_region_export: None,
            edit_draft: EditDraft::new(),
            edit_drafts: DraftStore::default(),
            edit_save_sender,
            edit_save_receiver,
            saving_edit_copy: false,
            pending_close_tab: None,
            pending_redaction_fallback: None,
            edit_text: None,
            sticky_note_draft: None,
            pending_overwrite_confirm: false,
            pending_overwrite: None,
            pending_page_op_dialog: None,
            overwrite_reply_seq: 1,
            edit_mode: false,
            edit_tool: EditorTool::Select,
            selected_edit_id: None,
            overlay_drag: None,
            active_text_box: None,
            show_content_borders: true,
            cached_text_blocks: HashMap::new(),
            hovered_block: None,
            text_box_defaults: TextBoxDefaults::default(),
            edit_image_textures: HashMap::new(),
            preview_worker,
            preview_receiver,
            preview_status: PreviewStatus::Idle,
            preview_revision: 0,
            preview_last_draft_rev: 0,
            preview_last_theme: config.ui.page_theme.reader_theme(),
            preview_last_zoom: 1.0,
            preview_last_ppp: 1.0,
            preview_debounce_at: None,
            preview_page_textures: HashMap::new(),
            preview_page_ready: HashSet::new(),
            edit_page_rects: Vec::new(),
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
            open_generation: 0,
            is_loading: false,
            scroll_offset: egui::Vec2::ZERO,
            prev_scroll_offset: egui::Vec2::ZERO,
            viewport_height: 700.0,
            viewport_width: 1000.0,
            pixels_per_point: 1.0,
            canvas_rect: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0)),
            desired_scroll_offset: None,
            scroll_spring: ScrollSpring::new(),
            wheel_scroll_lines: crate::platform::wheel_scroll_lines(),
            pending_wheel_events: Vec::new(),
            row_layout: RowLayout::default(),
            zoom_settle_deadline: None,
            last_interaction: Instant::now(),
            trace_prev_start: None,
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
            config_warnings: (!warnings.is_empty()).then(|| warnings.join(" · ")),
            library_error: None,
            records: Vec::new(),
            reading_pages: HashMap::new(),
            visible: Vec::new(),
            counts: LibraryCounts::default(),
            active_filter: DocumentFilter::new(),
            library_view: LibraryView {
                saved_searches: saved_searches.clone(),
                ingest_paused: config.ingest.paused,
                ..LibraryView::default()
            },
            import_status: None,
            import_sender,
            import_receiver,
            worker: Worker::Idle,
            library_roots,
            scan_options,
            rescan_interval,
            last_reconcile: Instant::now(),
            current_document_id: None,
            auto_read_suppressed: false,
            probing: HashSet::new(),
            thumbnails: HashMap::new(),
            pending_thumbnails: HashSet::new(),
            failed_thumbnails: HashSet::new(),
            config,
            config_file: paths.config_file.clone(),
            data_dir: paths.data_dir.clone(),
            all_documents: Vec::new(),
            search_view: SearchView {
                history: load_search_history(&paths.data_dir),
                saved: saved_searches,
                ..SearchView::default()
            },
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
            instance_guard: None,
            instance_commands: None,
            watcher: None,
            watch_rx: None,
            watch_pending: false,
            watch_synced: None,
            was_focused: true,
        };
        app.refresh_library();
        let start_scope = match start_view {
            StartView::Recent if app.counts.recent > 0 => DocumentScope::Recent,
            StartView::Recent | StartView::All => DocumentScope::All,
            StartView::Favorites => DocumentScope::Favorites,
        };
        app.library_view.filter = start_scope;
        app.refresh_library();
        app.restore_tabs();
        if scan_on_startup && !app.config.ingest.paused {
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
    SelectAll,
}

/// Traduce una tecla pulsada a una acción de la biblioteca.
///
/// Con el foco en un campo de texto, `Enter` y `Esc` son del campo: no producen
/// acción. Las combinaciones con `Ctrl` siguen activas mientras se escribe.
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
            egui::Key::A if !editing => Some(LibraryShortcut::SelectAll),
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

/// Evento que envían los hilos de importación y de reconciliación.
enum ImportEvent {
    Imported(Result<ImportSummary, String>),
    Reconciled(Result<ReconcileSummary, String>),
}

/// Resumen de una pasada de importación para la barra de estado.
#[derive(Default)]
pub(crate) struct ImportSummary {
    added: usize,
    updated: usize,
    duplicates: usize,
    unchanged: usize,
}

impl ImportSummary {
    pub(crate) fn message(&self) -> String {
        messages::import_summary(self.added, self.updated, self.duplicates, self.unchanged)
    }
}

/// Resumen de una pasada de reconciliación para la barra de estado.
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
        messages::reconcile_summary(
            self.added,
            self.updated,
            self.moved,
            self.missing,
            self.stale,
        )
    }
}

fn open_catalog(path: &Path) -> (Option<Arc<CatalogStore>>, Option<String>) {
    match CatalogStore::open(path) {
        Ok(store) => (Some(Arc::new(store)), None),
        Err(error) => (None, Some(error.to_string())),
    }
}

/// Proyecta la configuración a lo que la pantalla de Ajustes puede editar.
fn settings_from_config(config: &Config) -> SettingsModel {
    SettingsModel {
        page_theme: config.ui.page_theme.reader_theme(),
        ui_theme: ui_theme_preference(config.ui.theme),
        language: language_preference(config.ui.language),
        accent: config.ui.accent.accent_preset(),
        density: density_preference(config.ui.density),
        start_view: start_view_preference(config.ui.start_view),
        zoom: match config.reader.default_zoom {
            ZoomMode::FitWidth => ZoomPreference::FitWidth,
            ZoomMode::FitPage => ZoomPreference::FitPage,
            ZoomMode::Numeric => ZoomPreference::ActualSize,
        },
        scan_on_startup: config.library.scan_on_startup,
        watch_folders: config.ingest.watch,
        ingest_paused: config.ingest.paused,
        rescan_minutes: config.library.rescan_interval_minutes,
        roots: config
            .library
            .roots
            .iter()
            .map(|root| root.display().to_string())
            .collect(),
        exclude_patterns: config.library.exclude.clone(),
        reduce_motion: config.ui.reduce_motion,
    }
}

const fn ui_theme_preference(theme: UiTheme) -> UiThemePreference {
    match theme {
        UiTheme::System => UiThemePreference::System,
        UiTheme::Dark => UiThemePreference::Dark,
        UiTheme::Light => UiThemePreference::Light,
    }
}

const fn ui_theme_from_preference(preference: UiThemePreference) -> UiTheme {
    match preference {
        UiThemePreference::System => UiTheme::System,
        UiThemePreference::Dark => UiTheme::Dark,
        UiThemePreference::Light => UiTheme::Light,
    }
}

const fn language_preference(language: Language) -> LanguagePreference {
    match language {
        Language::System => LanguagePreference::System,
        Language::Es => LanguagePreference::Es,
        Language::En => LanguagePreference::En,
    }
}

const fn language_from_preference(preference: LanguagePreference) -> Language {
    match preference {
        LanguagePreference::System => Language::System,
        LanguagePreference::Es => Language::Es,
        LanguagePreference::En => Language::En,
    }
}

fn resolve_locale(language: Language) -> woffices_ui::Locale {
    match language {
        Language::Es => woffices_ui::Locale::Es,
        Language::En => woffices_ui::Locale::En,
        Language::System => {
            if crate::platform::system_prefers_english() {
                woffices_ui::Locale::En
            } else {
                woffices_ui::Locale::Es
            }
        }
    }
}

fn resolve_light_mode(theme: UiTheme) -> bool {
    match theme {
        UiTheme::Light => true,
        UiTheme::Dark => false,
        UiTheme::System => crate::platform::system_prefers_light_theme(),
    }
}

const fn density_preference(density: Density) -> DensityPreference {
    match density {
        Density::Comfortable => DensityPreference::Comfortable,
        Density::Compact => DensityPreference::Compact,
    }
}

const fn density_from_preference(preference: DensityPreference) -> Density {
    match preference {
        DensityPreference::Comfortable => Density::Comfortable,
        DensityPreference::Compact => Density::Compact,
    }
}

const fn start_view_preference(start_view: StartView) -> StartViewPreference {
    match start_view {
        StartView::Recent => StartViewPreference::Recent,
        StartView::All => StartViewPreference::All,
        StartView::Favorites => StartViewPreference::Favorites,
    }
}

const fn start_view_from_preference(preference: StartViewPreference) -> StartView {
    match preference {
        StartViewPreference::Recent => StartView::Recent,
        StartViewPreference::All => StartView::All,
        StartViewPreference::Favorites => StartView::Favorites,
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
/// cifras aparecerán al indexar y el resumen final sale del catálogo real.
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
    // Una etiqueta se agrupa sin distinguir mayúsculas; se muestra la primera
    // grafía encontrada para no reescribir lo que escribió el usuario.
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
        }
        if !record.read {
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

struct RawFolder {
    path: String,
    name: String,
    direct_count: usize,
    total_count: usize,
    children: std::collections::BTreeMap<String, RawFolder>,
}

fn path_segments(raw: &str) -> Vec<String> {
    woffices_core::strip_verbatim_prefix(raw.trim())
        .split(['\\', '/'])
        .filter(|seg| !seg.is_empty())
        .map(str::to_owned)
        .collect()
}

fn join_windows_segment(base: &str, seg: &str) -> String {
    if base.ends_with('\\') {
        format!("{base}{seg}")
    } else {
        format!("{base}\\{seg}")
    }
}

fn root_display_path(root: &Path) -> String {
    let raw = root.display().to_string();
    let stripped = woffices_core::strip_verbatim_prefix(raw.trim()).replace('/', "\\");
    let mut out = stripped;
    while out.ends_with('\\') {
        if out.len() == 3 && out.as_bytes()[1] == b':' {
            break;
        }
        out.pop();
    }
    out
}

fn flatten_folder(
    dir: RawFolder,
    depth: usize,
    is_root: bool,
    parent_path: Option<&str>,
    out: &mut Vec<woffices_ui::FolderNode>,
) {
    let mut label = dir.name;
    let mut path = dir.path;
    let mut direct_count = dir.direct_count;
    let mut children = dir.children;

    if !is_root {
        while direct_count == 0 && children.len() == 1 {
            let Some((_, child)) = children.pop_first() else {
                break;
            };
            label = format!("{label} / {}", child.name);
            path = child.path;
            direct_count = child.direct_count;
            children = child.children;
        }
    }

    let has_children = !children.is_empty();
    out.push(woffices_ui::FolderNode {
        path: path.clone(),
        label,
        depth,
        has_children,
        is_root,
        count: dir.total_count,
        parent_path: parent_path.map(str::to_owned),
    });
    for child in children.into_values() {
        flatten_folder(child, depth + 1, false, Some(&path), out);
    }
}

/// Construye el árbol plano de carpetas importadas (`[library].roots`) con PDFs.
///
/// Compacta cadenas lineales sin PDFs ni ramas intermedias (estilo VS Code
/// `compactFolders`) y solo incluye carpetas que contienen al menos un documento.
fn build_folder_tree(
    roots: &[PathBuf],
    records: &[DocumentRecord],
) -> Vec<woffices_ui::FolderNode> {
    let mut raw_roots: Vec<(String, Vec<String>, RawFolder)> = Vec::new();
    let mut seen_keys = HashSet::new();

    for root in roots {
        let display = root_display_path(root);
        let key = woffices_core::normalize_folder_key(&display);
        if key.is_empty() || !seen_keys.insert(key.clone()) {
            continue;
        }
        let segs = path_segments(&display);
        let segs_lower: Vec<String> = segs.iter().map(|s| s.to_lowercase()).collect();
        let name = segs.last().cloned().unwrap_or_else(|| display.clone());
        let label = if name.ends_with(':') {
            format!("{name}\\")
        } else {
            name
        };
        raw_roots.push((
            key,
            segs_lower,
            RawFolder {
                path: display,
                name: label,
                direct_count: 0,
                total_count: 0,
                children: std::collections::BTreeMap::new(),
            },
        ));
    }

    // Ordenar de más profunda a más superficial para que, si dos raíces se
    // anidan, cada PDF cuelgue de la raíz más específica.
    let mut match_order: Vec<usize> = (0..raw_roots.len()).collect();
    match_order.sort_by(|&a, &b| raw_roots[b].1.len().cmp(&raw_roots[a].1.len()));

    for record in records {
        let doc_segs = path_segments(&record.path);
        if doc_segs.len() < 2 {
            continue;
        }
        let parent_segs = &doc_segs[..doc_segs.len() - 1];
        let matched = match_order.iter().copied().find(|&idx| {
            let root_segs = &raw_roots[idx].1;
            parent_segs.len() >= root_segs.len()
                && parent_segs[..root_segs.len()]
                    .iter()
                    .zip(root_segs.iter())
                    .all(|(a, b)| a.to_lowercase() == *b)
        });
        let Some(root_idx) = matched else {
            continue;
        };
        let root_len = raw_roots[root_idx].1.len();
        let root_dir = &mut raw_roots[root_idx].2;
        root_dir.total_count += 1;

        let rel = &parent_segs[root_len..];
        if rel.is_empty() {
            root_dir.direct_count += 1;
            continue;
        }

        let mut current = root_dir;
        for seg in rel {
            let next_path = join_windows_segment(&current.path, seg);
            let child_key = seg.to_lowercase();
            current = current
                .children
                .entry(child_key)
                .or_insert_with(|| RawFolder {
                    path: next_path,
                    name: seg.clone(),
                    direct_count: 0,
                    total_count: 0,
                    children: std::collections::BTreeMap::new(),
                });
            current.total_count += 1;
        }
        current.direct_count += 1;
    }

    let mut non_empty: Vec<RawFolder> = raw_roots
        .into_iter()
        .map(|(_, _, dir)| dir)
        .filter(|dir| dir.total_count > 0)
        .collect();
    non_empty.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.path.to_lowercase().cmp(&b.path.to_lowercase()))
    });

    let mut out = Vec::new();
    for dir in non_empty {
        flatten_folder(dir, 0, true, None, &mut out);
    }
    out
}

/// Fabrica el mapa de páginas guardadas a partir de los estados de lectura.
///
/// La página 1 no es una continuación útil, así que no entra en el mapa.
fn reading_pages(states: Vec<ReadingStateRecord>) -> HashMap<String, u32> {
    states
        .into_iter()
        .filter(|state| state.page > 0)
        .map(|state| (state.document_id, state.page + 1))
        .collect()
}

fn load_search_list(path: &Path) -> Vec<String> {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for line in raw.lines().rev() {
        record_search_history(&mut items, line);
    }
    items
}

fn save_search_list(data_dir: &Path, filename: &str, items: &[String]) {
    let path = data_dir.join(filename);
    let tmp = path.with_extension("txt.tmp");
    let content = items.join("\n");
    if std::fs::create_dir_all(data_dir).is_ok() && std::fs::write(&tmp, content).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

fn load_search_history(data_dir: &Path) -> Vec<String> {
    load_search_list(&data_dir.join("search-history.txt"))
}

fn save_search_history(data_dir: &Path, history: &[String]) {
    save_search_list(data_dir, "search-history.txt", history);
}

/// Renombra `old` a `new_tag` en `tags`, evitando duplicados sin distinguir mayúsculas.
fn rename_tag_in_vec(tags: &mut Vec<String>, old: &str, new_tag: &str) -> bool {
    let has_new_other = tags
        .iter()
        .any(|t| !t.eq_ignore_ascii_case(old) && t.eq_ignore_ascii_case(new_tag));
    let mut changed = false;
    let mut out = Vec::with_capacity(tags.len());
    let mut inserted_new = false;
    for tag in tags.drain(..) {
        if tag.eq_ignore_ascii_case(old) {
            changed |= tag != new_tag || has_new_other;
            if !has_new_other && !inserted_new {
                out.push(new_tag.to_owned());
                inserted_new = true;
            }
        } else {
            out.push(tag);
        }
    }
    *tags = out;
    changed
}

fn load_saved_searches(data_dir: &Path) -> Vec<String> {
    load_search_list(&data_dir.join("saved-searches.txt"))
}

fn save_saved_searches(data_dir: &Path, saved: &[String]) {
    save_search_list(data_dir, "saved-searches.txt", saved);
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
        failure: record.failure.clone(),
        read: record.read,
        content_hash: record.content_hash.clone(),
    }
}

/// Si el documento aún necesita una sonda de metadatos.
///
/// `Stale` se incluye: el archivo existe pero cambió, así que hay que releerlo
/// para volver a `Ready`. `Missing` se reintenta solo con una reconciliación.
const fn needs_probe(status: DocumentStatus) -> bool {
    matches!(status, DocumentStatus::Pending | DocumentStatus::Stale)
}

/// Proyección del registro que necesita el planificador de importación.
fn known_document(record: &DocumentRecord) -> KnownDocument {
    KnownDocument {
        id: record.id.clone(),
        path: record.path.clone(),
        content_hash: record.content_hash.clone(),
        size_bytes: record.size_bytes,
        mtime_unix: record.mtime_unix,
    }
}

/// Cruza las raíces configuradas con el catálogo y aplica el resultado.
///
/// Una raíz que no se puede recorrer se omite: una carpeta desconectada no debe
/// marcar como faltantes los documentos de las demás. Si el archivo se movió, la
/// ficha conserva su identificador, sus etiquetas y su progreso: solo cambia la
/// ruta. Los PDF que aparecieron desde la última pasada se indexan y los que
/// cambiaron de contenido quedan pendientes de releer (RF-BIB-06).
///
/// # Errors
///
/// Devuelve [`StoreError`] si no se puede leer o escribir el catálogo.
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
    // una importación; la reconciliación se queda con faltantes, reenlaces y
    // obsoletos. Ambos planes se calculan sobre la misma foto del catálogo.
    let import_plan = plan_import(&candidates, &known);
    let now = crate::clock::now_rfc3339();
    let mut summary = ReconcileSummary::default();
    let mut updates = Vec::new();

    for action in plan.actions {
        match action {
            ReconcileAction::Missing { document_id } => {
                if let Some(mut record) = catalog.get_document(&document_id)?
                    && record.status != DocumentStatus::Missing
                {
                    record.status = DocumentStatus::Missing;
                    record.failure = Some(messages::FILE_NOT_IN_PATH.to_owned());
                    record.updated_at = now.clone();
                    updates.push(record);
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
                    // El hash no cambió: lo que ya estaba listo sigue listo.
                    if matches!(
                        record.status,
                        DocumentStatus::Missing | DocumentStatus::Stale
                    ) {
                        record.status = DocumentStatus::Ready;
                    }
                    record.failure = None;
                    record.updated_at = now.clone();
                    updates.push(record);
                    summary.moved += 1;
                }
            }
            ReconcileAction::Stale { document_id } => {
                if let Some(mut record) = catalog.get_document(&document_id)?
                    && record.status != DocumentStatus::Stale
                {
                    record.status = DocumentStatus::Stale;
                    record.updated_at = now.clone();
                    updates.push(record);
                    summary.stale += 1;
                }
            }
        }
    }
    catalog.upsert_documents_batch(&updates)?;

    // Después de reenlazar, una importación normal añade los PDF nuevos y
    // refresca los que cambiaron de contenido.
    let imported = apply_import_plan(catalog, import_plan, &now)?;
    summary.added = imported.added;
    summary.updated = imported.updated;

    Ok(summary)
}

/// Escribe en el catálogo el resultado de un plan de importación.
fn apply_import_plan(
    catalog: &CatalogStore,
    actions: Vec<ImportAction>,
    now: &str,
) -> Result<ImportSummary, StoreError> {
    let mut summary = ImportSummary::default();
    let mut batch = Vec::new();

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
                batch.push(record);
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
                    batch.push(record);
                    summary.updated += 1;
                }
            }
            ImportAction::Duplicate { .. } => summary.duplicates += 1,
            ImportAction::Unchanged { .. } => summary.unchanged += 1,
        }
    }
    catalog.upsert_documents_batch(&batch)?;

    Ok(summary)
}

/// Escanea `folder`, decide qué hacer y escribe el resultado en el catálogo.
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

    /// Asocia el guardia de instancia única para que viva junto a la ventana.
    pub fn attach_instance(
        &mut self,
        guard: crate::single_instance::InstanceGuard,
        commands: Option<Receiver<crate::single_instance::InstanceCommand>>,
    ) {
        self.instance_guard = Some(guard);
        self.instance_commands = commands;
    }

    fn drain_instance_commands(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.instance_commands else {
            return;
        };
        let mut pending = Vec::new();
        while let Ok(command) = rx.try_recv() {
            pending.push(command);
        }
        for command in pending {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            if let crate::single_instance::InstanceCommand::Open(path) = command {
                self.open_in_new_tab(path);
            }
        }
    }

    /// Abre un documento en la pestaña activa; si no hay pestañas, crea una.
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

    /// Limpia el documento anterior y pide abrir el de la pestaña activa.
    ///
    /// El texto, las texturas y la búsqueda se tiran: solo la pestaña activa
    /// tiene documento cargado, así que nada de eso sirve para la siguiente.
    fn load_active(&mut self, path: &Path, restore: Option<(usize, f32, f32)>) {
        self.screen = Screen::Reader;
        self.bump_generation();
        self.open_generation += 1;
        self.page_views.clear();
        self.page_texts.clear();
        self.page_objects.clear();
        self.page_objects_pending.clear();
        self.texts_pending.clear();
        self.selection = None;
        self.object_selection = None;
        self.object_marquee = None;
        if let Some(prev_path) = self.current_path.take() {
            let prev_draft = std::mem::take(&mut self.edit_draft);
            self.edit_drafts.store(&prev_path, prev_draft);
        }
        let target_key = path.to_path_buf();
        self.edit_draft = self.edit_drafts.take(&target_key);
        self.edit_text = None;
        self.selected_edit_id = None;
        self.overlay_drag = None;
        self.active_text_box = None;
        self.cached_text_blocks.clear();
        self.hovered_block = None;
        self.edit_image_textures.clear();
        self.reset_edit_preview_state();
        self.edit_page_rects.clear();
        self.pending_copy = None;
        self.pending_region_export = None;
        self.auto_read_suppressed = false;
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
        self.clear_outline_thumbnails();
        self.current_page = 0;
        self.page_input = "1".to_string();
        self.scroll_offset = egui::Vec2::ZERO;
        self.prev_scroll_offset = egui::Vec2::ZERO;
        self.desired_scroll_offset = Some(egui::Vec2::ZERO);
        self.scroll_spring.stop();
        self.row_layout.invalidate();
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
        // La posición de la pestaña manda; si no hay, la última lectura del
        // catálogo. El ajuste `restore_position` desactiva las dos.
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
            generation: self.open_generation,
        });
    }

    /// Guarda la posición de la pestaña activa.
    fn remember_position(&mut self) {
        if self.total_pages == 0 {
            return;
        }
        let position = TabPosition {
            page: self.current_page,
            zoom: self.zoom,
            scroll: self.saved_scroll_y(),
        };
        if let Some(tab) = self.tabs.active_mut() {
            tab.position = Some(position);
        }
    }

    /// Guarda la lista de pestañas en `config.toml`.
    fn persist_tabs(&mut self) {
        self.config.reader.open_tabs = self.tabs.paths();
        self.config.reader.active_tab = self.tabs.active_index();
        let _ = crate::config::save(&self.config_file, &self.config);
    }

    /// Recupera las pestañas guardadas que aún existen en disco.
    ///
    /// No abre ningún documento: el arranque sigue en la biblioteca y la
    /// pestaña activa se abre al cambiar a ella.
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

    /// Vuelve al lector. Si la pestaña activa aún no se cargó (arranque en
    /// biblioteca), la abre; si ya está cargada, solo cambia de pantalla.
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

    /// Cambia de pestaña: guarda la posición actual, limpia el lienzo y abre
    /// el documento de la pestaña destino.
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

    /// Cierra la pestaña activa; si tiene cambios sin guardar, pide confirmación.
    fn close_active_tab(&mut self) {
        if self.tabs.is_empty() {
            return;
        }
        if self.edit_draft.is_dirty() {
            self.pending_close_tab = Some(self.tabs.active_index());
            return;
        }
        self.force_close_tab(self.tabs.active_index());
    }

    fn force_close_tab(&mut self, index: usize) {
        if self.tabs.is_empty() {
            return;
        }
        if index != self.tabs.active_index() {
            let closed_path = self.tabs.items().get(index).map(|tab| tab.path.clone());
            if self.tabs.close(index).is_some() {
                if let Some(path) = closed_path.as_ref() {
                    self.edit_drafts.remove(path);
                }
                self.persist_tabs();
            }
            return;
        }
        self.save_reading_state();
        if let Some(path) = self.current_path.as_ref() {
            self.edit_drafts.remove(path);
        }
        if self.tabs.close(index).is_none() {
            self.open_generation += 1;
            self.is_loading = false;
            self.screen = Screen::Library;
            self.current_path = None;
            self.current_document_id = None;
            self.total_pages = 0;
            self.page_views.clear();
            self.clear_outline_thumbnails();
            self.page_texts.clear();
            self.page_objects.clear();
            self.page_objects_pending.clear();
            self.selection = None;
            self.object_selection = None;
            self.object_marquee = None;
            self.edit_draft.clear();
            self.edit_text = None;
            self.selected_edit_id = None;
            self.overlay_drag = None;
            self.active_text_box = None;
            self.cached_text_blocks.clear();
            self.hovered_block = None;
            self.edit_image_textures.clear();
            self.reset_edit_preview_state();
            self.edit_page_rects.clear();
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

    /// Pasa a la pestaña siguiente; con una sola no hace nada.
    fn next_tab(&mut self) {
        if self.tabs.len() < 2 {
            return;
        }
        let next = (self.tabs.active_index() + 1) % self.tabs.len();
        self.switch_to_tab(next);
    }

    pub fn open_file_dialog(&mut self) {
        let file = rfd::FileDialog::new()
            .add_filter(messages::PDF_FILTER, &["pdf"])
            .set_title(messages::SELECT_PDF_TITLE)
            .pick_file();

        if let Some(path) = file {
            self.open_file(path);
        }
    }

    /// Abre un documento en una pestaña nueva y la activa.
    ///
    /// Si el documento ya está abierto, solo se activa su pestaña.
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
            self.error_message = Some(messages::max_tabs_reached(crate::tabs::MAX_TABS));
            return;
        }
        self.persist_tabs();
        self.load_active(&path, None);
    }

    /// Pide un PDF y lo abre en una pestaña nueva.
    fn open_in_new_tab_dialog(&mut self) {
        let file = rfd::FileDialog::new()
            .add_filter(messages::PDF_FILTER, &["pdf"])
            .set_title(messages::OPEN_TAB_TITLE)
            .pick_file();
        if let Some(path) = file {
            self.open_in_new_tab(path);
        }
    }

    /// Cierra una pestaña concreta de la barra.
    fn close_tab_at(&mut self, index: usize) {
        if index == self.tabs.active_index() {
            self.close_active_tab();
            return;
        }
        self.force_close_tab(index);
    }

    /// Cierra todas las pestañas abiertas salvo la indicada.
    fn close_other_tabs(&mut self, keep_index: usize) {
        if keep_index >= self.tabs.len() || self.tabs.len() <= 1 {
            return;
        }
        if keep_index != self.tabs.active_index() {
            self.switch_to_tab(keep_index);
        }
        while self.tabs.len() > 1 {
            let active = self.tabs.active_index();
            let victim = if active == 0 { 1 } else { 0 };
            self.force_close_tab(victim);
        }
    }

    /// Abre el Explorador de Windows seleccionando el archivo de la pestaña.
    fn reveal_tab_at(&mut self, index: usize) {
        let Some(path) = self.tabs.items().get(index).map(|tab| tab.path.clone()) else {
            return;
        };
        self.library_error = crate::platform::reveal_in_explorer(&path).err();
    }

    fn refresh_library(&mut self) {
        let Some(catalog) = self.catalog.as_ref().map(Arc::clone) else {
            self.visible.clear();
            return;
        };
        // La página donde se quedó cada lectura se pide una vez por refresco.
        self.reading_pages = catalog
            .list_reading_states()
            .map(reading_pages)
            .unwrap_or_default();
        match catalog.list_documents() {
            Ok(records) => {
                let mut counts = library_counts(&records);
                counts.folders = build_folder_tree(&self.library_roots, &records);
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
        // Cualquier cambio del catálogo invalida los resultados de búsqueda.
        self.search_filter = None;
    }

    /// Pide al catálogo lo que pide la vista; no filtra registros en memoria.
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

    /// Repite la consulta de la vista de búsqueda cuando cambia el filtro.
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
            && let Ok(hits) = index.search(
                &parsed,
                if has_catalog_filters(&parsed) {
                    1000
                } else {
                    200
                },
            )
        {
            let mut items = Vec::with_capacity(hits.len().min(200));
            for hit in hits {
                if items.len() >= 200 {
                    break;
                }
                let Some(record) = self.records.iter().find(|r| r.id == hit.doc_id) else {
                    continue;
                };
                if !matches_parsed_filters(record, &parsed) {
                    continue;
                }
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
        let text_query = parsed.text_terms().join(" ");
        let catalog_filter = DocumentFilter::new()
            .with_search(&text_query)
            .with_search_field(self.search_view.scope.field());
        match catalog.query(&catalog_filter) {
            Ok(records) => {
                self.search_results = records
                    .iter()
                    .filter(|record| matches_parsed_filters(record, &parsed))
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

    /// Copia el modelo de Ajustes a `config.toml` y aplica lo que ya está vivo.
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

        let exclude: Vec<String> = self
            .settings_model
            .exclude_patterns
            .iter()
            .map(|pattern| pattern.trim())
            .filter(|pattern| !pattern.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        let exclude_changed = exclude != self.config.library.exclude;

        let was_paused = self.config.ingest.paused;
        self.config.ui.page_theme = PageTheme::from_reader(self.settings_model.page_theme);
        self.config.ui.theme = ui_theme_from_preference(self.settings_model.ui_theme);
        self.config.ui.language = language_from_preference(self.settings_model.language);
        self.config.ui.accent = Accent::from_preset(self.settings_model.accent);
        self.config.ui.density = density_from_preference(self.settings_model.density);
        self.config.ui.start_view = start_view_from_preference(self.settings_model.start_view);
        self.config.reader.default_zoom = zoom_mode(self.settings_model.zoom);
        self.config.library.scan_on_startup = self.settings_model.scan_on_startup;
        self.config.ingest.watch = self.settings_model.watch_folders;
        self.config.ingest.paused = self.settings_model.ingest_paused;
        self.config.library.rescan_interval_minutes = self.settings_model.rescan_minutes;
        self.config.ui.reduce_motion = self.settings_model.reduce_motion;
        self.config.library.roots = roots;
        self.config.library.exclude = exclude;

        match crate::config::save(&self.config_file, &self.config) {
            Ok(()) => self.settings.notice = None,
            Err(error) => self.settings.notice = Some(error),
        }
        self.apply_config_live();
        if was_paused && !self.config.ingest.paused {
            self.probe_unresolved();
            if self.watch_pending {
                self.watch_pending = false;
                self.start_reconcile();
            }
        }
        // Añadir una carpeta o cambiar exclusiones debe reflejarse sin obligar a pulsar «Reconciliar».
        if !self.config.ingest.paused && (roots_changed || exclude_changed) {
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

    /// Refleja en el estado vivo lo que acaba de cambiar en la configuración.
    fn apply_config_live(&mut self) {
        let next_theme = self.config.ui.page_theme.reader_theme();
        if next_theme != self.page_theme {
            self.page_theme = next_theme;
            self.clear_outline_thumbnails();
        }
        woffices_ui::Theme::set_light_mode(resolve_light_mode(self.config.ui.theme));
        woffices_ui::set_locale(resolve_locale(self.config.ui.language));
        woffices_ui::Theme::set_accent_preset(self.config.ui.accent.accent_preset());
        woffices_ui::Theme::set_compact_density(matches!(self.config.ui.density, Density::Compact));
        woffices_ui::Theme::set_reduce_motion(self.config.ui.reduce_motion);
        self.library_view.ingest_paused = self.config.ingest.paused;
        self.library_roots.clone_from(&self.config.library.roots);
        self.scan_options = ScanOptions {
            follow_symlinks: self.config.library.follow_symlinks,
            exclude: self.config.library.exclude.clone(),
            ..ScanOptions::default()
        };
        self.rescan_interval = (self.config.library.rescan_interval_minutes > 0).then(|| {
            Duration::from_secs(u64::from(self.config.library.rescan_interval_minutes) * 60)
        });
    }

    /// Abre los ajustes con el modelo sincronizado con la configuración.
    fn open_deep_search(&mut self, query: &str) {
        let trimmed = query.trim();
        if !trimmed.is_empty() {
            self.search_view.query = trimmed.to_owned();
            self.search_view.scope = SearchScope::All;
            self.search_view.active = 0;
            self.remember_search_query();
        }
        self.go_to(Screen::Search);
        self.focus_search = true;
    }

    fn open_settings(&mut self) {
        // Si ya está abierta, no se pisa lo que el usuario acaba de cambiar.
        if self.screen == Screen::Settings {
            return;
        }
        self.settings_model = settings_from_config(&self.config);
        self.settings_applied = self.settings_model.clone();
        self.settings_changed_at = None;
        self.settings.section = SettingsSection::default();
        self.settings.association = crate::platform::pdf_association_status().into();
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

    /// Cierra el recorrido con las cifras reales que ya tiene el catálogo.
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
            self.onboarding.error = Some(messages::CATALOG_UNAVAILABLE.to_owned());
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
                self.import_status = Some(messages::INDEXING_FOLDERS.to_owned());
            }
            Err(error) => {
                self.onboarding.error = Some(messages::import_start_failed(error));
            }
        }
    }

    fn toggle_ui_theme(&mut self, ctx: &egui::Context) {
        let next = !woffices_ui::Theme::is_light_mode();
        woffices_ui::Theme::set_light_mode(next);
        woffices_ui::Theme::apply(ctx);
        // La preferencia sobrevive al cierre, como el resto de ajustes.
        let ui_theme = if next { UiTheme::Light } else { UiTheme::Dark };
        self.config.ui.theme = ui_theme;
        self.settings_model.ui_theme = ui_theme_preference(ui_theme);
        self.settings_applied.ui_theme = self.settings_model.ui_theme;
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
            PaletteAction::ToggleIngestPaused => self.set_ingest_paused(!self.config.ingest.paused),
            PaletteAction::Shortcuts => self.show_shortcuts = true,
            PaletteAction::ToggleUiTheme => self.toggle_ui_theme(ctx),
            PaletteAction::SetPageTheme(theme) => {
                self.handle_toolbar_action(ctx, ToolbarAction::ChangeTheme(theme));
            }
            PaletteAction::ToggleFullscreen => self.toggle_fullscreen(ctx),
            PaletteAction::CloseTab => self.close_active_tab(),
            PaletteAction::ExportPage => self.export_page_as_image(self.current_page),
            PaletteAction::ToggleRead => {
                if let Some(id) = self.current_document_id.clone() {
                    self.toggle_read(&id, true);
                }
            }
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

    /// Página guardada de un documento, si «Recordar posición» está activo.
    fn page_for(&self, id: &str) -> Option<u32> {
        if !self.config.reader.restore_position {
            return None;
        }
        self.reading_pages.get(id).copied()
    }

    /// Devuelve la posición guardada del documento que se acaba de abrir.
    ///
    /// Solo se usa con «Recordar posición» activo (RF-LEC-03). La página y el
    /// zoom se corrigen al aplicarlos, cuando ya se conoce el total de páginas.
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
        self.maybe_mark_current_doc_read();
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
            scroll_offset: self.saved_scroll_y(),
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

    /// Aplica la posición guardada; el zoom guardado manda sobre el inicial.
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

    /// Traduce el estado efímero de la vista a una consulta del dominio.
    fn document_filter(&self) -> DocumentFilter {
        DocumentFilter::new()
            .with_scope(self.library_view.filter)
            .with_search(self.library_view.search.trim())
            .with_sort(self.library_view.sort)
            .with_status(self.library_view.status)
            .with_tag(self.library_view.tag.clone())
            .with_folder(self.library_view.folder.clone())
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

    /// Muestra el archivo del catálogo en el Explorador.
    ///
    /// Un fallo se queda en [`Self::library_error`] y la biblioteca lo enseña
    /// en rojo, con el texto que devuelve la capa de plataforma.
    fn reveal_document(&mut self, id: &str) {
        let Some(path) = self
            .records
            .iter()
            .find(|record| record.id == id)
            .map(|record| PathBuf::from(&record.path))
        else {
            self.library_error = Some(messages::FILE_NOT_IN_LIBRARY.to_owned());
            return;
        };
        self.library_error = crate::platform::reveal_in_explorer(&path).err();
    }

    /// Abre una carpeta importada directamente en el Explorador de Windows.
    fn reveal_folder(&mut self, path: &str) {
        self.library_error = crate::platform::open_folder(Path::new(path)).err();
    }

    /// Abre el archivo con el visor externo del sistema (`RF-LEC-05`).
    fn open_external_document(&mut self, id: &str) {
        let Some(path) = self
            .records
            .iter()
            .find(|record| record.id == id)
            .map(|record| PathBuf::from(&record.path))
        else {
            self.library_error = Some(messages::FILE_NOT_IN_LIBRARY.to_owned());
            return;
        };
        self.library_error = crate::platform::open_in_external_viewer(&path).err();
    }

    /// Guarda título y autor editados manualmente y refresca la biblioteca (`RF-CAT-02`).
    fn update_document_metadata(&mut self, id: &str, title: &str, author: Option<String>) {
        let now = crate::clock::now_rfc3339();
        if let Some(catalog) = self.catalog.as_ref()
            && let Err(error) = catalog.set_metadata(id, title, author, &now)
        {
            self.library_error = Some(error.to_string());
            return;
        }
        self.refresh_library();
    }

    /// Reencola un documento fallido o desactualizado para volver a sondearlo (`RF-BIB-08`).
    fn retry_document(&mut self, id: &str) {
        let now = crate::clock::now_rfc3339();
        if let Some(catalog) = self.catalog.as_ref()
            && let Err(error) = catalog.update_status(id, DocumentStatus::Pending, 0, None, &now)
        {
            self.library_error = Some(error.to_string());
            return;
        }
        self.probing.remove(id);
        self.extracting_text.remove(id);
        self.indexed_docs.remove(id);
        self.failed_thumbnails.remove(id);
        self.refresh_library();
        self.probe_unresolved();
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
        self.search_filter = None;
        self.refresh_library();
    }

    /// Alterna el estado leído / no leído de un documento (`RF-ORG-05`).
    fn toggle_read(&mut self, id: &str, from_reader: bool) {
        let next_read = !self
            .records
            .iter()
            .any(|record| record.id == id && record.read);
        self.set_document_read(id, next_read, from_reader);
    }

    fn set_document_read(&mut self, id: &str, read: bool, show_toast: bool) {
        let now = crate::clock::now_rfc3339();
        {
            let Some(catalog) = self.catalog.as_ref() else {
                return;
            };
            let _ = catalog.set_read(id, read, &now);
        }
        if self.current_document_id.as_deref() == Some(id) {
            self.auto_read_suppressed = !read;
        }
        self.search_filter = None;
        self.refresh_library();
        if show_toast {
            self.toast = Some(Toast {
                text: if read {
                    "Marcado como leído".to_owned()
                } else {
                    "Marcado como no leído".to_owned()
                },
                since: Instant::now(),
            });
        }
    }

    fn maybe_mark_current_doc_read(&mut self) {
        if self.auto_read_suppressed
            || !reached_last_page(self.current_page, self.total_pages, self.two_page)
        {
            return;
        }
        let Some(id) = self.current_document_id.clone() else {
            return;
        };
        let already_read = self
            .records
            .iter()
            .any(|record| record.id == id && record.read);
        if !already_read {
            self.set_document_read(&id, true, false);
        }
    }

    /// Sustituye las etiquetas de un documento y refresca la lista.
    ///
    /// Normaliza la entrada: recorta espacios, descarta vacías y evita
    /// repetidas sin distinguir mayúsculas.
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
        let mut updated_record = None;
        {
            let Some(catalog) = self.catalog.as_ref() else {
                return;
            };
            if catalog.set_tags(id, &clean, &now).is_ok() {
                updated_record = catalog.get_document(id).ok().flatten();
            }
        }
        if let Some(record) = updated_record {
            self.reindex_document_tags(&[record]);
        }
        self.search_filter = None;
        self.refresh_library();
    }

    /// Reindexa el campo `tags` en Tantivy para los registros ya extraídos.
    fn reindex_document_tags(&self, records: &[DocumentRecord]) {
        let (Some(index), Some(texts)) = (self.search_index.as_ref(), self.texts.as_ref()) else {
            return;
        };
        let mut dirty = false;
        for record in records {
            if !self.indexed_docs.contains(&record.id) {
                continue;
            }
            let Ok(pages) = texts.document_pages(&record.id) else {
                continue;
            };
            let borrowed = pages.iter().map(|(page, text)| (*page, text.as_str()));
            if index
                .index_document(&record.id, &record.title, &record.tags, borrowed, false)
                .is_ok()
            {
                dirty = true;
            }
        }
        if dirty {
            let _ = index.commit();
        }
    }

    /// Aplica una mutación en lote a los documentos indicados con una sola transacción `redb`.
    fn apply_batch_update<F>(&mut self, ids: &[String], mut mutate: F, reindex_tags: bool)
    where
        F: FnMut(&mut DocumentRecord) -> bool,
    {
        if ids.is_empty() {
            return;
        }
        let id_set: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let now = crate::clock::now_rfc3339();
        let mut updated = Vec::new();
        for record in &self.records {
            if !id_set.contains(record.id.as_str()) {
                continue;
            }
            let mut next = record.clone();
            if mutate(&mut next) {
                next.updated_at.clone_from(&now);
                updated.push(next);
            }
        }
        if updated.is_empty() {
            return;
        }
        if let Some(catalog) = self.catalog.as_ref() {
            let _ = catalog.upsert_documents_batch(&updated);
        }
        if reindex_tags {
            self.reindex_document_tags(&updated);
        }
        self.search_filter = None;
        self.refresh_library();
    }

    fn bulk_set_favorite(&mut self, ids: &[String], favorite: bool) {
        self.apply_batch_update(
            ids,
            |record| {
                if record.favorite == favorite {
                    return false;
                }
                record.favorite = favorite;
                true
            },
            false,
        );
    }

    fn bulk_set_read(&mut self, ids: &[String], read: bool) {
        self.apply_batch_update(
            ids,
            |record| {
                if record.read == read {
                    return false;
                }
                record.read = read;
                true
            },
            false,
        );
    }

    fn bulk_add_tag(&mut self, ids: &[String], raw_tag: &str) {
        let tag = raw_tag.trim();
        if tag.is_empty() {
            return;
        }
        self.apply_batch_update(
            ids,
            |record| {
                if record
                    .tags
                    .iter()
                    .any(|known| known.eq_ignore_ascii_case(tag))
                {
                    return false;
                }
                record.tags.push(tag.to_owned());
                true
            },
            true,
        );
    }

    fn bulk_remove_tag(&mut self, ids: &[String], target: &str) {
        self.apply_batch_update(
            ids,
            |record| {
                let before = record.tags.len();
                record
                    .tags
                    .retain(|known| !known.eq_ignore_ascii_case(target));
                record.tags.len() != before
            },
            true,
        );
    }

    /// Renombra una etiqueta en todo el catálogo (`RF-ORG-01`), evitando duplicados.
    fn rename_tag(&mut self, old: &str, new_raw: &str) {
        let new_tag = new_raw.trim();
        if new_tag.is_empty() || old == new_tag {
            return;
        }
        let ids: Vec<String> = self
            .records
            .iter()
            .filter(|record| record.tags.iter().any(|t| t.eq_ignore_ascii_case(old)))
            .map(|record| record.id.clone())
            .collect();
        self.apply_batch_update(
            &ids,
            |record| rename_tag_in_vec(&mut record.tags, old, new_tag),
            true,
        );
        if self
            .library_view
            .tag
            .as_deref()
            .is_some_and(|active| active.eq_ignore_ascii_case(old))
        {
            self.library_view.tag = Some(new_tag.to_owned());
            self.refresh_visible();
        }
    }

    /// Elimina una etiqueta de todo el catálogo (`RF-ORG-01`) sin borrar los PDFs.
    fn delete_tag(&mut self, target: &str) {
        let ids: Vec<String> = self
            .records
            .iter()
            .filter(|record| record.tags.iter().any(|t| t.eq_ignore_ascii_case(target)))
            .map(|record| record.id.clone())
            .collect();
        self.bulk_remove_tag(&ids, target);
        if self
            .library_view
            .tag
            .as_deref()
            .is_some_and(|active| active.eq_ignore_ascii_case(target))
        {
            self.library_view.tag = None;
            self.refresh_visible();
        }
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

    /// Refleja en el catálogo que el documento abierto tiene `total_pages`.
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

    /// Lanza una pasada de reconciliación en segundo plano.
    fn start_reconcile(&mut self) {
        if self.shutting_down || self.worker != Worker::Idle || self.library_roots.is_empty() {
            return;
        }
        let Some(catalog) = self.catalog.as_ref().map(Arc::clone) else {
            return;
        };

        let roots = self.library_roots.clone();
        let options = self.scan_options.clone();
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
                self.import_status = Some(messages::RECONCILING_LIBRARY.to_owned());
            }
            Err(error) => {
                self.import_status = Some(messages::reconcile_start_failed(error));
            }
        }
    }

    /// Repite la reconciliación cada `library.rescan_interval_minutes`.
    fn tick_reconcile(&mut self) {
        if self.config.ingest.paused {
            return;
        }
        let Some(interval) = self.rescan_interval else {
            return;
        };
        if self.last_reconcile.elapsed() >= interval {
            self.start_reconcile();
        }
    }

    /// Pausa o reanuda la ingesta automática en segundo plano (`RF-BIB-09`).
    fn set_ingest_paused(&mut self, paused: bool) {
        self.config.ingest.paused = paused;
        self.library_view.ingest_paused = paused;
        self.settings_model.ingest_paused = paused;
        self.settings_applied.ingest_paused = paused;
        let _ = crate::config::save(&self.config_file, &self.config);
        self.apply_config_live();
        if !paused {
            self.probe_unresolved();
            if self.watch_pending {
                self.watch_pending = false;
                self.start_reconcile();
            }
            self.show_toast("Ingesta en segundo plano reanudada.");
        } else {
            self.show_toast("Ingesta en segundo plano en pausa.");
        }
    }

    /// Mantiene el vigilante de carpetas sincronizado con raíces y ajustes.
    fn sync_watcher(&mut self, ctx: &egui::Context) {
        if self.shutting_down {
            self.watcher = None;
            self.watch_rx = None;
            return;
        }
        let desired = (
            self.library_roots.clone(),
            self.config.ingest.watch && !self.config.ingest.paused,
            self.config.library.ignore_network_paths,
            self.config.library.exclude.clone(),
        );
        if self.watch_synced.as_ref() == Some(&desired) {
            return;
        }
        self.watcher = None;
        self.watch_rx = None;
        self.watch_pending = false;
        self.watch_synced = Some(desired.clone());

        if !desired.1 || desired.0.is_empty() {
            return;
        }
        let repaint_ctx = ctx.clone();
        match FolderWatcher::start(
            &desired.0,
            desired.2,
            desired.3,
            DEFAULT_WATCH_DEBOUNCE,
            move || {
                repaint_ctx.request_repaint();
            },
        ) {
            Ok((watcher, rx)) => {
                self.watcher = Some(watcher);
                self.watch_rx = Some(rx);
            }
            Err(error) => {
                self.import_status = Some(error.to_string());
            }
        }
    }

    /// Atiende señales debounced del vigilante sin lanzar dos tareas a la vez.
    fn drain_watch_events(&mut self) {
        let Some(rx) = self.watch_rx.as_ref() else {
            return;
        };
        let mut disconnected = false;
        loop {
            match rx.try_recv() {
                Ok(()) => self.watch_pending = true,
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }
        if disconnected {
            self.watch_rx = None;
            self.watcher = None;
        }
        if self.watch_pending
            && !self.config.ingest.paused
            && self.worker == Worker::Idle
            && !self.shutting_down
        {
            self.watch_pending = false;
            self.start_reconcile();
        }
    }

    fn import_folder(&mut self) {
        if self.worker != Worker::Idle {
            return;
        }

        let Some(folder) = rfd::FileDialog::new()
            .set_title(messages::IMPORT_FOLDER_TITLE)
            .pick_folder()
        else {
            return;
        };

        let Some(catalog) = self.catalog.as_ref().map(Arc::clone) else {
            self.import_status = Some(messages::CATALOG_UNAVAILABLE.to_owned());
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
                self.import_status = Some(messages::IMPORTING_FOLDER.to_owned());
            }
            Err(error) => {
                self.import_status = Some(messages::import_start_failed(error));
            }
        }
    }

    /// Recoge el resultado de la importación en segundo plano.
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
    /// La sonda corre en el hilo de PDFium, así que la UI nunca toca FFI. Una
    /// ficha obsoleta vuelve a sondearse para salir de `Stale` en cuanto se lee
    /// el archivo cambiado.
    fn probe_unresolved(&mut self) {
        if self.config.ingest.paused {
            return;
        }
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
        if !record.manual_title
            && let Some(title) = metadata.title.as_ref()
        {
            record.title.clone_from(title);
        }
        if !record.manual_author
            && let Some(author) = metadata.author.as_ref()
        {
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

        // Una sonda que falla después de una reconciliación no debe borrar el
        // estado `Missing`: el archivo ya no está, no es un PDF ilegible.
        if record.status == DocumentStatus::Missing {
            return;
        }

        record.status = DocumentStatus::Failed;
        record.failure = Some(message.to_owned());
        record.updated_at = crate::clock::now_rfc3339();
        let _ = catalog.upsert_document(&record);
    }

    fn handle_library_shortcuts(&mut self, ctx: &egui::Context) {
        // La paleta y el diálogo consumen sus propias teclas.
        if self.palette.open || self.show_shortcuts {
            return;
        }
        // Con el foco en un campo de texto, «Enter» y «Esc» son de ese campo.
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
                // «Esc» cierra los detalles; sin panel abierto no hace nada.
                LibraryShortcut::CloseDetails => self.library_view.selection.clear(),
                LibraryShortcut::SelectAll => {
                    self.library_view.selection =
                        self.visible.iter().map(|doc| doc.id.clone()).collect();
                }
            }
        }
    }

    /// Las texturas siguen en pantalla como marcador de posición, pero se
    /// marcan como obsoletas para que se vuelvan a renderizar progresivamente.
    fn invalidate_render_cache(&mut self) {
        self.bump_generation();
        self.pending.clear();
        self.upload_queue.clear();
        self.outline_thumbnails_pending.clear();
        for view in self.page_views.values_mut() {
            view.generation = 0;
        }
    }

    /// Descarta las miniaturas de páginas del panel de índice.
    fn clear_outline_thumbnails(&mut self) {
        self.outline_thumbnails.clear();
        self.outline_thumbnails_pending.clear();
        self.outline_thumbnails_failed.clear();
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
        // Actualizamos el tamaño lógico ya para que el layout no salte; la
        // textura antigua se estira unos milisegundos hasta la pasada rápida.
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

    fn ensure_row_layout(&mut self) {
        self.row_layout
            .ensure(&self.page_sizes, self.total_pages, self.zoom, self.two_page);
    }

    fn total_content_height(&self, zoom: f32) -> f32 {
        if (zoom - self.zoom).abs() < 1e-4 && self.row_layout.row_count() == self.row_count() {
            return self.row_layout.total_height();
        }
        let rows_h: f32 = (0..self.row_count())
            .map(|row| self.row_size(row, zoom).y + PAGE_GAP)
            .sum();
        CANVAS_TOP_MARGIN + rows_h + CANVAS_BOTTOM_MARGIN
    }

    /// Recorta un desplazamiento a los límites del documento en el zoom actual (`O(1)` con layout cacheado).
    fn clamp_scroll_offset(&self, offset: egui::Vec2) -> egui::Vec2 {
        let (total, max_width) = if self.row_layout.row_count() == self.row_count() {
            (self.row_layout.total_height(), self.row_layout.max_width())
        } else {
            let max_w = (0..self.row_count())
                .map(|row| self.row_size(row, self.zoom).x)
                .fold(0.0_f32, f32::max);
            (self.total_content_height(self.zoom), max_w)
        };
        let max_y = (total - self.viewport_height).max(0.0);
        let max_x = (max_width + 36.0 - self.viewport_width).max(0.0);
        egui::vec2(offset.x.clamp(0.0, max_x), offset.y.clamp(0.0, max_y))
    }

    /// Desplazamiento vertical que se guarda al cerrar o cambiar de pestaña.
    ///
    /// Si la animación del resorte sigue en curso se guarda su destino, no la
    /// posición intermedia, para no perder el tramo que el usuario ya pidió.
    fn saved_scroll_y(&self) -> f32 {
        self.scroll_spring.target().unwrap_or(self.scroll_offset).y
    }

    /// Convierte los eventos de rueda o *touchpad* interceptados en `raw_input_hook`
    /// en impulsos del resorte.
    fn capture_canvas_wheel(&mut self, ctx: &egui::Context, scroll_to: bool) {
        let ctrl = ctx.input(|input| input.modifiers.ctrl || input.modifiers.command);
        let now_secs = ctx.input(|input| input.time);
        // Evita que la rueda con Ctrl también desplace el ScrollArea.
        ctx.input_mut(|input| {
            input.smooth_scroll_delta = Vec2::ZERO;
        });
        let wheel_events = std::mem::take(&mut self.pending_wheel_events);
        if ctrl {
            self.scroll_spring.stop();
        } else if !wheel_events.is_empty() && !scroll_to {
            let current = self.scroll_offset;
            let total = self.row_layout.total_height();
            let max_width = self.row_layout.max_width();
            let max_y = (total - self.viewport_height).max(0.0);
            let max_x = (max_width + 36.0 - self.viewport_width).max(0.0);
            for (unit, delta) in wheel_events {
                if delta == Vec2::ZERO {
                    continue;
                }
                self.scroll_spring.push_wheel_event(
                    current,
                    WheelInput {
                        unit,
                        delta,
                        viewport_height: self.viewport_height,
                        wheel_scroll_lines: self.wheel_scroll_lines,
                        now_secs,
                    },
                    |pos| egui::vec2(pos.x.clamp(0.0, max_x), pos.y.clamp(0.0, max_y)),
                );
            }
            self.mark_interacted();
        }
    }

    /// Solicita el siguiente fotograma sin forzar `ControlFlow::Poll` (`Duration::ZERO`)
    /// mientras el resorte de scroll sigue activo.
    ///
    /// En `egui 0.29`, `request_repaint_after(delay)` resta `predicted_dt` antes de
    /// avisar a `eframe`; por eso sumamos `predicted_dt` al margen de `18 ms` para que
    /// `eframe` entre realmente en `ControlFlow::WaitUntil` tras `swap_buffers` y
    /// Windows entregue la inercia del *touchpad* sin retenerla detrás de `WM_PAINT`.
    fn request_scroll_aware_repaint(&self, ctx: &egui::Context) {
        if self.scroll_spring.target().is_some() || self.scroll_spring.velocity_y().abs() >= 5.0 {
            let predicted = ctx.input(|input| input.predicted_dt).clamp(0.0, 0.033);
            ctx.request_repaint_after(Duration::from_secs_f32(predicted + 0.018));
        } else {
            ctx.request_repaint();
        }
    }

    /// Avanza el resorte críticamente amortiguado y solicita repintado mientras haya movimiento.
    fn step_wheel_scroll(&mut self, ctx: &egui::Context) -> Option<egui::Vec2> {
        let dt = ctx.input(|input| input.stable_dt);
        let total = self.row_layout.total_height();
        let max_width = self.row_layout.max_width();
        let max_y = (total - self.viewport_height).max(0.0);
        let max_x = (max_width + 36.0 - self.viewport_width).max(0.0);
        let next = self.scroll_spring.step(
            self.scroll_offset,
            dt,
            self.pixels_per_point,
            Theme::reduce_motion(),
            |pos| egui::vec2(pos.x.clamp(0.0, max_x), pos.y.clamp(0.0, max_y)),
        );
        if self.scroll_spring.target().is_some() || self.scroll_spring.velocity_y().abs() >= 5.0 {
            self.request_scroll_aware_repaint(ctx);
        }
        next
    }

    fn page_top(&self, page: usize, zoom: f32) -> f32 {
        let target_row = self.page_row(page);
        if target_row == 0 {
            return 0.0;
        }
        if (zoom - self.zoom).abs() < 1e-4 && self.row_layout.row_count() == self.row_count() {
            return (self.row_layout.row_top(target_row) - 12.0).max(0.0);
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
        let adjacent = page.abs_diff(self.current_page) == 1 && !Theme::reduce_motion();
        self.current_page = page;
        self.page_input = (page + 1).to_string();
        self.ensure_row_layout();
        let target_y = self.page_top(page, self.zoom);
        let target = self.clamp_scroll_offset(egui::vec2(self.scroll_offset.x, target_y));
        if adjacent {
            self.scroll_spring.glide_to(target, OMEGA_NAV);
        } else {
            self.scroll_spring.stop();
            self.desired_scroll_offset = Some(egui::vec2(0.0, target.y));
        }
        self.mark_interacted();
        self.maybe_mark_current_doc_read();
    }

    /// Abre la barra de búsqueda o la cierra si ya estaba abierta.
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
    /// El worker recibe una petición por texto distinto; las respuestas de una
    /// consulta vieja se ignoran al comparar el texto.
    fn sync_find(&mut self, ctx: &egui::Context) {
        let visible = self.find.open && self.total_pages > 0 && self.screen == Screen::Reader;
        let query = if visible {
            self.find.query.trim().to_owned()
        } else {
            String::new()
        };

        // Cerrar la barra o borrar la consulta cancela la búsqueda en curso.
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

        // Se espera a que el usuario deje de escribir: una búsqueda en un PDF
        // largo recorre cientos de hojas y taparía el render.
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

    /// Lleva la vista a la coincidencia: página, desplazamiento y píldora.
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
                RenderResponse::Opened { generation, info }
                    if generation == self.open_generation =>
                {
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
                    self.scroll_spring.stop();
                    self.row_layout.invalidate();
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
                    // Una pasada rápida nunca debe pisar una nítida ya lista.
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
                    self.request_scroll_aware_repaint(ctx);
                }
                RenderResponse::Text {
                    generation,
                    page,
                    text,
                } => {
                    // La página sale de pendientes siempre: si no, una respuesta
                    // vieja la dejaba marcada y su texto no se volvía a pedir.
                    self.texts_pending.remove(&page);
                    if generation == self.generation {
                        self.page_texts.insert(page, text);
                        // Una copia en espera se completa al llegar la última
                        // hoja que le faltaba.
                        if let Some(selection) = self.pending_copy
                            && !self.request_missing_text(selection)
                        {
                            self.pending_copy = None;
                            self.write_selection(ctx, selection);
                        }
                    } else if page < self.total_pages {
                        // Documento o generación anteriores: se pide otra vez con
                        // la generación actual.
                        self.texts_pending.insert(page);
                        let _ = self.requests.send(RenderRequest::Text {
                            page,
                            generation: self.generation,
                        });
                    }
                    // Al quedar un hueco, entra la siguiente hoja de la cola.
                    self.pump_text_requests();
                }
                RenderResponse::PageObjects {
                    generation,
                    page,
                    objects,
                } => {
                    self.page_objects_pending.remove(&page);
                    if generation == self.generation {
                        self.page_objects.insert(page, objects);
                    } else if page < self.total_pages {
                        self.page_objects_pending.insert(page);
                        let _ = self.requests.send(RenderRequest::PageObjects {
                            page,
                            generation: self.generation,
                        });
                    }
                    self.request_scroll_aware_repaint(ctx);
                }
                RenderResponse::ExtractedImage {
                    generation,
                    page,
                    object_index,
                    image,
                } => {
                    if generation != self.generation {
                        continue;
                    }
                    let Some(pos) = self.pending_image_saves.iter().position(|pending| {
                        pending.page == page && pending.object_index == object_index
                    }) else {
                        continue;
                    };
                    let pending = self.pending_image_saves.remove(pos);
                    match Self::save_rgba_png(&pending.path, &image) {
                        Ok(()) => {
                            self.toast = Some(Toast {
                                text: format!("Imagen guardada: {}", pending.path.display()),
                                since: Instant::now(),
                            });
                        }
                        Err(message) => {
                            self.toast = Some(Toast {
                                text: format!("No se pudo guardar la imagen: {message}"),
                                since: Instant::now(),
                            });
                        }
                    }
                    ctx.request_repaint();
                }
                RenderResponse::ExtractImageFailed {
                    generation,
                    page,
                    object_index,
                    message,
                } => {
                    if generation != self.generation {
                        continue;
                    }
                    self.pending_image_saves.retain(|pending| {
                        !(pending.page == page && pending.object_index == object_index)
                    });
                    self.toast = Some(Toast {
                        text: format!("No se pudo extraer la imagen: {message}"),
                        since: Instant::now(),
                    });
                    ctx.request_repaint();
                }
                RenderResponse::ExportedRegion {
                    generation,
                    page: _,
                    rect: _,
                    image,
                } => {
                    if generation != self.generation {
                        continue;
                    }
                    let Some(path) = self.pending_region_export.take() else {
                        continue;
                    };
                    match Self::save_rgba_png(&path, &image) {
                        Ok(()) => {
                            self.toast = Some(Toast {
                                text: format!("Imagen exportada: {}", path.display()),
                                since: Instant::now(),
                            });
                        }
                        Err(message) => {
                            self.toast = Some(Toast {
                                text: format!("No se pudo exportar la imagen: {message}"),
                                since: Instant::now(),
                            });
                        }
                    }
                    ctx.request_repaint();
                }
                RenderResponse::ExportRegionFailed {
                    generation,
                    page: _,
                    rect: _,
                    message,
                } => {
                    if generation != self.generation {
                        continue;
                    }
                    self.pending_region_export = None;
                    self.toast = Some(Toast {
                        text: format!("No se pudo exportar la selección: {message}"),
                        since: Instant::now(),
                    });
                    ctx.request_repaint();
                }
                RenderResponse::PreviewRendered {
                    generation,
                    revision,
                    page,
                    data,
                } if generation == self.open_generation && revision == self.preview_revision => {
                    let size = [data.image.width, data.image.height];
                    let max_tex = ctx.input(|i| i.max_texture_side).min(8192);
                    let expected_len = size[0].checked_mul(size[1]).and_then(|n| n.checked_mul(4));
                    if size[0] > 0
                        && size[1] > 0
                        && size[0] <= max_tex
                        && size[1] <= max_tex
                        && expected_len == Some(data.image.rgba.len())
                    {
                        let image =
                            egui::ColorImage::from_rgba_unmultiplied(size, &data.image.rgba);
                        // Reutiliza el mismo handle GL por página para evitar crear y destruir
                        // texturas en cada pulsación (previene corrupción en drivers Intel OpenGL).
                        if let Some(handle) = self.preview_page_textures.get_mut(&page) {
                            handle.set(image, egui::TextureOptions::LINEAR);
                        } else {
                            let handle = ctx.load_texture(
                                format!("edit_preview_p{page}"),
                                image,
                                egui::TextureOptions::LINEAR,
                            );
                            self.preview_page_textures.insert(page, handle);
                        }
                        self.preview_page_ready.insert(page);
                        self.preview_status = PreviewStatus::Synced;
                        ctx.request_repaint();
                    }
                }
                RenderResponse::PreviewFailed {
                    generation,
                    revision,
                    page,
                    message,
                } if generation == self.open_generation && revision == self.preview_revision => {
                    self.preview_page_ready.remove(&page);
                    self.preview_status = PreviewStatus::Warning {
                        page,
                        detail: message,
                        kind: PreviewIssueKind::Failed,
                    };
                }
                RenderResponse::DocumentClosed { reply_id } => {
                    if self
                        .pending_overwrite
                        .as_ref()
                        .is_some_and(|pending| match pending {
                            PendingOverwrite::Edits { reply_id: rid, .. }
                            | PendingOverwrite::PageOp { reply_id: rid, .. } => *rid == reply_id,
                        })
                        && let Some(pending) = self.pending_overwrite.take()
                    {
                        self.start_pending_overwrite(pending);
                    }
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
                        // Primera coincidencia desde la página visible; si no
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
                    // El worker la descartó por estar fuera de pantalla.
                    if self.pending.get(&page) == Some(&quality) {
                        self.pending.remove(&page);
                    }
                }
                RenderResponse::Error {
                    generation,
                    message,
                } if (self.is_loading && generation == self.open_generation)
                    || (!self.is_loading && generation == self.generation) =>
                {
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
                RenderResponse::PageThumbnail {
                    generation,
                    page,
                    image,
                } => {
                    self.outline_thumbnails_pending.remove(&page);
                    if generation == self.generation {
                        let color_image = egui::ColorImage::from_rgba_unmultiplied(
                            [image.width, image.height],
                            &image.rgba,
                        );
                        let texture = ctx.load_texture(
                            format!("outline_page_{page}"),
                            color_image,
                            egui::TextureOptions::LINEAR,
                        );
                        self.outline_thumbnails.insert(page, texture);
                        ctx.request_repaint();
                    }
                }
                RenderResponse::PageThumbnailFailed { generation, page } => {
                    self.outline_thumbnails_pending.remove(&page);
                    if generation == self.generation {
                        self.outline_thumbnails_failed.insert(page);
                    }
                }
                // Respuesta de una generación ya descartada: se ignora.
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

    /// Píxeles de las texturas de una hoja, para el presupuesto de la caché.
    fn view_pixels(view: &PageView) -> usize {
        view.bands
            .iter()
            .map(|band| band.texture.size()[0] * band.texture.size()[1])
            .sum()
    }

    /// Convierte el arrastre del puntero en una selección de texto.
    ///
    /// Solo trabaja con el texto ya extraído de esa hoja; si aún no llegó, el
    /// arrastre no selecciona nada y la selección se descarta.
    fn handle_object_drag(&mut self, drag: ObjectDrag) {
        let x0 = drag.start.x.min(drag.current.x);
        let y0 = drag.start.y.min(drag.current.y);
        let x1 = drag.start.x.max(drag.current.x);
        let y1 = drag.start.y.max(drag.current.y);
        let rect = PdfRect::new(x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0));
        self.object_marquee = Some((drag.page, rect));

        if drag.finished {
            self.object_marquee = None;
            let selected = self
                .page_objects
                .get(&drag.page)
                .map(|objects| {
                    objects
                        .items
                        .iter()
                        .filter(|object| {
                            let b = object.bounds;
                            b.x < rect.x + rect.width
                                && rect.x < b.x + b.width
                                && b.y < rect.y + rect.height
                                && rect.y < b.y + b.height
                        })
                        .copied()
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            if selected.is_empty() {
                self.object_selection = None;
                self.toast = Some(Toast {
                    text: "No se encontró ningún objeto en la selección.".to_owned(),
                    since: Instant::now(),
                });
            } else {
                let images = selected
                    .iter()
                    .filter(|object| object.kind == woffices_core::PageObjectKind::Image)
                    .count();
                let count = selected.len();
                self.selection = None;
                self.object_selection = Some(ObjectSelectionState {
                    page: drag.page,
                    objects: selected,
                });
                let label = if count == 1 {
                    if images == 1 {
                        "1 imagen seleccionada".to_owned()
                    } else {
                        "1 objeto seleccionado".to_owned()
                    }
                } else if images == count {
                    format!("{count} imágenes seleccionadas")
                } else if images == 0 {
                    format!("{count} objetos seleccionados")
                } else {
                    format!("{count} objetos seleccionados ({images} imágenes)")
                };
                self.toast = Some(Toast {
                    text: label,
                    since: Instant::now(),
                });
            }
        } else {
            // Durante el arrastre no mezclamos con seleccion de texto.
            self.selection = None;
        }
    }

    fn handle_text_drag(&mut self, drag: TextDrag) {
        if self.edit_mode {
            return;
        }
        let Some(index) = self
            .page_texts
            .get(&drag.page)
            .and_then(|text| text.char_at(drag.position.x, drag.position.y))
        else {
            return;
        };

        let point = TextPoint::new(drag.page, index);
        // El ancla se queda donde empezó el gesto aunque el arrastre siga en
        // otra hoja; solo se reinicia cuando empieza un gesto nuevo.
        if drag.started || self.selection.is_none() {
            self.object_selection = None;
            self.object_marquee = None;
            self.selection = Some(TextSelection {
                anchor: point,
                focus: point,
            });
        } else if let Some(selection) = &mut self.selection {
            selection.focus = point;
        }
    }

    /// Selecciona la palabra o el renglón de un doble o triple clic.
    fn handle_text_click(&mut self, click: TextClick) {
        if self.edit_mode {
            return;
        }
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
        // El último índice no se conoce hasta tener el texto de esa hoja; el
        // rango se recorta al copiar, así que basta con un valor alto.
        self.selection = Some(TextSelection {
            anchor: TextPoint::new(0, 0),
            focus: TextPoint::new(self.total_pages - 1, usize::MAX),
        });
    }

    /// Copia al portapapeles el texto seleccionado.
    ///
    /// Si falta el texto de alguna hoja, lo pide y deja la copia en espera: se
    /// hace sola cuando llega la última hoja del rango.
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

    /// Pide el texto de las hojas del rango que aún no esté cargado.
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

    /// Envía peticiones de texto hasta llenar el cupo en vuelo.
    /// Pide los objetos visibles de una pagina si aun no estan cargados.
    fn request_page_objects(&mut self, page: usize) {
        if page >= self.total_pages
            || self.page_objects.contains_key(&page)
            || self.page_objects_pending.contains(&page)
        {
            return;
        }
        self.page_objects_pending.insert(page);
        let _ = self.requests.send(RenderRequest::PageObjects {
            page,
            generation: self.generation,
        });
    }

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

    /// Convierte la selección actual en rectángulos agrupados por línea.
    fn selection_rects(&self) -> Vec<(usize, PdfRect)> {
        let Some(selection) = self.selection else {
            return Vec::new();
        };
        let (start, end) = selection.ordered();
        let mut result = Vec::new();
        for page in start.page..=end.page {
            let Some(text) = self.page_texts.get(&page) else {
                continue;
            };
            let Some((from, to)) = selection.range_in(page, text.chars.len()) else {
                continue;
            };
            if from >= to || to > text.chars.len() {
                continue;
            }
            let mut current: Option<PdfRect> = None;
            let mut rects: Vec<PdfRect> = Vec::new();
            for ch in &text.chars[from..to] {
                let r = PdfRect::new(ch.x, ch.y, ch.width.max(1.0), ch.height.max(1.0));
                current = Some(match current {
                    None => r,
                    Some(c)
                        if (c.y - r.y).abs() < (r.height * 0.5)
                            && r.x <= c.x + c.width + (r.height * 0.8) =>
                    {
                        let right = (c.x + c.width).max(r.x + r.width);
                        let bottom = (c.y + c.height).max(r.y + r.height);
                        let x = c.x.min(r.x);
                        let y = c.y.min(r.y);
                        PdfRect::new(x, y, right - x, bottom - y)
                    }
                    Some(c) => {
                        rects.push(c);
                        r
                    }
                });
            }
            if let Some(c) = current {
                rects.push(c);
            }
            for rect in rects {
                result.push((page, rect));
            }
        }
        result
    }

    /// Cubre la selección con un overlay blanco (el contenido sigue en el PDF).
    fn cover_selection(&mut self) {
        let rects = self.selection_rects();
        let added = rects.len();
        for (page, rect) in rects {
            self.edit_draft.push(EditOperation::CoverRect {
                page,
                rect,
                color: PdfColor::white(),
            });
        }
        if added > 0 {
            self.selection = None;
            self.object_selection = None;
            self.object_marquee = None;
            self.show_toast(if woffices_ui::is_english() {
                format!("Visual cover queued ({added} area(s)). Original stays in PDF.")
            } else {
                format!("Tapado visual preparado ({added} bloque/s). El contenido sigue en el PDF.")
            });
        } else {
            self.show_toast(woffices_ui::tr(
                "No hay texto seleccionable para tapar.",
                "Select text first to cover.",
            ));
        }
    }

    /// Elimina de verdad el contenido bajo la selección al guardar la copia.
    fn cover_selected_objects(&mut self) {
        let Some(selection) = self.object_selection.clone() else {
            return;
        };
        if selection.objects.is_empty() {
            return;
        }
        let count = selection.objects.len();
        for object in &selection.objects {
            self.edit_draft.push(EditOperation::CoverRect {
                page: selection.page,
                rect: object.bounds,
                color: woffices_core::PdfColor::white(),
            });
        }
        self.object_selection = None;
        let label = if woffices_ui::is_english() {
            if count == 1 {
                "Visual cover queued. Original stays in PDF.".to_owned()
            } else {
                format!("{count} objects covered (visual only). Original stays in PDF.")
            }
        } else if count == 1 {
            "Tapado visual preparado. El original sigue en el PDF.".to_owned()
        } else {
            format!("{count} objetos tapados (solo visual). El original sigue en el PDF.")
        };
        self.show_toast(&label);
    }

    fn redact_selected_objects(&mut self) {
        let Some(selection) = self.object_selection.clone() else {
            return;
        };
        let images: Vec<_> = selection
            .objects
            .iter()
            .copied()
            .filter(|object| object.kind == woffices_core::PageObjectKind::Image)
            .collect();
        if images.is_empty() {
            self.show_toast("Solo se pueden eliminar imágenes seleccionadas por ahora.");
            return;
        }
        let count = images.len();
        for object in &images {
            self.edit_draft.push(EditOperation::RedactRect {
                page: selection.page,
                rect: object.bounds,
            });
        }
        self.object_selection = None;
        let label = if count == 1 {
            "Eliminación de imagen preparada. Guarda una copia para aplicar.".to_owned()
        } else {
            format!("{count} imágenes marcadas para eliminar. Guarda una copia para aplicar.")
        };
        self.show_toast(&label);
    }

    fn redact_selection(&mut self) {
        let rects = self.selection_rects();
        let added = rects.len();
        for (page, rect) in rects {
            self.edit_draft
                .push(EditOperation::RedactRect { page, rect });
        }
        if added > 0 {
            self.selection = None;
            self.object_selection = None;
            self.object_marquee = None;
            self.show_toast(if woffices_ui::is_english() {
                format!("Redaction queued ({added} area(s)). Removed when saving copy.")
            } else {
                format!(
                    "Eliminación preparada ({added} área/s). Se borrará del archivo al guardar la copia."
                )
            });
        } else {
            self.show_toast(woffices_ui::tr(
                "No hay texto seleccionable para eliminar.",
                "Select text first to redact.",
            ));
        }
    }

    fn save_edit_copy(&mut self) {
        if self.saving_edit_copy {
            self.show_toast("Ya hay un guardado en curso…");
            return;
        }
        if !self.edit_draft.is_dirty() {
            self.show_toast("No hay cambios de edición para guardar.");
            return;
        }
        let Some(source) = self.current_path.clone() else {
            self.show_toast("No hay documento abierto para guardar.");
            return;
        };
        let default_name = source
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("documento");
        let default_name = format!("{default_name} (editado).pdf");
        let Some(target) = rfd::FileDialog::new()
            .set_title("Guardar copia editada")
            .set_file_name(default_name)
            .add_filter("PDF", &["pdf"])
            .save_file()
        else {
            return;
        };

        let ops = self.edit_draft.operations().to_vec();
        match spawn_save_copy(source, target, ops, self.edit_save_sender.clone()) {
            Ok(()) => {
                self.saving_edit_copy = true;
                self.show_toast("Guardando copia editada…");
            }
            Err(err) => {
                self.show_toast(format!("No se pudo iniciar el guardado: {err}"));
            }
        }
    }

    fn drain_edit_save_events(&mut self) {
        while let Ok(event) = self.edit_save_receiver.try_recv() {
            self.saving_edit_copy = false;
            match event {
                EditSaveEvent::Saved {
                    source,
                    report,
                    backup,
                    reload,
                } => {
                    let was_current = self.current_path.as_ref() == Some(&source);
                    if was_current && !reload {
                        self.edit_draft.clear();
                        self.selected_edit_id = None;
                        self.overlay_drag = None;
                        self.active_text_box = None;
                        self.edit_image_textures.clear();
                        self.reset_edit_preview_state();
                    }
                    if reload {
                        self.edit_draft.clear();
                        self.selected_edit_id = None;
                        self.overlay_drag = None;
                        self.active_text_box = None;
                        self.edit_image_textures.clear();
                        self.edit_drafts.remove(&source);
                        if was_current {
                            let restore = Some((
                                self.current_page.min(self.total_pages.saturating_sub(1)),
                                self.zoom,
                                self.scroll_offset.y,
                            ));
                            self.load_active(&source, restore);
                        }
                    } else {
                        self.edit_drafts.remove(&source);
                    }
                    let redaction_note = if report.redactions_applied > 0 {
                        format!(" ({} redacción/es)", report.redactions_applied)
                    } else {
                        String::new()
                    };
                    if let Some(bak) = backup {
                        self.show_toast(if woffices_ui::is_english() {
                            format!(
                                "Saved ({} change(s){}). Backup: {}",
                                report.operations_applied,
                                redaction_note,
                                bak.display()
                            )
                        } else {
                            format!(
                                "Original actualizado ({} cambio/s{}). Respaldo: {}",
                                report.operations_applied,
                                redaction_note,
                                bak.display()
                            )
                        });
                    } else {
                        self.show_toast(if woffices_ui::is_english() {
                            format!(
                                "Copy saved ({} change(s){}): {}",
                                report.operations_applied,
                                redaction_note,
                                report.output.display()
                            )
                        } else {
                            format!(
                                "Copia guardada ({} cambio/s{}): {}",
                                report.operations_applied,
                                redaction_note,
                                report.output.display()
                            )
                        });
                    }
                }
                EditSaveEvent::UnsupportedRedaction {
                    source,
                    target,
                    page,
                    detail,
                } => {
                    if self.current_path.as_ref() == Some(&source) {
                        self.pending_redaction_fallback = Some(RedactionFallback {
                            source,
                            target,
                            page,
                            detail,
                            is_text_edit: false,
                        });
                    } else {
                        self.show_toast(format!(
                            "No se pudo eliminar definitivamente (página {}): {detail}",
                            page + 1
                        ));
                    }
                }
                EditSaveEvent::UnsupportedTextEdit {
                    source,
                    target,
                    page,
                    detail,
                } => {
                    if self.current_path.as_ref() == Some(&source) {
                        self.pending_redaction_fallback = Some(RedactionFallback {
                            source,
                            target,
                            page,
                            detail,
                            is_text_edit: true,
                        });
                    } else {
                        self.show_toast(format!(
                            "No se pudo editar el texto nativo (página {}): {detail}",
                            page + 1
                        ));
                    }
                }
                EditSaveEvent::Failed {
                    source,
                    message,
                    reopen,
                } => {
                    if reopen
                        && let Some(path) = source
                        && self.current_path.as_ref() == Some(&path)
                    {
                        let restore = Some((self.current_page, self.zoom, self.scroll_offset.y));
                        self.load_active(&path, restore);
                    }
                    self.show_toast(if woffices_ui::is_english() {
                        format!("Could not save PDF: {message}")
                    } else {
                        format!("No se pudo guardar el PDF: {message}")
                    });
                }
            }
        }
    }

    fn render_edit_mode_bar(&mut self, ctx: &egui::Context) {
        if !self.edit_mode || self.total_pages == 0 || self.fullscreen {
            return;
        }

        // Si está activa «Añadir texto» o «Nota», un clic en la hoja crea el elemento.
        if matches!(self.edit_tool, EditorTool::AddText | EditorTool::StickyNote)
            && self.edit_text.is_none()
            && self.sticky_note_draft.is_none()
            && self.context_menu.is_none()
            && let Some(pos) = ctx.input(|input| {
                input
                    .pointer
                    .primary_clicked()
                    .then(|| input.pointer.interact_pos())
                    .flatten()
            })
            && self.canvas_rect.contains(pos)
            && let Some((page, local_x, local_y)) = self.point_in_page(pos)
        {
            if self.edit_tool == EditorTool::AddText {
                self.open_add_text(pos);
            } else {
                self.sticky_note_draft = Some(StickyNoteDraft {
                    editing_id: None,
                    page,
                    rect: PdfRect::new(local_x, local_y, 22.0, 22.0),
                    contents: String::new(),
                    color: PdfColor::rgba(1.0, 0.88, 0.32, 1.0),
                });
            }
            self.edit_tool = EditorTool::Select;
        }

        let active_style = self
            .selected_edit_id
            .and_then(|id| self.edit_draft.find(id))
            .and_then(|(_, op)| match op {
                EditOperation::TextBox(tb) => Some((
                    tb.family,
                    tb.font_size,
                    tb.bold,
                    tb.italic,
                    tb.color,
                    tb.align,
                    tb.line_height,
                    tb.first_line_indent,
                )),
                _ => None,
            })
            .unwrap_or((
                self.text_box_defaults.family,
                self.text_box_defaults.font_size,
                self.text_box_defaults.bold,
                self.text_box_defaults.italic,
                self.text_box_defaults.color,
                self.text_box_defaults.align,
                self.text_box_defaults.line_height,
                self.text_box_defaults.first_line_indent,
            ));

        let mut close_mode = false;
        let mut do_cover = false;
        let mut do_redact = false;
        let mut do_undo = false;
        let mut do_redo = false;
        let mut do_save = false;
        let mut do_overwrite_prompt = false;
        let mut do_highlight = false;
        let mut do_insert_image = false;
        let mut do_convert_visual: Option<PreviewIssueKind> = None;
        let mut delete_selected = None;
        let mut next_family = None;
        let mut next_size = None;
        let mut toggle_bold = false;
        let mut toggle_italic = false;
        let mut next_color = None;
        let mut next_align = None;
        let mut next_line_height = None;
        let mut next_indent = None;
        let count = self.edit_draft.operations().len();

        egui::TopBottomPanel::top("reader_edit_ribbon")
            .frame(
                egui::Frame::none()
                    .fill(Theme::bg_surface())
                    .inner_margin(egui::Margin::symmetric(10.0, 5.0)),
            )
            .show(ctx, |ui| {
                woffices_ui::bottom_rule(ui, egui::vec2(10.0, 5.0));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);

                    let select_active = self.edit_tool == EditorTool::Select;
                    if woffices_ui::ghost_button(
                        ui,
                        format!(
                            "{} {}",
                            woffices_ui::icons::PENCIL_SIMPLE,
                            woffices_ui::tr("Editar", "Edit")
                        ),
                        select_active,
                    )
                    .on_hover_text(woffices_ui::tr(
                        "Haz clic en cualquier párrafo punteado para editarlo en el sitio",
                        "Click any dashed paragraph to edit it in place",
                    ))
                    .clicked()
                    {
                        self.edit_tool = EditorTool::Select;
                    }
                    let add_active = self.edit_tool == EditorTool::AddText;
                    if woffices_ui::ghost_button(
                        ui,
                        format!(
                            "{} {}",
                            woffices_ui::icons::PLUS,
                            woffices_ui::tr("Texto", "Text")
                        ),
                        add_active,
                    )
                    .on_hover_text(woffices_ui::tr(
                        "Haz clic en una página para crear un cuadro de texto",
                        "Click on a page to create a text box",
                    ))
                    .clicked()
                    {
                        self.edit_tool = if add_active {
                            EditorTool::Select
                        } else {
                            EditorTool::AddText
                        };
                    }
                    if woffices_ui::ghost_button(
                        ui,
                        format!(
                            "{} {}",
                            woffices_ui::icons::IMAGE,
                            woffices_ui::tr("Imagen", "Image")
                        ),
                        false,
                    )
                    .on_hover_text(woffices_ui::tr(
                        "Insertar imagen o firma PNG sobre la página actual",
                        "Insert PNG image or signature on current page",
                    ))
                    .clicked()
                    {
                        do_insert_image = true;
                    }
                    if woffices_ui::ghost_button(ui, woffices_ui::icons::HIGHLIGHTER, false)
                        .on_hover_text(woffices_ui::tr(
                            "Resaltar texto seleccionado (/Annot /Highlight)",
                            "Highlight selected text (/Annot /Highlight)",
                        ))
                        .clicked()
                    {
                        do_highlight = true;
                    }
                    let note_active = self.edit_tool == EditorTool::StickyNote;
                    if woffices_ui::ghost_button(ui, woffices_ui::icons::NOTE_PENCIL, note_active)
                        .on_hover_text(woffices_ui::tr(
                            "Haz clic en una página para añadir una nota adhesiva",
                            "Click on a page to place a sticky note",
                        ))
                        .clicked()
                    {
                        self.edit_tool = if note_active {
                            EditorTool::Select
                        } else {
                            EditorTool::StickyNote
                        };
                    }
                    ui.separator();

                    // Controles tipográficos (se aplican en vivo al cuadro seleccionado).
                    if woffices_ui::ghost_button(ui, active_style.0.label(), false)
                        .on_hover_text(woffices_ui::tr(
                            "Cambiar familia tipográfica",
                            "Cycle font family",
                        ))
                        .clicked()
                    {
                        next_family = Some(active_style.0.next());
                    }
                    if woffices_ui::ghost_button(ui, woffices_ui::icons::MINUS, false).clicked() {
                        next_size = Some((active_style.1 - 1.0).max(6.0));
                    }
                    ui.label(
                        egui::RichText::new(format!("{:.0}", active_style.1))
                            .size(11.5)
                            .monospace()
                            .color(Theme::text_primary()),
                    );
                    if woffices_ui::ghost_button(ui, woffices_ui::icons::PLUS, false).clicked() {
                        next_size = Some((active_style.1 + 1.0).min(72.0));
                    }
                    if woffices_ui::ghost_button(ui, "B", active_style.2)
                        .on_hover_text(woffices_ui::tr("Negrita", "Bold"))
                        .clicked()
                    {
                        toggle_bold = true;
                    }
                    if woffices_ui::ghost_button(ui, "I", active_style.3)
                        .on_hover_text(woffices_ui::tr("Cursiva", "Italic"))
                        .clicked()
                    {
                        toggle_italic = true;
                    }
                    let mut rgb = [
                        active_style.4.r.clamp(0.0, 1.0),
                        active_style.4.g.clamp(0.0, 1.0),
                        active_style.4.b.clamp(0.0, 1.0),
                    ];
                    if ui
                        .color_edit_button_rgb(&mut rgb)
                        .on_hover_text(woffices_ui::tr("Color del texto", "Text color"))
                        .changed()
                    {
                        next_color = Some(PdfColor::rgba(rgb[0], rgb[1], rgb[2], 1.0));
                    }
                    ui.separator();

                    for (align, lbl) in [
                        (PdfTextAlign::Left, woffices_ui::tr("Izq.", "L")),
                        (PdfTextAlign::Center, woffices_ui::tr("Cen.", "C")),
                        (PdfTextAlign::Right, woffices_ui::tr("Der.", "R")),
                    ] {
                        if woffices_ui::ghost_button(ui, lbl, active_style.5 == align)
                            .on_hover_text(woffices_ui::tr(
                                "Alineación del párrafo",
                                "Paragraph alignment",
                            ))
                            .clicked()
                        {
                            next_align = Some(align);
                        }
                    }
                    ui.label(
                        egui::RichText::new(woffices_ui::tr("Int.", "LH"))
                            .size(11.0)
                            .color(Theme::text_muted()),
                    );
                    if woffices_ui::ghost_button(ui, woffices_ui::icons::MINUS, false).clicked() {
                        next_line_height = Some((active_style.6 - 0.1).max(1.05));
                    }
                    ui.label(
                        egui::RichText::new(format!("{:.2}", active_style.6))
                            .size(11.0)
                            .monospace()
                            .color(Theme::text_secondary()),
                    );
                    if woffices_ui::ghost_button(ui, woffices_ui::icons::PLUS, false).clicked() {
                        next_line_height = Some((active_style.6 + 0.1).min(2.2));
                    }
                    ui.label(
                        egui::RichText::new(woffices_ui::tr("Sang.", "Ind."))
                            .size(11.0)
                            .color(Theme::text_muted()),
                    );
                    if woffices_ui::ghost_button(ui, woffices_ui::icons::MINUS, false).clicked() {
                        next_indent = Some((active_style.7 - 4.0).max(0.0));
                    }
                    ui.label(
                        egui::RichText::new(format!("{:.0}", active_style.7))
                            .size(11.0)
                            .monospace()
                            .color(Theme::text_secondary()),
                    );
                    if woffices_ui::ghost_button(ui, woffices_ui::icons::PLUS, false).clicked() {
                        next_indent = Some((active_style.7 + 4.0).min(48.0));
                    }
                    ui.separator();

                    ui.checkbox(
                        &mut self.show_content_borders,
                        egui::RichText::new(woffices_ui::tr("Bordes", "Borders"))
                            .size(11.5)
                            .color(Theme::text_secondary()),
                    )
                    .on_hover_text(woffices_ui::tr(
                        "Mostrar borde punteado del contenido",
                        "Show dashed content borders",
                    ));
                    if woffices_ui::ghost_button(ui, woffices_ui::icons::ERASER, false)
                        .on_hover_text(woffices_ui::tr("Tapar selección", "Cover selection"))
                        .clicked()
                    {
                        do_cover = true;
                    }
                    if woffices_ui::ghost_button(ui, woffices_ui::icons::X_CIRCLE, false)
                        .on_hover_text(woffices_ui::tr(
                            "Redactar selección (elimina del PDF)",
                            "Redact selection (removes from PDF)",
                        ))
                        .clicked()
                    {
                        do_redact = true;
                    }
                    if let Some(sel_id) = self.selected_edit_id
                        && woffices_ui::ghost_button(ui, woffices_ui::tr("Quitar", "Delete"), false)
                            .on_hover_text(woffices_ui::tr(
                                "Eliminar el cambio seleccionado (Supr)",
                                "Delete selected change (Del)",
                            ))
                            .clicked()
                    {
                        delete_selected = Some(sel_id);
                    }
                    if self.edit_draft.can_undo()
                        && woffices_ui::ghost_button(
                            ui,
                            woffices_ui::icons::CARET_DOUBLE_LEFT,
                            false,
                        )
                        .on_hover_text(woffices_ui::tr("Deshacer (Ctrl Z)", "Undo (Ctrl Z)"))
                        .clicked()
                    {
                        do_undo = true;
                    }
                    if self.edit_draft.can_redo()
                        && woffices_ui::ghost_button(
                            ui,
                            woffices_ui::icons::CARET_DOUBLE_RIGHT,
                            false,
                        )
                        .on_hover_text(woffices_ui::tr("Rehacer (Ctrl Y)", "Redo (Ctrl Y)"))
                        .clicked()
                    {
                        do_redo = true;
                    }

                    if count > 0 {
                        match &self.preview_status {
                            PreviewStatus::Editing => {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} {}",
                                        woffices_ui::icons::PENCIL_SIMPLE,
                                        woffices_ui::tr("Editando…", "Editing…")
                                    ))
                                    .size(11.0)
                                    .color(Theme::text_secondary()),
                                );
                            }
                            PreviewStatus::Updating => {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} {}",
                                        woffices_ui::icons::ARROWS_CLOCKWISE,
                                        woffices_ui::tr("Actualizando…", "Updating…")
                                    ))
                                    .size(11.0)
                                    .color(Theme::text_secondary()),
                                );
                            }
                            PreviewStatus::Synced => {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} {}",
                                        woffices_ui::icons::CHECK,
                                        woffices_ui::tr("Sincronizado", "Synced")
                                    ))
                                    .size(11.0)
                                    .color(Theme::success()),
                                );
                            }
                            PreviewStatus::Warning { page, detail, kind } => {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} {}",
                                        woffices_ui::icons::WARNING,
                                        woffices_ui::tr("Modo visual", "Visual mode")
                                    ))
                                    .size(11.0)
                                    .color(Theme::warning()),
                                )
                                .on_hover_text(format!(
                                    "{} {}: {detail}",
                                    woffices_ui::tr("Página", "Page"),
                                    page + 1
                                ));
                                if matches!(
                                    kind,
                                    PreviewIssueKind::UnsupportedTextEdit
                                        | PreviewIssueKind::UnsupportedRedaction
                                ) && woffices_ui::ghost_button(
                                    ui,
                                    woffices_ui::tr("Usar visual", "Use visual"),
                                    false,
                                )
                                .clicked()
                                {
                                    do_convert_visual = Some(*kind);
                                }
                            }
                            PreviewStatus::Idle => {}
                        }
                    }
                    if count > 0
                        && !self.saving_edit_copy
                        && ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(woffices_ui::tr("Guardar…", "Save…"))
                                        .size(11.5)
                                        .strong()
                                        .color(egui::Color32::WHITE),
                                )
                                .fill(Theme::accent_fill())
                                .rounding(egui::Rounding::same(woffices_ui::theme::RADIUS_PILL)),
                            )
                            .on_hover_text(woffices_ui::tr(
                                "Guardar copia editada del PDF",
                                "Save edited PDF copy",
                            ))
                            .clicked()
                    {
                        do_save = true;
                    }
                    if count > 0
                        && !self.saving_edit_copy
                        && woffices_ui::ghost_button(ui, woffices_ui::icons::FLOPPY_DISK, false)
                            .on_hover_text(woffices_ui::tr(
                                "Sobrescribir el archivo original (crea respaldo .bak)",
                                "Overwrite original file (creates .bak backup)",
                            ))
                            .clicked()
                    {
                        do_overwrite_prompt = true;
                    }
                    if woffices_ui::ghost_button(
                        ui,
                        format!(
                            "{} {}",
                            woffices_ui::icons::X,
                            woffices_ui::tr("Salir", "Exit")
                        ),
                        false,
                    )
                    .on_hover_text(woffices_ui::tr("Salir del modo edición", "Exit edit mode"))
                    .clicked()
                    {
                        close_mode = true;
                    }
                });
            });

        // No contamina `text_box_defaults` cuando el usuario solo ajusta un bloque existente.
        let editing_existing_textbox = self
            .selected_edit_id
            .and_then(|id| self.edit_draft.find(id))
            .is_some_and(|(_, op)| matches!(op, EditOperation::TextBox(_)));
        if let Some(fam) = next_family {
            if !editing_existing_textbox {
                self.text_box_defaults.family = fam;
            }
            self.apply_style_to_active_textbox(|tb| {
                tb.family = fam;
                tb.preserve_original_font = false;
            });
        }
        if let Some(sz) = next_size {
            if !editing_existing_textbox {
                self.text_box_defaults.font_size = sz;
            }
            self.apply_style_to_active_textbox(|tb| tb.font_size = sz);
        }
        if toggle_bold {
            let v = !active_style.2;
            if !editing_existing_textbox {
                self.text_box_defaults.bold = v;
            }
            self.apply_style_to_active_textbox(|tb| {
                tb.bold = v;
                tb.preserve_original_font = false;
            });
        }
        if toggle_italic {
            let v = !active_style.3;
            if !editing_existing_textbox {
                self.text_box_defaults.italic = v;
            }
            self.apply_style_to_active_textbox(|tb| {
                tb.italic = v;
                tb.preserve_original_font = false;
            });
        }
        if let Some(c) = next_color {
            if !editing_existing_textbox {
                self.text_box_defaults.color = c;
            }
            self.apply_style_to_active_textbox(|tb| tb.color = c);
        }
        if let Some(a) = next_align {
            if !editing_existing_textbox {
                self.text_box_defaults.align = a;
            }
            self.apply_style_to_active_textbox(|tb| tb.align = a);
        }
        if let Some(lh) = next_line_height {
            if !editing_existing_textbox {
                self.text_box_defaults.line_height = lh;
            }
            self.apply_style_to_active_textbox(|tb| tb.line_height = lh);
        }
        if let Some(ind) = next_indent {
            if !editing_existing_textbox {
                self.text_box_defaults.first_line_indent = ind;
            }
            self.apply_style_to_active_textbox(|tb| tb.first_line_indent = ind);
        }

        if do_cover {
            self.cover_selection();
        }
        if do_insert_image {
            self.insert_image_dialog();
        }
        if do_highlight {
            self.highlight_selection();
        }
        if let Some(sel_id) = delete_selected {
            self.active_text_box = None;
            if self.edit_draft.remove(sel_id) {
                self.selected_edit_id = None;
                self.show_toast(woffices_ui::tr("Cambio eliminado.", "Change removed."));
            }
        }
        if do_redact {
            self.redact_selection();
        }
        if do_undo {
            self.commit_active_text_box();
            self.undo_edit();
        }
        if do_redo {
            self.commit_active_text_box();
            self.redo_edit();
        }
        if let Some(kind) = do_convert_visual {
            let converted = match kind {
                PreviewIssueKind::UnsupportedTextEdit => self
                    .edit_draft
                    .replace_native_text_with_overlays(PdfColor::white()),
                PreviewIssueKind::UnsupportedRedaction => self
                    .edit_draft
                    .replace_redactions_with_covers(PdfColor::white()),
                PreviewIssueKind::Failed => 0,
            };
            if converted > 0 {
                self.selected_edit_id = None;
                self.active_text_box = None;
                self.show_toast(woffices_ui::tr(
                    "Convertido a modo visual (tapado + texto).",
                    "Converted to visual mode (cover + text).",
                ));
            }
        }
        if do_save {
            self.commit_active_text_box();
            self.save_edit_copy();
        }
        if do_overwrite_prompt {
            self.commit_active_text_box();
            self.pending_overwrite_confirm = true;
        }
        if close_mode {
            self.commit_active_text_box();
            self.edit_mode = false;
            self.edit_tool = EditorTool::Select;
            self.selected_edit_id = None;
            self.overlay_drag = None;
            self.hovered_block = None;
        }
    }

    /// Limpia la textura en vivo y la caché del worker de vista previa.
    fn reset_edit_preview_state(&mut self) {
        self.preview_revision = self.preview_revision.wrapping_add(1);
        self.preview_last_draft_rev = self.edit_draft.revision();
        self.preview_last_theme = self.page_theme;
        self.preview_last_zoom = self.zoom;
        self.preview_last_ppp = self.pixels_per_point;
        self.preview_debounce_at = None;
        self.preview_page_ready.clear();
        self.preview_page_textures.clear();
        self.preview_status = PreviewStatus::Idle;
        if let Some(worker) = self.preview_worker.as_ref() {
            worker.clear_cache();
        }
    }

    /// Reenvía a PDFium los bytes generados por `woffices-pdf-preview` o muestra avisos.
    fn drain_preview_events(&mut self) {
        while let Ok(event) = self.preview_receiver.try_recv() {
            match event {
                PreviewEvent::Ready {
                    generation,
                    revision,
                    page,
                    pdf_bytes,
                } => {
                    if generation != self.open_generation || revision != self.preview_revision {
                        continue;
                    }
                    let _ = self.requests.send(RenderRequest::RenderPreviewPage {
                        pdf_bytes,
                        page,
                        zoom: self.zoom,
                        pixels_per_point: self.pixels_per_point,
                        theme: self.page_theme,
                        quality: RenderQuality::Sharp,
                        generation,
                        revision,
                    });
                }
                PreviewEvent::UnsupportedRedaction {
                    generation,
                    revision,
                    page,
                    detail,
                } => {
                    if generation != self.open_generation || revision != self.preview_revision {
                        continue;
                    }
                    self.preview_page_ready.remove(&page);
                    self.preview_status = PreviewStatus::Warning {
                        page,
                        detail,
                        kind: PreviewIssueKind::UnsupportedRedaction,
                    };
                }
                PreviewEvent::UnsupportedTextEdit {
                    generation,
                    revision,
                    page,
                    detail,
                } => {
                    if generation != self.open_generation || revision != self.preview_revision {
                        continue;
                    }
                    self.preview_page_ready.remove(&page);
                    self.preview_status = PreviewStatus::Warning {
                        page,
                        detail,
                        kind: PreviewIssueKind::UnsupportedTextEdit,
                    };
                }
                PreviewEvent::Failed {
                    generation,
                    revision,
                    page,
                    detail,
                } => {
                    if generation != self.open_generation || revision != self.preview_revision {
                        continue;
                    }
                    self.preview_page_ready.remove(&page);
                    self.preview_status = PreviewStatus::Warning {
                        page,
                        detail,
                        kind: PreviewIssueKind::Failed,
                    };
                }
            }
        }
    }

    /// Programa la regeneración real con PDFium tras 300 ms sin cambios (debounce).
    fn pump_preview_sync(&mut self, ctx: &egui::Context) {
        const DEBOUNCE: Duration = Duration::from_millis(300);

        let draft_rev = self.edit_draft.revision();
        let zoom_changed = (self.zoom - self.preview_last_zoom).abs() > 0.01;
        let ppp_changed = (self.pixels_per_point - self.preview_last_ppp).abs() > 0.01;
        let theme_changed = self.page_theme != self.preview_last_theme;
        if draft_rev != self.preview_last_draft_rev || zoom_changed || ppp_changed || theme_changed
        {
            self.preview_last_draft_rev = draft_rev;
            self.preview_last_zoom = self.zoom;
            self.preview_last_ppp = self.pixels_per_point;
            self.preview_last_theme = self.page_theme;
            self.preview_page_ready.clear();
            self.preview_revision = self.preview_revision.wrapping_add(1);
            if self.edit_draft.is_dirty() {
                self.preview_debounce_at = Some(Instant::now() + DEBOUNCE);
                self.preview_status =
                    if self.overlay_drag.is_some() || self.active_text_box.is_some() {
                        PreviewStatus::Editing
                    } else {
                        PreviewStatus::Updating
                    };
            } else {
                self.preview_debounce_at = None;
                self.preview_status = PreviewStatus::Idle;
                return;
            }
        }

        if !self.edit_draft.is_dirty() {
            return;
        }
        if self.overlay_drag.is_some() || self.active_text_box.is_some() {
            self.preview_debounce_at = Some(Instant::now() + DEBOUNCE);
            if !matches!(self.preview_status, PreviewStatus::Editing) {
                self.preview_status = PreviewStatus::Editing;
            }
            return;
        }

        let Some(due) = self.preview_debounce_at else {
            return;
        };
        let now = Instant::now();
        if now < due {
            ctx.request_repaint_after(due - now);
            return;
        }

        self.preview_debounce_at = None;
        let Some(source) = self.current_path.clone() else {
            return;
        };
        let Some(worker) = self.preview_worker.as_ref() else {
            return;
        };

        let target_page = self
            .selected_edit_id
            .and_then(|id| self.edit_draft.find(id))
            .and_then(|(_, op)| edit_op_page(op))
            .or_else(|| {
                self.edit_draft
                    .operations()
                    .iter()
                    .any(|op| edit_op_page(op) == Some(self.current_page))
                    .then_some(self.current_page)
            })
            .or_else(|| self.edit_draft.operations().first().and_then(edit_op_page));

        let Some(page) = target_page else {
            self.preview_status = PreviewStatus::Idle;
            return;
        };
        self.preview_revision = self.preview_revision.wrapping_add(1);
        self.preview_status = PreviewStatus::Updating;
        worker.schedule(
            source,
            page,
            self.edit_draft.operations().to_vec(),
            self.open_generation,
            self.preview_revision,
        );
    }

    /// Mantiene subidas a GPU las texturas de los overlays `InsertImage` activos.
    fn sync_edit_image_textures(&mut self, ctx: &egui::Context) {
        let active_ids: HashSet<u64> = self.edit_draft.ids().iter().copied().collect();
        self.edit_image_textures
            .retain(|id, _| active_ids.contains(id));

        for (&id, op) in self
            .edit_draft
            .ids()
            .iter()
            .zip(self.edit_draft.operations())
        {
            if self.edit_image_textures.contains_key(&id) {
                continue;
            }
            if let EditOperation::InsertImage {
                pixels,
                pixel_width,
                pixel_height,
                ..
            } = op
            {
                let size = [*pixel_width as usize, *pixel_height as usize];
                let max_tex = ctx.input(|i| i.max_texture_side).min(8192);
                let expected_len = size[0].checked_mul(size[1]).and_then(|n| n.checked_mul(4));
                if size[0] > 0
                    && size[1] > 0
                    && size[0] <= max_tex
                    && size[1] <= max_tex
                    && expected_len == Some(pixels.len())
                {
                    let img = egui::ColorImage::from_rgba_unmultiplied(size, pixels);
                    let handle = ctx.load_texture(
                        format!("edit_img_{id}"),
                        img,
                        egui::TextureOptions::LINEAR,
                    );
                    self.edit_image_textures.insert(id, handle);
                }
            }
        }
    }

    /// Abre el selector de archivo PNG e inserta la imagen centrada en la página actual.
    fn insert_image_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter(woffices_ui::tr("Imagen PNG", "PNG image"), &["png"])
            .pick_file()
        else {
            return;
        };
        let rgba = match image::open(&path) {
            Ok(img) => img.to_rgba8(),
            Err(err) => {
                self.show_toast(if woffices_ui::is_english() {
                    format!("Could not load image: {err}")
                } else {
                    format!("No se pudo cargar la imagen: {err}")
                });
                return;
            }
        };
        let (pw, ph) = rgba.dimensions();
        if pw == 0 || ph == 0 {
            self.show_toast(woffices_ui::tr(
                "La imagen está vacía.",
                "The image is empty.",
            ));
            return;
        }
        let page = self.current_page;
        let page_size = self
            .page_sizes
            .get(page)
            .copied()
            .unwrap_or(egui::vec2(595.0, 842.0));
        let max_w = (page_size.x * 0.45).clamp(60.0, 220.0);
        let target_w = max_w.min(pw as f32);
        let target_h = (target_w * (ph as f32 / pw as f32)).max(12.0);
        let x = ((page_size.x - target_w) * 0.5).max(8.0);
        let y = ((page_size.y - target_h) * 0.5).max(8.0);
        let id = self.edit_draft.push_with_id(EditOperation::InsertImage {
            page,
            rect: PdfRect::new(x, y, target_w, target_h),
            pixels: rgba.into_raw(),
            pixel_width: pw,
            pixel_height: ph,
        });
        self.selected_edit_id = Some(id);
        self.show_toast(woffices_ui::tr(
            "Imagen insertada. Arrastra o redimensiona desde la esquina.",
            "Image inserted. Drag or resize from the corner.",
        ));
    }

    /// Agrupa y cachea los bloques de párrafo editables de cada hoja cargada.
    fn sync_detected_text_blocks(&mut self) {
        if !self.edit_mode {
            return;
        }
        for &(page, _) in &self.edit_page_rects {
            if self.cached_text_blocks.contains_key(&page) {
                continue;
            }
            if let Some(page_text) = self.page_texts.get(&page) {
                let blocks = group_page_text_blocks(page, page_text);
                self.cached_text_blocks.insert(page, blocks);
            }
        }
    }

    fn hit_test_detected_block(&self, screen: egui::Pos2) -> Option<EditableTextBlock> {
        for &(page, page_rect) in &self.edit_page_rects {
            if !page_rect.contains(screen) {
                continue;
            }
            let Some(blocks) = self.cached_text_blocks.get(&page) else {
                continue;
            };
            for block in blocks {
                let already_replaced = self.edit_draft.operations().iter().any(|op| {
                    matches!(
                        op,
                        EditOperation::TextBox(tb)
                            if tb.page == page
                                && tb.original_rect.is_some_and(|orig| {
                                    (orig.x - block.rect.x).abs() < 1.5
                                        && (orig.y - block.rect.y).abs() < 1.5
                                        && (orig.width - block.rect.width).abs() < 1.5
                                })
                    )
                });
                if already_replaced {
                    continue;
                }
                let r = egui::Rect::from_min_size(
                    page_rect.min + egui::vec2(block.rect.x * self.zoom, block.rect.y * self.zoom),
                    egui::vec2(block.rect.width * self.zoom, block.rect.height * self.zoom),
                )
                .expand(3.0);
                if r.contains(screen) {
                    return Some(block.clone());
                }
            }
        }
        None
    }

    fn apply_style_to_active_textbox(&mut self, mutate: impl FnOnce(&mut TextBoxEdit)) {
        let Some(sel_id) = self.selected_edit_id else {
            return;
        };
        let Some((_, EditOperation::TextBox(mut tb))) =
            self.edit_draft.find(sel_id).map(|(i, o)| (i, o.clone()))
        else {
            return;
        };
        let before = EditOperation::TextBox(tb.clone());
        mutate(&mut tb);
        let after = EditOperation::TextBox(tb);
        if self
            .active_text_box
            .as_ref()
            .is_some_and(|a| a.id == sel_id)
        {
            self.edit_draft.update_in_place(sel_id, after);
        } else {
            self.edit_draft.commit_replace(sel_id, before, after);
        }
    }

    fn commit_active_text_box(&mut self) {
        let Some(active) = self.active_text_box.take() else {
            return;
        };
        let Some((_, current)) = self.edit_draft.find(active.id).map(|(i, o)| (i, o.clone()))
        else {
            return;
        };
        let is_empty_new = matches!(
            &current,
            EditOperation::TextBox(tb) if tb.original_rect.is_none() && tb.text.trim().is_empty()
        );
        let untouched_new = active.created_on_open
            && (current == active.initial
                || textbox_only_height_changed(&active.initial, &current));
        if is_empty_new || untouched_new {
            self.edit_draft.remove(active.id);
            if self.selected_edit_id == Some(active.id) {
                self.selected_edit_id = None;
            }
            return;
        }
        if !active.created_on_open
            && current != active.initial
            && !textbox_only_height_changed(&active.initial, &current)
        {
            self.edit_draft
                .commit_replace(active.id, active.initial, current);
        }
    }

    fn cancel_active_text_box(&mut self) {
        let Some(active) = self.active_text_box.take() else {
            return;
        };
        if active.created_on_open {
            self.edit_draft.remove(active.id);
            if self.selected_edit_id == Some(active.id) {
                self.selected_edit_id = None;
            }
        } else {
            self.edit_draft.update_in_place(active.id, active.initial);
        }
    }

    /// Dibuja el `TextEdit` multilínea directamente dentro del cuadro azul activo.
    fn render_active_text_box_editor(&mut self, ctx: &egui::Context) {
        if !self.edit_mode || self.overlay_drag.is_some() {
            return;
        }
        let Some(active_id) = self.active_text_box.as_ref().map(|a| a.id) else {
            return;
        };
        let Some((_, EditOperation::TextBox(mut tb))) =
            self.edit_draft.find(active_id).map(|(i, o)| (i, o.clone()))
        else {
            self.active_text_box = None;
            return;
        };
        let Some((_, page_rect)) = self.edit_page_rects.iter().find(|(p, _)| *p == tb.page) else {
            return;
        };

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.cancel_active_text_box();
            return;
        }

        if !page_rect.is_finite()
            || !self.zoom.is_finite()
            || self.zoom <= 0.0
            || !tb.rect.x.is_finite()
            || !tb.rect.y.is_finite()
            || !tb.rect.width.is_finite()
            || !tb.rect.height.is_finite()
        {
            return;
        }
        let box_rect = egui::Rect::from_min_size(
            page_rect.min + egui::vec2(tb.rect.x * self.zoom, tb.rect.y * self.zoom),
            egui::vec2(tb.rect.width * self.zoom, tb.rect.height * self.zoom),
        );
        if !box_rect.is_finite()
            || !self.canvas_rect.is_finite()
            || !box_rect.intersects(self.canvas_rect.expand(40.0))
        {
            return;
        }
        let box_w = box_rect.width().clamp(24.0, 4096.0);
        let raw_px = tb.font_size * self.zoom;
        let px_size = if raw_px.is_finite() {
            raw_px.clamp(7.0, 160.0)
        } else {
            11.0
        };
        let safe_lh = if tb.line_height.is_finite() {
            tb.line_height.clamp(1.05, 2.5)
        } else {
            1.3
        };
        let safe_indent = if tb.first_line_indent.is_finite() {
            tb.first_line_indent.clamp(0.0, 48.0) * self.zoom
        } else {
            0.0
        };
        let font_id = Theme::pdf_editor_font(tb.family, tb.bold, tb.italic, px_size);
        let synthetic_italic = tb.italic && !Theme::has_pdf_editor_font(tb.family, tb.bold, true);
        let align = tb.align;
        let leading_space = if align == PdfTextAlign::Left {
            safe_indent
        } else {
            0.0
        };
        let to_u8 = |v: f32| {
            let safe = if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            };
            (safe * 255.0).round() as u8
        };
        let fg = egui::Color32::from_rgba_unmultiplied(
            to_u8(tb.color.r),
            to_u8(tb.color.g),
            to_u8(tb.color.b),
            255,
        );
        let need_focus = self
            .active_text_box
            .as_ref()
            .is_some_and(|a| a.focus_requested);
        if let Some(active) = &mut self.active_text_box {
            active.focus_requested = false;
        }

        let mut text_changed = false;
        let mut galley_h_px = 0.0_f32;
        let mut layouter = |ui: &egui::Ui, string: &str, _wrap_width: f32| {
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = box_w;
            job.halign = egui::Align::LEFT;
            job.append(
                string,
                leading_space,
                egui::TextFormat {
                    font_id: font_id.clone(),
                    color: fg,
                    italics: synthetic_italic,
                    line_height: Some(px_size * safe_lh),
                    ..Default::default()
                },
            );
            let mut galley = ui.fonts(|f| f.layout_job(job));
            align_galley_rows(&mut galley, box_w, align);
            galley_h_px = galley_h_px.max(galley.size().y);
            galley
        };
        // `.constrain(false)` evita que egui empuje el cuadro hacia arriba cuando
        // el bloque es alto (con zoom fuerte) y sobresale por abajo del viewport.
        egui::Area::new(egui::Id::new(("active_text_box_editor", active_id)))
            .order(egui::Order::Middle)
            .constrain(false)
            .fixed_pos(box_rect.min)
            .show(ctx, |ui| {
                ui.set_clip_rect(self.canvas_rect.intersect(ui.clip_rect()));
                ui.set_min_width(box_w);
                ui.set_max_width(box_w);
                let edit = egui::TextEdit::multiline(&mut tb.text)
                    .id(egui::Id::new(("active_tb_input", active_id)))
                    .frame(false)
                    .margin(egui::Margin::ZERO)
                    .desired_width(box_w)
                    .layouter(&mut layouter);
                let resp = ui.add(edit);
                if need_focus {
                    resp.request_focus();
                }
                if resp.changed() {
                    text_changed = true;
                }
            });

        let needed_h = (galley_h_px / self.zoom).max(tb.font_size * safe_lh);
        let height_grew = needed_h.is_finite() && needed_h > tb.rect.height + 0.5;
        if text_changed || height_grew {
            if needed_h.is_finite() && needed_h > tb.rect.height {
                tb.rect.height = needed_h;
            }
            self.edit_draft
                .update_in_place(active_id, EditOperation::TextBox(tb));
        }
    }

    /// Gestiona selección, arrastre, redimensionado, doble clic y borrado de overlays.
    fn handle_edit_overlay_interactions(&mut self, ctx: &egui::Context) {
        if !self.edit_mode
            || self.edit_tool != EditorTool::Select
            || self.edit_text.is_some()
            || self.context_menu.is_some()
        {
            self.hovered_block = None;
            return;
        }

        // Actualiza el bloque punteado bajo el cursor.
        let hover_pos = ctx.pointer_hover_pos();
        self.hovered_block = hover_pos
            .filter(|pos| self.canvas_rect.contains(*pos))
            .and_then(|pos| self.hit_test_detected_block(pos))
            .map(|b| (b.page, b.rect));
        if self.hovered_block.is_some() && self.overlay_drag.is_none() {
            ctx.set_cursor_icon(egui::CursorIcon::Text);
        }

        // Tecla Supr/Backspace borra el overlay seleccionado si no hay foco en texto.
        let editing_text = self.active_text_box.is_some() || ctx.memory(|m| m.focused()).is_some();
        if !editing_text
            && let Some(sel_id) = self.selected_edit_id
            && ctx
                .input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace))
        {
            if self.edit_draft.remove(sel_id) {
                self.selected_edit_id = None;
                self.overlay_drag = None;
                self.show_toast(woffices_ui::tr("Cambio eliminado.", "Change removed."));
            }
            return;
        }

        let (pressed, down, released, double_clicked, pos) = ctx.input(|input| {
            (
                input.pointer.primary_pressed(),
                input.pointer.primary_down(),
                input.pointer.primary_released(),
                input
                    .pointer
                    .button_double_clicked(egui::PointerButton::Primary),
                input.pointer.interact_pos(),
            )
        });
        let Some(pointer_pos) = pos else {
            if released
                && let Some(drag) = self.overlay_drag.take()
                && let Some((_, after)) = self.edit_draft.find(drag.id).map(|(i, o)| (i, o.clone()))
            {
                self.edit_draft.commit_replace(drag.id, drag.before, after);
            }
            return;
        };

        if let Some(drag) = self.overlay_drag.clone() {
            if down {
                let delta = (pointer_pos - drag.start_screen) / self.zoom.max(0.1);
                let next = transform_edit_operation_with_handle(
                    &drag.before,
                    delta,
                    drag.resize,
                    drag.box_handle,
                    drag.aspect_ratio,
                );
                self.edit_draft.update_in_place(drag.id, next);
                return;
            }
            if released {
                self.overlay_drag = None;
                if let Some((_, after)) = self.edit_draft.find(drag.id).map(|(i, o)| (i, o.clone()))
                    && self
                        .active_text_box
                        .as_ref()
                        .is_none_or(|a| a.id != drag.id)
                {
                    self.edit_draft.commit_replace(drag.id, drag.before, after);
                }
                return;
            }
        }

        if !self.canvas_rect.contains(pointer_pos) {
            return;
        }

        if double_clicked
            && let Some((id, op)) = self.hit_test_edit_overlay(pointer_pos)
            && !matches!(op, EditOperation::TextBox(_))
        {
            self.open_edit_existing_overlay(id, &op);
            return;
        }

        if pressed {
            // Prioridad 1: los 8 tiradores o el borde del TextBox seleccionado.
            if let Some(sel_id) = self.selected_edit_id
                && let Some((_, op)) = self.edit_draft.find(sel_id)
                && matches!(op, EditOperation::TextBox(_))
                && let Some(op_page) = edit_op_page(op)
                && let Some((_, page_rect)) =
                    self.edit_page_rects.iter().find(|(p, _)| *p == op_page)
                && let Some(screen_rect) = edit_operation_screen_rect(page_rect.min, op, self.zoom)
            {
                let handle = box_handle_at(screen_rect.expand(2.0), pointer_pos);
                if handle != woffices_ui::reader::BoxHandle::None {
                    self.overlay_drag = Some(OverlayDrag {
                        id: sel_id,
                        resize: handle != woffices_ui::reader::BoxHandle::Border,
                        box_handle: Some(handle),
                        start_screen: pointer_pos,
                        before: op.clone(),
                        aspect_ratio: None,
                    });
                    return;
                }
                // Clic dentro del TextBox ya activo: dejar que egui::TextEdit mueva el cursor.
                if self
                    .active_text_box
                    .as_ref()
                    .is_some_and(|a| a.id == sel_id)
                    && screen_rect.contains(pointer_pos)
                {
                    return;
                }
            }

            // Prioridad 2: asa inferior derecha para imágenes, capas y AddText clásico.
            if let Some(sel_id) = self.selected_edit_id
                && let Some((_, op)) = self.edit_draft.find(sel_id)
                && !matches!(op, EditOperation::TextBox(_))
                && let Some(op_page) = edit_op_page(op)
                && let Some((_, page_rect)) =
                    self.edit_page_rects.iter().find(|(p, _)| *p == op_page)
                && let Some(screen_rect) = edit_operation_screen_rect(page_rect.min, op, self.zoom)
                && edit_resize_handle_rect(screen_rect.expand(2.0))
                    .expand(4.0)
                    .contains(pointer_pos)
            {
                let aspect_ratio = match op {
                    EditOperation::InsertImage { rect, .. } if rect.height > 0.0 => {
                        Some(rect.width / rect.height)
                    }
                    _ => None,
                };
                self.overlay_drag = Some(OverlayDrag {
                    id: sel_id,
                    resize: true,
                    box_handle: None,
                    start_screen: pointer_pos,
                    before: op.clone(),
                    aspect_ratio,
                });
                return;
            }

            // Prioridad 3: clic en cualquier overlay ya existente.
            if let Some((id, op)) = self.hit_test_edit_overlay(pointer_pos) {
                self.commit_active_text_box();
                self.selected_edit_id = Some(id);
                if matches!(op, EditOperation::TextBox(_)) {
                    self.active_text_box = Some(ActiveTextBox {
                        id,
                        initial: op,
                        created_on_open: false,
                        focus_requested: true,
                    });
                } else {
                    self.overlay_drag = Some(OverlayDrag {
                        id,
                        resize: false,
                        box_handle: None,
                        start_screen: pointer_pos,
                        before: op,
                        aspect_ratio: None,
                    });
                }
                return;
            }

            // Prioridad 4: clic en un párrafo punteado detectado → edición directa en tiempo real.
            if let Some(block) = self.hit_test_detected_block(pointer_pos) {
                self.commit_active_text_box();
                let max_page_w = self.page_sizes.get(block.page).map(|s| s.x);
                let op = textbox_from_detected_block(&block, max_page_w);
                let id = self.edit_draft.push_with_id(op.clone());
                self.selected_edit_id = Some(id);
                self.active_text_box = Some(ActiveTextBox {
                    id,
                    initial: op,
                    created_on_open: true,
                    focus_requested: true,
                });
                return;
            }

            // Clic en vacío: confirmar y cerrar el cuadro activo.
            self.commit_active_text_box();
            self.selected_edit_id = None;
        }
    }

    fn hit_test_edit_overlay(&self, screen: egui::Pos2) -> Option<(u64, EditOperation)> {
        let ids = self.edit_draft.ids();
        let ops = self.edit_draft.operations();
        for idx in (0..ops.len()).rev() {
            let op = &ops[idx];
            let Some(op_page) = edit_op_page(op) else {
                continue;
            };
            let Some((_, page_rect)) = self.edit_page_rects.iter().find(|(p, _)| *p == op_page)
            else {
                continue;
            };
            if let Some(screen_rect) = edit_operation_screen_rect(page_rect.min, op, self.zoom)
                && screen_rect.expand(3.0).contains(screen)
            {
                let id = ids.get(idx).copied()?;
                return Some((id, op.clone()));
            }
        }
        None
    }

    fn open_edit_existing_overlay(&mut self, id: u64, op: &EditOperation) {
        match op {
            EditOperation::AddText {
                page,
                x,
                y,
                text,
                font_size,
                color,
                family,
                bold,
                italic,
            } => {
                self.edit_text = Some(EditTextDraft {
                    editing_id: Some(id),
                    page: *page,
                    x: *x,
                    y: *y,
                    original_text: String::new(),
                    text: text.clone(),
                    font_size: *font_size,
                    font_family: *family,
                    bold: *bold,
                    italic: *italic,
                    color: *color,
                    replace_rects: Vec::new(),
                    replace_mode: ReplaceMode::Cover,
                    bg_color: PdfColor::white(),
                });
            }
            EditOperation::ReplaceText {
                page,
                rect,
                original,
                replacement,
            } => {
                self.edit_text = Some(EditTextDraft {
                    editing_id: Some(id),
                    page: *page,
                    x: rect.x,
                    y: rect.y + rect.height,
                    original_text: original.clone(),
                    text: replacement.clone(),
                    font_size: (rect.height * 0.86).clamp(6.0, 72.0),
                    font_family: PdfFontFamily::Helvetica,
                    bold: false,
                    italic: false,
                    color: PdfColor::black(),
                    replace_rects: vec![(*page, *rect)],
                    replace_mode: ReplaceMode::Native,
                    bg_color: PdfColor::white(),
                });
            }
            EditOperation::StickyNote {
                page,
                rect,
                contents,
                color,
            } => {
                self.sticky_note_draft = Some(StickyNoteDraft {
                    editing_id: Some(id),
                    page: *page,
                    rect: *rect,
                    contents: contents.clone(),
                    color: *color,
                });
            }
            _ => {}
        }
    }

    fn render_edit_pending_pill(&mut self, ctx: &egui::Context) {
        if self.edit_mode {
            return;
        }
        let count = self.edit_draft.operations().len();
        if count == 0 && !self.saving_edit_copy {
            return;
        }
        let canvas = self.canvas_rect;
        if canvas.width() < 260.0 || canvas.height() < 120.0 {
            return;
        }
        let mut do_undo = false;
        let mut do_redo = false;
        let mut do_save = false;
        let mut do_discard = false;

        egui::Area::new(egui::Id::new("reader_edit_pending_pill"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2(canvas.left() + 16.0, canvas.bottom() - 50.0))
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(Theme::bg_surface())
                    .stroke(egui::Stroke::new(1.0_f32, Theme::border_card()))
                    .rounding(egui::Rounding::same(woffices_ui::theme::RADIUS_PILL))
                    .inner_margin(egui::Margin::symmetric(12.0, 5.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let status = if self.saving_edit_copy {
                                woffices_ui::tr("Guardando copia…", "Saving copy…").to_owned()
                            } else if woffices_ui::is_english() {
                                if count == 1 {
                                    "1 unsaved change".to_owned()
                                } else {
                                    format!("{count} unsaved changes")
                                }
                            } else if count == 1 {
                                "1 cambio sin guardar".to_owned()
                            } else {
                                format!("{count} cambios sin guardar")
                            };
                            ui.label(
                                egui::RichText::new(status)
                                    .size(11.5)
                                    .color(Theme::warning()),
                            );
                            if !self.saving_edit_copy {
                                if self.edit_draft.can_undo()
                                    && woffices_ui::ghost_button(
                                        ui,
                                        woffices_ui::icons::CARET_DOUBLE_LEFT,
                                        false,
                                    )
                                    .on_hover_text(woffices_ui::tr(
                                        "Deshacer cambio (Ctrl Z)",
                                        "Undo change (Ctrl Z)",
                                    ))
                                    .clicked()
                                {
                                    do_undo = true;
                                }
                                if self.edit_draft.can_redo()
                                    && woffices_ui::ghost_button(
                                        ui,
                                        woffices_ui::icons::CARET_DOUBLE_RIGHT,
                                        false,
                                    )
                                    .on_hover_text(woffices_ui::tr(
                                        "Rehacer cambio (Ctrl Y)",
                                        "Redo change (Ctrl Y)",
                                    ))
                                    .clicked()
                                {
                                    do_redo = true;
                                }
                                if woffices_ui::ghost_button(ui, woffices_ui::icons::X, false)
                                    .on_hover_text(woffices_ui::tr(
                                        "Descartar cambios sin guardar",
                                        "Discard unsaved changes",
                                    ))
                                    .clicked()
                                {
                                    do_discard = true;
                                }
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new(woffices_ui::tr(
                                                "Guardar copia…",
                                                "Save copy…",
                                            ))
                                            .size(11.5)
                                            .strong()
                                            .color(egui::Color32::WHITE),
                                        )
                                        .fill(Theme::accent_fill())
                                        .rounding(
                                            egui::Rounding::same(woffices_ui::theme::RADIUS_PILL),
                                        ),
                                    )
                                    .clicked()
                                {
                                    do_save = true;
                                }
                            }
                        });
                    });
            });

        if do_undo {
            self.undo_edit();
        }
        if do_redo {
            self.redo_edit();
        }
        if do_discard {
            self.edit_draft.clear();
            self.selected_edit_id = None;
            self.overlay_drag = None;
            self.active_text_box = None;
            self.edit_image_textures.clear();
            self.reset_edit_preview_state();
            if let Some(path) = self.current_path.as_ref() {
                self.edit_drafts.remove(path);
            }
            self.show_toast(woffices_ui::tr(
                "Cambios descartados.",
                "Changes discarded.",
            ));
        }
        if do_save {
            self.save_edit_copy();
        }
    }

    fn render_close_tab_confirm(&mut self, ctx: &egui::Context) {
        let Some(index) = self.pending_close_tab else {
            return;
        };
        let count = self.edit_draft.operations().len();
        let mut save = false;
        let mut discard = false;
        let mut cancel = false;

        egui::Window::new(woffices_ui::tr("Cambios sin guardar", "Unsaved changes"))
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_min_width(300.0);
                ui.label(if woffices_ui::is_english() {
                    format!("There are {count} unsaved edit(s) in this tab.")
                } else {
                    format!("Hay {count} cambio(s) de edición sin guardar en esta pestaña.")
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(woffices_ui::tr(
                                    "Guardar copia…",
                                    "Save copy…",
                                ))
                                .strong()
                                .color(egui::Color32::WHITE),
                            )
                            .fill(Theme::accent_fill()),
                        )
                        .clicked()
                    {
                        save = true;
                    }
                    if ui.button(woffices_ui::tr("Descartar", "Discard")).clicked() {
                        discard = true;
                    }
                    if ui.button(woffices_ui::tr("Cancelar", "Cancel")).clicked() {
                        cancel = true;
                    }
                });
            });

        if save {
            self.pending_close_tab = None;
            self.save_edit_copy();
        } else if discard {
            self.pending_close_tab = None;
            self.force_close_tab(index);
        } else if cancel {
            self.pending_close_tab = None;
        }
    }

    fn render_redaction_fallback_dialog(&mut self, ctx: &egui::Context) {
        let Some(fallback) = self.pending_redaction_fallback.clone() else {
            return;
        };
        let mut convert_and_save = false;
        let mut cancel = false;

        let (title, lead, warning, button_label) = if fallback.is_text_edit {
            (
                woffices_ui::tr(
                    "No se pudo editar el texto nativo",
                    "Could not edit native text",
                ),
                if woffices_ui::is_english() {
                    format!(
                        "Could not rewrite original text on page {}: {}",
                        fallback.page + 1,
                        fallback.detail
                    )
                } else {
                    format!(
                        "No se pudo reescribir el texto original en la página {}: {}",
                        fallback.page + 1,
                        fallback.detail
                    )
                },
                woffices_ui::tr(
                    "Puedes usar tapado visual y escribir el texto nuevo encima (el original seguirá dentro del PDF).",
                    "You can use a visual cover and place the new text on top (original remains in the PDF).",
                ),
                woffices_ui::tr("Tapar y escribir encima", "Cover and write on top"),
            )
        } else {
            (
                woffices_ui::tr(
                    "No se puede eliminar definitivamente",
                    "Cannot permanently redact",
                ),
                if woffices_ui::is_english() {
                    format!(
                        "Could not permanently remove content on page {}: {}",
                        fallback.page + 1,
                        fallback.detail
                    )
                } else {
                    format!(
                        "No se pudo borrar de forma permanente en la página {}: {}",
                        fallback.page + 1,
                        fallback.detail
                    )
                },
                woffices_ui::tr(
                    "Puedes cambiar a tapado visual: el área quedará cubierta en blanco, pero el contenido original seguirá dentro del archivo PDF.",
                    "You can switch to a visual cover: the area turns white, but original content remains inside the PDF.",
                ),
                woffices_ui::tr("Cambiar a tapado visual", "Switch to visual cover"),
            )
        };

        egui::Window::new(title)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_min_width(340.0);
                ui.set_max_width(420.0);
                ui.add(egui::Label::new(lead).wrap());
                ui.add_space(8.0);
                ui.add(
                    egui::Label::new(egui::RichText::new(warning).color(Theme::text_secondary()))
                        .wrap(),
                );
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(button_label)
                                    .strong()
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(Theme::accent_fill()),
                        )
                        .clicked()
                    {
                        convert_and_save = true;
                    }
                    if ui.button(woffices_ui::tr("Cancelar", "Cancel")).clicked() {
                        cancel = true;
                    }
                });
            });

        if convert_and_save {
            self.pending_redaction_fallback = None;
            if self.current_path.as_ref() == Some(&fallback.source) {
                let converted = if fallback.is_text_edit {
                    self.edit_draft
                        .replace_native_text_with_overlays(PdfColor::white())
                } else {
                    self.edit_draft
                        .replace_redactions_with_covers(PdfColor::white())
                };
                if converted > 0 {
                    let ops = self.edit_draft.operations().to_vec();
                    match spawn_save_copy(
                        fallback.source,
                        fallback.target,
                        ops,
                        self.edit_save_sender.clone(),
                    ) {
                        Ok(()) => {
                            self.saving_edit_copy = true;
                            self.show_toast(if fallback.is_text_edit {
                                woffices_ui::tr(
                                    "Cambiado a tapado y texto encima. Guardando copia…",
                                    "Switched to cover + overlay. Saving copy…",
                                )
                            } else {
                                woffices_ui::tr(
                                    "Cambiado a tapado visual. Guardando copia…",
                                    "Switched to visual cover. Saving copy…",
                                )
                            });
                        }
                        Err(err) => {
                            self.show_toast(if woffices_ui::is_english() {
                                format!("Could not start save: {err}")
                            } else {
                                format!("No se pudo iniciar el guardado: {err}")
                            });
                        }
                    }
                }
            }
        } else if cancel {
            self.pending_redaction_fallback = None;
        }
    }

    /// Crea una anotación estándar `/Highlight` a partir de la selección actual.
    fn highlight_selection(&mut self) {
        let rects = self.selection_rects();
        if rects.is_empty() {
            self.show_toast(woffices_ui::tr(
                "Selecciona texto primero para resaltar.",
                "Select text first to highlight.",
            ));
            return;
        }
        let mut by_page: BTreeMap<usize, Vec<PdfRect>> = BTreeMap::new();
        for (page, rect) in rects {
            by_page.entry(page).or_default().push(rect);
        }
        let mut count = 0_usize;
        for (page, page_rects) in by_page {
            count += 1;
            self.edit_draft.push(EditOperation::Highlight {
                page,
                rects: page_rects,
                color: PdfColor::rgba(1.0, 0.88, 0.28, 1.0),
            });
        }
        self.selection = None;
        self.show_toast(if woffices_ui::is_english() {
            format!("Highlight added ({count} page(s)). Save to persist as PDF annotation.")
        } else {
            format!("Resaltado añadido ({count} pág.). Guarda para escribir la anotación PDF.")
        });
    }

    fn prompt_page_operation(&mut self, op: woffices_pdf_edit::PageOperation, label: String) {
        if self.saving_edit_copy {
            self.show_toast(woffices_ui::tr(
                "Ya hay un guardado en curso…",
                "A save operation is already running…",
            ));
            return;
        }
        if self.edit_draft.is_dirty() {
            self.show_toast(woffices_ui::tr(
                "Guarda o descarta los cambios de texto antes de modificar páginas.",
                "Save or discard text edits before modifying pages.",
            ));
            return;
        }
        let Some(source) = self.current_path.clone() else {
            return;
        };
        self.pending_page_op_dialog = Some(PendingPageOpDialog { source, op, label });
    }

    fn request_overwrite_edits(&mut self) {
        if self.saving_edit_copy || !self.edit_draft.is_dirty() {
            return;
        }
        let Some(source) = self.current_path.clone() else {
            return;
        };
        let reply_id = self.overwrite_reply_seq;
        self.overwrite_reply_seq = self.overwrite_reply_seq.wrapping_add(1);
        let ops = self.edit_draft.operations().to_vec();
        self.reset_edit_preview_state();
        self.saving_edit_copy = true;
        self.pending_overwrite = Some(PendingOverwrite::Edits {
            source,
            operations: ops,
            reply_id,
        });
        let _ = self
            .requests
            .send(RenderRequest::CloseDocument { reply_id });
        self.show_toast(woffices_ui::tr(
            "Creando respaldo .bak y sobrescribiendo original…",
            "Creating .bak backup and overwriting original…",
        ));
    }

    fn request_overwrite_page_op(&mut self, source: PathBuf, op: woffices_pdf_edit::PageOperation) {
        if self.saving_edit_copy {
            return;
        }
        let reply_id = self.overwrite_reply_seq;
        self.overwrite_reply_seq = self.overwrite_reply_seq.wrapping_add(1);
        self.reset_edit_preview_state();
        self.saving_edit_copy = true;
        self.pending_overwrite = Some(PendingOverwrite::PageOp {
            source,
            op,
            reply_id,
        });
        let _ = self
            .requests
            .send(RenderRequest::CloseDocument { reply_id });
        self.show_toast(woffices_ui::tr(
            "Creando respaldo .bak y aplicando operación de página…",
            "Creating .bak backup and applying page operation…",
        ));
    }

    fn start_pending_overwrite(&mut self, pending: PendingOverwrite) {
        let res = match pending {
            PendingOverwrite::Edits {
                source, operations, ..
            } => spawn_save_overwrite(source, operations, self.edit_save_sender.clone()),
            PendingOverwrite::PageOp { source, op, .. } => {
                spawn_page_operation(source, None, op, self.edit_save_sender.clone())
            }
        };
        if let Err(err) = res {
            self.saving_edit_copy = false;
            if let Some(path) = self.current_path.clone() {
                let restore = Some((self.current_page, self.zoom, self.scroll_offset.y));
                self.load_active(&path, restore);
            }
            self.show_toast(if woffices_ui::is_english() {
                format!("Could not start overwrite: {err}")
            } else {
                format!("No se pudo iniciar la sobrescritura: {err}")
            });
        }
    }

    fn render_sticky_note_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut draft) = self.sticky_note_draft.take() else {
            return;
        };
        let mut save = false;
        let mut cancel = false;

        egui::Window::new(woffices_ui::tr("Nota adhesiva PDF", "PDF sticky note"))
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_min_width(300.0);
                ui.add(
                    egui::TextEdit::multiline(&mut draft.contents)
                        .desired_rows(4)
                        .desired_width(300.0)
                        .hint_text(woffices_ui::tr(
                            "Escribe el contenido de la nota…",
                            "Write the note contents…",
                        )),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(woffices_ui::tr("Color:", "Color:"))
                            .size(11.5)
                            .color(Theme::text_secondary()),
                    );
                    for (r, g, b, label) in [
                        (1.0, 0.88, 0.32, woffices_ui::tr("Ámbar", "Amber")),
                        (0.45, 0.78, 1.0, woffices_ui::tr("Azul", "Blue")),
                        (0.48, 0.88, 0.62, woffices_ui::tr("Verde", "Green")),
                    ] {
                        let c = PdfColor::rgba(r, g, b, 1.0);
                        let active = (draft.color.r - r).abs() < 0.05
                            && (draft.color.g - g).abs() < 0.05
                            && (draft.color.b - b).abs() < 0.05;
                        if woffices_ui::ghost_button(ui, label, active).clicked() {
                            draft.color = c;
                        }
                    }
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(woffices_ui::tr("Guardar nota", "Save note"))
                                    .strong()
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(Theme::accent_fill()),
                        )
                        .clicked()
                    {
                        save = true;
                    }
                    if ui.button(woffices_ui::tr("Cancelar", "Cancel")).clicked()
                        || ctx.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        cancel = true;
                    }
                });
            });

        if save {
            let op = EditOperation::StickyNote {
                page: draft.page,
                rect: draft.rect,
                contents: draft.contents,
                color: draft.color,
            };
            if let Some(id) = draft.editing_id
                && let Some((_, before)) = self.edit_draft.find(id).map(|(i, o)| (i, o.clone()))
            {
                self.edit_draft.commit_replace(id, before, op);
            } else {
                let id = self.edit_draft.push_with_id(op);
                self.selected_edit_id = Some(id);
            }
            self.show_toast(woffices_ui::tr(
                "Nota adhesiva añadida al borrador.",
                "Sticky note added to draft.",
            ));
        } else if !cancel {
            self.sticky_note_draft = Some(draft);
        }
    }

    fn render_overwrite_confirm_dialog(&mut self, ctx: &egui::Context) {
        if !self.pending_overwrite_confirm {
            return;
        }
        let mut confirm = false;
        let mut cancel = false;
        let filename = self
            .current_path
            .as_deref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("PDF");

        egui::Window::new(woffices_ui::tr(
            "Sobrescribir archivo original",
            "Overwrite original file",
        ))
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            ui.set_min_width(340.0);
            ui.set_max_width(420.0);
            ui.add(
                egui::Label::new(if woffices_ui::is_english() {
                    format!("Overwrite \"{filename}\" directly on disk?")
                } else {
                    format!("¿Sobrescribir \"{filename}\" directamente en disco?")
                })
                .wrap(),
            );
            ui.add_space(6.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(woffices_ui::tr(
                        "Antes de escribir se guardará una copia de respaldo (.bak) junto al archivo original.",
                        "A backup copy (.bak) will be saved next to the original file before writing.",
                    ))
                    .color(Theme::text_secondary()),
                )
                .wrap(),
            );
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new(woffices_ui::tr(
                                "Sobrescribir con .bak",
                                "Overwrite with .bak",
                            ))
                            .strong()
                            .color(egui::Color32::WHITE),
                        )
                        .fill(Theme::danger_fill()),
                    )
                    .clicked()
                {
                    confirm = true;
                }
                if ui.button(woffices_ui::tr("Cancelar", "Cancel")).clicked()
                    || ctx.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    cancel = true;
                }
            });
        });

        if confirm {
            self.pending_overwrite_confirm = false;
            self.request_overwrite_edits();
        } else if cancel {
            self.pending_overwrite_confirm = false;
        }
    }

    fn render_page_op_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.pending_page_op_dialog.clone() else {
            return;
        };
        let mut save_copy = false;
        let mut overwrite = false;
        let mut cancel = false;

        egui::Window::new(woffices_ui::tr("Operación de página", "Page operation"))
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_min_width(340.0);
                ui.set_max_width(420.0);
                ui.add(egui::Label::new(&dialog.label).wrap());
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(woffices_ui::tr(
                            "Elige guardar una copia nueva (recomendado) o sobrescribir el original creando respaldo .bak.",
                            "Choose saving a new copy (recommended) or overwriting the original with a .bak backup.",
                        ))
                        .color(Theme::text_secondary()),
                    )
                    .wrap(),
                );
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(woffices_ui::tr(
                                    "Guardar copia…",
                                    "Save copy…",
                                ))
                                .strong()
                                .color(egui::Color32::WHITE),
                            )
                            .fill(Theme::accent_fill()),
                        )
                        .clicked()
                    {
                        save_copy = true;
                    }
                    if ui
                        .button(woffices_ui::tr("Sobrescribir (.bak)", "Overwrite (.bak)"))
                        .clicked()
                    {
                        overwrite = true;
                    }
                    if ui.button(woffices_ui::tr("Cancelar", "Cancel")).clicked()
                        || ctx.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        cancel = true;
                    }
                });
            });

        if save_copy {
            self.pending_page_op_dialog = None;
            let stem = dialog
                .source
                .file_stem()
                .and_then(|n| n.to_str())
                .unwrap_or("documento");
            if let Some(target) = rfd::FileDialog::new()
                .set_title(woffices_ui::tr("Guardar copia editada", "Save edited copy"))
                .set_file_name(format!("{stem} (paginas).pdf"))
                .add_filter("PDF", &["pdf"])
                .save_file()
            {
                match spawn_page_operation(
                    dialog.source,
                    Some(target),
                    dialog.op,
                    self.edit_save_sender.clone(),
                ) {
                    Ok(()) => {
                        self.saving_edit_copy = true;
                        self.show_toast(woffices_ui::tr(
                            "Aplicando operación de página…",
                            "Applying page operation…",
                        ));
                    }
                    Err(err) => {
                        self.show_toast(format!("No se pudo iniciar el guardado: {err}"));
                    }
                }
            }
        } else if overwrite {
            self.pending_page_op_dialog = None;
            self.request_overwrite_page_op(dialog.source, dialog.op);
        } else if cancel {
            self.pending_page_op_dialog = None;
        }
    }
    /// Busca si hay una imagen visible bajo `screen` y devuelve su rectángulo en pantalla.
    fn image_at_screen(
        &self,
        screen: egui::Pos2,
    ) -> Option<(usize, woffices_core::PageObject, egui::Rect)> {
        if !self.canvas_rect.contains(screen) {
            return None;
        }
        let (page, page_rect) = self
            .edit_page_rects
            .iter()
            .find(|(_, rect)| rect.contains(screen))?;
        let objects = self.page_objects.get(page)?;
        let local = (screen - page_rect.min) / self.zoom;
        let hit = objects.items.iter().rev().find(|obj| {
            obj.kind == woffices_core::PageObjectKind::Image
                && local.x >= obj.bounds.x
                && local.x <= obj.bounds.x + obj.bounds.width
                && local.y >= obj.bounds.y
                && local.y <= obj.bounds.y + obj.bounds.height
        })?;
        let screen_rect = egui::Rect::from_min_size(
            page_rect.min + egui::vec2(hit.bounds.x * self.zoom, hit.bounds.y * self.zoom),
            egui::vec2(hit.bounds.width * self.zoom, hit.bounds.height * self.zoom),
        );
        Some((*page, *hit, screen_rect))
    }

    /// Convierte un punto de pantalla en coordenadas PDF de la hoja bajo él.
    fn point_in_page(&self, screen: egui::Pos2) -> Option<(usize, f32, f32)> {
        let (page, rect) = self
            .edit_page_rects
            .iter()
            .find(|(_, rect)| rect.contains(screen))?;
        let local = (screen - rect.min) / self.zoom;
        Some((*page, local.x.max(0.0), local.y.max(0.0)))
    }

    /// Crea un nuevo cuadro de texto editable en el punto indicado.
    fn open_add_text(&mut self, screen: egui::Pos2) {
        let Some((page, x, y)) = self.point_in_page(screen) else {
            self.show_toast(woffices_ui::tr(
                "El clic no está sobre una página.",
                "The click is not on a page.",
            ));
            return;
        };
        self.commit_active_text_box();
        let d = self.text_box_defaults;
        let op = EditOperation::TextBox(TextBoxEdit {
            page,
            original_rect: None,
            bg_color: PdfColor::white(),
            rect: PdfRect::new(x, y, 190.0, (d.font_size * 1.8).max(24.0)),
            text: String::new(),
            font_size: d.font_size,
            line_height: d.line_height,
            first_line_indent: d.first_line_indent,
            align: d.align,
            color: d.color,
            family: d.family,
            bold: d.bold,
            italic: d.italic,
            preserve_original_font: false,
        });
        let id = self.edit_draft.push_with_id(op.clone());
        self.selected_edit_id = Some(id);
        self.active_text_box = Some(ActiveTextBox {
            id,
            initial: op,
            created_on_open: true,
            focus_requested: true,
        });
        self.context_menu = None;
    }

    fn undo_edit(&mut self) {
        if self.edit_draft.undo() {
            self.show_toast(woffices_ui::tr(
                "Último cambio deshecho.",
                "Last change undone.",
            ));
        }
    }

    fn redo_edit(&mut self) {
        if self.edit_draft.redo() {
            self.show_toast(woffices_ui::tr("Cambio rehecho.", "Change redone."));
        }
    }

    /// Editor de texto en línea posicionado directamente sobre la hoja PDF.
    fn render_edit_text_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut draft) = self.edit_text.take() else {
            return;
        };
        let is_replace = draft.is_replace();
        let needs_focus = ctx.memory(|memory| memory.focused().is_none());
        let mut save = false;
        let mut cancel = false;

        let (paper_bg, _) = woffices_ui::paper_swatch(self.page_theme);
        let luminance = u16::from(paper_bg.r()) + u16::from(paper_bg.g()) + u16::from(paper_bg.b());
        let paper_ink = if luminance > 384 {
            egui::Color32::from_rgb(24, 24, 28)
        } else {
            egui::Color32::from_rgb(240, 242, 246)
        };

        let target_screen = self
            .edit_page_rects
            .iter()
            .find(|(p, _)| *p == draft.page)
            .map(|(_, page_rect)| {
                page_rect.min
                    + egui::vec2(draft.x * self.zoom, (draft.y - draft.font_size) * self.zoom)
            })
            .unwrap_or_else(|| self.canvas_rect.center() - egui::vec2(120.0, 24.0));

        let box_w = if let Some((_, rect)) = draft.replace_rects.first() {
            (rect.width * self.zoom).clamp(160.0, 420.0)
        } else {
            240.0
        };
        let max_x =
            (self.canvas_rect.right() - box_w.max(280.0) - 12.0).max(self.canvas_rect.left() + 8.0);
        let max_y = (self.canvas_rect.bottom() - 120.0).max(self.canvas_rect.top() + 58.0);
        let anchor = egui::pos2(
            target_screen.x.clamp(self.canvas_rect.left() + 8.0, max_x),
            target_screen.y.clamp(self.canvas_rect.top() + 58.0, max_y),
        );

        let font_px = (draft.font_size * self.zoom).clamp(11.0, 40.0);
        let text_font = if matches!(draft.font_family, PdfFontFamily::Courier) {
            egui::FontId::monospace(font_px)
        } else {
            egui::FontId::proportional(font_px)
        };

        egui::Area::new(egui::Id::new("inline_pdf_text_editor"))
            .order(egui::Order::Foreground)
            .fixed_pos(anchor)
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(paper_bg)
                    .stroke(egui::Stroke::new(1.5_f32, Theme::accent()))
                    .rounding(egui::Rounding::same(woffices_ui::theme::RADIUS_SM))
                    .shadow(egui::Shadow {
                        offset: egui::vec2(0.0, 6.0),
                        blur: 18.0,
                        spread: 0.0,
                        color: egui::Color32::from_black_alpha(120),
                    })
                    .inner_margin(egui::Margin::symmetric(6.0, 4.0))
                    .show(ui, |ui| {
                        let edit = if is_replace {
                            egui::TextEdit::singleline(&mut draft.text)
                        } else {
                            egui::TextEdit::multiline(&mut draft.text).desired_rows(2)
                        }
                        .id(egui::Id::new("inline_pdf_text_input"))
                        .frame(false)
                        .font(text_font)
                        .text_color(if is_replace {
                            paper_ink
                        } else {
                            egui::Color32::from_rgba_unmultiplied(
                                (draft.color.r.clamp(0.0, 1.0) * 255.0).round() as u8,
                                (draft.color.g.clamp(0.0, 1.0) * 255.0).round() as u8,
                                (draft.color.b.clamp(0.0, 1.0) * 255.0).round() as u8,
                                255,
                            )
                        })
                        .hint_text(if is_replace {
                            woffices_ui::tr("Nuevo texto…", "New text…")
                        } else {
                            woffices_ui::tr("Escribe aquí…", "Type here…")
                        })
                        .desired_width(box_w);
                        let resp = ui.add(edit);
                        if needs_focus {
                            resp.request_focus();
                        }
                        let (enter, ctrl_enter, escape) = ui.input(|i| {
                            (
                                i.key_pressed(egui::Key::Enter),
                                i.modifiers.ctrl && i.key_pressed(egui::Key::Enter),
                                i.key_pressed(egui::Key::Escape),
                            )
                        });
                        if escape {
                            cancel = true;
                        } else if (is_replace && enter && resp.lost_focus()) || ctrl_enter {
                            save = true;
                        }
                    });

                ui.add_space(4.0);
                egui::Frame::none()
                    .fill(Theme::bg_surface())
                    .stroke(egui::Stroke::new(1.0_f32, Theme::border_card()))
                    .rounding(egui::Rounding::same(woffices_ui::theme::RADIUS_PILL))
                    .shadow(egui::Shadow {
                        offset: egui::vec2(0.0, 4.0),
                        blur: 14.0,
                        spread: 0.0,
                        color: egui::Color32::from_black_alpha(120),
                    })
                    .inner_margin(egui::Margin::symmetric(8.0, 4.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if is_replace {
                                for (mode, label, tip) in [
                                    (
                                        ReplaceMode::Native,
                                        woffices_ui::tr("Nativo", "Native"),
                                        woffices_ui::tr(
                                            "Reescribe el operador Tj/TJ dentro del PDF",
                                            "Rewrites Tj/TJ operator inside PDF",
                                        ),
                                    ),
                                    (
                                        ReplaceMode::Cover,
                                        woffices_ui::tr("Tapar", "Cover"),
                                        woffices_ui::tr(
                                            "Cubre visualmente y escribe encima",
                                            "Covers visually and writes on top",
                                        ),
                                    ),
                                    (
                                        ReplaceMode::Redact,
                                        woffices_ui::tr("Redactar", "Redact"),
                                        woffices_ui::tr(
                                            "Elimina el texto original al guardar",
                                            "Removes original text when saving",
                                        ),
                                    ),
                                ] {
                                    if woffices_ui::ghost_button(
                                        ui,
                                        label,
                                        draft.replace_mode == mode,
                                    )
                                    .on_hover_text(tip)
                                    .clicked()
                                    {
                                        draft.replace_mode = mode;
                                    }
                                }
                                if draft.replace_mode == ReplaceMode::Cover {
                                    let mut rgb = [
                                        draft.bg_color.r.clamp(0.0, 1.0),
                                        draft.bg_color.g.clamp(0.0, 1.0),
                                        draft.bg_color.b.clamp(0.0, 1.0),
                                    ];
                                    if ui.color_edit_button_rgb(&mut rgb).changed() {
                                        draft.bg_color =
                                            PdfColor::rgba(rgb[0], rgb[1], rgb[2], 1.0);
                                    }
                                }
                            } else {
                                if woffices_ui::ghost_button(ui, draft.font_family.label(), false)
                                    .on_hover_text(woffices_ui::tr(
                                        "Cambiar familia tipográfica",
                                        "Cycle font family",
                                    ))
                                    .clicked()
                                {
                                    draft.font_family = draft.font_family.next();
                                }
                                if woffices_ui::ghost_button(ui, "B", draft.bold)
                                    .on_hover_text(woffices_ui::tr("Negrita", "Bold"))
                                    .clicked()
                                {
                                    draft.bold = !draft.bold;
                                }
                                if woffices_ui::ghost_button(ui, "I", draft.italic)
                                    .on_hover_text(woffices_ui::tr("Cursiva", "Italic"))
                                    .clicked()
                                {
                                    draft.italic = !draft.italic;
                                }
                                if woffices_ui::ghost_button(ui, woffices_ui::icons::MINUS, false)
                                    .clicked()
                                {
                                    draft.font_size = (draft.font_size - 1.0).max(6.0);
                                }
                                ui.label(
                                    egui::RichText::new(format!("{:.0}", draft.font_size))
                                        .size(11.0)
                                        .monospace()
                                        .color(Theme::text_secondary()),
                                );
                                if woffices_ui::ghost_button(ui, woffices_ui::icons::PLUS, false)
                                    .clicked()
                                {
                                    draft.font_size = (draft.font_size + 1.0).min(72.0);
                                }
                                let mut rgb = [
                                    draft.color.r.clamp(0.0, 1.0),
                                    draft.color.g.clamp(0.0, 1.0),
                                    draft.color.b.clamp(0.0, 1.0),
                                ];
                                if ui.color_edit_button_rgb(&mut rgb).changed() {
                                    draft.color = PdfColor::rgba(rgb[0], rgb[1], rgb[2], 1.0);
                                }
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new(woffices_ui::icons::CHECK)
                                            .size(12.0)
                                            .color(egui::Color32::WHITE),
                                    )
                                    .fill(Theme::accent_fill())
                                    .rounding(egui::Rounding::same(woffices_ui::theme::RADIUS_SM)),
                                )
                                .on_hover_text(woffices_ui::tr(
                                    "Aplicar (Ctrl+Enter)",
                                    "Apply (Ctrl+Enter)",
                                ))
                                .clicked()
                            {
                                save = true;
                            }
                            if woffices_ui::ghost_button(ui, woffices_ui::icons::X, false)
                                .on_hover_text(woffices_ui::tr("Cancelar (Esc)", "Cancel (Esc)"))
                                .clicked()
                            {
                                cancel = true;
                            }
                        });
                    });
            });

        if save {
            let text = draft.text.trim_end().to_owned();
            if text.trim().is_empty() {
                self.show_toast(woffices_ui::tr(
                    "Escribe texto para continuar.",
                    "Type text to continue.",
                ));
                self.edit_text = Some(draft);
                return;
            }
            let mut ops = draft.build_operations(text);
            if let Some(editing_id) = draft.editing_id
                && ops.len() == 1
                && let Some(op) = ops.pop()
            {
                self.edit_draft.update(editing_id, op);
                self.selected_edit_id = Some(editing_id);
                self.show_toast(woffices_ui::tr("Cambio actualizado.", "Change updated."));
                return;
            }
            let mut last_id = None;
            for op in ops {
                last_id = Some(self.edit_draft.push_with_id(op));
            }
            self.selected_edit_id = last_id;
            if is_replace {
                self.selection = None;
                self.object_selection = None;
                self.object_marquee = None;
                let msg = match draft.replace_mode {
                    ReplaceMode::Native => woffices_ui::tr(
                        "Reemplazo nativo (Tj/TJ) preparado. Guarda una copia para aplicar.",
                        "Native replacement (Tj/TJ) queued. Save a copy to apply.",
                    ),
                    ReplaceMode::Cover => woffices_ui::tr(
                        "Texto reemplazado (tapado visual). Guarda una copia para aplicar.",
                        "Text replaced (visual cover). Save a copy to apply.",
                    ),
                    ReplaceMode::Redact => woffices_ui::tr(
                        "Texto reemplazado (eliminación preparada). Guarda una copia para aplicar.",
                        "Text replaced (redaction queued). Save a copy to apply.",
                    ),
                };
                self.show_toast(msg);
            } else {
                self.show_toast(woffices_ui::tr(
                    "Texto añadido. Arrastra para mover o pulsa Supr para borrar.",
                    "Text added. Drag to move or press Del to remove.",
                ));
            }
        } else if !cancel {
            self.edit_text = Some(draft);
        }
    }

    fn save_rgba_png(
        path: &std::path::Path,
        image: &woffices_core::RasterImage,
    ) -> Result<(), String> {
        let img =
            image::RgbaImage::from_raw(image.width as u32, image.height as u32, image.rgba.clone())
                .ok_or_else(|| "los datos de imagen no son válidos".to_owned())?;

        let tmp = path.with_extension("png.tmp");
        img.save_with_format(&tmp, image::ImageFormat::Png)
            .map_err(|error| {
                let _ = std::fs::remove_file(&tmp);
                error.to_string()
            })?;
        std::fs::rename(&tmp, path).map_err(|error| {
            let _ = std::fs::remove_file(&tmp);
            error.to_string()
        })
    }

    fn export_page_as_image(&mut self, page: usize) {
        const PAGE_EXPORT_SCALE: f32 = 1.5;

        let Some(size) = self.page_sizes.get(page).copied() else {
            self.toast = Some(Toast {
                text: "No hay una página cargada para exportar.".to_owned(),
                since: Instant::now(),
            });
            return;
        };
        if self.pending_region_export.is_some() {
            self.toast = Some(Toast {
                text: "Ya hay una exportación de imagen en curso.".to_owned(),
                since: Instant::now(),
            });
            return;
        }

        let default_name = page_export_filename(self.current_path.as_deref(), page);
        let Some(target) = rfd::FileDialog::new()
            .set_title("Exportar página como PNG")
            .set_file_name(&default_name)
            .add_filter("PNG", &["png"])
            .save_file()
        else {
            return;
        };
        let target = if target.extension().is_none() {
            target.with_extension("png")
        } else {
            target
        };

        let rect = PdfRect::new(0.0, 0.0, size.x.max(1.0), size.y.max(1.0));
        self.pending_region_export = Some(target);
        let _ = self.requests.send(RenderRequest::ExportRegion {
            page,
            rect,
            scale: PAGE_EXPORT_SCALE,
            theme: ReaderTheme::Light,
            generation: self.generation,
        });
        self.toast = Some(Toast {
            text: format!("Exportando página {} como PNG...", page + 1),
            since: Instant::now(),
        });
    }

    fn export_selected_object_as_image(&mut self) {
        let Some(selection) = self.object_selection.clone() else {
            self.toast = Some(Toast {
                text: "Selecciona un objeto primero (Alt + arrastrar).".to_owned(),
                since: Instant::now(),
            });
            return;
        };
        if selection.objects.is_empty() {
            return;
        }

        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for object in &selection.objects {
            let b = object.bounds;
            min_x = min_x.min(b.x);
            min_y = min_y.min(b.y);
            max_x = max_x.max(b.x + b.width);
            max_y = max_y.max(b.y + b.height);
        }
        if !min_x.is_finite() || !min_y.is_finite() || !max_x.is_finite() || !max_y.is_finite() {
            return;
        }
        let rect = PdfRect::new(
            min_x,
            min_y,
            (max_x - min_x).max(1.0),
            (max_y - min_y).max(1.0),
        );

        let stem = self
            .current_path
            .as_ref()
            .and_then(|path| path.file_stem())
            .and_then(|name| name.to_str())
            .unwrap_or("documento")
            .to_owned();
        let page_number = selection.page + 1;
        let default_name = format!("{stem} - p{page_number} - objeto.png");
        let Some(target) = rfd::FileDialog::new()
            .set_title("Exportar objeto como imagen")
            .set_file_name(&default_name)
            .add_filter("PNG", &["png"])
            .save_file()
        else {
            return;
        };

        self.pending_region_export = Some(target);
        let _ = self.requests.send(RenderRequest::ExportRegion {
            page: selection.page,
            rect,
            scale: 3.0,
            theme: ReaderTheme::Light,
            generation: self.generation,
        });
        self.toast = Some(Toast {
            text: "Exportando selección como imagen...".to_owned(),
            since: Instant::now(),
        });
    }

    fn extract_page_images(&mut self, page: usize) {
        let Some(objects) = self.page_objects.get(&page) else {
            self.toast = Some(Toast {
                text: "Los objetos de la página todavía no se han cargado.".to_owned(),
                since: Instant::now(),
            });
            return;
        };
        let images: Vec<woffices_core::PageObject> = objects
            .items
            .iter()
            .copied()
            .filter(|object| object.kind == woffices_core::PageObjectKind::Image)
            .collect();
        if images.is_empty() {
            self.toast = Some(Toast {
                text: "No se encontraron imágenes en esta página.".to_owned(),
                since: Instant::now(),
            });
            return;
        }

        let stem = self
            .current_path
            .as_ref()
            .and_then(|path| path.file_stem())
            .and_then(|name| name.to_str())
            .unwrap_or("documento")
            .to_owned();
        let page_number = page + 1;

        let targets: Vec<(woffices_core::PageObject, std::path::PathBuf)> = if images.len() == 1 {
            let object = images[0];
            let default_name = format!("{stem} - p{page_number} - imagen {}.png", object.index + 1);
            let Some(target) = rfd::FileDialog::new()
                .set_title("Extraer imagen")
                .set_file_name(&default_name)
                .add_filter("PNG", &["png"])
                .save_file()
            else {
                return;
            };
            vec![(object, target)]
        } else {
            let Some(folder) = rfd::FileDialog::new()
                .set_title("Elegir carpeta para extraer imágenes")
                .pick_folder()
            else {
                return;
            };
            images
                .iter()
                .map(|object| {
                    let name = format!("{stem} - p{page_number} - imagen {}.png", object.index + 1);
                    (*object, folder.join(name))
                })
                .collect()
        };

        let mut queued = 0usize;
        for (object, target) in targets {
            if target.exists() {
                self.toast = Some(Toast {
                    text: format!("No se sobrescribió: {} ya existe.", target.display()),
                    since: Instant::now(),
                });
                continue;
            }
            self.pending_image_saves.push(PendingImageSave {
                page,
                object_index: object.index,
                path: target,
            });
            let _ = self.requests.send(RenderRequest::ExtractImage {
                page,
                object_index: object.index,
                generation: self.generation,
            });
            queued += 1;
        }

        if queued > 0 {
            let label = if queued == 1 {
                "Extrayendo imagen...".to_owned()
            } else {
                format!("Extrayendo {queued} imágenes...")
            };
            self.toast = Some(Toast {
                text: label,
                since: Instant::now(),
            });
        }
    }

    fn extract_selected_image(&mut self) {
        let Some(selection) = self.object_selection.clone() else {
            self.toast = Some(Toast {
                text: "Selecciona una imagen primero (Alt + arrastrar).".to_owned(),
                since: Instant::now(),
            });
            return;
        };
        let images: Vec<woffices_core::PageObject> = selection
            .objects
            .iter()
            .copied()
            .filter(|object| object.kind == woffices_core::PageObjectKind::Image)
            .collect();
        if images.is_empty() {
            self.toast = Some(Toast {
                text: "La selección no contiene imágenes extraíbles.".to_owned(),
                since: Instant::now(),
            });
            return;
        }

        let stem = self
            .current_path
            .as_ref()
            .and_then(|path| path.file_stem())
            .and_then(|name| name.to_str())
            .unwrap_or("documento")
            .to_owned();
        let page_number = selection.page + 1;

        let mut targets: Vec<(woffices_core::PageObject, std::path::PathBuf)> = Vec::new();
        let mut overwrite_confirmed = false;
        if images.len() == 1 {
            let object = images[0];
            let default_name = format!("{stem} - p{page_number} - imagen {}.png", object.index + 1);
            let Some(target) = rfd::FileDialog::new()
                .set_title("Extraer imagen")
                .set_file_name(&default_name)
                .add_filter("PNG", &["png"])
                .save_file()
            else {
                return;
            };
            overwrite_confirmed = true; // el diálogo de guardar ya confirma sobrescritura
            targets.push((object, target));
        } else {
            let Some(folder) = rfd::FileDialog::new()
                .set_title("Elegir carpeta para extraer imágenes")
                .pick_folder()
            else {
                return;
            };
            targets = images
                .iter()
                .map(|object| {
                    let name = format!("{stem} - p{page_number} - imagen {}.png", object.index + 1);
                    (*object, folder.join(name))
                })
                .collect();
        }

        let mut queued = 0usize;
        for (object, target) in targets {
            if target.exists() && !overwrite_confirmed {
                // No sobrescribir sin confirmación explícita.
                self.toast = Some(Toast {
                    text: format!("No se sobrescribió: {} ya existe.", target.display()),
                    since: Instant::now(),
                });
                continue;
            }
            self.pending_image_saves.push(PendingImageSave {
                page: selection.page,
                object_index: object.index,
                path: target,
            });
            let _ = self.requests.send(RenderRequest::ExtractImage {
                page: selection.page,
                object_index: object.index,
                generation: self.generation,
            });
            queued += 1;
        }

        if queued > 0 {
            let label = if queued == 1 {
                "Extrayendo imagen...".to_owned()
            } else {
                format!("Extrayendo {queued} imágenes...")
            };
            self.toast = Some(Toast {
                text: label,
                since: Instant::now(),
            });
        }
    }

    fn render_context_menu(&mut self, ctx: &egui::Context) {
        let Some(pos) = self.context_menu else {
            return;
        };
        let mut close = false;
        let has_selection = self.selection.is_some();
        let has_image_selection = self.object_selection.as_ref().is_some_and(|sel| {
            sel.objects
                .iter()
                .any(|o| o.kind == woffices_core::PageObjectKind::Image)
        });
        let has_object_selection = self
            .object_selection
            .as_ref()
            .is_some_and(|sel| !sel.objects.is_empty());
        let page_for_menu = self
            .point_in_page(pos)
            .map(|(page, _, _)| page)
            .unwrap_or(self.current_page);
        let has_page_images = self
            .page_objects
            .get(&page_for_menu)
            .is_some_and(|objects| {
                objects
                    .items
                    .iter()
                    .any(|o| o.kind == woffices_core::PageObjectKind::Image)
            });
        let selection_query = self.selected_text_snippet();
        let area = egui::Area::new(egui::Id::new("reader_context_menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .constrain_to(ctx.screen_rect().shrink(8.0))
            .show(ctx, |ui| {
                woffices_ui::context_menu_frame().show(ui, |ui| {
                    ui.set_min_width(256.0);
                    ui.set_max_width(288.0);
                    if woffices_ui::context_menu_item(
                        ui,
                        woffices_ui::icons::CLIPBOARD,
                        woffices_ui::tr("Copiar", "Copy"),
                        Some("Ctrl C"),
                        has_selection,
                    ) {
                        self.copy_selection(ctx);
                        close = true;
                    }
                    if woffices_ui::context_menu_item(
                        ui,
                        woffices_ui::icons::MAGNIFYING_GLASS,
                        woffices_ui::tr("Buscar en biblioteca", "Search in library"),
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
                        woffices_ui::tr("Seleccionar todo", "Select all"),
                        Some("Ctrl A"),
                        self.total_pages > 0,
                    ) {
                        self.select_all_text();
                        close = true;
                    }
                    ui.separator();
                    if has_selection {
                        if woffices_ui::context_menu_item_tipped(
                            ui,
                            woffices_ui::icons::SQUARES_FOUR,
                            "Tapar (solo visual)",
                            None,
                            true,
                            Some("Cubre el área con un recuadro blanco; el texto sigue dentro del PDF."),
                        ) {
                            self.cover_selection();
                            close = true;
                        }
                        if woffices_ui::context_menu_item_tipped(
                            ui,
                            woffices_ui::icons::ERASER,
                            "Eliminar definitivamente",
                            None,
                            true,
                            Some("Borra el texto del archivo al guardar la copia."),
                        ) {
                            self.redact_selection();
                            close = true;
                        }
                    } else if has_object_selection {
                        if has_image_selection
                            && woffices_ui::context_menu_item(
                                ui,
                                woffices_ui::icons::IMAGE,
                                "Extraer imagen seleccionada...",
                                None,
                                true,
                            )
                        {
                            self.extract_selected_image();
                            close = true;
                        }
                        if woffices_ui::context_menu_item(
                            ui,
                            woffices_ui::icons::FILE_PDF,
                            "Exportar selección como imagen...",
                            None,
                            true,
                        ) {
                            self.export_selected_object_as_image();
                            close = true;
                        }
                        if woffices_ui::context_menu_item_tipped(
                            ui,
                            woffices_ui::icons::SQUARES_FOUR,
                            "Tapar (solo visual)",
                            None,
                            true,
                            Some("Cubre el objeto con un recuadro blanco; el original sigue dentro del PDF."),
                        ) {
                            self.cover_selected_objects();
                            close = true;
                        }
                        if has_image_selection
                            && woffices_ui::context_menu_item_tipped(
                                ui,
                                woffices_ui::icons::ERASER,
                                "Eliminar definitivamente",
                                None,
                                true,
                                Some("Borra la imagen del archivo al guardar la copia."),
                            )
                        {
                            self.redact_selected_objects();
                            close = true;
                        }
                    } else {
                        if woffices_ui::context_menu_item(
                            ui,
                            woffices_ui::icons::FILE_TEXT,
                            "Añadir texto aquí...",
                            None,
                            self.point_in_page(pos).is_some(),
                        ) {
                            self.open_add_text(pos);
                            close = true;
                        }
                        if woffices_ui::context_menu_item(
                            ui,
                            woffices_ui::icons::IMAGE,
                            woffices_ui::tr("Exportar página como PNG...", "Export page as PNG..."),
                            None,
                            self.total_pages > 0,
                        ) {
                            self.export_page_as_image(page_for_menu);
                            close = true;
                        }
                        if has_page_images
                            && woffices_ui::context_menu_item(
                                ui,
                                woffices_ui::icons::IMAGE,
                                "Extraer imágenes de la página...",
                                None,
                                true,
                            )
                        {
                            self.extract_page_images(page_for_menu);
                            close = true;
                        }
                    }
                    if self.edit_draft.is_dirty() {
                        ui.separator();
                        if woffices_ui::context_menu_item(
                            ui,
                            woffices_ui::icons::FILE_PDF,
                            "Guardar copia editada...",
                            None,
                            !self.saving_edit_copy,
                        ) {
                            self.save_edit_copy();
                            close = true;
                        }
                    }
                    ui.separator();
                    if woffices_ui::context_menu_item(
                        ui,
                        woffices_ui::icons::ARROWS_HORIZONTAL,
                        woffices_ui::tr("Ajustar al ancho", "Fit width"),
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

    fn show_toast(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast {
            text: text.into(),
            since: Instant::now(),
        });
    }

    fn render_toast(&mut self, ctx: &egui::Context) {
        let Some(toast) = &self.toast else {
            return;
        };
        let duration = if toast.text.len() > 60 {
            Duration::from_millis(5500)
        } else {
            TOAST_DURATION
        };
        let elapsed = toast.since.elapsed();
        if elapsed >= duration {
            self.toast = None;
            return;
        }
        let text = toast.text.clone();
        let max_w = (ctx.screen_rect().width() - 48.0).clamp(220.0, 520.0);

        egui::Area::new(egui::Id::new("reader_toast"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -72.0))
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_max_width(max_w);
                egui::Frame::none()
                    .fill(Theme::bg_card())
                    .stroke(egui::Stroke::new(1.0_f32, Theme::border_card()))
                    .rounding(egui::Rounding::same(woffices_ui::theme::RADIUS_CARD))
                    .inner_margin(egui::Margin::symmetric(16.0, 9.0))
                    .show(ui, |ui| {
                        ui.set_max_width((max_w - 32.0).max(180.0));
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(text)
                                    .size(12.0)
                                    .color(Theme::text_primary()),
                            )
                            .wrap(),
                        );
                    });
            });

        ctx.request_repaint_after(duration - elapsed);
    }

    /// Escribe en el portapapeles el texto de una selección ya cargada.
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
            text: messages::COPIED_TEXT.to_owned(),
            since: Instant::now(),
        });
    }

    /// Sube una sola franja por fotograma.
    ///
    /// Una textura de hoja completa bloqueaba el hilo de interfaz decenas de
    /// milisegundos y se sentía como un tirón al deslizar. Al trocearla, el
    /// peor fotograma cuesta una fracción y la hoja aparece mientras llega.
    fn upload_pending_bands(&mut self, ctx: &egui::Context) {
        // Descartar lo que llegó de una generación anterior (zoom o tema nuevos).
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
            // Una pasada rápida que llegó tarde no debe pisar la nítida.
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
                // está completa. Antes la primera franja la borraba y la hoja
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
            self.request_scroll_aware_repaint(ctx);
        }
    }

    /// Pide miniaturas de las filas visibles del índice de páginas.
    fn request_outline_thumbnails(&mut self, ctx: &egui::Context) {
        const MAX_IN_FLIGHT: usize = 8;
        const MAX_PER_FRAME: usize = 4;
        const MAX_CACHED: usize = 256;
        const PREFETCH: usize = 4;
        const THUMB_WIDTH: u32 = 64;
        const THUMB_HEIGHT: u32 = 88;

        if self.total_pages == 0
            || !self.sidebar_open
            || self.outline_state.tab != OutlineTab::Pages
        {
            return;
        }
        let (start, end) = self.outline_state.visible_pages;
        if start >= end {
            return;
        }
        let from = start.saturating_sub(PREFETCH);
        let to = end.saturating_add(PREFETCH).min(self.total_pages);

        if self.outline_thumbnails.len() > MAX_CACHED {
            let center = (from + to) / 2;
            let mut keys: Vec<usize> = self.outline_thumbnails.keys().copied().collect();
            keys.sort_by_key(|page| std::cmp::Reverse(page.abs_diff(center)));
            for page in keys {
                if self.outline_thumbnails.len() <= MAX_CACHED {
                    break;
                }
                if (from..to).contains(&page) {
                    continue;
                }
                self.outline_thumbnails.remove(&page);
            }
        }

        let mut sent = 0;
        for page in from..to {
            if self.outline_thumbnails_pending.len() >= MAX_IN_FLIGHT || sent >= MAX_PER_FRAME {
                break;
            }
            if self.outline_thumbnails.contains_key(&page)
                || self.outline_thumbnails_pending.contains(&page)
                || self.outline_thumbnails_failed.contains(&page)
            {
                continue;
            }
            let _ = self.requests.send(RenderRequest::PageThumbnail {
                page,
                max_width: THUMB_WIDTH,
                max_height: THUMB_HEIGHT,
                theme: self.page_theme,
                generation: self.generation,
            });
            self.outline_thumbnails_pending.insert(page);
            sent += 1;
        }
        if !self.outline_thumbnails_pending.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
    }

    /// Pasada rápida para lo visible ya; pasada nítida cuando el usuario se detiene.
    ///
    /// `target` es el desplazamiento al que se dirige la vista en este fotograma
    /// (un salto o el avance de la rueda); si es `None`, se usa el visible.
    fn request_visible_pages(&mut self, target: Option<egui::Vec2>) {
        if self.total_pages == 0 || self.page_sizes.len() != self.total_pages {
            return;
        }
        self.ensure_row_layout();

        let viewport = self.viewport_height.max(200.0);
        let offset = target.unwrap_or(self.scroll_offset).y.max(0.0);
        let Some(visible_rows) = self.row_layout.visible_rows(offset, offset + viewport) else {
            return;
        };
        let first = self.row_pages(*visible_rows.start()).0;
        let (last_left, last_right) = self.row_pages(*visible_rows.end());
        let last = last_right.unwrap_or(last_left);

        // Prefetch direccional según la velocidad del resorte: cuando se baja o
        // sube deprisa, adelantamos 2 páginas extra en el sentido de la marcha.
        let vel = self.scroll_spring.velocity_y();
        let lead_back = if vel < -900.0 { 2 } else { 1 };
        let lead_fwd = if vel > 900.0 { 2 } else { 1 };

        let keep_min = first.saturating_sub(3);
        let keep_max = (last + 3).min(self.total_pages - 1);
        let from = first.saturating_sub(lead_back);
        let to = (last + lead_fwd).min(self.total_pages - 1);

        // Publicar el rango ANTES de encolar: el worker lo usa para descartar.
        self.visible_range
            .store(pack_range(from, to), Ordering::Relaxed);

        self.page_views
            .retain(|&page, _| (keep_min..=keep_max).contains(&page));
        self.pending
            .retain(|&page, _| (keep_min..=keep_max).contains(&page));

        // El texto y los objetos de las hojas visibles se piden tambien.
        for page in from..=to {
            self.queue_text(page);
            self.request_page_objects(page);
        }

        // Se descartan las páginas más lejanas hasta caber en el presupuesto.
        // Las visibles y las vecinas pedidas (`from..=to`) se quedan: expulsar
        // una vecina hacía que se volviera a pedir y a subir en bucle.
        let views: Vec<(usize, usize)> = self
            .page_views
            .iter()
            .map(|(&page, view)| (page, Self::view_pixels(view)))
            .collect();
        for page in plan_evictions(
            &views,
            from..=to,
            first..=last,
            CACHE_PIXEL_BUDGET,
            MIN_CACHED_PAGES,
        ) {
            self.page_views.remove(&page);
        }

        // Si las visibles ya llenan el presupuesto, las vecinas no se piden:
        // solo servirían para subirse y volver a expulsarse una y otra vez.
        let visible_pixels: usize = self
            .page_views
            .iter()
            .filter(|entry| (first..=last).contains(entry.0))
            .map(|(_, view)| Self::view_pixels(view))
            .sum();
        let prefetch_allowed = visible_pixels <= CACHE_PIXEL_BUDGET;

        let idle = self.last_interaction.elapsed() >= SHARP_DELAY;
        let generation = self.generation;
        let mut wanted: Vec<(usize, usize, RenderQuality)> = Vec::new(); // (prioridad, página, calidad)
        let queued: HashSet<usize> = self.upload_queue.iter().map(|job| job.page).collect();

        for page in from..=to {
            let is_visible = (first..=last).contains(&page);
            if !is_visible && !prefetch_allowed {
                continue;
            }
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

        // La página actual primero: es la que el usuario está leyendo.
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
        let mut undo_edit = false;
        let mut redo_edit = false;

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

            if input.modifiers.ctrl && input.key_pressed(egui::Key::Z) {
                if input.modifiers.shift {
                    redo_edit = true;
                } else {
                    undo_edit = true;
                }
            }
            if input.modifiers.ctrl && input.key_pressed(egui::Key::Y) {
                redo_edit = true;
            }

            if input.modifiers.ctrl && input.key_pressed(egui::Key::F) {
                self.find.open = true;
                self.find.focus = true;
            }

            // `Ctrl+C` llega como `Event::Copy`, no como tecla: lo traduce así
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

            // Pestañas: `Ctrl+W` cierra la activa y `Ctrl+Tab` pasa a la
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
                let base_y = self.scroll_spring.target().unwrap_or(self.scroll_offset).y;
                let direction = if input.modifiers.shift { -1.0 } else { 1.0 };
                let target = self.clamp_scroll_offset(egui::vec2(
                    self.scroll_offset.x,
                    base_y + direction * self.viewport_height * 0.85,
                ));
                if Theme::reduce_motion() {
                    self.desired_scroll_offset = Some(target);
                } else {
                    self.scroll_spring.glide_to(target, OMEGA_NAV);
                }
                self.mark_interacted();
            }

            if input.key_pressed(egui::Key::ArrowDown) && !input.modifiers.ctrl {
                let base_y = self.scroll_spring.target().unwrap_or(self.scroll_offset).y;
                let target = self.clamp_scroll_offset(egui::vec2(
                    self.scroll_offset.x,
                    base_y + ARROW_SCROLL_STEP,
                ));
                if Theme::reduce_motion() {
                    self.desired_scroll_offset = Some(target);
                } else {
                    self.scroll_spring.glide_to(target, OMEGA_NAV);
                }
                self.mark_interacted();
            }
            if input.key_pressed(egui::Key::ArrowUp) && !input.modifiers.ctrl {
                let base_y = self.scroll_spring.target().unwrap_or(self.scroll_offset).y;
                let target = self.clamp_scroll_offset(egui::vec2(
                    self.scroll_offset.x,
                    base_y - ARROW_SCROLL_STEP,
                ));
                if Theme::reduce_motion() {
                    self.desired_scroll_offset = Some(target);
                } else {
                    self.scroll_spring.glide_to(target, OMEGA_NAV);
                }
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
        if undo_edit {
            self.undo_edit();
        }
        if redo_edit {
            self.redo_edit();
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
            // Evita que la rueda con Ctrl también desplace el ScrollArea.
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
                self.clear_outline_thumbnails();
                self.invalidate_render_cache();
            }
            ToolbarAction::ToggleFullscreen => self.toggle_fullscreen(ctx),
            ToolbarAction::ToggleTwoPage => self.toggle_two_page(),
            ToolbarAction::ExportPage => self.export_page_as_image(self.current_page),
            ToolbarAction::ToggleEditMode => {
                self.edit_mode = !self.edit_mode;
                if !self.edit_mode {
                    self.edit_tool = EditorTool::Select;
                }
            }
        }
    }
}

impl WofficesApp {
    fn update_reader(&mut self, ctx: &egui::Context) {
        // Detectar movimiento/rueda/ratón para retractar la pasada nítida.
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
        self.drain_preview_events();
        self.pump_preview_sync(ctx);

        let has_document = self.total_pages > 0;
        self.tick_reading_stats(ctx, has_document);
        let doc_name = self
            .current_path
            .as_ref()
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .map(str::to_string);
        let active_catalog_doc = self.current_path.as_ref().and_then(|path| {
            let path_str = path.display().to_string();
            self.all_documents
                .iter()
                .find(|doc| doc.path.eq_ignore_ascii_case(&path_str))
        });
        let doc_meta = active_catalog_doc
            .map(|doc| ReaderDocMeta {
                title: doc.title.as_str(),
                author: doc.author.as_deref(),
                thumbnail: self.thumbnails.get(&doc.id).map(egui::TextureHandle::id),
            })
            .or_else(|| {
                doc_name.as_deref().map(|title| ReaderDocMeta {
                    title,
                    author: None,
                    thumbnail: None,
                })
            });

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
                        doc_meta,
                        self.current_page,
                        self.total_pages,
                        self.page_theme,
                        self.sidebar_open,
                        self.find.open,
                        self.fullscreen,
                        self.edit_mode,
                    )
                })
                .inner;

            if let Some(action) = action {
                self.handle_toolbar_action(ctx, action);
            }
        }

        // Barra de pestañas, debajo de la barra del lector.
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
                Some(TabAction::CloseOthers(index)) => self.close_other_tabs(index),
                Some(TabAction::Reveal(index)) => self.reveal_tab_at(index),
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
            let card_frame =
                woffices_ui::theme::floating_panel_frame(egui::Margin::symmetric(12.0, 12.0));
            egui::SidePanel::right("reader_outline")
                .resizable(false)
                .show_separator_line(false)
                .exact_width(264.0)
                .frame(
                    egui::Frame::none()
                        .fill(Theme::bg_reader())
                        .inner_margin(egui::Margin {
                            left: 8.0,
                            right: 12.0,
                            top: 12.0,
                            bottom: 12.0,
                        }),
                )
                .show(ctx, |ui| {
                    card_frame.show(ui, |ui| {
                        ui.set_min_size(ui.available_size());
                        match render_outline_panel_with_actions(
                            ui,
                            &mut self.outline_state,
                            &self.outline,
                            self.total_pages,
                            self.current_page,
                            &self.page_views,
                            &self.outline_thumbnails,
                            self.total_pages > 0,
                        ) {
                            Some(OutlineAction::SelectPage(selected)) => self.goto_page(selected),
                            Some(OutlineAction::Close) => self.sidebar_open = false,
                            Some(OutlineAction::RotatePage {
                                page,
                                delta_degrees,
                            }) => self.prompt_page_operation(
                                woffices_pdf_edit::PageOperation::Rotate {
                                    page,
                                    delta_degrees,
                                },
                                if woffices_ui::is_english() {
                                    format!("Rotate page {} by {delta_degrees}°", page + 1)
                                } else {
                                    format!("Rotar página {} {delta_degrees}°", page + 1)
                                },
                            ),
                            Some(OutlineAction::MovePage { from, to }) => {
                                if from != to && from < self.total_pages && to < self.total_pages {
                                    let mut order: Vec<usize> = (0..self.total_pages).collect();
                                    order.swap(from, to);
                                    self.prompt_page_operation(
                                        woffices_pdf_edit::PageOperation::Reorder { order },
                                        if woffices_ui::is_english() {
                                            format!("Move page {} to position {}", from + 1, to + 1)
                                        } else {
                                            format!(
                                                "Mover página {} a la posición {}",
                                                from + 1,
                                                to + 1
                                            )
                                        },
                                    );
                                }
                            }
                            Some(OutlineAction::InsertBlankAfter(page)) => {
                                let size = self
                                    .page_sizes
                                    .get(page)
                                    .copied()
                                    .unwrap_or(egui::vec2(612.0, 792.0));
                                self.prompt_page_operation(
                                    woffices_pdf_edit::PageOperation::InsertBlank {
                                        after_page: Some(page),
                                        width: size.x.max(72.0),
                                        height: size.y.max(72.0),
                                    },
                                    if woffices_ui::is_english() {
                                        format!("Insert blank page after page {}", page + 1)
                                    } else {
                                        format!(
                                            "Insertar página en blanco tras la página {}",
                                            page + 1
                                        )
                                    },
                                );
                            }
                            Some(OutlineAction::DeletePage(page)) => self.prompt_page_operation(
                                woffices_pdf_edit::PageOperation::Delete { page },
                                if woffices_ui::is_english() {
                                    format!("Delete page {}", page + 1)
                                } else {
                                    format!("Eliminar página {}", page + 1)
                                },
                            ),
                            None => {}
                        }
                    });
                });
        }
        self.request_outline_thumbnails(ctx);

        // HiDPI: si cambia la escala (otro monitor o ajuste de Windows), se
        // vuelve a renderizar a resolución nativa para evitar texto borroso.
        let ppp = ctx.pixels_per_point();
        if (ppp - self.pixels_per_point).abs() > 0.01 {
            self.pixels_per_point = ppp;
            if self.total_pages > 0 {
                self.invalidate_render_cache();
            }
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

        self.ensure_row_layout();
        let scroll_to = self.desired_scroll_offset.take();
        if scroll_to.is_some() {
            self.scroll_spring.stop();
        }
        if self.total_pages > 0 {
            self.capture_canvas_wheel(ctx, scroll_to.is_some());
        }
        let animated = self.step_wheel_scroll(ctx);
        let target_scroll = scroll_to.or(animated);
        // El rango visible se pide con el destino del desplazamiento: así las
        // páginas del salto o del tramo de rueda ya están en marcha al llegar.
        self.request_visible_pages(target_scroll);
        self.pump_text_requests();
        self.render_edit_mode_bar(ctx);
        self.sync_detected_text_blocks();

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(Theme::bg_reader()))
            .show(ctx, |ui| {
                // Se vuelve a mirar: una acción de esta misma frame (cambiar o
                // cerrar una pestaña) puede haber dejado el documento a cero.
                if self.total_pages > 0 {
                    let object_selections = self
                        .object_selection
                        .as_ref()
                        .map(|sel| {
                            let mut map = std::collections::HashMap::new();
                            map.insert(sel.page, sel.rects());
                            map
                        })
                        .unwrap_or_default();
                    self.sync_edit_image_textures(ctx);
                    let edit_img_ids: HashMap<u64, egui::TextureId> = self
                        .edit_image_textures
                        .iter()
                        .map(|(&id, handle)| (id, handle.id()))
                        .collect();
                    let preview_tex_ids: HashMap<usize, egui::TextureId> = self
                        .preview_page_ready
                        .iter()
                        .filter_map(|&page| {
                            self.preview_page_textures
                                .get(&page)
                                .map(|handle| (page, handle.id()))
                        })
                        .collect();
                    let output: CanvasOutput = render_canvas(
                        ui,
                        &self.row_layout,
                        &self.page_sizes,
                        self.zoom,
                        &self.page_views,
                        &self.page_texts,
                        self.selection,
                        self.edit_draft.operations(),
                        self.edit_draft.ids(),
                        self.selected_edit_id,
                        self.active_text_box.as_ref().map(|a| a.id),
                        self.edit_mode && self.show_content_borders,
                        &self.cached_text_blocks,
                        self.hovered_block,
                        &edit_img_ids,
                        &preview_tex_ids,
                        &object_selections,
                        self.object_marquee,
                        self.current_page,
                        self.total_pages,
                        self.page_theme,
                        target_scroll,
                        &self.find_hits,
                        (self.find.open && !self.find_hits.is_empty()).then_some(self.find.active),
                        target_scroll.unwrap_or(self.scroll_offset),
                        egui::vec2(self.viewport_width, self.viewport_height),
                        self.scroll_spring.velocity_y(),
                    );
                    self.scroll_offset = output.scroll_offset;
                    self.viewport_height = output.viewport_height;
                    self.viewport_width = output.viewport_width;
                    self.edit_page_rects = output.page_rects;
                    self.canvas_rect = ui.max_rect();
                    if let Some(drag) = output.object_drag {
                        self.handle_object_drag(drag);
                    } else if self.object_marquee.is_some() {
                        // El arrastre terminó fuera del flujo normal.
                        self.object_marquee = None;
                    }
                    if let Some(drag) = output.text_drag {
                        self.handle_text_drag(drag);
                    }
                    if let Some(click) = output.text_click {
                        self.handle_text_click(click);
                    }
                    // No procesar hover ni clic directo sobre el lienzo cuando
                    // hay menús, diálogos o áreas flotantes encima.
                    let overlays_open = self.context_menu.is_some()
                        || self.edit_text.is_some()
                        || self.sticky_note_draft.is_some()
                        || self.pending_overwrite_confirm
                        || self.pending_page_op_dialog.is_some()
                        || self.pending_close_tab.is_some()
                        || self.pending_redaction_fallback.is_some()
                        || self.palette.open
                        || self.show_shortcuts;
                    let pointer_over_overlay = |pos: egui::Pos2| {
                        ctx.layer_id_at(pos)
                            .is_some_and(|layer| layer.order != egui::Order::Background)
                    };

                    // Hover visual sutil sobre imágenes, recortado al lienzo y
                    // por debajo de la UI flotante (menú contextual, HUD, etc.).
                    if !overlays_open
                        && let Some(pos) = ctx.pointer_hover_pos()
                        && !pointer_over_overlay(pos)
                        && let Some((_, _, screen_rect)) = self.image_at_screen(pos)
                    {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                        let accent = Theme::accent();
                        ui.painter().with_clip_rect(self.canvas_rect).rect_stroke(
                            screen_rect,
                            egui::Rounding::same(woffices_ui::theme::RADIUS_XS),
                            egui::Stroke::new(
                                1.5_f32,
                                egui::Color32::from_rgba_unmultiplied(
                                    accent.r(),
                                    accent.g(),
                                    accent.b(),
                                    180,
                                ),
                            ),
                        );
                    }

                    let primary_clicked = ctx.input(|i| i.pointer.primary_clicked());
                    if primary_clicked
                        && !overlays_open
                        && output.object_drag.is_none()
                        && output.text_drag.is_none()
                        && output.text_click.is_none()
                        && output.context_menu.is_none()
                        && let Some(pos) = ctx.input(|i| i.pointer.interact_pos())
                        && self.canvas_rect.contains(pos)
                        && !pointer_over_overlay(pos)
                    {
                        if let Some((page, img_obj, _)) = self.image_at_screen(pos) {
                            self.selection = None;
                            self.object_selection = Some(ObjectSelectionState {
                                page,
                                objects: vec![img_obj],
                            });
                            self.show_toast(
                                "Imagen seleccionada · clic derecho para extraer o cubrir",
                            );
                        } else if self.object_selection.is_some()
                            && self
                                .edit_page_rects
                                .iter()
                                .any(|(_, rect)| rect.contains(pos))
                        {
                            self.object_selection = None;
                        }
                    }
                    if let Some(pos) = output.context_menu {
                        self.context_menu = Some(pos);
                    }
                    // Con el puntero en el borde, el documento se desplaza solo
                    // mientras se arrastra: así se selecciona más texto sin
                    // soltar el botón.
                    if let Some(speed) = output.auto_scroll {
                        let dt = ctx.input(|input| input.stable_dt).clamp(0.001, 0.05);
                        let total = self.total_content_height(self.zoom);
                        let max_offset = (total - self.viewport_height).max(0.0);
                        let next = (self.scroll_offset.y + speed * dt).clamp(0.0, max_offset);
                        if (next - self.scroll_offset.y).abs() > 0.01 {
                            self.desired_scroll_offset =
                                Some(egui::vec2(self.scroll_offset.x, next));
                            ctx.request_repaint();
                        }
                    }
                } else if self.is_loading {
                    // Evita mostrar la pantalla vacía mientras PDFium abre el archivo.
                    let filename = self
                        .current_path
                        .as_deref()
                        .and_then(|path| path.file_name())
                        .and_then(|name| name.to_str())
                        .unwrap_or("");
                    render_reader_loading(ui, filename);
                } else if let Some(error) = self.error_message.as_deref() {
                    if render_reader_error(ui, error) {
                        self.leave_screen();
                    }
                } else {
                    self.leave_screen();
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

        self.render_edit_text_dialog(ctx);
        self.render_sticky_note_dialog(ctx);
        self.handle_edit_overlay_interactions(ctx);
        self.render_active_text_box_editor(ctx);
        self.render_edit_pending_pill(ctx);
        self.render_overwrite_confirm_dialog(ctx);
        self.render_page_op_dialog(ctx);
        self.render_close_tab_confirm(ctx);
        self.render_redaction_fallback_dialog(ctx);
        self.render_context_menu(ctx);
        self.render_minimap(ctx);

        // En modo continuo el indicador sigue a la hoja que encabeza el viewport (`O(log N)`).
        if has_document && scroll_to.is_none() && self.row_layout.row_count() > 0 {
            let row = self.row_layout.row_at_y(self.scroll_offset.y + 4.0);
            let visible_page = self.row_pages(row).0;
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
            Some(LibraryAction::ToggleRead(id)) => self.toggle_read(&id, false),
            Some(LibraryAction::Reveal(id)) => self.reveal_document(&id),
            Some(LibraryAction::RevealFolder(path)) => self.reveal_folder(&path),
            Some(LibraryAction::OpenExternal(id)) => self.open_external_document(&id),
            Some(LibraryAction::Retry(id)) => self.retry_document(&id),
            Some(LibraryAction::UpdateMetadata { id, title, author }) => {
                self.update_document_metadata(&id, &title, author);
            }
            Some(LibraryAction::SetTags(id, tags)) => self.set_tags(&id, tags),
            Some(LibraryAction::RenameTag { old, new }) => self.rename_tag(&old, &new),
            Some(LibraryAction::DeleteTag(tag)) => self.delete_tag(&tag),
            Some(LibraryAction::BulkSetFavorite { ids, favorite }) => {
                self.bulk_set_favorite(&ids, favorite);
            }
            Some(LibraryAction::BulkSetRead { ids, read }) => self.bulk_set_read(&ids, read),
            Some(LibraryAction::BulkAddTag { ids, tag }) => self.bulk_add_tag(&ids, &tag),
            Some(LibraryAction::BulkRemoveTag { ids, tag }) => self.bulk_remove_tag(&ids, &tag),
            Some(LibraryAction::ToggleUiTheme) => self.toggle_ui_theme(ctx),
            Some(LibraryAction::DeepSearch(query)) => self.open_deep_search(&query),
            Some(LibraryAction::RemoveSavedSearch(query)) => self.remove_saved_search(&query),
            Some(LibraryAction::ToggleIngestPaused) => {
                self.set_ingest_paused(!self.config.ingest.paused);
            }
            Some(LibraryAction::OpenPalette) => {
                self.palette.open = true;
                self.palette.query.clear();
                self.palette.active = 0;
                ctx.memory_mut(|memory| memory.request_focus(egui::Id::new(PALETTE_INPUT_ID)));
            }
            Some(LibraryAction::ShowShortcuts) => self.show_shortcuts = true,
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

        let mut suggestions: Vec<&LibraryDocument> = self.all_documents.iter().collect();
        suggestions.sort_by(|a, b| {
            b.favorite
                .cmp(&a.favorite)
                .then_with(|| b.last_opened_at.cmp(&a.last_opened_at))
                .then_with(|| b.added_at.cmp(&a.added_at))
        });
        suggestions.truncate(4);

        if let Some(action) = render_search(
            ctx,
            &mut self.search_view,
            &self.search_results,
            self.counts.all,
            &thumb_ids,
            &suggestions,
        ) {
            // Las capas abiertas tienen prioridad: «Enter» no abre un documento
            // detrás de la paleta.
            if self.palette.open || self.show_shortcuts {
                return;
            }
            match action {
                SearchAction::Open(id) => {
                    self.remember_search_query();
                    self.open_document_by_id(&id);
                }
                SearchAction::OpenAtPage(id, page) => {
                    self.remember_search_query();
                    self.open_document_by_id(&id);
                    self.goto_page(page as usize);
                }
                SearchAction::ToggleFavorite(id) => self.toggle_favorite(&id),
                SearchAction::Reveal(id) => self.reveal_document(&id),
                SearchAction::ClearHistory => {
                    self.search_view.history.clear();
                    save_search_history(&self.data_dir, &self.search_view.history);
                }
                SearchAction::SaveSearch(query) => self.save_search_query(&query),
                SearchAction::RemoveSavedSearch(query) => self.remove_saved_search(&query),
                SearchAction::Back => self.screen = Screen::Library,
            }
        }

        self.render_library_notice(ctx);
    }

    fn remember_search_query(&mut self) {
        let query = self.search_view.query.trim().to_owned();
        if query.is_empty() {
            return;
        }
        record_search_history(&mut self.search_view.history, &query);
        save_search_history(&self.data_dir, &self.search_view.history);
    }

    fn save_search_query(&mut self, query: &str) {
        record_search_history(&mut self.search_view.saved, query);
        self.library_view
            .saved_searches
            .clone_from(&self.search_view.saved);
        save_saved_searches(&self.data_dir, &self.search_view.saved);
    }

    fn remove_saved_search(&mut self, query: &str) {
        let trimmed = query.trim();
        self.search_view
            .saved
            .retain(|item| !item.eq_ignore_ascii_case(trimmed));
        self.library_view
            .saved_searches
            .clone_from(&self.search_view.saved);
        save_saved_searches(&self.data_dir, &self.search_view.saved);
    }

    fn export_catalog_backup(&mut self) {
        let Some(catalog) = self.catalog.as_ref().map(Arc::clone) else {
            self.settings.backup_status =
                Some((false, "El catálogo no está disponible.".to_owned()));
            return;
        };
        let now = crate::clock::now_rfc3339();
        let default_name = backup_default_filename(&now);
        let Some(target) = rfd::FileDialog::new()
            .set_title("Exportar respaldo del catálogo")
            .set_file_name(&default_name)
            .add_filter("JSON", &["json"])
            .save_file()
        else {
            return;
        };
        let target = if target.extension().is_none() {
            target.with_extension("json")
        } else {
            target
        };

        let backup = match catalog.export_backup(self.search_view.saved.clone(), now) {
            Ok(backup) => backup,
            Err(error) => {
                self.settings.backup_status = Some((false, error.to_string()));
                return;
            }
        };
        let json = match encode_backup_json(&backup) {
            Ok(json) => json,
            Err(error) => {
                self.settings.backup_status = Some((false, error.to_string()));
                return;
            }
        };
        let tmp = target.with_extension("json.tmp");
        let write_result = std::fs::write(&tmp, json).and_then(|()| std::fs::rename(&tmp, &target));
        match write_result {
            Ok(()) => {
                self.settings.notice = None;
                let file_name = target
                    .file_name()
                    .and_then(std::ffi::OsStr::to_str)
                    .unwrap_or("respaldo.json");
                let msg = format!(
                    "Respaldo exportado ({} documentos): {file_name}",
                    backup.documents.len()
                );
                self.settings.backup_status = Some((true, msg.clone()));
                self.show_toast(msg);
            }
            Err(error) => {
                let _ = std::fs::remove_file(&tmp);
                self.settings.backup_status =
                    Some((false, format!("No se pudo guardar el respaldo: {error}")));
            }
        }
    }

    fn import_catalog_backup(&mut self) {
        let Some(catalog) = self.catalog.as_ref().map(Arc::clone) else {
            self.settings.backup_status =
                Some((false, "El catálogo no está disponible.".to_owned()));
            return;
        };
        let Some(source) = rfd::FileDialog::new()
            .set_title("Importar respaldo del catálogo")
            .add_filter("JSON", &["json"])
            .pick_file()
        else {
            return;
        };
        let raw = match std::fs::read_to_string(&source) {
            Ok(raw) => raw,
            Err(error) => {
                self.settings.backup_status =
                    Some((false, format!("No se pudo leer el respaldo: {error}")));
                return;
            }
        };
        let backup = match decode_backup_json(&raw) {
            Ok(backup) => backup,
            Err(error) => {
                self.settings.backup_status = Some((false, error.to_string()));
                return;
            }
        };
        let now = crate::clock::now_rfc3339();
        let report = match catalog.import_backup(&backup, &now) {
            Ok(report) => report,
            Err(error) => {
                self.settings.backup_status = Some((false, error.to_string()));
                return;
            }
        };

        let mut added_searches = 0usize;
        for entry in &backup.saved_searches {
            let trimmed = entry.trim();
            if !trimmed.is_empty()
                && !self
                    .search_view
                    .saved
                    .iter()
                    .any(|known| known.eq_ignore_ascii_case(trimmed))
            {
                self.search_view.saved.push(trimmed.to_owned());
                added_searches += 1;
            }
        }
        if added_searches > 0 {
            self.library_view
                .saved_searches
                .clone_from(&self.search_view.saved);
            save_saved_searches(&self.data_dir, &self.search_view.saved);
        }

        self.refresh_library();
        self.settings.notice = None;
        let summary = if report.unmatched_documents > 0 {
            format!(
                "Respaldo importado: {} actualizados, {} búsquedas nuevas, {} sin coincidencia local.",
                report.updated_documents, added_searches, report.unmatched_documents
            )
        } else {
            format!(
                "Respaldo importado: {} actualizados, {} búsquedas nuevas.",
                report.updated_documents, added_searches
            )
        };
        self.settings.backup_status = Some((true, summary.clone()));
        self.show_toast(summary);
    }

    fn update_settings(&mut self, ctx: &egui::Context) {
        let prev_ui_theme = self.settings_model.ui_theme;
        let action = render_settings(
            ctx,
            &mut self.settings,
            &mut self.settings_model,
            &self.counts,
        );
        // Aplica las preferencias al instante para que el usuario vea el efecto.
        let ui_theme_changed = self.settings_model.ui_theme != prev_ui_theme;
        let next_light = if ui_theme_changed {
            resolve_light_mode(ui_theme_from_preference(self.settings_model.ui_theme))
        } else {
            woffices_ui::Theme::is_light_mode()
        };
        let next_accent = self.settings_model.accent;
        let theme_changed = (ui_theme_changed && next_light != woffices_ui::Theme::is_light_mode())
            || next_accent != woffices_ui::Theme::accent_preset();
        if theme_changed {
            woffices_ui::Theme::set_light_mode(next_light);
            woffices_ui::Theme::set_accent_preset(next_accent);
            woffices_ui::Theme::apply(ctx);
        }
        woffices_ui::Theme::set_compact_density(matches!(
            self.settings_model.density,
            DensityPreference::Compact
        ));
        woffices_ui::Theme::set_reduce_motion(self.settings_model.reduce_motion);
        woffices_ui::set_locale(resolve_locale(language_from_preference(
            self.settings_model.language,
        )));
        if let Some(action) = action {
            match action {
                SettingsAction::Back => {
                    self.flush_settings();
                    self.screen = Screen::Library;
                }
                SettingsAction::AddRoot => {
                    if let Some(folder) = rfd::FileDialog::new()
                        .set_title(messages::ADD_LIBRARY_FOLDER_TITLE)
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
                SettingsAction::AssociatePdf => match crate::platform::register_pdf_association() {
                    Ok(()) => {
                        self.settings.association =
                            crate::platform::pdf_association_status().into();
                        self.settings.notice = None;
                        self.show_toast("Woffices añadido a «Abrir con» para archivos .pdf.");
                    }
                    Err(error) => self.settings.notice = Some(error),
                },
                SettingsAction::UnassociatePdf => {
                    match crate::platform::unregister_pdf_association() {
                        Ok(()) => {
                            self.settings.association =
                                crate::platform::pdf_association_status().into();
                            self.settings.notice = None;
                            self.show_toast("Asociación de Woffices retirada.");
                        }
                        Err(error) => self.settings.notice = Some(error),
                    }
                }
                SettingsAction::OpenDefaultApps => {
                    self.settings.notice = crate::platform::open_default_apps_settings().err();
                }
                SettingsAction::ExportBackup => self.export_catalog_backup(),
                SettingsAction::ImportBackup => self.import_catalog_backup(),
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
                    .set_title(messages::ADD_LIBRARY_FOLDER_TITLE)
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

    /// Persiste las raíces elegidas y lanza la primera indexación.
    fn start_onboarding_scan(&mut self) {
        let folders: Vec<PathBuf> = self
            .onboarding
            .folders
            .iter()
            .filter(|folder| folder.selected)
            .map(|folder| PathBuf::from(&folder.path))
            .collect();
        if folders.is_empty() {
            self.onboarding.error = Some(messages::ONBOARDING_NO_FOLDERS.to_owned());
            return;
        }
        if self.worker != Worker::Idle {
            self.onboarding.error = Some(messages::TASK_IN_PROGRESS.to_owned());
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

    /// Atajos globales: no pisan la paleta ni el diálogo de atajos.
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
            // `Esc` cierra primero la búsqueda del documento, luego pantalla completa.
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
            if self.screen == Screen::Library && !self.library_view.search.trim().is_empty() {
                let query = self.library_view.search.trim().to_owned();
                self.open_deep_search(&query);
            } else {
                self.go_to(Screen::Search);
                self.focus_search = true;
            }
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
            // El foco vuelve al documento para que las flechas sigan pasando páginas.
            ctx.memory_mut(|memory| memory.surrender_focus(egui::Id::new(FIND_INPUT_ID)));
        }
        if leave {
            self.leave_screen();
        }
    }

    fn render_layers(&mut self, ctx: &egui::Context) {
        let doc_read = self.current_document_id.as_deref().is_some_and(|id| {
            self.records
                .iter()
                .any(|record| record.id == id && record.read)
        });
        let palette_ctx = PaletteContext {
            in_reader: self.screen == Screen::Reader && self.total_pages > 0,
            total_pages: self.total_pages,
            fullscreen: self.fullscreen,
            doc_read,
            ingest_paused: self.config.ingest.paused,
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
                        messages::DROP_HINT,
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
            let msg = messages::DROP_NOT_PDF_OR_FOLDER.to_owned();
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
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if self.screen != Screen::Reader
            || self.total_pages == 0
            || self.palette.open
            || self.show_shortcuts
            || self.context_menu.is_some()
            || self.edit_text.is_some()
            || self.pending_close_tab.is_some()
            || self.pending_redaction_fallback.is_some()
        {
            self.pending_wheel_events.clear();
            return;
        }
        let pointer_pos = raw_input
            .events
            .iter()
            .rev()
            .find_map(|event| match event {
                egui::Event::PointerMoved(pos) => Some(*pos),
                _ => None,
            })
            .or_else(|| ctx.input(|input| input.pointer.hover_pos()));
        let Some(pos) = pointer_pos else {
            return;
        };
        let over_overlay = ctx
            .layer_id_at(pos)
            .is_some_and(|layer| layer.order != egui::Order::Background);
        if !self.canvas_rect.contains(pos) || over_overlay {
            return;
        }
        let ctrl_held = raw_input.modifiers.ctrl || raw_input.modifiers.command;
        if ctrl_held {
            return;
        }
        raw_input.events.retain(|event| {
            if let egui::Event::MouseWheel {
                unit,
                delta,
                modifiers,
            } = event
            {
                if modifiers.ctrl || modifiers.command || modifiers.mac_cmd {
                    return true;
                }
                let mapped = if modifiers.shift {
                    egui::vec2(delta.x + delta.y, 0.0)
                } else {
                    *delta
                };
                self.pending_wheel_events.push((*unit, mapped));
                return false;
            }
            true
        });
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let frame_start = Instant::now();
        let trace = trace_enabled();
        if trace {
            let prev = self.trace_prev_start.replace(frame_start);
            let gap = prev.map_or(0.0, |p| (frame_start - p).as_secs_f64() * 1000.0);
            let (raw, smooth, dt) =
                ctx.input(|i| (i.raw_scroll_delta.y, i.smooth_scroll_delta.y, i.stable_dt));
            let wheel_y: f32 = self
                .pending_wheel_events
                .iter()
                .map(|(_, d)| d.y * 40.0)
                .sum();
            let tgt = self.scroll_spring.target().map_or(-1.0, |t| t.y);
            trace_log(&format!(
                "F gap={gap:.2} dt={:.1} raw={raw:.1} wheel={wheel_y:.1} smooth={smooth:.1} screen={:?} scroll={:.1} tgt={tgt:.1}",
                dt * 1000.0,
                self.screen,
                self.scroll_offset.y,
            ));
        }
        if ctx.input(|input| input.viewport().close_requested()) {
            self.shutting_down = true;
            self.watcher = None;
            self.watch_rx = None;
            self.flush_settings();
            self.save_reading_state();
            self.remember_position();
            self.persist_tabs();
        }
        // Solo relee `AppsUseLightTheme` al recuperar el foco cuando la app sigue al SO.
        let focused = ctx.input(|input| input.viewport().focused.unwrap_or(true));
        if focused && !self.was_focused && self.config.ui.theme == UiTheme::System {
            let system_light = crate::platform::system_prefers_light_theme();
            if system_light != woffices_ui::Theme::is_light_mode() {
                woffices_ui::Theme::set_light_mode(system_light);
                woffices_ui::Theme::apply(ctx);
            }
        }
        self.was_focused = focused;

        self.drain_instance_commands(ctx);
        self.drain_responses(ctx);
        self.upload_pending_bands(ctx);
        self.drain_import_events();
        self.drain_edit_save_events();
        self.sync_watcher(ctx);
        self.drain_watch_events();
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

        self.render_toast(ctx);
        self.render_layers(ctx);
        // `egui` llama a `request_repaint()` en `end_pass` cuando un widget se mueve
        // (p. ej. las hojas al desplazar). Mientras dura la animación del resorte lo
        // desactivamos para no anular `ControlFlow::WaitUntil`.
        let animating_scroll = self.screen == Screen::Reader
            && (self.scroll_spring.target().is_some()
                || self.scroll_spring.velocity_y().abs() >= 5.0);
        ctx.options_mut(|options| {
            options.repaint_on_widget_change = !animating_scroll;
        });
    }
}

/// Estado de carga silencioso mientras PDFium abre el documento pedido.
fn render_reader_loading(ui: &mut egui::Ui, filename: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.36).max(48.0));
        if Theme::reduce_motion() {
            ui.label(
                egui::RichText::new(woffices_ui::icons::CLOCK)
                    .size(24.0)
                    .color(Theme::accent_text()),
            );
            ui.ctx().request_repaint_after(Duration::from_millis(80));
        } else {
            ui.add(egui::Spinner::new().size(24.0).color(Theme::accent_text()));
        }
        ui.add_space(12.0);
        ui.label(
            egui::RichText::new("Abriendo documento…")
                .size(13.5)
                .color(Theme::text_secondary()),
        );
        if !filename.is_empty() {
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(filename)
                        .size(11.5)
                        .color(Theme::text_muted()),
                )
                .truncate(),
            );
        }
    });
}

/// Vista de error cuando PDFium no consigue abrir el archivo pedido.
fn render_reader_error(ui: &mut egui::Ui, error: &str) -> bool {
    let mut back = false;
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.24).clamp(40.0, 120.0));
        woffices_ui::theme::floating_panel_frame(egui::Margin::symmetric(32.0, 28.0)).show(
            ui,
            |ui| {
                ui.set_max_width(440.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new(woffices_ui::icons::WARNING)
                            .size(26.0)
                            .color(Theme::danger()),
                    );
                    ui.add_space(10.0);
                    ui.label(
                        Theme::display("No se pudo abrir el documento", 20.0)
                            .strong()
                            .color(Theme::text_primary()),
                    );
                    ui.add_space(8.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(error)
                                .size(12.0)
                                .color(Theme::text_secondary()),
                        )
                        .wrap(),
                    );
                    ui.add_space(18.0);
                    if woffices_ui::theme::panel_primary_button(
                        ui,
                        210.0,
                        &format!("{}  Volver a la biblioteca", woffices_ui::icons::ARROW_LEFT),
                    ) {
                        back = true;
                    }
                });
            },
        );
    });
    back
}

/// `true` si la consulta incluye algún filtro de catálogo que se aplica sobre registros.
fn has_catalog_filters(parsed: &ParsedQuery) -> bool {
    !parsed.tags.is_empty()
        || !parsed.is_filters.is_empty()
        || parsed.after.is_some()
        || parsed.before.is_some()
        || !parsed.paths.is_empty()
}

/// Evalúa los filtros estructurados (`tag:`, `is:`, `after:`, `before:`, `path:`).
fn matches_parsed_filters(record: &DocumentRecord, parsed: &ParsedQuery) -> bool {
    for tag in &parsed.tags {
        if !record
            .tags
            .iter()
            .any(|known| known.eq_ignore_ascii_case(tag))
        {
            return false;
        }
    }
    for flag in &parsed.is_filters {
        let ok = match flag {
            IsFilter::Favorite => record.favorite,
            IsFilter::Read => record.read,
            IsFilter::Unread => !record.read,
            IsFilter::Missing => record.status == DocumentStatus::Missing,
            IsFilter::Failed => record.status == DocumentStatus::Failed,
            IsFilter::Scanned => record.scanned,
        };
        if !ok {
            return false;
        }
    }
    let added_date = record.added_at.get(..10).unwrap_or("");
    if let Some(after) = parsed.after.as_deref()
        && (added_date.is_empty() || added_date < after)
    {
        return false;
    }
    if let Some(before) = parsed.before.as_deref()
        && (added_date.is_empty() || added_date > before)
    {
        return false;
    }
    if !parsed.paths.is_empty() {
        let path_lower = record.display_path.to_lowercase();
        if !parsed
            .paths
            .iter()
            .all(|sub| path_lower.contains(&sub.to_lowercase()))
        {
            return false;
        }
    }
    true
}

/// Nombre sugerido para el archivo de respaldo portable (`RF-SIS-03`).
fn backup_default_filename(now_rfc3339: &str) -> String {
    match now_rfc3339.get(..10) {
        Some(day) => format!("woffices-respaldo-{day}.json"),
        None => "woffices-respaldo.json".to_owned(),
    }
}

/// Indica si el lector alcanzó la última página de un documento de varias páginas (`RF-ORG-05`).
const fn reached_last_page(current_page: usize, total_pages: usize, two_page: bool) -> bool {
    if total_pages <= 1 {
        return false;
    }
    let rightmost = if two_page {
        current_page.saturating_add(1)
    } else {
        current_page
    };
    rightmost.saturating_add(1) >= total_pages
}

/// Nombre sugerido para exportar una página como imagen PNG (`RF-LEC-07`).
fn page_export_filename(path: Option<&Path>, page: usize) -> String {
    let stem = path
        .and_then(Path::file_stem)
        .and_then(std::ffi::OsStr::to_str)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or("documento");
    format!("{stem} - p{}.png", page + 1)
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
    fn evictions_never_drop_the_visible_range_or_its_neighbors() {
        // Tres visibles nítidas de 16 Mpx superan el presupuesto de 32 Mpx: la
        // vecina pedida no se expulsa aunque el total siga por encima.
        let views = [(49, 4), (50, 16), (51, 16), (52, 16), (53, 4), (54, 16)];
        let evicted = plan_evictions(&views, 49..=53, 50..=52, 32, 4);
        assert_eq!(evicted, vec![54]);

        // Si todas las hojas son visibles o vecinas, no se expulsa ninguna.
        let views = [(50, 16), (51, 16), (52, 16)];
        assert!(plan_evictions(&views, 49..=53, 50..=52, 32, 4).is_empty());
    }

    #[test]
    fn evictions_drop_the_farthest_pages_first() {
        // Con el presupuesto al 300 %, salen primero las más lejanas al centro
        // (135 y 105), no la más cercana (50), que se queda en caché.
        let views = [(50, 5), (70, 5), (71, 5), (105, 5), (135, 5)];
        let evicted = plan_evictions(&views, 70..=71, 70..=71, 15, 2);
        assert_eq!(evicted, vec![135, 105]);
    }

    #[test]
    fn evictions_stop_at_the_minimum_cached_pages() {
        let views = [(50, 100), (70, 100), (71, 100)];
        let evicted = plan_evictions(&views, 70..=71, 70..=71, 10, 2);
        assert_eq!(evicted, vec![50]);
    }

    #[test]
    fn wheel_scroll_starts_from_the_visible_offset() {
        let current = egui::vec2(0.0, 100.0);
        let target = accumulate_wheel_target(current, None, egui::vec2(0.0, 120.0));
        assert_eq!(target, egui::vec2(0.0, -20.0));
    }

    #[test]
    fn wheel_scroll_accumulates_fast_spins_without_the_visual_offset() {
        // La posición visible se queda en 100 mientras el objetivo ya va muy
        // por delante: el evento nuevo parte del objetivo, no de la vista.
        let current = egui::vec2(0.0, 100.0);
        let pending = Some(egui::vec2(0.0, 1800.0));
        let target = accumulate_wheel_target(current, pending, egui::vec2(0.0, 120.0));
        assert_eq!(target, egui::vec2(0.0, 1680.0));
    }

    #[test]
    fn restores_a_saved_position_within_the_document() {
        assert_eq!(clamp_position(5, 1.25, 900.0, 10), Some((5, 1.25, 900.0)));
        // Página y zoom fuera de rango se recortan, no rompen el lector.
        assert_eq!(clamp_position(42, 9.0, -3.0, 10), Some((9, 4.0, 0.0)));
        // Un zoom no finito vuelve al 100 %.
        assert_eq!(clamp_position(0, f32::NAN, 10.0, 10), Some((0, 1.0, 10.0)));
        // Sin páginas no hay nada que restaurar.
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
        // Mientras se escribe, «Enter» y «Esc» son del campo de texto.
        assert_eq!(library_shortcut(egui::Key::Enter, plain, true), None);
        assert_eq!(library_shortcut(egui::Key::Escape, plain, true), None);
        // Las combinaciones con «Ctrl» siguen activas con el foco en el campo.
        assert_eq!(
            library_shortcut(egui::Key::O, egui::Modifiers::CTRL, true),
            Some(LibraryShortcut::Import)
        );
        // «Ctrl+A» selecciona todo solo cuando no se está escribiendo.
        assert_eq!(
            library_shortcut(egui::Key::A, egui::Modifiers::CTRL, false),
            Some(LibraryShortcut::SelectAll)
        );
        assert_eq!(
            library_shortcut(egui::Key::A, egui::Modifiers::CTRL, true),
            None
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
        assert_eq!(records.len(), 2, "la reconciliación no crea fichas");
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

        // Una raíz configurada sobre un catálogo vacío debe indexar sus PDF.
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

    #[test]
    fn save_rgba_png_writes_valid_png_via_tmp_file() {
        let temp = TempDir::new("woffices-save-rgba-png");
        let target = temp.path().join("extract.png");
        let image = woffices_core::RasterImage {
            width: 2,
            height: 2,
            rgba: vec![
                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
            ],
        };

        WofficesApp::save_rgba_png(&target, &image).expect("Should write PNG via .png.tmp");

        assert!(target.exists());
        assert!(!target.with_extension("png.tmp").exists());
        let bytes = std::fs::read(&target).expect("Should read output PNG");
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    fn page_export_filename_uses_stem_and_one_based_page() {
        assert_eq!(
            page_export_filename(Some(Path::new(r"C:\docs\informe.pdf")), 0),
            "informe - p1.png"
        );
        assert_eq!(
            page_export_filename(Some(Path::new("manual.v2.pdf")), 11),
            "manual.v2 - p12.png"
        );
        assert_eq!(page_export_filename(None, 2), "documento - p3.png");
    }

    #[test]
    fn reached_last_page_handles_single_and_two_page_modes() {
        assert!(!reached_last_page(0, 0, false));
        assert!(!reached_last_page(0, 1, false));
        assert!(!reached_last_page(0, 1, true));
        assert!(!reached_last_page(8, 10, false));
        assert!(reached_last_page(9, 10, false));
        assert!(!reached_last_page(7, 10, true));
        assert!(reached_last_page(8, 10, true));
    }

    #[test]
    fn backup_default_filename_uses_rfc3339_date_prefix() {
        assert_eq!(
            backup_default_filename("2026-12-25T16:30:00Z"),
            "woffices-respaldo-2026-12-25.json"
        );
        assert_eq!(backup_default_filename(""), "woffices-respaldo.json");
    }

    #[test]
    fn matches_parsed_filters_handles_is_tag_date_and_path() {
        let mut record = DocumentRecord::new_pending(
            DocumentId::new("doc-1"),
            PathBuf::from(r"C:\Libros\Rust\Arquitectura.pdf"),
            "hash".to_owned(),
            2048,
            0,
            "2026-06-15T10:00:00Z".to_owned(),
        );
        record.favorite = true;
        record.read = true;
        record.scanned = true;
        record.status = DocumentStatus::Failed;
        record.tags = vec!["Arquitectura".to_owned()];

        let ok = parse_query(
            "is:favorite is:read is:scanned is:failed tag:arquitectura after:2026-06-01 before:2026-06-30 path:rust",
        )
        .expect("parse");
        assert!(matches_parsed_filters(&record, &ok));

        assert!(!matches_parsed_filters(
            &record,
            &parse_query("is:unread").expect("parse")
        ));
        assert!(!matches_parsed_filters(
            &record,
            &parse_query("is:missing").expect("parse")
        ));
        assert!(!matches_parsed_filters(
            &record,
            &parse_query("after:2026-06-16").expect("parse")
        ));
        assert!(!matches_parsed_filters(
            &record,
            &parse_query("before:2026-06-14").expect("parse")
        ));
        assert!(!matches_parsed_filters(
            &record,
            &parse_query("tag:otro").expect("parse")
        ));
        assert!(!matches_parsed_filters(
            &record,
            &parse_query("path:novelas").expect("parse")
        ));
    }

    #[test]
    fn build_folder_tree_compacts_chains_and_respects_nested_roots() {
        let make_doc = |id: &str, path: &str| {
            DocumentRecord::new_pending(
                DocumentId::new(id),
                PathBuf::from(path),
                format!("hash-{id}"),
                100,
                0,
                "2026-12-25T10:00:00Z".to_owned(),
            )
        };
        let roots = vec![
            PathBuf::from(r"C:\Users\Ana\Documents"),
            PathBuf::from(r"C:\Users\Ana\Documents\Work"),
            PathBuf::from(r"C:\Empty"),
        ];
        let records = vec![
            make_doc(
                "d1",
                r"C:\Users\Ana\Documents\Image-Line\FL Studio\Settings\Hardware\MiniLab\guide.pdf",
            ),
            make_doc(
                "d2",
                r"C:\Users\Ana\Documents\Image-Line\FL Studio\Settings\Hardware\KeyLab\guide.pdf",
            ),
            make_doc("d3", r"C:\Users\Ana\Documents\Libros\novela.pdf"),
            make_doc("d4", r"C:\Users\Ana\Documents\Work\report.pdf"),
            make_doc("d5", r"D:\Outside\other.pdf"),
        ];

        let nodes = build_folder_tree(&roots, &records);
        let summary: Vec<(&str, &str, usize, bool, usize)> = nodes
            .iter()
            .map(|n| {
                (
                    n.label.as_str(),
                    n.path.as_str(),
                    n.depth,
                    n.has_children,
                    n.count,
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                ("Documents", r"C:\Users\Ana\Documents", 0, true, 3),
                (
                    "Image-Line / FL Studio / Settings / Hardware",
                    r"C:\Users\Ana\Documents\Image-Line\FL Studio\Settings\Hardware",
                    1,
                    true,
                    2,
                ),
                (
                    "KeyLab",
                    r"C:\Users\Ana\Documents\Image-Line\FL Studio\Settings\Hardware\KeyLab",
                    2,
                    false,
                    1,
                ),
                (
                    "MiniLab",
                    r"C:\Users\Ana\Documents\Image-Line\FL Studio\Settings\Hardware\MiniLab",
                    2,
                    false,
                    1,
                ),
                ("Libros", r"C:\Users\Ana\Documents\Libros", 1, false, 1),
                ("Work", r"C:\Users\Ana\Documents\Work", 0, false, 1),
            ]
        );
    }

    #[test]
    fn rename_tag_in_vec_merges_duplicates_and_updates_case() {
        let mut tags = vec!["rust".to_owned(), "Redes".to_owned()];
        assert!(rename_tag_in_vec(&mut tags, "rust", "Rust"));
        assert_eq!(tags, vec!["Rust", "Redes"]);

        let mut dup = vec!["Vieja".to_owned(), "Nueva".to_owned()];
        assert!(rename_tag_in_vec(&mut dup, "Vieja", "nueva"));
        assert_eq!(dup, vec!["Nueva"]);

        let mut untouched = vec!["Otra".to_owned()];
        assert!(!rename_tag_in_vec(&mut untouched, "Falta", "Nueva"));
        assert_eq!(untouched, vec!["Otra"]);
    }
}
