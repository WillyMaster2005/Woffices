mod annotations_export;
mod bookmarks_export;
mod duplicates;
mod editor_ui;
mod export;
mod folder_tree;
mod library_actions;
mod library_helpers;
mod ocr_ui;
mod print_ui;
mod quick_look;
mod reader_find;
mod reader_layout;
mod reader_overlays;
mod reader_render;
mod reader_selection;
mod reading_lists;
mod reading_state;
mod responses;
mod screens;
mod sessions;
mod settings_nav;
mod shortcuts;
mod split;
mod tabs_io;
mod thumbnails;
mod tiles;
mod watcher;

use library_helpers::{
    ImportEvent, Worker, backup_default_filename, language_from_preference, load_custom_tags,
    load_saved_searches, load_search_history, open_catalog, page_export_filename, resolve_locale,
    resolve_ui_surface, settings_from_config, suggested_folders, ui_font_from_preference,
    ui_theme_from_preference, ui_theme_preference,
};
pub(crate) use library_helpers::{ImportSummary, import_into};

use std::collections::{BTreeMap, HashSet, VecDeque};

use rustc_hash::FxHashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use eframe::egui::{self, Vec2};
use woffices_core::{
    AnnotationKind, DocumentFilter, DocumentId, DocumentScope, DocumentStatus, EditDraft,
    EditOperation, EditableTextBlock, OutlineItem, PageAnnotation, PageObjects, PageText, PdfColor,
    PdfFontFamily, PdfRect, PdfTextAlign, RasterImage, ReaderTheme, RenderQuality, TextBoxEdit,
    TextHit, TextSelection, UserBookmark, group_page_text_blocks,
};
use woffices_import::{
    FolderWatcher, ImportAction, KnownDocument, ReconcileAction, ScanOptions, canonical_path,
    document_id_for_hash, plan_import, plan_reconcile, scan_pdf_files_with_known,
};
use woffices_pdf::{RenderRequest, RenderResponse, spawn_render_worker_process};
use woffices_search::{IsFilter, ParsedQuery, SearchIndex};
use woffices_store::{
    CatalogStore, DocumentRecord, ReadingStateRecord, StoreError, TextStore, decode_backup_json,
    encode_backup_json,
};

use crate::config::{Config, Density, Language, LoadedConfig, StartView, UiTheme, ZoomMode};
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
use crate::stats::ReadingSession;
use crate::tabs::{JumpHistory, Tabs};
use woffices_ui::messages;
use woffices_ui::reader::{
    CanvasOutput, FIND_INPUT_ID, FindAction, FindState, OutlineAction, OutlineState, PAGE_INPUT_ID,
    PageBand, PageView, ReaderDocMeta, RecentTabItem, RowLayout, ScrollSpring, TabView,
    edit_operation_screen_rect, render_canvas, render_find_bar, render_outline_panel,
    render_reader_hud, render_toolbar,
};
use woffices_ui::{
    DensityPreference, LanguagePreference, LibraryAction, LibraryCounts, LibraryDocument,
    LibraryView, OnboardingAction, OnboardingFolder, OnboardingState, OnboardingStep,
    PALETTE_INPUT_ID, PaletteContext, PaletteState, SEARCH_INPUT_ID, SearchAction,
    SearchResultItem, SearchView, SettingsAction, SettingsModel, SettingsSection, SettingsState,
    StartViewPreference, Theme, UiThemePreference, ZoomPreference, record_search_history,
    render_library_indexed, render_licenses_dialog, render_onboarding, render_search,
    render_settings, render_shortcuts_dialog,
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
#[derive(Clone, Copy)]
struct BookTurnAnim {
    started_at: Instant,
    direction: i8,
}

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
    study_sessions: woffices_ui::StudySessionsState,
}

