mod annotations_export;
mod duplicates;
mod editor_ui;
mod export;
mod folder_tree;
mod library_helpers;
mod print_ui;
mod reading_lists;
mod responses;
mod screens;

use folder_tree::build_folder_tree;
use library_helpers::{
    ImportEvent, Worker, backup_default_filename, density_from_preference, has_catalog_filters,
    language_from_preference, library_counts, load_custom_tags, load_saved_searches,
    load_search_history, matches_parsed_filters, merge_custom_tags, needs_probe, open_catalog,
    page_export_filename, reached_last_page, reading_pages, rename_tag_in_vec, resolve_locale,
    resolve_ui_surface, save_custom_tags, save_saved_searches, save_search_history,
    selection_rects_for_pages, settings_from_config, start_view_from_preference, suggested_folders,
    to_library_document, ui_font_from_preference, ui_theme_from_preference, ui_theme_preference,
    zoom_mode,
};
pub(crate) use library_helpers::{
    ImportSummary, LibraryShortcut, import_into, library_shortcut, reconcile_into,
};

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use eframe::egui::{self, Vec2};
use woffices_core::{
    AnnotationKind, DocumentFilter, DocumentId, DocumentMetadata, DocumentScope, DocumentStatus,
    EditDraft, EditOperation, EditableTextBlock, OutlineItem, PageAnnotation, PageObjects,
    PageText, PdfColor, PdfFontFamily, PdfRect, PdfTextAlign, RasterImage, ReaderTheme,
    RenderQuality, TextBoxEdit, TextHit, TextPoint, TextSelection, UserBookmark,
    group_page_text_blocks,
};
use woffices_import::{
    DEFAULT_WATCH_DEBOUNCE, FolderWatcher, ImportAction, KnownDocument, ReconcileAction,
    ScanOptions, canonical_path, document_id_for_hash, plan_import, plan_reconcile, scan_pdf_files,
};
use woffices_pdf::{RenderRequest, RenderResponse, spawn_render_worker_process};
use woffices_search::{IsFilter, ParsedQuery, SearchIndex, parse_query};
use woffices_store::{
    CatalogStore, DocumentRecord, ReadingStateRecord, StoreError, TextStore, decode_backup_json,
    encode_backup_json,
};

use crate::config::{
    Accent, Config, Density, Language, LoadedConfig, PageTheme, StartView, UiTheme, ZoomMode,
};
use crate::editor::{
    ActiveTextBox, DraftStore, EditSaveEvent, EditTextDraft, EditorTool, ExtractPagesDialog,
    HIGHLIGHT_PRESETS, OverlayDrag, PageColorSample, PendingFileOp, PendingOverwrite,
    PendingPageOpDialog, PreviewEvent, PreviewIssueKind, PreviewStatus, PreviewWorker, ReplaceMode,
    StickyNoteDraft, TextBoxDefaults, align_galley_rows, duplicate_edit_operation, edit_op_page,
    edit_operation_summary, rect_overlaps_any, rects_match_approx, rotate_rgba_90_cw,
    spawn_annotation_operation, spawn_extract_pages, spawn_merge_pdfs, spawn_page_operation,
    spawn_save_copy, spawn_save_overwrite, textbox_from_detected_block,
    textbox_only_height_changed, transform_edit_operation_with_handle,
};
use crate::paths::Paths;
use crate::stats::{ReadingSession, summarize_stats};
use crate::tabs::{JumpHistory, JumpPoint, Tab, TabPosition, Tabs};
use woffices_ui::messages;
use woffices_ui::reader::{
    CANVAS_BOTTOM_MARGIN, CANVAS_TOP_MARGIN, CanvasOutput, FIND_INPUT_ID, FindAction, FindState,
    OMEGA_NAV, ObjectDrag, OutlineAction, OutlineState, OutlineTab, PAGE_GAP, PAGE_INPUT_ID,
    PageBand, PageView, ReaderDocMeta, RecentTabItem, RowLayout, SPREAD_GAP, ScrollSpring,
    TabAction, TabView, TextClick, TextClickKind, TextDrag, ToolbarAction, WheelInput,
    edit_operation_screen_rect, render_canvas, render_find_bar, render_outline_panel,
    render_reader_hud, render_tabs, render_toolbar,
};
use woffices_ui::{
    DensityPreference, LanguagePreference, LibraryAction, LibraryCounts, LibraryDocument,
    LibraryMode, LibraryView, OnboardingAction, OnboardingFolder, OnboardingState, OnboardingStats,
    OnboardingStep, PALETTE_INPUT_ID, PaletteAction, PaletteContext, PaletteState, SEARCH_INPUT_ID,
    SearchAction, SearchResultItem, SearchScope, SearchView, SettingsAction, SettingsModel,
    SettingsSection, SettingsState, StartViewPreference, Theme, UiThemePreference, ZoomPreference,
    record_search_history, render_library, render_licenses_dialog, render_onboarding,
    render_palette, render_search, render_settings, render_shortcuts_dialog,
};

/// Presupuesto mínimo de píxeles en caché (~128 MB en RGBA8).
///
/// Escala dinámicamente según el viewport físico HiDPI hasta [`MAX_CACHE_PIXEL_BUDGET`]
/// para evitar expulsiones en bucle en pantallas 1440p/4K sin disparar el uso en 1080p.
const CACHE_PIXEL_BUDGET: usize = 32_000_000;
const MAX_CACHE_PIXEL_BUDGET: usize = 64_000_000;

fn adaptive_cache_pixel_budget(pixels_per_point: f32, viewport_w: f32, viewport_h: f32) -> usize {
    let ppp = pixels_per_point.clamp(0.5, 4.0);
    let phys_w = (viewport_w.max(1.0) * ppp) as f64;
    let phys_h = (viewport_h.max(1.0) * ppp) as f64;
    let desired = (phys_w * phys_h * 8.0) as usize;
    desired.clamp(CACHE_PIXEL_BUDGET, MAX_CACHE_PIXEL_BUDGET)
}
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

#[derive(Clone, Copy, Debug)]
struct PendingImageEdit {
    page: usize,
    object_index: usize,
    rect: PdfRect,
}

#[derive(Clone, Copy, Debug)]
struct PendingImageDelete {
    transform_id: u64,
    page: usize,
    rect: PdfRect,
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

/// Estado agrupado de capas globales (paleta, atajos y licencias).
#[derive(Default)]
struct OverlaysState {
    palette: PaletteState,
    show_shortcuts: bool,
    show_licenses: bool,
}

impl OverlaysState {
    const fn any_open(&self) -> bool {
        self.palette.open || self.show_shortcuts || self.show_licenses
    }

    fn open_palette(&mut self) {
        self.palette.open = true;
        self.palette.query.clear();
        self.palette.active = 0;
    }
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
    /// Historial de saltos (`Alt+←` / `Alt+→`) de la pestaña activa.
    jump_history: JumpHistory,
    /// Historiales de saltos conservados por ruta al cambiar de pestaña.
    jump_histories: HashMap<PathBuf, JumpHistory>,
    /// Marcadores personales del documento abierto.
    bookmarks: Vec<UserBookmark>,
    /// Secuencia interna para generar identificadores únicos de marcador.
    next_bookmark_seq: u64,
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
    preserve_images_in_dark: bool,
    preserve_images_in_sepia: bool,
    sidebar_open: bool,
    show_minimap: bool,
    two_page: bool,
    page_views: HashMap<usize, PageView>,
    /// Muestras reducidas RGB por página junto con el tema con el que se renderizaron.
    page_color_samples: HashMap<usize, (ReaderTheme, PageColorSample)>,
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
    /// Extracciones de imagen existentes pendientes de convertir en `RedactRect + InsertImage`.
    pending_image_edits: Vec<PendingImageEdit>,
    /// Aviso pendiente antes de eliminar definitivamente una imagen con texto solapado encima.
    pending_image_overlap_confirm: Option<PendingImageDelete>,
    /// Menú contextual para ajustar una imagen editable (`InsertImage`).
    image_context_menu: Option<(u64, egui::Pos2)>,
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
    /// Confirmación pendiente al cerrar la ventana con cambios o guardados activos.
    pending_close_app: bool,
    /// Permite cerrar la ventana tras confirmar el descarte.
    allow_close_app: bool,
    /// Respaldo ofrecido cuando no se puede eliminar definitivamente un área.
    pending_redaction_fallback: Option<RedactionFallback>,
    /// Diálogo de texto nuevo, si está abierto.
    edit_text: Option<EditTextDraft>,
    /// Diálogo de nota adhesiva (`/Annot /Text`), si está abierto.
    sticky_note_draft: Option<StickyNoteDraft>,
    /// Nota adhesiva guardada del PDF actualmente abierta para lectura/edición.
    open_note_popup: Option<(usize, PageAnnotation)>,
    /// Borrador editable del texto dentro del popup de nota guardada.
    open_note_draft: String,
    /// Todas las anotaciones guardadas (`/Text`, `/Highlight`, `/Underline`, `/StrikeOut`) del documento.
    document_annotations: Vec<PageAnnotation>,
    /// `true` mientras PDFium escanea las anotaciones del documento abierto.
    document_annotations_loading: bool,
    /// Confirmación explícita antes de sobrescribir el original con `.bak`.
    pending_overwrite_confirm: bool,
    /// Operación de sobrescritura esperando a que PDFium libere el archivo.
    pending_overwrite: Option<PendingOverwrite>,
    /// Diálogo para confirmar una operación estructural sobre páginas.
    pending_page_op_dialog: Option<PendingPageOpDialog>,
    /// Diálogo para extraer un rango de páginas a un PDF nuevo.
    extract_pages_dialog: Option<ExtractPagesDialog>,
    /// Diálogo de firmas reutilizables (trazo libre o PNG local).
    signature_dialog: editor_ui::signatures::SignatureDialogState,
    /// Diálogo activo de utilidades PDF (marca de agua, numeración, compresión).
    pdf_utility_dialog: Option<editor_ui::signatures::PdfUtilityDialog>,
    overwrite_reply_seq: u64,
    /// `true` cuando está visible la barra contextual de edición sobre el lector.
    edit_mode: bool,
    /// Herramienta activa dentro de la barra de edición.
    edit_tool: EditorTool,
    /// Operación de edición seleccionada en el lienzo para mover/redimensionar/borrar.
    selected_edit_id: Option<u64>,
    /// Conjunto de operaciones seleccionadas (incluye `selected_edit_id` como principal).
    selected_edit_ids: Vec<u64>,
    /// Líneas guía magnéticas activas durante un arrastre `(page, vertical, pos_pdf)`.
    snap_guides: Vec<(usize, bool, f32)>,
    /// Marquesina activa de multiselección en modo edición `(page, start_screen, end_screen)`.
    edit_marquee: Option<(usize, egui::Pos2, egui::Pos2)>,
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
    /// Páginas ya inspeccionadas para extraer fuentes TrueType (`FontFile2`).
    live_pdf_fonts_loaded_pages: HashSet<usize>,
    /// Fuentes TrueType extraídas del PDF actual, indexadas por `pdf_name` en minúsculas.
    live_pdf_fonts: HashMap<String, editor_ui::LivePdfFont>,
    /// Revisión de `live_pdf_fonts` para invalidar la caché por frame.
    live_pdf_fonts_rev: u64,
    /// Canal de resultados de extracción asíncrona de fuentes TrueType del PDF.
    live_font_sender: Sender<editor_ui::LiveFontEvent>,
    live_font_receiver: Receiver<editor_ui::LiveFontEvent>,
    live_font_in_flight: bool,
    /// Caché de familias vivas por `op_id` para evitar asignar un `HashMap` cada frame.
    live_font_keys_cache: HashMap<u64, String>,
    live_font_keys_cache_stamp: (u64, u64),
    /// Caché de `TextureId` por `op_id` para evitar reconstruirla cada frame.
    edit_img_ids_cache: HashMap<u64, egui::TextureId>,
    /// Aviso discreto si el cuadro activo usa una fuente sustituta aproximada en vivo.
    active_box_approx_font: Option<String>,
    /// Estilo por defecto de la cinta de edición.
    text_box_defaults: TextBoxDefaults,
    /// Color activo para nuevas anotaciones de resaltado (`/Annot /Highlight`).
    highlight_color: PdfColor,
    /// `true` durante el fotograma en que un desplegable de la cinta de edición está abierto
    /// o acaba de consumir un clic (evita cerrar o pisar el cuadro detrás del popup).
    editor_popup_blocking_canvas: bool,
    /// Estilo copiado temporalmente por la herramienta «Copiar formato» (brocha).
    format_painter_style: Option<woffices_core::TextSpanStyle>,
    /// Menú contextual de formato compacto (estilo cap 3) abierto sobre un cuadro de texto.
    text_box_context_menu: Option<(u64, egui::Pos2)>,
    /// Texturas GPU cacheadas para los overlays `InsertImage` por `op_id`.
    edit_image_textures: HashMap<u64, egui::TextureHandle>,
    /// Worker y estado de sincronización en vivo con PDFium en memoria (Fase 3).
    preview_worker: Option<PreviewWorker>,
    preview_receiver: Receiver<PreviewEvent>,
    preview_status: PreviewStatus,
    preview_revision: u64,
    preview_last_draft_rev: u64,
    preview_last_theme: ReaderTheme,
    preview_last_preserve_images: bool,
    preview_last_zoom: f32,
    preview_last_ppp: f32,
    preview_debounce_at: Option<Instant>,
    preview_page_textures: HashMap<usize, egui::TextureHandle>,
    page_risk_cache: HashMap<(PathBuf, usize), woffices_pdf_edit::EditRisks>,
    preview_page_ready: HashSet<usize>,
    preview_page_fingerprints: std::collections::BTreeMap<usize, u64>,
    preview_failed_pages: HashSet<usize>,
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
    /// Confirmación pendiente para quitar del catálogo varios documentos faltantes.
    pending_clear_missing: Option<Vec<String>>,
    /// Estado del diálogo de impresión nativa GDI y del trabajo activo (ADR-0020).
    print_dialog: print_ui::PrintDialogState,
    /// Identificador incremental de trabajos de impresión.
    next_print_job_id: u64,
    /// Estado del diálogo guiado de resolución de duplicados (BLAKE3).
    duplicates_dialog: duplicates::DuplicatesDialogState,
    /// Listas de lectura ordenadas cargadas desde la tabla `collections`.
    reading_lists: Vec<woffices_core::Collection>,
    /// Etiquetas creadas manualmente desde la barra lateral (persisten con 0 PDFs).
    custom_tags: Vec<String>,
    records: Vec<DocumentRecord>,
    /// Página guardada por documento, para «Continuar en la página n».
    reading_pages: HashMap<String, u32>,
    /// Lo que muestra la biblioteca: ya filtrado y ordenado por el catálogo.
    visible: Vec<LibraryDocument>,
    counts: LibraryCounts,
    /// Consulta con la que se calculó `visible`; si cambia, se vuelve a pedir.
    active_filter: DocumentFilter,
    /// Lista de lectura con la que se calculó `visible`.
    active_reading_list: Option<String>,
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
    /// `true` tras completar la primera reconciliación de la sesión (evita ráfagas al abrir).
    initial_reconcile_done: bool,
    /// `true` cuando la reconciliación actual la disparó el vigilante de carpetas.
    watch_triggered_reconcile: bool,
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
    ocr_scheduler: crate::ocr::OcrScheduler,
    indexed_docs: HashSet<String>,
    /// Consulta con la que se calcularon los resultados de búsqueda; `None`
    /// fuerza una consulta nueva tras cualquier cambio en el catálogo.
    search_filter: Option<DocumentFilter>,
    overlays: OverlaysState,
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
    /// Última personalidad tipográfica instalada en `egui`.
    last_ui_font: crate::config::UiFont,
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
        match std::env::current_exe() {
            Ok(worker_exe) => {
                if let Err(error) = spawn_render_worker_process(
                    worker_exe,
                    vec!["--pdf-worker".to_owned()],
                    request_receiver,
                    response_sender,
                    Arc::clone(&current_generation),
                    Arc::clone(&visible_range),
                    Arc::clone(&search_generation),
                ) {
                    init_error = Some(error.to_string());
                }
            }
            Err(error) => {
                init_error = Some(format!(
                    "no se pudo localizar el ejecutable para --pdf-worker: {error}"
                ));
            }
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
        let (live_font_sender, live_font_receiver) = channel();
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
        let custom_tags = load_custom_tags(&paths.data_dir);
        let mut app = Self {
            requests,
            responses,
            current_generation,
            visible_range,
            init_error,
            error_message: None,
            current_path: None,
            tabs: Tabs::default(),
            jump_history: JumpHistory::default(),
            jump_histories: HashMap::new(),
            bookmarks: Vec::new(),
            next_bookmark_seq: 1,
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
            preserve_images_in_dark: config.ui.preserve_images_in_dark,
            preserve_images_in_sepia: config.ui.preserve_images_in_sepia,
            sidebar_open: false,
            show_minimap: false,
            two_page: false,
            page_views: HashMap::new(),
            page_color_samples: HashMap::new(),
            page_texts: HashMap::new(),
            page_objects: HashMap::new(),
            page_objects_pending: HashSet::new(),
            texts_pending: HashSet::new(),
            selection: None,
            object_selection: None,
            object_marquee: None,
            pending_image_saves: Vec::new(),
            pending_image_edits: Vec::new(),
            pending_image_overlap_confirm: None,
            image_context_menu: None,
            pending_region_export: None,
            edit_draft: EditDraft::new(),
            edit_drafts: DraftStore::default(),
            edit_save_sender,
            edit_save_receiver,
            saving_edit_copy: false,
            pending_close_tab: None,
            pending_close_app: false,
            allow_close_app: false,
            pending_redaction_fallback: None,
            edit_text: None,
            sticky_note_draft: None,
            open_note_popup: None,
            open_note_draft: String::new(),
            document_annotations: Vec::new(),
            document_annotations_loading: false,
            pending_overwrite_confirm: false,
            pending_overwrite: None,
            pending_page_op_dialog: None,
            extract_pages_dialog: None,
            signature_dialog: editor_ui::signatures::SignatureDialogState::default(),
            pdf_utility_dialog: None,
            overwrite_reply_seq: 1,
            edit_mode: false,
            edit_tool: EditorTool::Select,
            selected_edit_id: None,
            selected_edit_ids: Vec::new(),
            snap_guides: Vec::new(),
            edit_marquee: None,
            overlay_drag: None,
            active_text_box: None,
            show_content_borders: true,
            cached_text_blocks: HashMap::new(),
            hovered_block: None,
            live_pdf_fonts_loaded_pages: HashSet::new(),
            live_pdf_fonts: HashMap::new(),
            live_pdf_fonts_rev: 0,
            live_font_sender,
            live_font_receiver,
            live_font_in_flight: false,
            live_font_keys_cache: HashMap::new(),
            live_font_keys_cache_stamp: (u64::MAX, u64::MAX),
            edit_img_ids_cache: HashMap::new(),
            active_box_approx_font: None,
            text_box_defaults: TextBoxDefaults::default(),
            highlight_color: HIGHLIGHT_PRESETS[0].0,
            editor_popup_blocking_canvas: false,
            format_painter_style: None,
            text_box_context_menu: None,
            edit_image_textures: HashMap::new(),
            preview_worker,
            preview_receiver,
            preview_status: PreviewStatus::Idle,
            preview_revision: 0,
            preview_last_draft_rev: 0,
            preview_last_theme: config.ui.page_theme.reader_theme(),
            preview_last_preserve_images: match config.ui.page_theme.reader_theme() {
                ReaderTheme::Light => false,
                ReaderTheme::DarkSoft | ReaderTheme::DarkInverted => {
                    config.ui.preserve_images_in_dark
                }
                ReaderTheme::Sepia => config.ui.preserve_images_in_sepia,
            },
            preview_last_zoom: 1.0,
            preview_last_ppp: 1.0,
            preview_debounce_at: None,
            preview_page_textures: HashMap::new(),
            page_risk_cache: HashMap::new(),
            preview_page_ready: HashSet::new(),
            preview_page_fingerprints: std::collections::BTreeMap::new(),
            preview_failed_pages: HashSet::new(),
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
            pending_clear_missing: None,
            print_dialog: print_ui::PrintDialogState::from_config(&config.print),
            next_print_job_id: 0,
            duplicates_dialog: duplicates::DuplicatesDialogState::default(),
            reading_lists: Vec::new(),
            custom_tags,
            records: Vec::new(),
            reading_pages: HashMap::new(),
            visible: Vec::new(),
            counts: LibraryCounts::default(),
            active_filter: DocumentFilter::new(),
            active_reading_list: None,
            library_view: LibraryView {
                saved_searches: saved_searches.clone(),
                ingest_paused: config.ingest.paused,
                ui_theme: ui_theme_preference(config.ui.theme),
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
            initial_reconcile_done: false,
            watch_triggered_reconcile: false,
            current_document_id: None,
            auto_read_suppressed: false,
            probing: HashSet::new(),
            thumbnails: HashMap::new(),
            pending_thumbnails: HashSet::new(),
            failed_thumbnails: HashSet::new(),
            last_ui_font: config.ui.font,
            ocr_scheduler: crate::ocr::OcrScheduler::new(&config.ocr),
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
            overlays: OverlaysState::default(),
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
        app.restore_ocr_checkpoints();
        app.sync_ocr_ui_state();
        app.restore_tabs();
        if scan_on_startup && !app.config.ingest.paused {
            app.start_reconcile();
        }
        app
    }
}

impl WofficesApp {
    fn sync_ocr_ui_state(&mut self) {
        let caps = &self.ocr_scheduler.capabilities;
        self.library_view.ocr_available = caps.has_any_engine();
        self.library_view.ocr_jobs = self.ocr_scheduler.ui_jobs();
        let (active_jobs, paused_jobs) = self.ocr_scheduler.queue_counts();
        self.settings.ocr_status = woffices_ui::OcrUiStatus {
            windows_available: caps.windows_available,
            windows_languages: caps.windows_languages.clone(),
            tesseract_path: caps
                .tesseract_path
                .as_ref()
                .map(|p| p.display().to_string()),
            tesseract_languages: caps.tesseract_languages.clone(),
            active_jobs,
            paused_jobs,
        };
    }

    fn restore_ocr_checkpoints(&mut self) {
        let Some(texts) = self.texts.as_ref() else {
            return;
        };
        let Ok(saved_jobs) = texts.list_ocr_jobs() else {
            return;
        };
        for cp in saved_jobs {
            let Some(record) = self.records.iter().find(|r| r.id == cp.document_id) else {
                continue;
            };
            if record.status != DocumentStatus::Ready || record.page_count == 0 {
                continue;
            }
            self.ocr_scheduler.enqueue(
                record.id.clone(),
                PathBuf::from(&record.path),
                record.page_count,
                Some(cp),
                &self.config.ocr,
                true,
            );
        }
    }

    fn enqueue_ocr_doc(&mut self, document_id: &str, start_paused: bool) {
        if !self.ocr_scheduler.capabilities.has_any_engine() {
            self.show_toast(woffices_ui::tr(
                "No hay ningún motor OCR disponible. Revisa Ajustes → Índice.",
                "No OCR engine available. Check Settings → Index.",
            ));
            return;
        }
        let Some(record) = self
            .records
            .iter()
            .find(|r| r.id == document_id && r.status == DocumentStatus::Ready)
            .cloned()
        else {
            return;
        };
        let checkpoint = self
            .texts
            .as_ref()
            .and_then(|t| t.load_ocr_job(document_id).ok().flatten());
        self.ocr_scheduler.enqueue(
            record.id,
            PathBuf::from(record.path),
            record.page_count,
            checkpoint,
            &self.config.ocr,
            start_paused,
        );
        self.sync_ocr_ui_state();
        self.show_toast(woffices_ui::tr(
            "Documento añadido a la cola de OCR.",
            "Document queued for OCR.",
        ));
    }

    fn enqueue_ocr_batch(&mut self, ids: &[String]) {
        if !self.ocr_scheduler.capabilities.has_any_engine() {
            self.show_toast(woffices_ui::tr(
                "No hay ningún motor OCR disponible. Revisa Ajustes → Índice.",
                "No OCR engine available. Check Settings → Index.",
            ));
            return;
        }
        let mut added = 0_usize;
        for id in ids {
            let Some(record) = self
                .records
                .iter()
                .find(|r| &r.id == id && r.status == DocumentStatus::Ready)
                .cloned()
            else {
                continue;
            };
            let checkpoint = self
                .texts
                .as_ref()
                .and_then(|t| t.load_ocr_job(id).ok().flatten());
            self.ocr_scheduler.enqueue(
                record.id,
                PathBuf::from(record.path),
                record.page_count,
                checkpoint,
                &self.config.ocr,
                false,
            );
            added += 1;
        }
        self.sync_ocr_ui_state();
        if added > 0 {
            self.show_toast(if woffices_ui::is_english() {
                format!("{added} document(s) queued for OCR.")
            } else {
                format!("{added} documento(s) añadido(s) a la cola de OCR.")
            });
        }
    }

    fn pause_ocr_doc(&mut self, document_id: &str) {
        let now = crate::clock::now_rfc3339();
        if let Some(cp) = self.ocr_scheduler.pause(document_id, &now)
            && let Some(texts) = self.texts.as_ref()
        {
            let _ = texts.save_ocr_job(&cp);
        }
        self.sync_ocr_ui_state();
    }

    fn resume_ocr_doc(&mut self, document_id: &str) {
        let now = crate::clock::now_rfc3339();
        if let Some(cp) = self.ocr_scheduler.resume(document_id, &now)
            && let Some(texts) = self.texts.as_ref()
        {
            let _ = texts.save_ocr_job(&cp);
        }
        self.sync_ocr_ui_state();
    }

    fn cancel_ocr_doc(&mut self, document_id: &str) {
        self.ocr_scheduler.cancel(document_id);
        if let Some(texts) = self.texts.as_ref() {
            let _ = texts.clear_ocr_job(document_id);
        }
        self.sync_ocr_ui_state();
    }

    fn resume_all_ocr_jobs(&mut self) {
        let ids: Vec<String> = self
            .ocr_scheduler
            .jobs
            .iter()
            .filter(|(_, job)| job.paused)
            .map(|(id, _)| id.clone())
            .collect();
        let now = crate::clock::now_rfc3339();
        for id in ids {
            if let Some(cp) = self.ocr_scheduler.resume(&id, &now)
                && let Some(texts) = self.texts.as_ref()
            {
                let _ = texts.save_ocr_job(&cp);
            }
        }
        self.sync_ocr_ui_state();
    }

    fn clear_all_ocr_jobs(&mut self) {
        let ids = self.ocr_scheduler.clear_all();
        if let Some(texts) = self.texts.as_ref() {
            for id in ids {
                let _ = texts.clear_ocr_job(&id);
            }
        }
        self.sync_ocr_ui_state();
    }

    fn tick_ocr(&mut self, ctx: &egui::Context) {
        let now = crate::clock::now_rfc3339();
        let events = self.ocr_scheduler.poll_worker(&now);
        if !events.is_empty() {
            self.apply_ocr_events(events);
        }
        if self.ocr_scheduler.dispatch_next(&self.requests) {
            self.sync_ocr_ui_state();
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn apply_ocr_events(&mut self, events: Vec<crate::ocr::OcrTickEvent>) {
        let mut need_refresh = false;
        for event in events {
            match event {
                crate::ocr::OcrTickEvent::PageCompleted {
                    record,
                    page,
                    text,
                    words,
                } => {
                    if let Some(texts) = self.texts.as_ref()
                        && let Err(error) =
                            texts.save_ocr_page_with_words(&record, page, &text, &words)
                    {
                        self.library_error =
                            Some(format!("No se pudo guardar el avance de OCR: {error}"));
                    }
                }
                crate::ocr::OcrTickEvent::DocumentCompleted {
                    document_id,
                    engine,
                    language,
                } => {
                    let now = crate::clock::now_rfc3339();
                    let committed = self.texts.as_ref().and_then(|texts| {
                        match texts.commit_ocr_document(&document_id, &engine, &language, &now) {
                            Ok(pair) => Some(pair),
                            Err(error) => {
                                self.library_error =
                                    Some(format!("No se pudo guardar el texto OCR: {error}"));
                                None
                            }
                        }
                    });
                    if let Some((stats, promoted)) = committed {
                        let has_text = stats.pages_with_text > 0;
                        if let Some(catalog) = self.catalog.as_ref()
                            && let Ok(Some(mut record)) = catalog.get_document(&document_id)
                        {
                            record.text_chars = stats.total_chars;
                            record.scanned = stats.scanned;
                            record.text_source = stats.text_source;
                            record.ocr_engine = stats.ocr_engine.clone();
                            record.ocr_lang = stats.ocr_lang.clone();
                            record.updated_at = now;
                            if let Err(error) = catalog.upsert_document(&record) {
                                self.library_error = Some(format!(
                                    "No se pudo actualizar la ficha tras OCR: {error}"
                                ));
                            } else if has_text && let Some(index) = self.search_index.as_ref() {
                                let pages = promoted.iter().map(|(p, t)| (*p, t.as_str()));
                                if let Err(error) = index.index_document(
                                    &record.id,
                                    &record.title,
                                    &record.tags,
                                    pages,
                                    true,
                                ) {
                                    self.library_error =
                                        Some(format!("No se pudo indexar el texto OCR: {error}"));
                                }
                            }
                        }
                        if has_text && self.current_document_id.as_deref() == Some(&document_id) {
                            // Recarga la capa de texto del lector y los bloques del editor al vuelo.
                            self.page_texts.clear();
                            self.cached_text_blocks.clear();
                            self.texts_pending.clear();
                        }
                        self.indexed_docs.insert(document_id);
                        self.show_toast(if !has_text {
                            woffices_ui::tr(
                                "OCR no detectó texto legible en este documento.",
                                "OCR found no readable text in this document.",
                            )
                            .to_owned()
                        } else if woffices_ui::is_english() {
                            format!("OCR complete ({} pages with text).", stats.pages_with_text)
                        } else {
                            format!(
                                "OCR completado ({} páginas con texto).",
                                stats.pages_with_text
                            )
                        });
                        need_refresh = true;
                    }
                }
                crate::ocr::OcrTickEvent::DocumentFailed {
                    document_id,
                    reason,
                } => {
                    let _ = document_id;
                    self.show_toast(if woffices_ui::is_english() {
                        format!("OCR failed: {reason}")
                    } else {
                        format!("OCR falló: {reason}")
                    });
                }
            }
        }
        self.sync_ocr_ui_state();
        if need_refresh {
            self.refresh_library();
        }
    }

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
        self.page_color_samples.clear();
        self.page_texts.clear();
        self.page_objects.clear();
        self.page_objects_pending.clear();
        self.open_note_popup = None;
        self.open_note_draft.clear();
        self.document_annotations.clear();
        self.document_annotations_loading = false;
        self.texts_pending.clear();
        self.selection = None;
        self.object_selection = None;
        self.object_marquee = None;
        if let Some(prev_path) = self.current_path.take() {
            let prev_draft = std::mem::take(&mut self.edit_draft);
            self.edit_drafts.store(&prev_path, prev_draft);
            let prev_history = std::mem::take(&mut self.jump_history);
            self.jump_histories.insert(prev_path, prev_history);
        }
        let target_key = path.to_path_buf();
        self.edit_draft = self.edit_drafts.take(&target_key);
        self.jump_history = self.jump_histories.remove(&target_key).unwrap_or_default();
        self.bookmarks.clear();
        self.edit_text = None;
        self.selected_edit_id = None;
        self.selected_edit_ids.clear();
        self.snap_guides.clear();
        self.edit_marquee = None;
        self.overlay_drag = None;
        self.active_text_box = None;
        self.cached_text_blocks.clear();
        self.hovered_block = None;
        self.live_pdf_fonts_loaded_pages.clear();
        self.live_pdf_fonts.clear();
        self.live_pdf_fonts_rev = self.live_pdf_fonts_rev.wrapping_add(1);
        self.live_font_in_flight = false;
        self.live_font_keys_cache.clear();
        self.live_font_keys_cache_stamp = (u64::MAX, u64::MAX);
        self.active_box_approx_font = None;
        self.edit_image_textures.clear();
        self.edit_img_ids_cache.clear();
        self.reset_edit_preview_state();
        self.edit_page_rects.clear();
        self.pending_image_saves.clear();
        self.pending_image_edits.clear();
        self.pending_image_overlap_confirm = None;
        self.image_context_menu = None;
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
        self.page_risk_cache
            .retain(|(cached_path, _), _| cached_path != path);
        self.current_document_id = self
            .records
            .iter()
            .find(|record| record.path == canonical_path(path))
            .map(|record| record.id.clone());
        self.reading_session
            .reset_for(self.current_document_id.clone());
        self.reload_bookmarks();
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

    /// Guarda `config.toml` y muestra un aviso si falla la escritura en disco.
    pub(in crate::app) fn save_config_or_notify(&mut self) {
        if let Err(error) = crate::config::save(&self.config_file, &self.config) {
            let message = error.to_string();
            self.config_warnings = Some(message.clone());
            self.show_toast(message);
        }
    }

    /// Guarda la lista de pestañas en `config.toml`.
    fn persist_tabs(&mut self) {
        self.config.reader.open_tabs = self.tabs.paths();
        self.config.reader.active_tab = self.tabs.active_index();
        self.save_config_or_notify();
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
        if index >= self.tabs.len() {
            return;
        }
        if index == self.tabs.active_index() {
            if self.screen != Screen::Reader {
                if self.screen == Screen::Settings {
                    self.flush_settings();
                }
                self.screen = Screen::Reader;
            }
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
                    self.jump_histories.remove(path);
                }
                self.persist_tabs();
            }
            return;
        }
        self.save_reading_state();
        if let Some(path) = self.current_path.as_ref() {
            self.edit_drafts.remove(path);
            self.jump_histories.remove(path);
        }
        if self.tabs.close(index).is_none() {
            self.open_generation += 1;
            self.is_loading = false;
            self.screen = Screen::Library;
            self.current_path = None;
            self.current_document_id = None;
            self.jump_history.clear();
            self.bookmarks.clear();
            self.total_pages = 0;
            self.page_views.clear();
            self.page_color_samples.clear();
            self.clear_outline_thumbnails();
            self.page_texts.clear();
            self.page_objects.clear();
            self.page_objects_pending.clear();
            self.open_note_popup = None;
            self.open_note_draft.clear();
            self.document_annotations.clear();
            self.document_annotations_loading = false;
            self.selection = None;
            self.object_selection = None;
            self.object_marquee = None;
            self.edit_draft.clear();
            self.edit_text = None;
            self.selected_edit_id = None;
            self.selected_edit_ids.clear();
            self.snap_guides.clear();
            self.edit_marquee = None;
            self.overlay_drag = None;
            self.active_text_box = None;
            self.cached_text_blocks.clear();
            self.hovered_block = None;
            self.edit_image_textures.clear();
            self.reset_edit_preview_state();
            self.edit_page_rects.clear();
            self.pending_image_edits.clear();
            self.pending_image_overlap_confirm = None;
            self.image_context_menu = None;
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
            if index == self.tabs.active_index()
                && self.current_path.as_deref() != Some(path.as_path())
            {
                let restore = self
                    .tabs
                    .active()
                    .and_then(|tab| tab.position.map(|pos| (pos.page, pos.zoom, pos.scroll)));
                self.load_active(&path, restore);
                return;
            }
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
                merge_custom_tags(&mut counts.tags, &self.custom_tags);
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
                self.reading_lists = catalog.list_collections().unwrap_or_default();
                counts.reading_lists =
                    reading_lists::summarize_reading_lists(&self.reading_lists, &records);
                if let Ok(groups) = catalog.find_duplicate_groups() {
                    counts.duplicate_groups = groups.len();
                    counts.duplicate_docs = groups.iter().map(|g| g.documents.len()).sum();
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
            Ok(mut records) => {
                if let Some(list_id) = self.library_view.reading_list.as_deref()
                    && let Some(list) = self.reading_lists.iter().find(|l| l.id == list_id)
                {
                    reading_lists::order_records_by_list(&mut records, &list.document_ids);
                }
                self.visible = records
                    .iter()
                    .map(|record| to_library_document(record, self.page_for(&record.id)))
                    .collect();
                self.active_filter = query;
                self.active_reading_list = self.library_view.reading_list.clone();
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
        self.config.ui.preserve_images_in_dark = self.settings_model.preserve_images_in_dark;
        self.config.ui.preserve_images_in_sepia = self.settings_model.preserve_images_in_sepia;
        self.config.ui.theme = ui_theme_from_preference(self.settings_model.ui_theme);
        self.config.ui.font = ui_font_from_preference(self.settings_model.ui_font);
        self.config.ui.language = language_from_preference(self.settings_model.language);
        self.config.ui.accent = Accent::from_preset(self.settings_model.accent);
        self.config.ui.density = density_from_preference(self.settings_model.density);
        self.config.ui.start_view = start_view_from_preference(self.settings_model.start_view);
        self.config.reader.default_zoom = zoom_mode(self.settings_model.zoom);
        self.config.library.scan_on_startup = self.settings_model.scan_on_startup;
        self.config.ingest.watch = self.settings_model.watch_folders;
        self.config.ingest.paused = self.settings_model.ingest_paused;
        self.config.ingest.notify_new_pdfs = self.settings_model.notify_new_pdfs;
        self.config.library.rescan_interval_minutes = self.settings_model.rescan_minutes;
        self.config.ui.reduce_motion = self.settings_model.reduce_motion;
        let prev_tess = self.config.ocr.tesseract_path.clone();
        self.config.ocr.engine =
            library_helpers::ocr_engine_from_ui_preference(self.settings_model.ocr_engine);
        self.config.ocr.language = self.settings_model.ocr_language.trim().to_owned();
        let tess_trimmed = self.settings_model.ocr_tesseract_path.trim();
        self.config.ocr.tesseract_path =
            (!tess_trimmed.is_empty()).then(|| PathBuf::from(tess_trimmed));
        self.config.ocr.dpi = woffices_core::clamp_ocr_dpi(self.settings_model.ocr_dpi);
        self.config.ocr.auto_queue_scanned = self.settings_model.ocr_auto_queue;
        self.config.library.roots = roots;
        self.config.library.exclude = exclude;
        if self.config.ocr.tesseract_path != prev_tess {
            self.ocr_scheduler.refresh_capabilities(&self.config.ocr);
            self.sync_ocr_ui_state();
        }

        match crate::config::save(&self.config_file, &self.config) {
            Ok(()) => self.settings.notice = None,
            Err(error) => self.settings.notice = Some(error.to_string()),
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
    const fn preserve_images_for_theme(&self, theme: ReaderTheme) -> bool {
        match theme {
            ReaderTheme::Light => false,
            ReaderTheme::DarkSoft | ReaderTheme::DarkInverted => self.preserve_images_in_dark,
            ReaderTheme::Sepia => self.preserve_images_in_sepia,
        }
    }

    fn apply_config_live(&mut self) {
        let next_theme = self.config.ui.page_theme.reader_theme();
        let next_preserve_dark = self.config.ui.preserve_images_in_dark;
        let next_preserve_sepia = self.config.ui.preserve_images_in_sepia;
        if next_theme != self.page_theme
            || next_preserve_dark != self.preserve_images_in_dark
            || next_preserve_sepia != self.preserve_images_in_sepia
        {
            self.page_theme = next_theme;
            self.preserve_images_in_dark = next_preserve_dark;
            self.preserve_images_in_sepia = next_preserve_sepia;
            self.clear_outline_thumbnails();
            self.invalidate_render_cache();
        }
        let (light, warm_dark) = resolve_ui_surface(self.config.ui.theme);
        woffices_ui::Theme::set_light_mode(light);
        woffices_ui::Theme::set_warm_dark(warm_dark);
        woffices_ui::set_locale(resolve_locale(self.config.ui.language));
        woffices_ui::Theme::set_accent_preset(self.config.ui.accent.accent_preset());
        woffices_ui::Theme::set_compact_density(matches!(self.config.ui.density, Density::Compact));
        woffices_ui::Theme::set_reduce_motion(self.config.ui.reduce_motion);
        self.library_view.ingest_paused = self.config.ingest.paused;
        self.library_view.ui_theme = ui_theme_preference(self.config.ui.theme);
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
        self.open_settings_at(SettingsSection::default());
    }

    pub(super) fn open_settings_at(&mut self, section: SettingsSection) {
        // Si ya está abierta, solo cambia de sección sin pisar lo recién editado.
        if self.screen == Screen::Settings {
            self.settings.section = section;
            return;
        }
        self.settings_model = settings_from_config(&self.config);
        self.settings_applied = self.settings_model.clone();
        self.settings_changed_at = None;
        self.settings.section = section;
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

    fn apply_ui_font(&mut self, ctx: &egui::Context, font: crate::config::UiFont) {
        if font != self.last_ui_font {
            self.last_ui_font = font;
            self.reinstall_fonts_with_live_pdf(ctx);
        }
    }

    pub(in crate::app) fn reinstall_fonts_with_live_pdf(&self, ctx: &egui::Context) {
        let extra: Vec<(String, Vec<u8>)> = self
            .live_pdf_fonts
            .values()
            .map(|entry| (entry.family_key.clone(), entry.ttf_bytes.clone()))
            .collect();
        let mut definitions = crate::fonts::load_for_with_live_pdf_fonts(self.last_ui_font, &extra);
        woffices_ui::icons::install(&mut definitions);
        woffices_ui::Theme::install_fonts(ctx, definitions);
    }

    fn set_ui_theme(&mut self, ctx: &egui::Context, ui_theme: UiTheme) {
        let (light, warm_dark) = resolve_ui_surface(ui_theme);
        woffices_ui::Theme::set_light_mode(light);
        woffices_ui::Theme::set_warm_dark(warm_dark);
        woffices_ui::Theme::apply(ctx);
        // La preferencia sobrevive al cierre, como el resto de ajustes.
        self.config.ui.theme = ui_theme;
        let pref = ui_theme_preference(ui_theme);
        self.settings_model.ui_theme = pref;
        self.settings_applied.ui_theme = pref;
        self.library_view.ui_theme = pref;
        if let Err(error) = crate::config::save(&self.config_file, &self.config) {
            self.library_error = Some(error.to_string());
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
            PaletteAction::Shortcuts => self.overlays.show_shortcuts = true,
            PaletteAction::SetUiTheme(pref) => {
                self.set_ui_theme(ctx, ui_theme_from_preference(pref));
            }
            PaletteAction::SetPageTheme(theme) => {
                self.handle_toolbar_action(ctx, ToolbarAction::ChangeTheme(theme));
            }
            PaletteAction::ToggleFullscreen => self.toggle_fullscreen(ctx),
            PaletteAction::CloseTab => self.close_active_tab(),
            PaletteAction::ExportPage => self.export_page_as_image(self.current_page),
            PaletteAction::ExportTextMarkdown => {
                let id = self.current_document_id.clone();
                let stem = self
                    .current_path
                    .as_ref()
                    .and_then(|p| p.file_stem())
                    .and_then(|s| s.to_str())
                    .unwrap_or("documento")
                    .to_owned();
                self.export_document_text_dialog(id.as_deref(), &stem, false);
            }
            PaletteAction::ExportTextJson => {
                let id = self.current_document_id.clone();
                let stem = self
                    .current_path
                    .as_ref()
                    .and_then(|p| p.file_stem())
                    .and_then(|s| s.to_str())
                    .unwrap_or("documento")
                    .to_owned();
                self.export_document_text_dialog(id.as_deref(), &stem, true);
            }
            PaletteAction::RunOcr => {
                if let Some(id) = self.current_document_id.clone() {
                    self.enqueue_ocr_doc(&id, false);
                } else {
                    self.show_toast(woffices_ui::tr(
                        "Abre o selecciona un documento para ejecutar OCR.",
                        "Open or select a document to run OCR.",
                    ));
                }
            }
            PaletteAction::ExportSearchableOcrPdf => {
                if let Some(id) = self.current_document_id.clone() {
                    self.export_searchable_ocr_pdf(&id);
                } else {
                    self.show_toast(woffices_ui::tr(
                        "Abre un documento con OCR para exportar una copia buscable.",
                        "Open an OCR document to export a searchable copy.",
                    ));
                }
            }
            PaletteAction::ExportAnnotationsMarkdown => self.export_annotations_dialog(false),
            PaletteAction::ExportAnnotationsJson => self.export_annotations_dialog(true),
            PaletteAction::Print => self.open_print_dialog(),
            PaletteAction::ExtractPages => self.open_extract_pages_dialog(),
            PaletteAction::MergePdfs => self.start_merge_pdfs_dialog(),
            PaletteAction::PdfFromImages => self.start_pdf_from_images_dialog(),
            PaletteAction::WatermarkPdf => {
                self.pdf_utility_dialog = Some(editor_ui::signatures::PdfUtilityDialog::Watermark(
                    woffices_pdf_edit::WatermarkOptions::default(),
                ));
            }
            PaletteAction::PageNumbersPdf => {
                self.pdf_utility_dialog =
                    Some(editor_ui::signatures::PdfUtilityDialog::PageNumbers(
                        woffices_pdf_edit::PageNumberOptions::default(),
                    ));
            }
            PaletteAction::CompressPdfImages => {
                self.pdf_utility_dialog =
                    Some(editor_ui::signatures::PdfUtilityDialog::CompressImages { quality: 72 });
            }
            PaletteAction::ResolveDuplicates => {
                self.screen = Screen::Library;
                self.open_duplicates_dialog();
            }
            PaletteAction::ToggleRead => {
                if let Some(id) = self.current_document_id.clone() {
                    self.toggle_read(&id, true);
                }
            }
            PaletteAction::GotoPage(page) => self.goto_page_recorded(page),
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
        if let Err(error) = catalog.save_reading_state(&state) {
            let message = format!("No se pudo guardar el progreso de lectura: {error}");
            self.library_error = Some(message.clone());
            self.show_toast(message);
        }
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

    /// Reubica manualmente un documento faltante conservando etiquetas y progreso.
    fn relocate_missing_document(&mut self, id: &str) {
        let Some(mut record) = self
            .records
            .iter()
            .find(|record| record.id == id && record.status == DocumentStatus::Missing)
            .cloned()
        else {
            return;
        };
        let Some(picked) = rfd::FileDialog::new()
            .set_title(woffices_ui::tr(
                "Reubicar PDF faltante",
                "Relocate missing PDF",
            ))
            .add_filter("PDF", &["pdf"])
            .pick_file()
        else {
            return;
        };
        let canonical = woffices_import::canonical_path(&picked);
        let Some(catalog) = self.catalog.as_ref() else {
            return;
        };
        match catalog.get_document_by_path(&canonical) {
            Ok(Some(existing)) if existing.id != id => {
                self.toast = Some(Toast {
                    text: woffices_ui::tr(
                        "Ese archivo ya está registrado en la biblioteca.",
                        "That file is already registered in the library.",
                    )
                    .to_owned(),
                    since: Instant::now(),
                });
                return;
            }
            Ok(_) => {}
            Err(error) => {
                self.library_error = Some(error.to_string());
                return;
            }
        }
        let candidate = match woffices_import::candidate_from_path(&picked, u64::MAX) {
            Ok(Some(candidate)) => candidate,
            Ok(None) => return,
            Err(error) => {
                self.library_error = Some(error.to_string());
                return;
            }
        };
        let hash_changed = candidate.content_hash != record.content_hash;
        record.path = canonical;
        record.display_path = woffices_core::strip_verbatim_prefix(&picked.to_string_lossy());
        record.size_bytes = candidate.size_bytes;
        record.mtime_unix = candidate.mtime_unix;
        record.content_hash = candidate.content_hash;
        record.status = if hash_changed {
            DocumentStatus::Stale
        } else {
            DocumentStatus::Ready
        };
        if hash_changed {
            record.text_source = woffices_core::TextSource::Native;
            record.ocr_engine = None;
            record.ocr_lang = None;
            record.text_chars = 0;
            record.scanned = false;
        }
        record.failure = None;
        record.updated_at = crate::clock::now_rfc3339();
        if let Err(error) = catalog.upsert_document(&record) {
            self.library_error = Some(error.to_string());
            return;
        }
        if hash_changed {
            self.cancel_ocr_doc(id);
            if let Some(texts) = self.texts.as_ref() {
                let _ = texts.remove_document(id);
            }
            if let Some(index) = self.search_index.as_ref() {
                let _ = index.remove_document(id);
            }
            self.indexed_docs.remove(id);
        }
        self.library_error = None;
        self.refresh_library();
        if hash_changed {
            self.probe_unresolved();
        }
        self.toast = Some(Toast {
            text: if hash_changed {
                woffices_ui::tr(
                    "Archivo reubicado. Se actualizarán sus metadatos y texto.",
                    "File relocated. Metadata and text will be refreshed.",
                )
            } else {
                woffices_ui::tr(
                    "Archivo reubicado y vinculado correctamente.",
                    "File relocated and relinked successfully.",
                )
            }
            .to_owned(),
            since: Instant::now(),
        });
    }

    /// Quita del catálogo los documentos faltantes indicados (sin borrar archivos).
    fn remove_missing_documents(&mut self, ids: &[String]) {
        let missing_ids: Vec<String> = self
            .records
            .iter()
            .filter(|record| {
                record.status == DocumentStatus::Missing
                    && ids.iter().any(|target| target == &record.id)
            })
            .map(|record| record.id.clone())
            .collect();
        if missing_ids.is_empty() {
            return;
        }
        let Some(catalog) = self.catalog.as_ref() else {
            return;
        };
        let removed = match catalog.remove_documents(&missing_ids) {
            Ok(count) => count,
            Err(error) => {
                self.library_error = Some(error.to_string());
                return;
            }
        };
        for id in &missing_ids {
            if let Some(texts) = self.texts.as_ref() {
                let _ = texts.remove_document(id);
            }
            if let Some(index) = self.search_index.as_ref() {
                let _ = index.remove_document(id);
            }
            self.indexed_docs.remove(id);
        }
        self.library_view
            .selection
            .retain(|sel| !missing_ids.iter().any(|id| id == sel));
        self.library_error = None;
        self.refresh_library();
        let text = if removed == 1 {
            woffices_ui::tr(
                "1 referencia faltante quitada de la biblioteca.",
                "1 missing reference removed from library.",
            )
            .to_owned()
        } else if woffices_ui::is_english() {
            format!("{removed} missing references removed from library.")
        } else {
            format!("{removed} referencias faltantes quitadas de la biblioteca.")
        };
        self.toast = Some(Toast {
            text,
            since: Instant::now(),
        });
    }

    fn render_clear_missing_confirm(&mut self, ctx: &egui::Context) {
        let Some(ids) = self.pending_clear_missing.clone() else {
            return;
        };
        let count = ids.len();
        let mut cancel = false;
        let mut confirm = false;
        let close_req = woffices_ui::modal_dialog(
            ctx,
            woffices_ui::ModalConfig {
                id: "clear_missing_confirm",
                title: woffices_ui::tr("Quitar archivos faltantes", "Remove missing files"),
                icon: woffices_ui::icons::WARNING,
                tone: woffices_ui::ModalTone::Danger,
                width: 440.0,
            },
            |ui| {
                woffices_ui::modal_body(ui, |ui| {
                    let headline = if count == 1 {
                        woffices_ui::tr(
                            "¿Quitar 1 archivo faltante de la biblioteca?",
                            "Remove 1 missing file from library?",
                        )
                        .to_owned()
                    } else if woffices_ui::is_english() {
                        format!("Remove {count} missing files from library?")
                    } else {
                        format!("¿Quitar {count} archivos faltantes de la biblioteca?")
                    };
                    ui.add(
                        egui::Label::new(
                            Theme::semibold(headline, 13.5).color(Theme::text_primary()),
                        )
                        .wrap(),
                    );
                    woffices_ui::modal_callout(
                        ui,
                        woffices_ui::ModalTone::Neutral,
                        woffices_ui::icons::INFO,
                        woffices_ui::tr(
                            "Solo se eliminan las referencias del catálogo y sus textos indexados; no se borra ningún archivo del disco. Si una unidad externa está desconectada, espera a reconectarla.",
                            "Only catalog references and indexed text are removed; no files are deleted from disk. If an external drive is unplugged, reconnect it first.",
                        ),
                    );
                });
                woffices_ui::modal_footer(
                    ui,
                    |_| {},
                    |ui| {
                        if woffices_ui::modal_danger_button(
                            ui,
                            woffices_ui::tr("Quitar faltantes", "Remove missing"),
                            true,
                        ) {
                            confirm = true;
                        }
                        if woffices_ui::modal_secondary_button(
                            ui,
                            woffices_ui::tr("Cancelar", "Cancel"),
                        ) {
                            cancel = true;
                        }
                    },
                );
            },
        );
        cancel |= close_req;
        if cancel {
            self.pending_clear_missing = None;
        } else if confirm {
            self.pending_clear_missing = None;
            self.remove_missing_documents(&ids);
        }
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
    fn reindex_document_tags(&mut self, records: &[DocumentRecord]) {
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
        if dirty && let Err(error) = index.commit() {
            let message = format!("No se pudo confirmar cambios en el índice: {error}");
            self.library_error = Some(message.clone());
            self.show_toast(message);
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

    /// Crea una etiqueta persistente desde la barra lateral y la aplica a la selección si la hay.
    fn create_tag(&mut self, raw_tag: &str) {
        let tag = raw_tag.trim();
        if tag.is_empty() {
            return;
        }
        let mut custom_changed = false;
        if !self
            .custom_tags
            .iter()
            .any(|known| known.eq_ignore_ascii_case(tag))
        {
            self.custom_tags.push(tag.to_owned());
            save_custom_tags(&self.data_dir, &self.custom_tags);
            custom_changed = true;
        }
        let selected_ids = self.library_view.selection.clone();
        if !selected_ids.is_empty() {
            self.bulk_add_tag(&selected_ids, tag);
        } else if custom_changed {
            self.refresh_library();
        }
    }

    /// Renombra una etiqueta en todo el catálogo (`RF-ORG-01`), evitando duplicados.
    fn rename_tag(&mut self, old: &str, new_raw: &str) {
        let new_tag = new_raw.trim();
        if new_tag.is_empty() || old == new_tag {
            return;
        }
        let custom_changed = rename_tag_in_vec(&mut self.custom_tags, old, new_tag);
        if custom_changed {
            save_custom_tags(&self.data_dir, &self.custom_tags);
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
        if custom_changed && ids.is_empty() {
            self.refresh_library();
        }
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
        let before = self.custom_tags.len();
        self.custom_tags
            .retain(|tag| !tag.eq_ignore_ascii_case(target));
        let custom_changed = self.custom_tags.len() != before;
        if custom_changed {
            save_custom_tags(&self.data_dir, &self.custom_tags);
        }
        let ids: Vec<String> = self
            .records
            .iter()
            .filter(|record| record.tags.iter().any(|t| t.eq_ignore_ascii_case(target)))
            .map(|record| record.id.clone())
            .collect();
        self.bulk_remove_tag(&ids, target);
        if custom_changed && ids.is_empty() {
            self.refresh_library();
        }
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
        self.save_config_or_notify();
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
            self.watch_triggered_reconcile = true;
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
                    self.invalidate_changed_docs(&summary.changed_ids);
                    self.import_status = Some(summary.message());
                    self.refresh_library();
                    self.probe_unresolved();
                    if self.onboarding.scanning {
                        self.finish_onboarding();
                    }
                }
                Ok(ImportEvent::Reconciled(Ok(summary))) => {
                    self.worker = Worker::Idle;
                    self.invalidate_changed_docs(&summary.changed_ids);
                    self.import_status = Some(summary.message());
                    let allow_notify =
                        self.initial_reconcile_done || self.watch_triggered_reconcile;
                    let should_notify = allow_notify
                        && self.config.ingest.notify_new_pdfs
                        && !summary.added_paths.is_empty();
                    self.initial_reconcile_done = true;
                    self.watch_triggered_reconcile = false;
                    if should_notify {
                        let _ = crate::platform::notify_new_pdfs(&summary.added_paths);
                    }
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

    /// Invalida textos, índice Tantivy y trabajos OCR cuando un PDF cambia en disco.
    fn invalidate_changed_docs(&mut self, ids: &[String]) {
        for id in ids {
            self.cancel_ocr_doc(id);
            if let Some(texts) = self.texts.as_ref() {
                let _ = texts.remove_document(id);
            }
            if let Some(index) = self.search_index.as_ref() {
                let _ = index.remove_document(id);
            }
            self.indexed_docs.remove(id);
        }
    }

    /// Exporta una copia PDF buscable con capa de texto OCR invisible (`3 Tr`) sin tocar el original.
    pub(super) fn export_searchable_ocr_pdf(&mut self, doc_id: &str) {
        let Some(record) = self.records.iter().find(|r| r.id == doc_id).cloned() else {
            return;
        };
        let pages_words = self
            .texts
            .as_ref()
            .and_then(|ts| ts.document_ocr_words(doc_id).ok())
            .unwrap_or_default();
        if pages_words.is_empty() {
            self.show_toast(woffices_ui::tr(
                "Este documento aún no tiene coordenadas OCR. Pulsa «Reprocesar con OCR…».",
                "This document has no OCR word coordinates yet. Click «Re-run OCR…».",
            ));
            return;
        }
        let source = PathBuf::from(&record.path);
        let stem = source
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("documento");
        let suggested = format!("{stem}-ocr.pdf");
        let mut dialog = rfd::FileDialog::new()
            .set_title(woffices_ui::tr(
                "Guardar copia PDF con OCR",
                "Save searchable OCR PDF copy",
            ))
            .set_file_name(&suggested)
            .add_filter("PDF", &["pdf"]);
        if let Some(parent) = source.parent() {
            dialog = dialog.set_directory(parent);
        }
        let Some(target) = dialog.save_file() else {
            return;
        };
        match woffices_pdf_edit::embed_ocr_text_layer(&source, &target, &pages_words) {
            Ok(report) => {
                self.show_toast(if woffices_ui::is_english() {
                    format!(
                        "Searchable OCR copy saved ({} words): {}",
                        report.operations_applied,
                        target.display()
                    )
                } else {
                    format!(
                        "Copia PDF con OCR guardada ({} palabras): {}",
                        report.operations_applied,
                        target.display()
                    )
                });
            }
            Err(error) => {
                self.show_toast(if woffices_ui::is_english() {
                    format!("Could not save OCR copy: {error}")
                } else {
                    format!("No se pudo guardar la copia con OCR: {error}")
                });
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
        if self.overlays.any_open() {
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

    /// Indica si hay una capa, menú contextual o diálogo modal abierto sobre el lector.
    fn reader_modal_open(&self) -> bool {
        self.overlays.any_open()
            || self.context_menu.is_some()
            || self.edit_text.is_some()
            || self.sticky_note_draft.is_some()
            || self.pending_overwrite_confirm
            || self.pending_page_op_dialog.is_some()
            || self.extract_pages_dialog.is_some()
            || self.signature_dialog.open
            || self.pdf_utility_dialog.is_some()
            || self.pending_close_tab.is_some()
            || self.pending_close_app
            || self.pending_redaction_fallback.is_some()
    }

    /// Convierte los eventos de rueda o *touchpad* interceptados en `raw_input_hook`
    /// en impulsos del resorte.
    fn capture_canvas_wheel(&mut self, ctx: &egui::Context, scroll_to: bool) {
        if self.reader_modal_open() {
            // No borrar `smooth_scroll_delta`: la paleta Ctrl+K y los diálogos
            // necesitan la rueda del ratón aunque estén abiertos sobre el lector.
            self.pending_wheel_events.clear();
            return;
        }
        let ctrl = ctx.input(|input| input.modifiers.ctrl || input.modifiers.command);
        let now_secs = ctx.input(|input| input.time);
        let pointer_on_canvas = ctx
            .input(|input| input.pointer.hover_pos())
            .is_some_and(|pos| {
                self.canvas_rect.contains(pos)
                    && !ctx
                        .layer_id_at(pos)
                        .is_some_and(|layer| layer.order != egui::Order::Background)
            });
        if ctrl || pointer_on_canvas {
            // Evita que la rueda sobre el lienzo (o con Ctrl para zoom) también desplace el ScrollArea.
            ctx.input_mut(|input| {
                input.smooth_scroll_delta = Vec2::ZERO;
            });
        }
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

    pub(super) fn current_jump_point(&self) -> JumpPoint {
        JumpPoint {
            page: self.current_page,
            scroll_y: self.scroll_offset.y,
        }
    }

    pub(super) fn record_jump_origin(&mut self) {
        if self.total_pages > 0 {
            self.jump_history.push(self.current_jump_point());
        }
    }

    pub(super) fn goto_page_recorded(&mut self, page: usize) {
        if page >= self.total_pages {
            return;
        }
        if page != self.current_page {
            self.record_jump_origin();
        }
        self.goto_page(page);
    }

    fn jump_to_point(&mut self, target: JumpPoint) {
        if self.total_pages == 0 {
            return;
        }
        let page = target.page.min(self.total_pages - 1);
        self.current_page = page;
        self.page_input = (page + 1).to_string();
        self.ensure_row_layout();
        let fallback_y = self.page_top(page, self.zoom);
        let target_y = if target.scroll_y.is_finite() && target.scroll_y >= 0.0 {
            target.scroll_y
        } else {
            fallback_y
        };
        let clamped = self.clamp_scroll_offset(egui::vec2(self.scroll_offset.x, target_y));
        self.scroll_spring.stop();
        self.desired_scroll_offset = Some(egui::vec2(0.0, clamped.y));
        self.mark_interacted();
    }

    fn history_back(&mut self) {
        let current = self.current_jump_point();
        if let Some(target) = self.jump_history.go_back(current) {
            self.jump_to_point(target);
        }
    }

    fn history_forward(&mut self) {
        let current = self.current_jump_point();
        if let Some(target) = self.jump_history.go_forward(current) {
            self.jump_to_point(target);
        }
    }

    pub(super) fn reload_bookmarks(&mut self) {
        self.bookmarks.clear();
        let (Some(catalog), Some(doc_id)) =
            (self.catalog.as_ref(), self.current_document_id.as_deref())
        else {
            return;
        };
        match catalog.list_bookmarks(doc_id) {
            Ok(list) => self.bookmarks = list,
            Err(error) => {
                self.show_toast(format!("No se pudieron cargar los marcadores: {error}"));
            }
        }
    }

    pub(super) fn current_page_is_bookmarked(&self) -> bool {
        self.bookmarks
            .iter()
            .any(|bm| bm.page as usize == self.current_page)
    }

    fn make_bookmark(&mut self, document_id: String) -> UserBookmark {
        let seq = self.next_bookmark_seq;
        self.next_bookmark_seq = self.next_bookmark_seq.wrapping_add(1);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let label = if woffices_ui::is_english() {
            format!("Page {}", self.current_page + 1)
        } else {
            format!("Página {}", self.current_page + 1)
        };
        UserBookmark {
            id: format!("bm-{stamp}-{seq}"),
            document_id,
            page: u32::try_from(self.current_page).unwrap_or(u32::MAX),
            scroll_y: self.scroll_offset.y.max(0.0),
            label,
            created_at: crate::clock::now_rfc3339(),
        }
    }

    pub(super) fn add_bookmark_on_current_page(&mut self) {
        let (Some(catalog), Some(doc_id)) =
            (self.catalog.clone(), self.current_document_id.clone())
        else {
            self.show_toast(woffices_ui::tr(
                "Importa este PDF a la biblioteca para guardar marcadores.",
                "Import this PDF into the library to save bookmarks.",
            ));
            return;
        };
        let bookmark = self.make_bookmark(doc_id);
        let id = bookmark.id.clone();
        let label = bookmark.label.clone();
        if let Err(error) = catalog.upsert_bookmark(&bookmark) {
            self.show_toast(format!("No se pudo guardar el marcador: {error}"));
            return;
        }
        self.reload_bookmarks();
        self.outline_state.editing_bookmark_id = Some(id);
        self.outline_state.editing_bookmark_draft = label;
        self.outline_state.focus_bookmark_input = true;
        self.sidebar_open = true;
        self.outline_state.tab = OutlineTab::Bookmarks;
    }

    fn toggle_bookmark_on_current_page(&mut self) {
        let (Some(catalog), Some(doc_id)) =
            (self.catalog.clone(), self.current_document_id.clone())
        else {
            self.show_toast(woffices_ui::tr(
                "Importa este PDF a la biblioteca para guardar marcadores.",
                "Import this PDF into the library to save bookmarks.",
            ));
            return;
        };
        let existing_ids: Vec<String> = self
            .bookmarks
            .iter()
            .filter(|bm| bm.page as usize == self.current_page)
            .map(|bm| bm.id.clone())
            .collect();
        if !existing_ids.is_empty() {
            for id in existing_ids {
                if let Err(error) = catalog.delete_bookmark(&id) {
                    self.show_toast(format!("No se pudo quitar el marcador: {error}"));
                    return;
                }
            }
            self.reload_bookmarks();
            self.show_toast(woffices_ui::tr(
                "Marcador quitado de esta página.",
                "Bookmark removed from this page.",
            ));
            return;
        }
        let bookmark = self.make_bookmark(doc_id);
        if let Err(error) = catalog.upsert_bookmark(&bookmark) {
            self.show_toast(format!("No se pudo guardar el marcador: {error}"));
            return;
        }
        self.reload_bookmarks();
        self.show_toast(woffices_ui::tr(
            "Marcador añadido en esta página.",
            "Bookmark added on this page.",
        ));
    }

    pub(super) fn rename_bookmark(&mut self, id: &str, raw_label: &str) {
        let Some(catalog) = self.catalog.clone() else {
            return;
        };
        let Some(mut bm) = self.bookmarks.iter().find(|bm| bm.id == id).cloned() else {
            return;
        };
        let clean = raw_label.trim();
        bm.label = if clean.is_empty() {
            if woffices_ui::is_english() {
                format!("Page {}", bm.page + 1)
            } else {
                format!("Página {}", bm.page + 1)
            }
        } else {
            clean.to_owned()
        };
        if let Err(error) = catalog.upsert_bookmark(&bm) {
            self.show_toast(format!("No se pudo renombrar el marcador: {error}"));
            return;
        }
        self.reload_bookmarks();
    }

    pub(super) fn delete_bookmark_by_id(&mut self, id: &str) {
        let Some(catalog) = self.catalog.clone() else {
            return;
        };
        if let Err(error) = catalog.delete_bookmark(id) {
            self.show_toast(format!("No se pudo eliminar el marcador: {error}"));
            return;
        }
        self.reload_bookmarks();
    }

    pub(super) fn export_annotations_dialog(&mut self, as_json: bool) {
        if self.document_annotations.is_empty() && self.bookmarks.is_empty() {
            self.show_toast(woffices_ui::tr(
                "No hay notas, marcas ni marcadores para exportar.",
                "There are no notes, markups, or bookmarks to export.",
            ));
            return;
        }
        let stem = self
            .current_path
            .as_ref()
            .and_then(|p| p.file_stem())
            .and_then(|s| s.to_str())
            .unwrap_or("documento");
        let (title, author) = self
            .current_document_id
            .as_deref()
            .and_then(|id| self.records.iter().find(|r| r.id == id))
            .map_or_else(
                || (stem.to_owned(), None),
                |r| (r.title.clone(), r.author.clone()),
            );
        let (ext, filter_name, suffix) = if as_json {
            ("json", "JSON", "notas")
        } else {
            ("md", "Markdown", "notas")
        };
        let Some(target) = rfd::FileDialog::new()
            .set_title(if as_json {
                woffices_ui::tr(
                    "Exportar anotaciones y marcadores (JSON)",
                    "Export annotations and bookmarks (JSON)",
                )
            } else {
                woffices_ui::tr(
                    "Exportar anotaciones y marcadores (Markdown)",
                    "Export annotations and bookmarks (Markdown)",
                )
            })
            .set_file_name(format!("{stem} ({suffix}).{ext}"))
            .add_filter(filter_name, &[ext])
            .save_file()
        else {
            return;
        };
        let meta = annotations_export::ExportDocMeta {
            title: &title,
            author: author.as_deref(),
            page_count: self.total_pages,
            exported_at: &crate::clock::now_rfc3339(),
        };
        let mut quotes = HashMap::new();
        for annot in &self.document_annotations {
            if annot.kind == AnnotationKind::Note {
                continue;
            }
            if let Some(page_text) = self.page_texts.get(&annot.page)
                && let Some(quote) =
                    annotations_export::extract_quoted_text(page_text, annot.bounds)
            {
                quotes.insert((annot.page, annot.annot_index), quote);
            }
        }
        let encoded = if as_json {
            match annotations_export::export_annotations_json(
                meta,
                &self.document_annotations,
                &self.bookmarks,
                &quotes,
            ) {
                Ok(text) => text,
                Err(error) => {
                    self.show_toast(format!("No se pudo generar JSON: {error}"));
                    return;
                }
            }
        } else {
            annotations_export::export_annotations_markdown(
                meta,
                &self.document_annotations,
                &self.bookmarks,
                &quotes,
                woffices_ui::is_english(),
            )
        };
        match annotations_export::write_text_atomic(&target, &encoded) {
            Ok(()) => self.show_toast(if woffices_ui::is_english() {
                format!("Exported to {}", target.display())
            } else {
                format!("Exportado en {}", target.display())
            }),
            Err(error) => self.show_toast(format!("No se pudo guardar el archivo: {error}")),
        }
    }

    pub(super) fn export_document_text_dialog(
        &mut self,
        doc_id: Option<&str>,
        stem_fallback: &str,
        as_json: bool,
    ) {
        let mut pages: Vec<(u32, String)> = doc_id
            .and_then(|id| {
                self.texts
                    .as_ref()
                    .and_then(|ts| ts.document_pages(id).ok())
            })
            .unwrap_or_default();
        if pages.is_empty() && doc_id == self.current_document_id.as_deref() {
            let mut loaded: Vec<(usize, String)> = self
                .page_texts
                .iter()
                .filter_map(|(&page, text)| {
                    if text.chars.is_empty() {
                        return None;
                    }
                    let reconstructed = text.text_between(0, text.chars.len() - 1);
                    let trimmed = reconstructed.trim();
                    (!trimmed.is_empty()).then(|| (page, trimmed.to_owned()))
                })
                .collect();
            loaded.sort_by_key(|(page, _)| *page);
            pages = loaded
                .into_iter()
                .map(|(page, text)| (u32::try_from(page).unwrap_or(u32::MAX), text))
                .collect();
        }
        if pages.is_empty() {
            self.show_toast(woffices_ui::tr(
                "Este PDF no tiene texto extraído todavía o es un escaneo.",
                "This PDF has no extracted text yet or is a scan.",
            ));
            return;
        }

        let record = doc_id.and_then(|id| self.records.iter().find(|r| r.id == id));
        let title = record.map_or_else(|| stem_fallback.to_owned(), |r| r.title.clone());
        let author = record.and_then(|r| r.author.clone());
        let page_count = record.map_or_else(
            || {
                if doc_id == self.current_document_id.as_deref() {
                    self.total_pages
                } else {
                    pages.len()
                }
            },
            |r| r.page_count as usize,
        );
        let stem = record
            .and_then(|r| Path::new(&r.path).file_stem().and_then(|s| s.to_str()))
            .unwrap_or(stem_fallback);
        let (ext, filter_name) = if as_json {
            ("json", "JSON")
        } else {
            ("md", "Markdown")
        };
        let Some(target) = rfd::FileDialog::new()
            .set_title(if as_json {
                woffices_ui::tr("Exportar texto completo (JSON)", "Export full text (JSON)")
            } else {
                woffices_ui::tr(
                    "Exportar texto completo (Markdown)",
                    "Export full text (Markdown)",
                )
            })
            .set_file_name(format!("{stem} (texto).{ext}"))
            .add_filter(filter_name, &[ext])
            .save_file()
        else {
            return;
        };

        let meta = annotations_export::ExportDocMeta {
            title: &title,
            author: author.as_deref(),
            page_count,
            exported_at: &crate::clock::now_rfc3339(),
        };
        let encoded = if as_json {
            match annotations_export::export_document_text_json(meta, &pages) {
                Ok(text) => text,
                Err(error) => {
                    self.show_toast(format!("No se pudo generar JSON: {error}"));
                    return;
                }
            }
        } else {
            annotations_export::export_document_text_markdown(
                meta,
                &pages,
                woffices_ui::is_english(),
            )
        };
        match annotations_export::write_text_atomic(&target, &encoded) {
            Ok(()) => self.show_toast(if woffices_ui::is_english() {
                format!("Full text exported to {}", target.display())
            } else {
                format!("Texto completo exportado en {}", target.display())
            }),
            Err(error) => self.show_toast(format!("No se pudo guardar el archivo: {error}")),
        }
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
        // Ruta rápida instantánea para PDFs 100 % OCR: evita escanear PDFium cuando
        // todas las páginas con contenido ya están en `ocr_words`.
        if let Some(doc_id) = self.current_document_id.as_deref()
            && self.records.iter().any(|r| {
                r.id == doc_id && r.text_source == woffices_core::TextSource::Ocr && !r.scanned
            })
            && let Some(texts) = self.texts.as_ref()
            && let Ok(ocr_pages) = texts.document_ocr_words(doc_id)
            && !ocr_pages.is_empty()
            && ocr_pages.len() >= self.total_pages
        {
            let mut hits = Vec::new();
            for (page_u32, words) in ocr_pages {
                let page = usize::try_from(page_u32).unwrap_or(usize::MAX);
                let Some(size) = self.page_sizes.get(page) else {
                    continue;
                };
                hits.extend(woffices_core::find_in_ocr_words(
                    page, &words, size.x, size.y, &query,
                ));
            }
            hits.sort_by(|a, b| {
                a.page
                    .cmp(&b.page)
                    .then_with(|| a.y.total_cmp(&b.y))
                    .then_with(|| a.x.total_cmp(&b.x))
            });
            self.find.searching = false;
            self.find.hits = hits.len();
            self.find.active = 0;
            let start = hits
                .iter()
                .position(|hit| hit.page >= self.current_page)
                .unwrap_or(0);
            self.find_hits = hits;
            if !self.find_hits.is_empty() {
                self.find.active = start;
                self.goto_find_hit(start);
            }
            return;
        }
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
        let top = self.page_top(hit.page, self.zoom);
        let whole = self.total_content_height(self.zoom);
        let max_offset = (whole - self.viewport_height).max(0.0);
        // La coincidencia queda a un tercio de la ventana, no pegada al borde.
        let target = (top + hit.y * self.zoom - self.viewport_height * 0.3).clamp(0.0, max_offset);
        if hit.page != self.current_page
            || (target - self.scroll_offset.y).abs() > self.viewport_height * 0.5
        {
            self.record_jump_origin();
        }
        self.current_page = hit.page;
        self.page_input = (hit.page + 1).to_string();
        self.desired_scroll_offset = Some(egui::vec2(self.scroll_offset.x, target));
        self.mark_interacted();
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
        if self.edit_mode
            && !matches!(
                self.edit_tool,
                EditorTool::Highlight | EditorTool::Underline | EditorTool::StrikeOut
            )
        {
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
        if self.edit_mode
            && !matches!(
                self.edit_tool,
                EditorTool::Highlight | EditorTool::Underline | EditorTool::StrikeOut
            )
        {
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
        selection_rects_for_pages(selection, &self.page_texts)
    }

    /// Cubre visualmente los objetos seleccionados (el original sigue en el PDF).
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
                rotation_deg: 0.0,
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
            // Pequeño margen (1 pt) para compensar redondeos entre PDFium y lopdf.
            let b = object.bounds;
            let padded = PdfRect::new(
                (b.x - 1.0).max(0.0),
                (b.y - 1.0).max(0.0),
                b.width + 2.0,
                b.height + 2.0,
            );
            self.edit_draft.push(EditOperation::RedactRect {
                page: selection.page,
                rect: padded,
            });
        }
        self.object_selection = None;
        let label = if count == 1 {
            woffices_ui::tr(
                "Imagen eliminada (vista previa en tiempo real; guarda para persistir).",
                "Image removed (live preview; save to persist).",
            )
            .to_owned()
        } else if woffices_ui::is_english() {
            format!("{count} images removed (live preview; save to persist).")
        } else {
            format!(
                "{count} imágenes eliminadas (vista previa en tiempo real; guarda para persistir)."
            )
        };
        self.show_toast(&label);
    }

    /// Muestrea el color de fondo real alrededor de `rect` (p. ej. banners oscuros).
    pub(super) fn sample_page_bg_color(&self, page: usize, rect: PdfRect) -> PdfColor {
        let Some((sample_theme, sample)) = self.page_color_samples.get(&page) else {
            return PdfColor::white();
        };
        let Some(size) = self.page_sizes.get(page) else {
            return PdfColor::white();
        };
        let raw = sample.sample_border_color(rect, size.x, size.y);
        if *sample_theme == ReaderTheme::Light {
            return raw;
        }
        let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let orig = woffices_core::approx_unmap_rgb_from_reader_theme(
            [to_u8(raw.r), to_u8(raw.g), to_u8(raw.b)],
            *sample_theme,
        );
        PdfColor::rgba(
            f32::from(orig[0]) / 255.0,
            f32::from(orig[1]) / 255.0,
            f32::from(orig[2]) / 255.0,
            1.0,
        )
    }

    /// Busca si hay una imagen visible bajo `screen` y devuelve su rectángulo en pantalla.
    fn annotation_at_screen(
        &self,
        screen: egui::Pos2,
    ) -> Option<(usize, PageAnnotation, egui::Rect)> {
        if !self.canvas_rect.contains(screen) {
            return None;
        }
        let (page, page_rect) = self
            .edit_page_rects
            .iter()
            .find(|(_, rect)| rect.contains(screen))?;
        let objects = self.page_objects.get(page)?;
        let local = (screen - page_rect.min) / self.zoom.max(0.05);
        let pad = (4.0 / self.zoom.max(0.25)).min(8.0);
        let hit = objects.annotations.iter().rev().find(|annot| {
            annot.kind == AnnotationKind::Note
                && local.x >= annot.bounds.x - pad
                && local.x <= annot.bounds.x + annot.bounds.width + pad
                && local.y >= annot.bounds.y - pad
                && local.y <= annot.bounds.y + annot.bounds.height + pad
        })?;
        let screen_rect = egui::Rect::from_min_size(
            page_rect.min + egui::vec2(hit.bounds.x * self.zoom, hit.bounds.y * self.zoom),
            egui::vec2(hit.bounds.width * self.zoom, hit.bounds.height * self.zoom),
        );
        Some((*page, hit.clone(), screen_rect))
    }

    fn render_saved_note_popup(&mut self, ctx: &egui::Context) {
        let Some((page, annot)) = self.open_note_popup.clone() else {
            return;
        };
        let mut close = false;
        let mut copy_text = false;
        let mut save_edit = false;
        let mut delete_note = false;
        let dirty = self.open_note_draft.trim() != annot.contents.trim()
            && !self.open_note_draft.trim().is_empty();
        let title = if woffices_ui::is_english() {
            format!("Note · Page {}", page + 1)
        } else {
            format!("Nota · Página {}", page + 1)
        };
        let save_label = format!(
            "{} {}",
            woffices_ui::icons::FLOPPY_DISK,
            woffices_ui::tr("Guardar…", "Save…")
        );
        let copy_label = format!(
            "{} {}",
            woffices_ui::icons::CLIPBOARD,
            woffices_ui::tr("Copiar", "Copy")
        );
        let delete_label = format!(
            "{} {}",
            woffices_ui::icons::TRASH,
            woffices_ui::tr("Eliminar…", "Delete…")
        );
        let close_req = woffices_ui::modal_dialog(
            ctx,
            woffices_ui::ModalConfig {
                id: "saved_note_popup",
                title: &title,
                icon: woffices_ui::icons::NOTE,
                tone: woffices_ui::ModalTone::Accent,
                width: 460.0,
            },
            |ui| {
                woffices_ui::modal_body(ui, |ui| {
                    ui.label(
                        egui::RichText::new(woffices_ui::tr(
                            "Guardada en el PDF · puedes copiar, editar o eliminar.",
                            "Saved in the PDF · you can copy, edit, or delete.",
                        ))
                        .size(11.5)
                        .color(Theme::text_muted()),
                    );
                    egui::ScrollArea::vertical()
                        .id_salt("saved_pdf_note_scroll")
                        .max_height(240.0)
                        .show(ui, |ui| {
                            ui.add_sized(
                                [ui.available_width(), 108.0],
                                egui::TextEdit::multiline(&mut self.open_note_draft)
                                    .font(egui::TextStyle::Body)
                                    .margin(egui::Margin::same(10.0)),
                            );
                        });
                });
                woffices_ui::modal_footer(
                    ui,
                    |ui| {
                        if woffices_ui::modal_danger_button(ui, &delete_label, false) {
                            delete_note = true;
                        }
                    },
                    |ui| {
                        if woffices_ui::modal_primary_button_enabled(ui, dirty, &save_label) {
                            save_edit = true;
                        }
                        if woffices_ui::modal_secondary_button(ui, &copy_label) {
                            copy_text = true;
                        }
                        if woffices_ui::modal_secondary_button(
                            ui,
                            woffices_ui::tr("Cerrar", "Close"),
                        ) {
                            close = true;
                        }
                    },
                );
            },
        );
        close |= close_req;
        if copy_text {
            ctx.copy_text(self.open_note_draft.clone());
            self.show_toast(woffices_ui::tr("Nota copiada.", "Note copied."));
        }
        if save_edit {
            let new_text = self.open_note_draft.trim().to_owned();
            self.open_note_popup = None;
            self.open_note_draft.clear();
            let label = if woffices_ui::is_english() {
                format!("Update note on page {}", page + 1)
            } else {
                format!("Actualizar nota de la página {}", page + 1)
            };
            self.prompt_annotation_operation(
                woffices_pdf_edit::AnnotationOperation::UpdateContents {
                    page,
                    annot_index: annot.annot_index,
                    contents: new_text,
                },
                label,
            );
        } else if delete_note {
            self.open_note_popup = None;
            self.open_note_draft.clear();
            let label = if woffices_ui::is_english() {
                format!("Delete note on page {}", page + 1)
            } else {
                format!("Eliminar nota de la página {}", page + 1)
            };
            self.prompt_annotation_operation(
                woffices_pdf_edit::AnnotationOperation::Delete {
                    page,
                    annot_index: annot.annot_index,
                },
                label,
            );
        } else if close {
            self.open_note_popup = None;
            self.open_note_draft.clear();
        }
    }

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
            spans: Vec::new(),
            font_size: d.font_size,
            line_height: d.line_height,
            first_line_indent: d.first_line_indent,
            align: d.align,
            color: d.color,
            family: d.family,
            bold: d.bold,
            italic: d.italic,
            underline: d.underline,
            strikethrough: d.strikethrough,
            script: woffices_core::PdfTextScript::Normal,
            letter_spacing: d.letter_spacing,
            font_hint: None,
            preserve_original_font: false,
            source_font_name: None,
            rotation_deg: 0.0,
        });
        let id = self.edit_draft.push_with_id(op.clone());
        self.selected_edit_id = Some(id);
        self.active_text_box = Some(ActiveTextBox {
            id,
            initial: op,
            created_on_open: true,
            focus_requested: true,
            pending_height_sync: false,
            selected_chars: None,
        });
        self.context_menu = None;
    }

    fn undo_edit(&mut self) {
        if self.edit_draft.undo() {
            self.selected_edit_ids
                .retain(|id| self.edit_draft.find(*id).is_some());
            if self
                .selected_edit_id
                .is_some_and(|id| self.edit_draft.find(id).is_none())
            {
                self.selected_edit_id = self.selected_edit_ids.last().copied();
                self.overlay_drag = None;
                self.snap_guides.clear();
            }
            self.show_toast(woffices_ui::tr(
                "Último cambio deshecho.",
                "Last change undone.",
            ));
        }
    }

    fn redo_edit(&mut self) {
        if self.edit_draft.redo() {
            self.selected_edit_ids
                .retain(|id| self.edit_draft.find(*id).is_some());
            if self
                .selected_edit_id
                .is_some_and(|id| self.edit_draft.find(id).is_none())
            {
                self.selected_edit_id = self.selected_edit_ids.last().copied();
                self.overlay_drag = None;
                self.snap_guides.clear();
            }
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
        let text_font = if draft.font_family.is_monospace() {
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
                        color: Theme::shadow_color(34, 120),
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
                let pill_frame = egui::Frame::none()
                    .fill(Theme::bg_surface())
                    .stroke(egui::Stroke::new(1.0_f32, Theme::border_card()))
                    .rounding(egui::Rounding::same(woffices_ui::theme::RADIUS_PILL))
                    .shadow(egui::Shadow {
                        offset: egui::vec2(0.0, 4.0),
                        blur: 14.0,
                        spread: 0.0,
                        color: Theme::shadow_color(34, 120),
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
                                        woffices_ui::tr("Eliminar", "Remove"),
                                        woffices_ui::tr(
                                            "Elimina definitivamente el texto original al guardar",
                                            "Permanently removes original text when saving",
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
                woffices_ui::theme::paint_top_highlight(
                    ui.painter(),
                    pill_frame.response.rect,
                    woffices_ui::theme::RADIUS_PILL,
                );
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
}

impl WofficesApp {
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
                    if has_selection {
                        ui.separator();
                        if woffices_ui::context_menu_item(
                            ui,
                            woffices_ui::icons::HIGHLIGHTER,
                            woffices_ui::tr("Resaltar", "Highlight"),
                            None,
                            true,
                        ) {
                            self.apply_markup_to_selection(woffices_core::MarkupKind::Highlight);
                            close = true;
                        }
                        if woffices_ui::context_menu_item(
                            ui,
                            woffices_ui::icons::TEXT_UNDERLINE,
                            woffices_ui::tr("Subrayar", "Underline"),
                            None,
                            true,
                        ) {
                            self.apply_markup_to_selection(woffices_core::MarkupKind::Underline);
                            close = true;
                        }
                        if woffices_ui::context_menu_item(
                            ui,
                            woffices_ui::icons::TEXT_STRIKETHROUGH,
                            woffices_ui::tr("Tachar", "Strike out"),
                            None,
                            true,
                        ) {
                            self.apply_markup_to_selection(woffices_core::MarkupKind::StrikeOut);
                            close = true;
                        }
                    } else if has_object_selection {
                        ui.separator();
                        if has_image_selection
                            && woffices_ui::context_menu_item_tipped(
                                ui,
                                woffices_ui::icons::CORNERS_OUT,
                                woffices_ui::tr(
                                    "Mover / redimensionar imagen",
                                    "Move / resize image",
                                ),
                                None,
                                true,
                                Some(woffices_ui::tr(
                                    "Convierte la imagen en editable (extrae píxeles y elimina el área original al guardar).",
                                    "Makes the image editable (extracts pixels and removes the original area on save).",
                                )),
                            )
                            && let Some(img) = self.object_selection.as_ref().and_then(|sel| {
                                sel.objects
                                    .iter()
                                    .find(|o| o.kind == woffices_core::PageObjectKind::Image)
                                    .map(|o| (sel.page, o.index, o.bounds))
                            })
                        {
                            self.begin_edit_existing_image(img.0, img.1, img.2);
                            close = true;
                        }
                        if has_image_selection
                            && woffices_ui::context_menu_item(
                                ui,
                                woffices_ui::icons::IMAGE,
                                woffices_ui::tr(
                                    "Extraer imagen seleccionada...",
                                    "Extract selected image...",
                                ),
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
                            woffices_ui::tr(
                                "Exportar selección como imagen...",
                                "Export selection as image...",
                            ),
                            None,
                            true,
                        ) {
                            self.export_selected_object_as_image();
                            close = true;
                        }
                        if has_image_selection
                            && woffices_ui::context_menu_item_tipped(
                                ui,
                                woffices_ui::icons::ERASER,
                                woffices_ui::tr("Eliminar definitivamente", "Remove permanently"),
                                None,
                                true,
                                Some(woffices_ui::tr(
                                    "Borra la imagen del archivo al guardar la copia.",
                                    "Removes the image from the file when saving a copy.",
                                )),
                            )
                        {
                            self.redact_selected_objects();
                            self.edit_mode = true;
                            close = true;
                        }
                        if woffices_ui::context_menu_item_tipped(
                            ui,
                            woffices_ui::icons::SQUARES_FOUR,
                            woffices_ui::tr("Tapar (solo visual)", "Cover (visual only)"),
                            None,
                            true,
                            Some(woffices_ui::tr(
                                "Cubre el objeto con un recuadro blanco; el original sigue dentro del PDF.",
                                "Covers the object with a white box; original stays inside the PDF.",
                            )),
                        ) {
                            self.cover_selected_objects();
                            self.edit_mode = true;
                            close = true;
                        }
                    } else {
                        ui.separator();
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
        let opacity = if Theme::reduce_motion() {
            1.0
        } else {
            let fade_in = (elapsed.as_secs_f32() / 0.14).clamp(0.0, 1.0);
            let remaining = (duration - elapsed).as_secs_f32();
            let fade_out = (remaining / 0.35).clamp(0.0, 1.0);
            fade_in.min(fade_out)
        };

        egui::Area::new(egui::Id::new("reader_toast"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -72.0))
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_opacity(opacity);
                ui.set_max_width(max_w);
                let frame = egui::Frame::none()
                    .fill(Theme::bg_card())
                    .stroke(egui::Stroke::new(1.0_f32, Theme::border_card()))
                    .rounding(egui::Rounding::same(woffices_ui::theme::RADIUS_CARD))
                    .shadow(egui::Shadow {
                        offset: egui::vec2(0.0, 8.0),
                        blur: 22.0,
                        spread: 0.0,
                        color: Theme::shadow_color(34, 135),
                    })
                    .inner_margin(egui::Margin::symmetric(14.0, 9.0))
                    .show(ui, |ui| {
                        ui.set_max_width((max_w - 28.0).max(180.0));
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.label(
                                egui::RichText::new(woffices_ui::icons::INFO)
                                    .size(13.5)
                                    .color(Theme::accent_text()),
                            );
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
                woffices_ui::theme::paint_top_highlight(
                    ui.painter(),
                    frame.response.rect,
                    woffices_ui::theme::RADIUS_CARD,
                );
            });

        if !Theme::reduce_motion()
            && (elapsed.as_secs_f32() < 0.16 || (duration - elapsed).as_secs_f32() < 0.37)
        {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(duration - elapsed);
        }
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
        let max_cached: usize = self.total_pages.clamp(128, 384);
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

        if self.outline_thumbnails.len() > max_cached {
            let center = (from + to) / 2;
            let mut keys: Vec<usize> = self.outline_thumbnails.keys().copied().collect();
            keys.sort_by_key(|page| std::cmp::Reverse(page.abs_diff(center)));
            for page in keys {
                if self.outline_thumbnails.len() <= max_cached {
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
                preserve_images: self.preserve_images_for_theme(self.page_theme),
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
        let pixel_budget = adaptive_cache_pixel_budget(
            self.pixels_per_point,
            self.viewport_width,
            self.viewport_height,
        );
        for page in plan_evictions(
            &views,
            from..=to,
            first..=last,
            pixel_budget,
            MIN_CACHED_PAGES,
        ) {
            self.page_views.remove(&page);
            self.page_color_samples.remove(&page);
        }

        // Si las visibles ya llenan el presupuesto, las vecinas no se piden:
        // solo servirían para subirse y volver a expulsarse una y otra vez.
        let visible_pixels: usize = self
            .page_views
            .iter()
            .filter(|entry| (first..=last).contains(entry.0))
            .map(|(_, view)| Self::view_pixels(view))
            .sum();
        let prefetch_allowed = visible_pixels <= pixel_budget;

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
                preserve_images: self.preserve_images_for_theme(self.page_theme),
                quality,
                generation,
            });
            self.pending.insert(page, quality);
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.overlays.any_open() {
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
        let mut open_print = false;
        let mut history_back = false;
        let mut history_forward = false;
        let mut toggle_bookmark = false;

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
            if input.modifiers.ctrl && input.key_pressed(egui::Key::P) && !editing_text {
                open_print = true;
            }
            if input.modifiers.ctrl
                && !input.modifiers.shift
                && !input.modifiers.alt
                && input.key_pressed(egui::Key::B)
                && !editing_text
            {
                toggle_bookmark = true;
            }
            if input.modifiers.alt && input.key_pressed(egui::Key::ArrowLeft) {
                history_back = true;
            }
            if input.modifiers.alt && input.key_pressed(egui::Key::ArrowRight) {
                history_forward = true;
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

            if !input.modifiers.alt
                && (input.key_pressed(egui::Key::ArrowRight)
                    || input.key_pressed(egui::Key::PageDown))
                && self.current_page + 1 < self.total_pages
            {
                let page = self.current_page + 1;
                self.goto_page(page);
            }
            if !input.modifiers.alt
                && (input.key_pressed(egui::Key::ArrowLeft) || input.key_pressed(egui::Key::PageUp))
                && self.current_page > 0
            {
                let page = self.current_page - 1;
                self.goto_page(page);
            }
            if input.key_pressed(egui::Key::Home) && self.current_page > 0 {
                self.goto_page_recorded(0);
            }
            if input.key_pressed(egui::Key::End) && self.current_page + 1 < self.total_pages {
                let page = self.total_pages - 1;
                self.goto_page_recorded(page);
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
        if open_print {
            self.open_print_dialog();
        }
        if history_back {
            self.history_back();
        } else if history_forward {
            self.history_forward();
        }
        if toggle_bookmark {
            self.toggle_bookmark_on_current_page();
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
            ToolbarAction::HistoryBack => self.history_back(),
            ToolbarAction::HistoryForward => self.history_forward(),
            ToolbarAction::ToggleBookmark => self.toggle_bookmark_on_current_page(),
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
            ToolbarAction::FirstPage => self.goto_page_recorded(0),
            ToolbarAction::LastPage => {
                if self.total_pages > 0 {
                    self.goto_page_recorded(self.total_pages - 1);
                }
            }
            ToolbarAction::SetPage(page) => self.goto_page_recorded(page),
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
                self.save_config_or_notify();
                self.clear_outline_thumbnails();
                self.invalidate_render_cache();
            }
            ToolbarAction::TogglePreserveImages => {
                if matches!(self.page_theme, ReaderTheme::Sepia) {
                    let next = !self.preserve_images_in_sepia;
                    self.preserve_images_in_sepia = next;
                    self.config.ui.preserve_images_in_sepia = next;
                    self.settings_model.preserve_images_in_sepia = next;
                    self.settings_applied.preserve_images_in_sepia = next;
                } else {
                    let next = !self.preserve_images_in_dark;
                    self.preserve_images_in_dark = next;
                    self.config.ui.preserve_images_in_dark = next;
                    self.settings_model.preserve_images_in_dark = next;
                    self.settings_applied.preserve_images_in_dark = next;
                }
                self.save_config_or_notify();
                self.clear_outline_thumbnails();
                self.invalidate_render_cache();
            }
            ToolbarAction::ToggleFullscreen => self.toggle_fullscreen(ctx),
            ToolbarAction::ToggleTwoPage => self.toggle_two_page(),
            ToolbarAction::ExportPage => self.export_page_as_image(self.current_page),
            ToolbarAction::Print => self.open_print_dialog(),
            ToolbarAction::ToggleEditMode => {
                self.edit_mode = !self.edit_mode;
                if !self.edit_mode {
                    self.edit_tool = EditorTool::Select;
                }
            }
        }
    }
}

impl eframe::App for WofficesApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if self.screen != Screen::Reader || self.total_pages == 0 || self.reader_modal_open() {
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
            self.commit_active_text_box();
            let has_unsaved = self.saving_edit_copy
                || self.edit_draft.is_dirty()
                || self.edit_drafts.dirty_count() > 0;
            if has_unsaved && !self.allow_close_app {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.pending_close_app = true;
                ctx.request_repaint();
            } else {
                self.shutting_down = true;
                self.watcher = None;
                self.watch_rx = None;
                self.flush_settings();
                self.save_reading_state();
                self.remember_position();
                self.persist_tabs();
            }
        }
        // Solo relee `AppsUseLightTheme` al recuperar el foco cuando la app sigue al SO.
        let focused = ctx.input(|input| input.viewport().focused.unwrap_or(true));
        if focused && !self.was_focused && self.config.ui.theme == UiTheme::System {
            let system_light = crate::platform::system_prefers_light_theme();
            if system_light != woffices_ui::Theme::is_light_mode()
                || woffices_ui::Theme::is_warm_dark()
            {
                woffices_ui::Theme::set_light_mode(system_light);
                woffices_ui::Theme::set_warm_dark(false);
                woffices_ui::Theme::apply(ctx);
            }
        }
        self.was_focused = focused;

        self.drain_instance_commands(ctx);
        self.drain_responses(ctx);
        self.tick_ocr(ctx);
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
        let panel = woffices_ui::theme::floating_panel_frame(egui::Margin::symmetric(32.0, 28.0))
            .show(ui, |ui| {
                ui.set_max_width(440.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new(woffices_ui::icons::WARNING)
                            .size(26.0)
                            .color(Theme::danger()),
                    );
                    ui.add_space(10.0);
                    ui.label(
                        Theme::display_bold(
                            woffices_ui::tr(
                                "No se pudo abrir el documento",
                                "Could not open document",
                            ),
                            20.0,
                        )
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
                        &format!(
                            "{}  {}",
                            woffices_ui::icons::ARROW_LEFT,
                            woffices_ui::tr("Volver a la biblioteca", "Back to library")
                        ),
                    ) {
                        back = true;
                    }
                });
            });
        woffices_ui::theme::paint_top_highlight(
            ui.painter(),
            panel.response.rect,
            woffices_ui::theme::RADIUS_PANEL,
        );
    });
    back
}

#[cfg(test)]
mod tests;