impl OverlaysState {
    const fn any_open(&self) -> bool {
        self.palette.open || self.show_shortcuts || self.show_licenses || self.study_sessions.open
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
    /// Contexto de `egui` compartido con el hilo puente para despertar la UI al
    /// instante cuando llega cualquier respuesta de `--pdf-worker` (sin polling).
    repaint_ctx: Arc<std::sync::OnceLock<egui::Context>>,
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
    jump_histories: FxHashMap<PathBuf, JumpHistory>,
    /// Marcadores personales del documento abierto.
    bookmarks: Vec<UserBookmark>,
    /// Secuencia interna para generar identificadores únicos de marcador.
    next_bookmark_seq: u64,
    current_page: usize,
    total_pages: usize,
    page_sizes: Vec<Vec2>,
    /// Tamaños originales sin rotación temporal de vista.
    base_page_sizes: Vec<Vec2>,
    /// Rotación temporal de lectura en pasos horarios de 90° (`0..=3`), nunca se guarda en el PDF.
    view_rotation_steps: u8,
    outline: Vec<OutlineItem>,
    outline_state: OutlineState,
    /// Miniaturas de páginas del panel de índice, por página.
    outline_thumbnails: FxHashMap<usize, egui::TextureHandle>,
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
    page_views: FxHashMap<usize, PageView>,
    /// Caché LRU de *tiles* 1:1 para zoom alto (`200%–400%`) y pósters grandes.
    tile_cache: tiles::TileCache,
    /// Muestras reducidas RGB por página junto con el tema con el que se renderizaron.
    page_color_samples: FxHashMap<usize, (ReaderTheme, PageColorSample)>,
    /// Capa de texto por página, para seleccionar y copiar.
    page_texts: FxHashMap<usize, PageText>,
    /// Objetos visibles por pagina (imagenes, trazados, XObjects).
    page_objects: FxHashMap<usize, PageObjects>,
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
    cached_text_blocks: FxHashMap<usize, Vec<EditableTextBlock>>,
    /// Bloque punteado actualmente bajo el puntero.
    hovered_block: Option<(usize, PdfRect)>,
    /// Páginas ya inspeccionadas para extraer fuentes TrueType (`FontFile2`).
    live_pdf_fonts_loaded_pages: HashSet<usize>,
    /// Fuentes TrueType extraídas del PDF actual, indexadas por `pdf_name` en minúsculas.
    live_pdf_fonts: FxHashMap<String, editor_ui::LivePdfFont>,
    /// Revisión de `live_pdf_fonts` para invalidar la caché por frame.
    live_pdf_fonts_rev: u64,
    /// Canal de resultados de extracción asíncrona de fuentes TrueType del PDF.
    live_font_sender: Sender<editor_ui::LiveFontEvent>,
    live_font_receiver: Receiver<editor_ui::LiveFontEvent>,
    live_font_in_flight: bool,
    /// Caché de familias vivas por `op_id` para evitar asignar un `HashMap` cada frame.
    live_font_keys_cache: FxHashMap<u64, String>,
    live_font_keys_cache_stamp: (u64, u64),
    /// Caché de `TextureId` por `op_id` para evitar reconstruirla cada frame.
    edit_img_ids_cache: FxHashMap<u64, egui::TextureId>,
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
    edit_image_textures: FxHashMap<u64, egui::TextureHandle>,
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
    preview_page_textures: FxHashMap<usize, egui::TextureHandle>,
    page_risk_cache: FxHashMap<(PathBuf, usize), woffices_pdf_edit::EditRisks>,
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
    pending: FxHashMap<usize, RenderQuality>,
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
    /// Animador de desplazamiento con resorte críticamente amortiguado (lienzo 2D).
    scroll_spring: ScrollSpring,
    /// Estado de la vista dividida (panel derecho y worker PDFium secundario perezoso).
    split: split::SplitPaneState,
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
    /// Momento de inicio del fotograma actual (`update()`), para calibrar
    /// `request_repaint_after` sin pasarse del siguiente vblank.
    update_started_at: Instant,
    trace_prev_start: Option<Instant>,
    reading_session: ReadingSession,
    last_stats_flush: Instant,
    fullscreen: bool,
    saved_window: Option<SavedWindowState>,
    last_fullscreen_toggle: Option<Instant>,
    presentation_mode: bool,
    presentation_started_fullscreen: bool,
    presentation_fit: woffices_ui::PresentationFit,
    presentation_scroll_y: f32,
    /// Última diapositiva completa mostrada en `F5`, para evitar parpadeos al saltar rápido.
    presentation_last_page: Option<usize>,
    last_presentation_wheel: Option<Instant>,
    book_mode: bool,
    book_standalone_cover: bool,
    book_fit: woffices_ui::BookFit,
    book_zoom_mult: f32,
    book_scroll_y: f32,
    book_max_scroll_y: f32,
    book_turn: Option<BookTurnAnim>,
    last_book_wheel: Option<Instant>,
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
    reading_pages: FxHashMap<String, u32>,
    /// Marca si el catálogo cambió mientras el lector estaba abierto y requiere refresco al volver.
    library_dirty: bool,
    /// Índices en `all_documents` que muestra la biblioteca, filtrados y ordenados.
    visible_indices: Vec<usize>,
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
    /// Miniaturas ya subidas a GPU para documentos sin hash `BLAKE3`.
    thumbnails: FxHashMap<String, egui::TextureHandle>,
    /// Miniaturas compartidas en GPU indexadas por `content_hash` en minúsculas.
    hash_thumbnails: FxHashMap<String, egui::TextureHandle>,
    /// Índice inverso `hash_key -> document_ids` para evicción `O(copias)`.
    hash_thumbnail_docs: FxHashMap<String, Vec<String>>,
    /// Mapa cacheado `document_id -> TextureId` para evitar clones por fotograma.
    thumbnail_ids: FxHashMap<String, egui::TextureId>,
    /// Hash `BLAKE3` correspondiente a cada miniatura cargada en GPU.
    thumbnail_hashes: FxHashMap<String, String>,
    /// Índice LRU `O(log N)` compartido entre miniaturas por hash y por documento.
    thumbnail_lru: thumbnails::ThumbLru,
    /// Contador monótono para ordenar la evicción LRU de miniaturas en GPU.
    thumb_tick: u64,
    /// Miniaturas actualmente buscándose en la caché de disco.
    pending_disk_thumbnails: HashSet<String>,
    /// Documentos cuya portada no estaba en disco y esperan turno en PDFium.
    missed_disk_thumbnails: HashSet<String>,
    /// Miniaturas actualmente en cola o renderizándose en PDFium.
    pending_thumbnails: HashSet<String>,
    /// Hash `BLAKE3` asociado a cada miniatura en vuelo hacia PDFium.
    pending_thumbnail_hashes: FxHashMap<String, String>,
    /// Documentos cuya miniatura falló para no reintentar en bucle.
    failed_thumbnails: HashSet<String>,
    /// Hilo de caché persistente en disco para portadas de biblioteca.
    thumb_cache: Option<crate::thumb_cache::ThumbCacheWorker>,
    /// `true` cuando ya se ejecutó la poda de huérfanos tras la reconciliación inicial.
    thumb_cache_pruned: bool,
    /// Configuración efectiva; la pantalla de Ajustes la edita y guarda.
    config: Config,
    config_file: PathBuf,
    data_dir: PathBuf,
    /// Biblioteca completa, sin filtrar: la usa la paleta de comandos.
    all_documents: Vec<LibraryDocument>,
    /// Versión del catálogo que se incrementa en cada `refresh_library()`.
    catalog_version: u64,
    /// Mapa `ruta_en_minúsculas -> índice` en `all_documents` para búsquedas `O(1)`.
    doc_index_by_path: FxHashMap<String, usize>,
    /// Mapa `id -> índice` en `all_documents` para construir `visible_indices` sin clonar.
    all_doc_index_by_id: FxHashMap<String, usize>,
    /// Caché `(título, ruta)` reutilizado por la barra superior y la paleta.
    tab_entries_cache: Vec<(String, String)>,
    /// Clave `(catalog_version, tabs.version())` con la que se construyó `tab_entries_cache`.
    tab_entries_cache_key: Option<(u64, u64)>,
    /// Índices en `all_documents` de las 4 sugerencias mostradas en Búsqueda.
    search_suggestions: Vec<usize>,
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
    /// Página solicitada explícitamente por un enlace `woffices-docs://` (base 0).
    /// Prevalece sobre `restore_position` al llegar `Opened`.
    pending_link_page: Option<usize>,
    /// La ventana se está cerrando: no se lanzan tareas nuevas.
    shutting_down: bool,
    /// Barra de búsqueda dentro del documento.
    find: FindState,
    /// Consulta enviada al worker; si el texto difiere, se pide otra búsqueda.
    find_requested: Option<String>,
    /// Coincidencias del documento abierto, en orden de página.
    find_hits: Vec<TextHit>,
    /// Vista rápida flotante (*Quick Look*) abierta sobre la biblioteca (`Espacio`).
    quick_look: Option<quick_look::QuickLookState>,
    /// Sesiones de estudio persistidas en `<data_dir>/study-sessions.json`.
    study_sessions: Vec<sessions::StudySession>,
    /// Versión incrementada en cada escritura de `study_sessions` para invalidar la paleta.
    study_sessions_version: u64,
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
        let repaint_ctx: Arc<std::sync::OnceLock<egui::Context>> =
            Arc::new(std::sync::OnceLock::new());
        let worker_resp_tx = {
            let (raw_resp_tx, raw_resp_rx) = channel();
            let wakeup_ctx = Arc::clone(&repaint_ctx);
            let relay_tx = response_sender.clone();
            match std::thread::Builder::new()
                .name("pdf-resp-wakeup".to_owned())
                .spawn(move || {
                    while let Ok(resp) = raw_resp_rx.recv() {
                        if relay_tx.send(resp).is_err() {
                            break;
                        }
                        if let Some(ctx) = wakeup_ctx.get() {
                            ctx.request_repaint();
                        }
                    }
                }) {
                Ok(_) => raw_resp_tx,
                Err(_) => response_sender,
            }
        };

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
                    worker_resp_tx,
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
            repaint_ctx,
            current_generation,
            visible_range,
            init_error,
            error_message: None,
            current_path: None,
            tabs: Tabs::default(),
            jump_history: JumpHistory::default(),
            jump_histories: FxHashMap::default(),
            bookmarks: Vec::new(),
            next_bookmark_seq: 1,
            current_page: 0,
            total_pages: 0,
            page_sizes: Vec::new(),
            base_page_sizes: Vec::new(),
            view_rotation_steps: 0,
            outline: Vec::new(),
            outline_state: OutlineState::default(),
            outline_thumbnails: FxHashMap::default(),
            outline_thumbnails_pending: HashSet::new(),
            outline_thumbnails_failed: HashSet::new(),
            zoom: 1.0,
            page_theme,
            preserve_images_in_dark: config.ui.preserve_images_in_dark,
            preserve_images_in_sepia: config.ui.preserve_images_in_sepia,
            sidebar_open: false,
            show_minimap: false,
            two_page: false,
            page_views: FxHashMap::default(),
            tile_cache: tiles::TileCache::default(),
            page_color_samples: FxHashMap::default(),
            page_texts: FxHashMap::default(),
            page_objects: FxHashMap::default(),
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
            show_content_borders: false,
            cached_text_blocks: FxHashMap::default(),
            hovered_block: None,
            live_pdf_fonts_loaded_pages: HashSet::new(),
            live_pdf_fonts: FxHashMap::default(),
            live_pdf_fonts_rev: 0,
            live_font_sender,
            live_font_receiver,
            live_font_in_flight: false,
            live_font_keys_cache: FxHashMap::default(),
            live_font_keys_cache_stamp: (u64::MAX, u64::MAX),
            edit_img_ids_cache: FxHashMap::default(),
            active_box_approx_font: None,
            text_box_defaults: TextBoxDefaults::default(),
            highlight_color: HIGHLIGHT_PRESETS[0].0,
            editor_popup_blocking_canvas: false,
            format_painter_style: None,
            text_box_context_menu: None,
            edit_image_textures: FxHashMap::default(),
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
            preview_page_textures: FxHashMap::default(),
            page_risk_cache: FxHashMap::default(),
            preview_page_ready: HashSet::new(),
            preview_page_fingerprints: std::collections::BTreeMap::new(),
            preview_failed_pages: HashSet::new(),
            edit_page_rects: Vec::new(),
            pending_copy: None,
            text_queue: VecDeque::new(),
            context_menu: None,
            toast: None,
            pending: FxHashMap::default(),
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
            split: split::SplitPaneState::default(),
            wheel_scroll_lines: crate::platform::wheel_scroll_lines(),
            pending_wheel_events: Vec::new(),
            row_layout: RowLayout::default(),
            zoom_settle_deadline: None,
            last_interaction: Instant::now(),
            update_started_at: Instant::now(),
            trace_prev_start: None,
            reading_session: ReadingSession::default(),
            last_stats_flush: Instant::now(),
            fullscreen: false,
            saved_window: None,
            last_fullscreen_toggle: None,
            presentation_mode: false,
            presentation_started_fullscreen: false,
            presentation_fit: woffices_ui::PresentationFit::Page,
            presentation_scroll_y: 0.0,
            presentation_last_page: None,
            last_presentation_wheel: None,
            book_mode: false,
            book_standalone_cover: true,
            book_fit: woffices_ui::BookFit::Spread,
            book_zoom_mult: 1.0,
            book_scroll_y: 0.0,
            book_max_scroll_y: 0.0,
            book_turn: None,
            last_book_wheel: None,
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
            reading_pages: FxHashMap::default(),
            library_dirty: false,
            visible_indices: Vec::new(),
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
            thumbnails: FxHashMap::default(),
            hash_thumbnails: FxHashMap::default(),
            hash_thumbnail_docs: FxHashMap::default(),
            thumbnail_ids: FxHashMap::default(),
            thumbnail_hashes: FxHashMap::default(),
            thumbnail_lru: thumbnails::ThumbLru::default(),
            thumb_tick: 0,
            pending_disk_thumbnails: HashSet::new(),
            missed_disk_thumbnails: HashSet::new(),
            pending_thumbnails: HashSet::new(),
            pending_thumbnail_hashes: FxHashMap::default(),
            failed_thumbnails: HashSet::new(),
            thumb_cache: crate::thumb_cache::ThumbCacheWorker::spawn(paths.data_dir.clone()),
            thumb_cache_pruned: false,
            last_ui_font: config.ui.font,
            ocr_scheduler: crate::ocr::OcrScheduler::new(&config.ocr),
            config,
            config_file: paths.config_file.clone(),
            data_dir: paths.data_dir.clone(),
            all_documents: Vec::new(),
            catalog_version: 0,
            doc_index_by_path: FxHashMap::default(),
            all_doc_index_by_id: FxHashMap::default(),
            tab_entries_cache: Vec::new(),
            tab_entries_cache_key: None,
            search_suggestions: Vec::new(),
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
            pending_link_page: None,
            quick_look: None,
            study_sessions: sessions::load_sessions(&paths.data_dir),
            study_sessions_version: 0,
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
}

impl eframe::App for WofficesApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if self.screen == Screen::Reader
            && self.total_pages > 0
            && !self.presentation_mode
            && !self.book_mode
            && !self.reader_modal_open()
        {
            let pointer_pos = raw_input
                .events
                .iter()
                .rev()
                .find_map(|event| match event {
                    egui::Event::PointerMoved(pos) => Some(*pos),
                    _ => None,
                })
                .or_else(|| ctx.input(|input| input.pointer.hover_pos()));
            let ctrl_held = raw_input.modifiers.ctrl || raw_input.modifiers.command;
            if let Some(pos) = pointer_pos {
                let on_right = self.split.active && self.split.canvas_rect.contains(pos);
                let on_left = self.canvas_rect.contains(pos);
                if !ctrl_held
                    && (on_right || on_left)
                    && !ctx
                        .layer_id_at(pos)
                        .is_some_and(|layer| layer.order != egui::Order::Background)
                {
                    let target_queue = if on_right {
                        &mut self.split.pending_wheel_events
                    } else {
                        &mut self.pending_wheel_events
                    };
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
                            target_queue.push((*unit, mapped));
                            return false;
                        }
                        true
                    });
                    return;
                }
            }
        } else {
            self.pending_wheel_events.clear();
        }
        // En el resto de la interfaz (Biblioteca, Búsqueda, Ajustes, Onboarding,
        // índice, paleta, diálogos y popups del editor), la rueda vertical pasa
        // al motor unificado `ScrollSpring`.
        if (!self.presentation_mode && !self.book_mode && self.quick_look.is_none())
            || self.overlays.any_open()
        {
            woffices_ui::route_smooth_wheel(ctx, raw_input);
        }
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let _ = self.repaint_ctx.get_or_init(|| ctx.clone());
        let frame_start = Instant::now();
        self.update_started_at = frame_start;
        woffices_ui::begin_scroll_frame(ctx, frame_start, self.wheel_scroll_lines);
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
        self.drain_thumb_cache(ctx);
        self.drain_responses(ctx);
        self.drain_split_responses(ctx);
        self.tick_ocr(ctx);
        self.upload_pending_bands(ctx);
        self.upload_split_pending_bands(ctx);
        self.drain_import_events();
        self.drain_edit_save_events();
        self.sync_watcher(ctx);
        self.drain_watch_events();
        self.tick_reconcile();
        self.handle_global_shortcuts(ctx);
        if self.presentation_mode && (self.screen != Screen::Reader || self.total_pages == 0) {
            self.exit_presentation(ctx);
        }
        if self.book_mode && (self.screen != Screen::Reader || self.total_pages == 0) {
            self.exit_book_mode();
        }
        if self.quick_look.is_some() && self.screen != Screen::Library {
            self.close_quick_look();
        }
        self.handle_dropped_files(ctx);

        let show_chrome = !self.fullscreen && !self.presentation_mode;
        if show_chrome {
            let show_tabs = self.screen != Screen::Onboarding;
            if show_tabs {
                self.sync_open_tab_entries_cache();
                let views: Vec<TabView<'_>> = self
                    .tab_entries_cache
                    .iter()
                    .enumerate()
                    .map(|(index, (title, path))| TabView {
                        title: title.as_str(),
                        path: path.as_str(),
                        pinned: self.tabs.items().get(index).is_some_and(|tab| tab.pinned),
                    })
                    .collect();
                let recents_open =
                    ctx.memory(|m| m.is_popup_open(egui::Id::new(woffices_ui::OPEN_TAB_POPUP_ID)));
                let recent_entries = if recents_open {
                    self.recent_tab_entries()
                } else {
                    Vec::new()
                };
                let recents: Vec<RecentTabItem<'_>> = recent_entries
                    .iter()
                    .map(|(title, path)| RecentTabItem {
                        title: title.as_str(),
                        path: path.as_str(),
                    })
                    .collect();
                let action = woffices_ui::render_titlebar_with_tabs(
                    ctx,
                    "Woffices Docs",
                    &views,
                    self.tabs.active_index(),
                    &recents,
                    woffices_ui::TitlebarTabOptions {
                        active_emphasized: self.screen == Screen::Reader,
                        can_split: self.screen == Screen::Reader && !self.edit_mode,
                        ingest_paused: self.config.ingest.paused,
                        can_reopen_tab: self.tabs.can_reopen_closed(),
                    },
                );
                if let Some(action) = action {
                    self.handle_tab_action(ctx, action);
                }
            } else {
                woffices_ui::render_titlebar(ctx, "Woffices Docs");
            }
        }

        match self.screen {
            Screen::Reader => self.update_reader(ctx),
            Screen::Search => self.update_search(ctx),
            Screen::Settings => self.update_settings(ctx),
            Screen::Onboarding => self.update_onboarding(ctx),
            Screen::Library => self.update_library(ctx),
        }

        self.render_toast(ctx);
        self.render_layers(ctx);
        if show_chrome {
            woffices_ui::render_resize_edges(ctx);
        }
        // `egui 0.29` mantiene `repaint_on_widget_change` en `false` por defecto
        // para evitar bucles infinitos de repintado (`rerun#5018`). No lo activamos.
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
                    if woffices_ui::theme::panel_primary_button_icon(
                        ui,
                        210.0,
                        woffices_ui::icons::ARROW_LEFT,
                        woffices_ui::tr("Volver a la biblioteca", "Back to library"),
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
