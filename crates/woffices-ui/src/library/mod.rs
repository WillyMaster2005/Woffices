//! Shell y retícula de la biblioteca.
//!
//! La UI no lee archivos ni conoce el catálogo: recibe documentos ya cargados y
//! devuelve acciones. El estado efímero (filtro, búsqueda, modo) vive aquí.

mod details;
mod grid;
mod header;
mod list;
mod quick_look;
mod sidebar;
mod topbar;

pub use quick_look::{
    QuickLookAction, QuickLookView, quick_look_modal_size, quick_look_page_rect, render_quick_look,
};

#[cfg(test)]
use details::render_bulk_details;
use details::render_details;
#[cfg(test)]
use grid::grid_metrics;
pub use grid::{compute_duplicate_title_ids, compute_duplicate_title_ids_indexed};

/// Vista prestada sobre documentos filtrados: slice directo o índices sobre `all_documents`.
#[derive(Clone, Copy)]
pub struct DocSlice<'a> {
    docs: &'a [LibraryDocument],
    indices: Option<&'a [usize]>,
}

impl<'a> DocSlice<'a> {
    /// Envuelve un slice ya filtrado.
    #[must_use]
    pub const fn all(docs: &'a [LibraryDocument]) -> Self {
        Self {
            docs,
            indices: None,
        }
    }

    /// Envuelve un slice completo proyectado mediante `indices`.
    #[must_use]
    pub const fn indexed(docs: &'a [LibraryDocument], indices: &'a [usize]) -> Self {
        Self {
            docs,
            indices: Some(indices),
        }
    }

    /// Número de documentos visibles en la vista.
    #[must_use]
    pub fn len(self) -> usize {
        self.indices.map_or(self.docs.len(), <[usize]>::len)
    }

    /// `true` si la vista no contiene documentos.
    #[must_use]
    pub fn is_empty(self) -> bool {
        self.len() == 0
    }

    /// Devuelve el documento en la posición visible `pos`.
    #[must_use]
    pub fn get(self, pos: usize) -> Option<&'a LibraryDocument> {
        match self.indices {
            Some(indices) => indices.get(pos).and_then(|&idx| self.docs.get(idx)),
            None => self.docs.get(pos),
        }
    }

    /// Itera sobre todos los documentos en orden visible.
    pub fn iter(self) -> impl Iterator<Item = &'a LibraryDocument> {
        (0..self.len()).filter_map(move |pos| self.get(pos))
    }

    /// Itera únicamente sobre el subrango `range` en orden visible.
    pub fn slice_iter(
        self,
        range: std::ops::Range<usize>,
    ) -> impl Iterator<Item = &'a LibraryDocument> {
        let start = range.start.min(self.len());
        let end = range.end.min(self.len());
        (start..end).filter_map(move |pos| self.get(pos))
    }
}
pub(crate) use grid::{
    fit_cover_rect, paint_cover_facsimile, paint_cover_or_thumbnail, texture_size,
};
use grid::{render_grid, status_badge};
use header::render_header;
#[cfg(test)]
use list::list_metrics;
use list::{date_only, opened_on, render_list, show_details_panel, tags_field};
use sidebar::render_sidebar;
use topbar::{
    count_label, render_status_bar, render_topbar_theme_menu, topbar_buttons_fit,
    topbar_ghost_button, topbar_primary_button, topbar_theme_chip,
};

use egui::{Align, Color32, Layout, Rect, RichText, Rounding, Stroke, Vec2};
use rustc_hash::FxHashMap;
use woffices_core::{DocumentScope, DocumentStatus, OcrJobStatus, SortKey, TextSource};

use crate::i18n::tr;
use crate::icons;
use crate::settings::UiThemePreference;
use crate::theme::Theme;

const SIDEBAR_WIDTH: f32 = 224.0;
const SIDEBAR_RAIL_WIDTH: f32 = 56.0;
/// Ancho que necesita el buscador para no quedar inservible; si no cabe, los
/// botones de la barra superior pasan a mostrar solo su icono.
const MIN_SEARCH_WIDTH: f32 = 240.0;
/// Ancho máximo del buscador; el resto de la barra queda como separación con
/// los botones anclados a la derecha.
const MAX_SEARCH_WIDTH: f32 = 540.0;
/// Altura unificada de los controles de la barra superior y de la cabecera.
const CONTROL_HEIGHT: f32 = 34.0;
/// Ancho fijo del selector de orden para evitar saltos al cambiar de criterio.
const SORT_DROPDOWN_WIDTH: f32 = 154.0;
/// Identificador del campo de búsqueda de la barra superior.
pub const LIBRARY_SEARCH_INPUT_ID: &str = "library_search_input";
/// Ancho del panel de detalles, igual que en `04-ui-ux.md` §3.1.
const DETAILS_WIDTH: f32 = 368.0;
/// Identificador del campo para añadir una etiqueta desde los detalles.
pub const TAG_INPUT_ID: &str = "details_tag_input";
/// Identificador del campo para añadir una etiqueta en selección múltiple.
pub const BULK_TAG_INPUT_ID: &str = "bulk_details_tag_input";
/// Etiquetas visibles en la barra lateral antes de «Ver n más».
const TAGS_VISIBLE: usize = 7;
const CARD_PAD: f32 = 8.0;
const GRID_GAP: f32 = 20.0;
const MIN_CELL: f32 = 186.0;
/// Relación alto/ancho de la portada (papel algo más alto que ancho).
const COVER_RATIO: f32 = 1.38;
/// Alto reservado bajo la portada para título (hasta 2 líneas), metadatos y avisos.
const CARD_TEXT_HEIGHT: f32 = 70.0;

/// Documento tal como lo presenta la biblioteca.
#[derive(Clone, Debug)]
pub struct LibraryDocument {
    pub id: String,
    pub title: String,
    pub author: Option<String>,
    pub path: String,
    pub page_count: u32,
    pub size_bytes: u64,
    pub status: DocumentStatus,
    pub favorite: bool,
    pub last_opened_at: Option<String>,
    /// Alta en el catálogo, en RFC 3339.
    pub added_at: String,
    /// Etiquetas del usuario, en orden de alta.
    pub tags: Vec<String>,
    /// Página donde se quedó la última lectura, si hay una guardada.
    pub reading_page: Option<u32>,
    /// `true` si el documento fue detectado como escaneado («Sin texto»).
    pub scanned: bool,
    /// Detalle legible del último fallo al analizar el PDF, si existe.
    pub failure: Option<String>,
    /// `true` si el documento está marcado como leído (`RF-ORG-05`).
    pub read: bool,
    /// Hash BLAKE3 hexadecimal del contenido del archivo (`RF-CAT-06`).
    pub content_hash: String,
    /// Origen de la capa de texto indexada (`native` u `ocr`).
    pub text_source: TextSource,
    /// Motor OCR usado cuando `text_source == TextSource::Ocr`.
    pub ocr_engine: Option<String>,
    /// Idioma efectivo usado cuando `text_source == TextSource::Ocr`.
    pub ocr_lang: Option<String>,
    /// Total de caracteres extraídos/indexados en el documento.
    pub text_chars: u64,
}

/// Ámbitos de la barra lateral, en el orden en que se muestran.
const SCOPES: [DocumentScope; 4] = [
    DocumentScope::All,
    DocumentScope::Recent,
    DocumentScope::Favorites,
    DocumentScope::Unread,
];

/// Etiqueta visible de un ámbito; la presentación vive en la UI.
#[must_use]
fn scope_label(scope: DocumentScope) -> &'static str {
    match scope {
        DocumentScope::All => tr("Todas", "All"),
        DocumentScope::Recent => tr("Recientes", "Recent"),
        DocumentScope::Favorites => tr("Favoritos", "Favorites"),
        DocumentScope::Unread => tr("Sin leer", "Unread"),
    }
}

/// Icono de un ámbito de la barra lateral.
const fn scope_icon(scope: DocumentScope) -> &'static str {
    match scope {
        DocumentScope::All => icons::HOUSE,
        DocumentScope::Recent => icons::CLOCK,
        DocumentScope::Favorites => icons::STAR,
        DocumentScope::Unread => icons::BOOK_OPEN,
    }
}

/// Nodo plano (en preorden) del árbol real de carpetas importadas (`[library].roots`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderNode {
    /// Ruta completa en disco de la carpeta representada.
    pub path: String,
    /// Nombre visible; las cadenas sin PDFs ni ramas intermedias se compactan con ` / `.
    pub label: String,
    /// Profundidad visual en el árbol (`0` para cada raíz importada).
    pub depth: usize,
    /// `true` si tiene subcarpetas con al menos un PDF.
    pub has_children: bool,
    /// `true` si corresponde a una raíz configurada en `[library].roots`.
    pub is_root: bool,
    /// Total de PDFs contenidos en esta carpeta y sus subcarpetas.
    pub count: usize,
    /// Ruta de la carpeta padre en el árbol, para las migas de pan.
    pub parent_path: Option<String>,
}

/// Cómo se presenta la retícula.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LibraryMode {
    Grid,
    List,
}

/// Resumen de una lista de lectura ordenada (`collections` en `redb`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadingListSummary {
    /// Identificador estable de la lista.
    pub id: String,
    /// Nombre visible.
    pub name: String,
    /// Número total de documentos válidos en la lista.
    pub total: usize,
    /// Documentos de la lista marcados como leídos.
    pub read_count: usize,
    /// Suma total de páginas de los documentos en la lista.
    pub pages_total: u64,
    /// Páginas pendientes (documentos aún no leídos).
    pub pages_remaining: u64,
    /// Identificadores de documentos en su orden manual de lectura.
    pub document_ids: Vec<String>,
}

impl ReadingListSummary {
    /// Progreso de lectura en `[0.0, 1.0]`.
    #[must_use]
    pub fn progress_ratio(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            (self.read_count as f32 / self.total as f32).clamp(0.0, 1.0)
        }
    }

    /// Porcentaje entero redondeado (`0..=100`).
    #[must_use]
    pub fn progress_percent(&self) -> u32 {
        (self.progress_ratio() * 100.0).round() as u32
    }
}

/// Estado efímero de la vista; no se persiste.
#[derive(Clone, Debug)]
pub struct LibraryView {
    pub filter: DocumentScope,
    pub mode: LibraryMode,
    pub search: String,
    pub sort: SortKey,
    /// Estado concreto que se está mirando desde «Estado»; `None` es todos.
    pub status: Option<DocumentStatus>,
    /// Documentos seleccionados, en orden de selección. Uno solo abre los
    /// detalles; varios muestran el resumen de la selección.
    pub selection: Vec<String>,
    /// Documento bajo el cursor, para que `Espacio` abra sus detalles.
    pub hovered: Option<String>,
    /// Etiqueta activa en la barra lateral; `None` es todas.
    pub tag: Option<String>,
    /// Lista de lectura activa en la barra lateral; `None` es todas.
    pub reading_list: Option<String>,
    /// `true` mientras se escribe el nombre de una nueva lista de lectura inline.
    pub creating_reading_list: bool,
    /// Borrador del nombre de la nueva lista.
    pub new_reading_list_input: String,
    /// `true` para enfocar el campo de nueva lista en el siguiente frame.
    pub new_reading_list_focus: bool,
    /// Lista de lectura actualmente en renombrado inline.
    pub renaming_reading_list: Option<String>,
    /// Borrador del nuevo nombre de la lista.
    pub rename_reading_list_input: String,
    /// `true` para enfocar el campo de renombrado de lista en el siguiente frame.
    pub rename_reading_list_focus: bool,
    /// Carpeta importada activa en la barra lateral; `None` es todas.
    pub folder: Option<String>,
    /// Claves normalizadas de las carpetas actualmente desplegadas.
    pub expanded_folders: std::collections::HashSet<String>,
    /// `true` tras expandir inicialmente las carpetas raíz la primera vez que llegan datos.
    pub folders_initialized: bool,
    /// Texto del campo para añadir una etiqueta desde los detalles.
    pub tag_input: String,
    /// Texto del campo para añadir una etiqueta a varios documentos.
    pub bulk_tag_input: String,
    /// `true` mientras se escribe el nombre de una nueva etiqueta inline.
    pub creating_tag: bool,
    /// Borrador del nombre de la nueva etiqueta.
    pub new_tag_input: String,
    /// `true` para enfocar el campo de nueva etiqueta en el siguiente frame.
    pub new_tag_focus: bool,
    /// Etiqueta del sidebar actualmente en edición en línea (`RF-ORG-01`).
    pub renaming_tag: Option<String>,
    /// Borrador del nuevo nombre al renombrar una etiqueta.
    pub rename_tag_input: String,
    /// `true` para enfocar el campo de renombrado en el siguiente frame.
    pub rename_tag_focus: bool,
    /// `true` si la lista de etiquetas de la barra lateral muestra todas.
    pub show_all_tags: bool,
    /// `true` si el usuario plegó manualmente la barra lateral a raíl de iconos.
    pub sidebar_collapsed: bool,
    /// `true` cuando está activo el filtro lateral de PDFs escaneados («Sin texto»).
    pub only_scanned: bool,
    /// Documento cuyos metadatos se están editando en el panel de detalles.
    pub editing_doc_id: Option<String>,
    /// Borrador de título durante la edición manual (`RF-CAT-02`).
    pub edit_title: String,
    /// Borrador de autor durante la edición manual (`RF-CAT-02`).
    pub edit_author: String,
    /// Búsquedas guardadas mostradas en la barra lateral (`RF-BUS-08`).
    pub saved_searches: Vec<String>,
    /// `true` cuando la ingesta automática en segundo plano está en pausa (`RF-BIB-09`).
    pub ingest_paused: bool,
    /// Preferencia de superficie de interfaz reflejada en el selector rápido de la barra superior.
    pub ui_theme: UiThemePreference,
    /// `true` si existe al menos un motor OCR utilizable en el equipo.
    pub ocr_available: bool,
    /// Trabajos OCR activos o pausados, indexados por `document_id`.
    pub ocr_jobs: FxHashMap<String, OcrJobStatus>,
    /// Rango de índices de documentos actualmente visibles en el viewport.
    pub visible_doc_range: std::ops::Range<usize>,
    /// Colores promedio `(superior, inferior)` de cada miniatura para teñir el paspartú apaisado.
    pub thumbnail_mats: FxHashMap<egui::TextureId, [Color32; 2]>,
    /// Reinicia el resorte de desplazamiento en el siguiente fotograma (cambio de filtro o vista).
    pub reset_scroll: bool,
    /// `true` para mostrar el logo `Woffices` en la barra lateral (se oculta cuando la pestaña fija ya lo muestra arriba).
    pub show_brand: bool,
    /// IDs de documentos en `visible` que comparten título limpio (caché `O(1)` para cuadrícula).
    pub duplicate_title_ids: rustc_hash::FxHashSet<String>,
}

impl Default for LibraryView {
    fn default() -> Self {
        Self {
            filter: DocumentScope::All,
            mode: LibraryMode::Grid,
            search: String::new(),
            sort: SortKey::RecentActivity,
            status: None,
            selection: Vec::new(),
            hovered: None,
            tag: None,
            reading_list: None,
            creating_reading_list: false,
            new_reading_list_input: String::new(),
            new_reading_list_focus: false,
            renaming_reading_list: None,
            rename_reading_list_input: String::new(),
            rename_reading_list_focus: false,
            folder: None,
            expanded_folders: std::collections::HashSet::new(),
            folders_initialized: false,
            tag_input: String::new(),
            bulk_tag_input: String::new(),
            creating_tag: false,
            new_tag_input: String::new(),
            new_tag_focus: false,
            renaming_tag: None,
            rename_tag_input: String::new(),
            rename_tag_focus: false,
            show_all_tags: false,
            sidebar_collapsed: false,
            only_scanned: false,
            editing_doc_id: None,
            edit_title: String::new(),
            edit_author: String::new(),
            saved_searches: Vec::new(),
            ingest_paused: false,
            ui_theme: UiThemePreference::System,
            ocr_available: false,
            ocr_jobs: FxHashMap::default(),
            visible_doc_range: 0..0,
            thumbnail_mats: FxHashMap::default(),
            reset_scroll: false,
            show_brand: true,
            duplicate_title_ids: rustc_hash::FxHashSet::default(),
        }
    }
}

/// Acción que la biblioteca delega al anfitrión.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LibraryAction {
    Open(String),
    /// Abre la vista rápida flotante (*Quick Look*) sobre la biblioteca (`Espacio`).
    QuickLook(String),
    Import,
    /// Marca o desmarca el documento como favorito.
    ToggleFavorite(String),
    /// Marca o desmarca el documento como leído (`RF-ORG-05`).
    ToggleRead(String),
    /// Abre el Explorador del sistema con el archivo seleccionado.
    Reveal(String),
    /// Abre una carpeta importada en el Explorador del sistema.
    RevealFolder(String),
    /// Abre el diálogo nativo de impresión para un documento de la biblioteca (ADR-0020).
    Print(String),
    /// Abre el documento en el visor externo del sistema (`RF-LEC-05`).
    OpenExternal(String),
    /// Reintenta analizar un documento fallido o desactualizado (`RF-BIB-08`).
    Retry(String),
    /// Permite elegir manualmente la nueva ubicación de un archivo faltante.
    RelocateMissing(String),
    /// Quita del catálogo la referencia de un documento faltante (no borra archivos).
    RemoveMissing(String),
    /// Solicita confirmación para quitar del catálogo todos los documentos faltantes.
    ClearMissing,
    /// Guarda título y autor editados manualmente (`RF-CAT-02`).
    UpdateMetadata {
        id: String,
        title: String,
        author: Option<String>,
    },
    /// Sustituye las etiquetas del documento por la lista dada.
    SetTags(String, Vec<String>),
    /// Crea una etiqueta nueva en la biblioteca (y la aplica a la selección si existe).
    CreateTag(String),
    /// Renombra una etiqueta en toda la biblioteca (`RF-ORG-01`).
    RenameTag {
        old: String,
        new: String,
    },
    /// Elimina una etiqueta de toda la biblioteca (`RF-ORG-01`).
    DeleteTag(String),
    /// Marca o desmarca favoritos en lote (`RF-ORG-02`).
    BulkSetFavorite {
        ids: Vec<String>,
        favorite: bool,
    },
    /// Marca o desmarca como leídos en lote (`RF-ORG-02`, `RF-ORG-05`).
    BulkSetRead {
        ids: Vec<String>,
        read: bool,
    },
    /// Añade una etiqueta a todos los documentos seleccionados (`RF-ORG-02`).
    BulkAddTag {
        ids: Vec<String>,
        tag: String,
    },
    /// Quita una etiqueta de todos los documentos seleccionados (`RF-ORG-02`).
    BulkRemoveTag {
        ids: Vec<String>,
        tag: String,
    },
    /// Crea una nueva lista de lectura ordenada.
    CreateReadingList(String),
    /// Renombra una lista de lectura existente.
    RenameReadingList {
        id: String,
        name: String,
    },
    /// Elimina una lista de lectura (no borra documentos).
    DeleteReadingList(String),
    /// Añade uno o varios documentos al final de una lista de lectura.
    AddToReadingList {
        list_id: String,
        ids: Vec<String>,
    },
    /// Quita uno o varios documentos de una lista de lectura.
    RemoveFromReadingList {
        list_id: String,
        ids: Vec<String>,
    },
    /// Reordena un documento dentro de una lista de lectura (`delta`: `-1` sube, `+1` baja).
    MoveInReadingList {
        list_id: String,
        doc_id: String,
        delta: isize,
    },
    /// Abre el primer documento no leído (o el primero) de la lista.
    ContinueReadingList(String),
    /// Abre los documentos de la lista en pestañas respetando el orden manual.
    OpenReadingListInTabs(String),
    /// Une los PDFs de la lista en un solo archivo respetando el orden manual.
    MergeReadingListPdf(String),
    /// Abre el diálogo guiado de resolución de duplicados (BLAKE3).
    OpenDuplicates,
    /// Exporta el texto extraído del documento a Markdown.
    ExportTextMarkdown(String),
    /// Exporta el texto extraído del documento a JSON.
    ExportTextJson(String),
    /// Inicia o reanuda el reconocimiento OCR local de un documento (`ADR-0022`).
    RunOcr(String),
    /// Encola varios documentos para OCR local en segundo plano.
    RunOcrBatch(Vec<String>),
    /// Pausa un trabajo OCR activo conservando el checkpoint por página.
    PauseOcr(String),
    /// Reanuda un trabajo OCR pausado desde el último checkpoint.
    ResumeOcr(String),
    /// Cancela y limpia el trabajo OCR de un documento.
    CancelOcr(String),
    /// Abre Ajustes directamente en la sección Índice / OCR local.
    OpenOcrSettings,
    /// Guarda una copia PDF buscable con capa de texto invisible (`3 Tr`).
    ExportSearchableOcrPdf(String),
    /// Cambia la superficie de la interfaz desde el selector rápido de la barra superior.
    SetUiTheme(UiThemePreference),
    /// Abre la vista de búsqueda profunda con la consulta indicada (vacía para ver recientes).
    DeepSearch(String),
    /// Quita una búsqueda guardada desde la barra lateral (`RF-BUS-08`).
    RemoveSavedSearch(String),
    /// Pausa o reanuda la ingesta automática en segundo plano (`RF-BIB-09`).
    ToggleIngestPaused,
    /// Abre la paleta de comandos (`Ctrl+K`).
    OpenPalette,
    /// Abre el diálogo de atajos de teclado (`F1`).
    ShowShortcuts,
    /// Abre la pantalla de ajustes.
    OpenSettings,
    /// Vuelve al documento que ya estaba abierto en el lector.
    ContinueReading,
}

/// Dibuja el shell completo de la biblioteca y devuelve la acción elegida.
///
/// `documents` llega ya filtrado y ordenado por el catálogo; `counts` describe
/// la biblioteca completa para la barra lateral y la de estado. `continue_reading`
/// es el título del documento abierto en el lector, si lo hay.
pub fn render_library(
    ctx: &egui::Context,
    view: &mut LibraryView,
    documents: &[LibraryDocument],
    counts: &LibraryCounts,
    importing: bool,
    thumbnails: &FxHashMap<String, egui::TextureId>,
    continue_reading: Option<&str>,
) -> Option<LibraryAction> {
    render_library_slice(
        ctx,
        view,
        DocSlice::all(documents),
        counts,
        importing,
        thumbnails,
        continue_reading,
    )
}

/// Renderiza la biblioteca a partir de una vista [`DocSlice`], evitando clonar
/// una segunda copia `Vec<LibraryDocument>` en cada filtro.
pub fn render_library_indexed(
    ctx: &egui::Context,
    view: &mut LibraryView,
    documents: DocSlice<'_>,
    counts: &LibraryCounts,
    importing: bool,
    thumbnails: &FxHashMap<String, egui::TextureId>,
    continue_reading: Option<&str>,
) -> Option<LibraryAction> {
    render_library_slice(
        ctx,
        view,
        documents,
        counts,
        importing,
        thumbnails,
        continue_reading,
    )
}

fn render_library_slice(
    ctx: &egui::Context,
    view: &mut LibraryView,
    documents: DocSlice<'_>,
    counts: &LibraryCounts,
    importing: bool,
    thumbnails: &FxHashMap<String, egui::TextureId>,
    continue_reading: Option<&str>,
) -> Option<LibraryAction> {
    let mut action = None;

    if let Some(active) = view.tag.as_deref()
        && !counts.tags.iter().any(|(tag, _)| tag == active)
    {
        view.tag = None;
    }
    if let Some(active_list) = view.reading_list.as_deref()
        && !counts
            .reading_lists
            .iter()
            .any(|list| list.id == active_list)
    {
        view.reading_list = None;
    }
    if !view.folders_initialized && !counts.folders.is_empty() {
        let root_count = counts.folders.iter().filter(|node| node.is_root).count();
        if root_count <= 4 {
            for node in &counts.folders {
                if node.is_root && node.has_children {
                    view.expanded_folders
                        .insert(woffices_core::normalize_folder_key(&node.path));
                }
            }
        }
        view.folders_initialized = true;
    }
    if let Some(active) = view.folder.as_deref() {
        let active_key = woffices_core::normalize_folder_key(active);
        if !counts
            .folders
            .iter()
            .any(|node| woffices_core::normalize_folder_key(&node.path) == active_key)
        {
            view.folder = None;
        }
    }

    render_sidebar(ctx, view, counts, &mut action);
    render_details(
        ctx,
        view,
        documents,
        &counts.tags,
        &counts.reading_lists,
        thumbnails,
        &mut action,
    );

    egui::TopBottomPanel::top("library_topbar")
        .show_separator_line(false)
        .frame(
            egui::Frame::none()
                .fill(Theme::bg_canvas())
                .inner_margin(egui::Margin {
                    left: 24.0,
                    right: 24.0,
                    top: 14.0,
                    bottom: 6.0,
                }),
        )
        .show(ctx, |ui| {
            // Los botones se anclan al borde derecho en orden inverso; el buscador
            // se coloca al final y toma el espacio que queda a su izquierda.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (theme_icon, theme_label) = topbar_theme_chip(view.ui_theme);
                let theme_button_full =
                    format!("{theme_icon}  {theme_label}  {}", icons::CARET_DOWN);
                let import_label = if importing {
                    tr("Importando…", "Importing…").to_owned()
                } else {
                    format!(
                        "{}  {}",
                        icons::FOLDER_PLUS,
                        tr("Importar carpeta", "Import folder")
                    )
                };
                let continue_label = continue_reading.map(|title| {
                    let clean = crate::display::clean_display_title(title);
                    let short = if clean.chars().count() > 28 {
                        let mut t: String = clean.chars().take(27).collect();
                        t.push('…');
                        t
                    } else {
                        clean.to_owned()
                    };
                    format!(
                        "{}  {}: {short}",
                        icons::BOOK_OPEN,
                        tr("Seguir leyendo", "Continue reading")
                    )
                });
                // Solo con el texto completo se sabe si los botones dejan sitio al
                // buscador; si no lo dejan, se muestran como icono con tooltip.
                let mut labels = vec![
                    theme_button_full.clone(),
                    format!("{}  {}", icons::GEAR, tr("Ajustes", "Settings")),
                    import_label.clone(),
                ];
                if let Some(label) = &continue_label {
                    labels.push(label.clone());
                }
                let compact = !topbar_buttons_fit(ui, &labels);

                let label = if importing {
                    import_label
                } else if compact {
                    icons::FOLDER_PLUS.to_owned()
                } else {
                    format!(
                        "{}  {}",
                        icons::FOLDER_PLUS,
                        tr("Importar carpeta", "Import folder")
                    )
                };
                if topbar_primary_button(ui, &label, compact && !importing, !importing)
                    .on_hover_text(tr("Importar carpeta", "Import folder"))
                    .clicked()
                {
                    action = Some(LibraryAction::Import);
                }

                let settings_text = if compact {
                    icons::GEAR.to_owned()
                } else {
                    format!("{}  {}", icons::GEAR, tr("Ajustes", "Settings"))
                };
                if topbar_ghost_button(ui, &settings_text, compact)
                    .on_hover_text(tr(
                        "Ajustes: apariencia, biblioteca y lector",
                        "Settings: appearance, library, and reader",
                    ))
                    .clicked()
                {
                    action = Some(LibraryAction::OpenSettings);
                }

                let theme_text = if compact {
                    theme_icon.to_owned()
                } else {
                    theme_button_full
                };
                if let Some(chosen) =
                    render_topbar_theme_menu(ui, &theme_text, theme_label, view.ui_theme, compact)
                {
                    action = Some(LibraryAction::SetUiTheme(chosen));
                }

                if let Some(label) = continue_label {
                    let text = if compact {
                        icons::ARROW_LEFT.to_owned()
                    } else {
                        label
                    };
                    let tooltip = continue_reading
                        .map(|title| format!("Volver al PDF: {title}"))
                        .unwrap_or_else(|| "Volver al PDF".to_owned());
                    if topbar_ghost_button(ui, &text, compact)
                        .on_hover_text(tooltip)
                        .clicked()
                    {
                        action = Some(LibraryAction::ContinueReading);
                    }
                }

                // Cápsula de búsqueda unificada tipo Spotlight con altura exacta de 34 px.
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let capsule_width = ui.available_width().clamp(140.0, MAX_SEARCH_WIDTH);
                    let search_id = egui::Id::new(LIBRARY_SEARCH_INPUT_ID);
                    let focused = ui.ctx().memory(|mem| mem.has_focus(search_id));
                    let stroke = if focused {
                        Stroke::new(1.5_f32, Theme::accent())
                    } else {
                        Stroke::new(1.0_f32, Theme::border_subtle())
                    };
                    let inner_w = (capsule_width - 20.0).max(96.0);
                    egui::Frame::none()
                        .fill(Theme::bg_subtle())
                        .stroke(stroke)
                        .rounding(Rounding::same(crate::theme::RADIUS_CONTROL))
                        .inner_margin(egui::Margin::symmetric(10.0, 0.0))
                        .show(ui, |ui| {
                            ui.set_min_size(Vec2::new(inner_w, CONTROL_HEIGHT));
                            ui.set_max_size(Vec2::new(inner_w, CONTROL_HEIGHT));
                            ui.horizontal_centered(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.label(RichText::new(icons::MAGNIFYING_GLASS).size(13.0).color(
                                    if focused {
                                        Theme::accent_text()
                                    } else {
                                        Theme::text_muted()
                                    },
                                ));
                                let has_clear = !view.search.is_empty();
                                let show_kbd = capsule_width > 260.0;
                                let deep_label = format!(
                                    "{} {}",
                                    tr("En contenido", "In content"),
                                    icons::ARROW_RIGHT
                                );
                                let right_reserve = if has_clear {
                                    if show_kbd { 132.0 } else { 24.0 }
                                } else if show_kbd {
                                    58.0
                                } else {
                                    0.0
                                };
                                let input_w = (ui.available_width() - right_reserve).max(60.0);
                                let input_resp = ui.add(
                                    egui::TextEdit::singleline(&mut view.search)
                                        .id(search_id)
                                        .frame(false)
                                        .hint_text(tr(
                                            "Filtrar o buscar en contenido…",
                                            "Filter or search content…",
                                        ))
                                        .desired_width(input_w),
                                );
                                let submitted = has_clear
                                    && input_resp.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                if submitted {
                                    let query = view.search.trim();
                                    if !query.is_empty() {
                                        action = Some(LibraryAction::DeepSearch(query.to_owned()));
                                    }
                                }
                                if show_kbd || has_clear {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(Align::Center),
                                        |ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            if show_kbd && has_clear {
                                                let deep_btn = egui::Button::new(
                                                    RichText::new(deep_label)
                                                        .size(10.0)
                                                        .color(Theme::accent_text()),
                                                )
                                                .fill(Theme::accent_subtle())
                                                .stroke(Stroke::new(1.0_f32, Theme::accent()))
                                                .rounding(Rounding::same(crate::theme::RADIUS_SM));
                                                if ui
                                                    .add(deep_btn)
                                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                    .on_hover_text(tr(
                                                        "Buscar dentro del texto de los PDFs (Enter)",
                                                        "Search inside PDF text (Enter)",
                                                    ))
                                                    .clicked()
                                                {
                                                    let query = view.search.trim();
                                                    if !query.is_empty() {
                                                        action = Some(LibraryAction::DeepSearch(
                                                            query.to_owned(),
                                                        ));
                                                    }
                                                }
                                            } else if show_kbd {
                                                let ctrl_f = ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new("Ctrl F")
                                                                .size(9.5)
                                                                .monospace()
                                                                .color(Theme::text_muted()),
                                                        )
                                                        .fill(Theme::bg_card())
                                                        .stroke(Stroke::new(
                                                            1.0_f32,
                                                            Theme::border_subtle(),
                                                        ))
                                                        .rounding(Rounding::same(
                                                            crate::theme::RADIUS_SM,
                                                        ))
                                                        .min_size(Vec2::new(42.0, 20.0)),
                                                    )
                                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                    .on_hover_text(tr(
                                                        "Abrir búsqueda profunda en contenido (Ctrl+F)",
                                                        "Open deep content search (Ctrl+F)",
                                                    ));
                                                if ctrl_f.clicked() {
                                                    action = Some(LibraryAction::DeepSearch(
                                                        String::new(),
                                                    ));
                                                }
                                            }
                                            if has_clear
                                                && ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new(icons::X)
                                                                .size(11.0)
                                                                .color(Theme::text_muted()),
                                                        )
                                                        .frame(false),
                                                    )
                                                    .on_hover_text(tr(
                                                        "Limpiar filtro",
                                                        "Clear filter",
                                                    ))
                                                    .clicked()
                                            {
                                                view.search.clear();
                                            }
                                        },
                                    );
                                }
                            });
                        });
                });
            });
        });

    render_status_bar(ctx, view, counts, documents.len(), importing, &mut action);

    egui::CentralPanel::default()
        .frame(
            egui::Frame::none()
                .fill(Theme::bg_canvas())
                .inner_margin(egui::Margin {
                    left: 24.0,
                    right: 24.0,
                    top: 12.0,
                    bottom: 12.0,
                }),
        )
        .show(ctx, |ui| {
            let active_list = if view.search.trim().is_empty() {
                view.reading_list
                    .as_deref()
                    .and_then(|id| counts.reading_lists.iter().find(|list| list.id == id))
            } else {
                None
            };
            let active_list_id = active_list.map(|l| l.id.as_str());

            render_header(
                ui,
                view,
                documents,
                &counts.folders,
                active_list,
                &mut action,
            );

            ui.add_space(16.0);

            if documents.is_empty() {
                render_empty_library(ui, view, counts.all == 0, importing, &mut action);
            } else if view.mode == LibraryMode::Grid {
                render_grid(ui, view, documents, thumbnails, active_list_id, &mut action);
            } else {
                render_list(ui, view, documents, thumbnails, active_list_id, &mut action);
            }
        });

    action
}

/// Recuento de la biblioteca completa; el ámbito activo solo cambia la lista.
///
/// Lo calcula el anfitrión al refrescar el catálogo, no la vista en cada frame.
#[derive(Clone, Debug, Default)]
pub struct LibraryCounts {
    pub all: usize,
    pub recent: usize,
    pub favorites: usize,
    pub unread: usize,
    /// Documentos que no se pudieron leer.
    pub failed: usize,
    /// Documentos cuyo archivo ya no está en su ruta.
    pub missing: usize,
    /// Documentos detectados como escaneados («Sin texto»).
    pub scanned: usize,
    /// Documentos listos ya indexados para búsqueda de contenido (M2).
    pub indexing_done: usize,
    /// Total de documentos listos candidatos a indexación de contenido (M2).
    pub indexing_total: usize,
    /// Páginas distintas leídas acumuladas en `reading_stats`.
    pub reading_pages_total: u64,
    /// Segundos aproximados de lectura acumulados en `reading_stats`.
    pub reading_seconds_total: u64,
    pub pages: u64,
    pub size: u64,
    /// Etiquetas de toda la biblioteca con su número de documentos, por nombre.
    pub tags: Vec<(String, usize)>,
    /// Árbol real de carpetas importadas (`[library].roots`) con al menos un PDF.
    pub folders: Vec<FolderNode>,
    /// Listas de lectura ordenadas del usuario (respaldadas por la tabla `collections`).
    pub reading_lists: Vec<ReadingListSummary>,
    /// Número de grupos de documentos duplicados (idéntico hash BLAKE3).
    pub duplicate_groups: usize,
    /// Total de archivos involucrados en grupos de duplicados.
    pub duplicate_docs: usize,
}

impl LibraryCounts {
    /// Documentos que necesitan atención: fallidos o faltantes.
    #[must_use]
    pub const fn broken(&self) -> usize {
        self.failed + self.missing
    }

    /// Documentos que entran en `scope`.
    #[must_use]
    pub const fn for_scope(&self, scope: DocumentScope) -> usize {
        match scope {
            DocumentScope::All => self.all,
            DocumentScope::Recent => self.recent,
            DocumentScope::Favorites => self.favorites,
            DocumentScope::Unread => self.unread,
        }
    }
}

fn render_empty_library(
    ui: &mut egui::Ui,
    view: &mut LibraryView,
    library_is_empty: bool,
    importing: bool,
    action: &mut Option<LibraryAction>,
) {
    let query = view.search.trim().to_owned();
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.22);
        if !query.is_empty() && !library_is_empty {
            ui.label(
                Theme::display_bold(
                    tr(
                        "Sin coincidencias en título o autor",
                        "No matches in title or author",
                    ),
                    19.0,
                )
                .color(Theme::text_primary()),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(if crate::i18n::is_english() {
                    format!("“{query}” might appear inside the text of your PDFs.")
                } else {
                    format!("«{query}» podría aparecer dentro del texto de tus PDFs.")
                })
                .size(12.0)
                .color(Theme::text_secondary()),
            );
            ui.add_space(18.0);
            let deep = egui::Button::new(
                Theme::semibold(
                    if crate::i18n::is_english() {
                        format!("{}  Search “{query}” in content", icons::MAGNIFYING_GLASS)
                    } else {
                        format!("{}  Buscar «{query}» en contenido", icons::MAGNIFYING_GLASS)
                    },
                    13.0,
                )
                .color(Color32::WHITE),
            )
            .fill(Theme::accent_fill())
            .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
            if ui
                .add(deep)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                *action = Some(LibraryAction::DeepSearch(query));
            }
            ui.add_space(8.0);
            if crate::theme::ghost_button(ui, tr("Limpiar filtro", "Clear filter"), false).clicked()
            {
                view.search.clear();
            }
            return;
        }
        if library_is_empty {
            ui.label(
                Theme::display_bold(
                    tr("Tu biblioteca está en calma", "Your library is quiet"),
                    20.0,
                )
                .color(Theme::text_primary()),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(tr(
                    "Añade una carpeta con PDFs. Woffices los referencia en su sitio, sin copiarlos.",
                    "Add a folder with PDFs. Woffices references them in place without copying.",
                ))
                .size(12.0)
                .color(Theme::text_secondary()),
            );
            ui.add_space(18.0);
            let label = if importing {
                tr("Importando…", "Importing…").to_owned()
            } else {
                format!(
                    "{}  {}",
                    icons::FOLDER_PLUS,
                    tr("Importar carpeta", "Import folder")
                )
            };
            let import = egui::Button::new(Theme::semibold(label, 13.0).color(Color32::WHITE))
                .fill(Theme::accent_fill())
                .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
            if ui.add_enabled(!importing, import).clicked() {
                *action = Some(LibraryAction::Import);
            }
            return;
        }

        let (icon, title, subtitle) = empty_filter_copy(view);
        ui.label(RichText::new(icon).size(26.0).color(Theme::text_muted()));
        ui.add_space(8.0);
        ui.label(Theme::display_bold(title, 20.0).color(Theme::text_primary()));
        ui.add_space(6.0);
        ui.label(
            RichText::new(subtitle)
                .size(12.0)
                .color(Theme::text_secondary()),
        );
        ui.add_space(16.0);
        if crate::theme::ghost_button(
            ui,
            tr("Ver todos los documentos", "View all documents"),
            false,
        )
        .clicked()
        {
            sidebar::apply_scope_filter(view, DocumentScope::All);
        }
    });
}

fn empty_filter_copy(view: &LibraryView) -> (&'static str, &'static str, &'static str) {
    if view.status == Some(DocumentStatus::Failed) {
        return (
            icons::CHECK,
            tr("Sin documentos fallidos", "No failed documents"),
            tr(
                "Todos los archivos importados se leyeron correctamente.",
                "All imported files loaded cleanly.",
            ),
        );
    }
    if view.status == Some(DocumentStatus::Missing) {
        return (
            icons::CHECK,
            tr("Sin archivos faltantes", "No missing files"),
            tr(
                "Todas las rutas del catálogo existen en disco.",
                "All catalog paths exist on disk.",
            ),
        );
    }
    if view.only_scanned {
        return (
            icons::FILE_TEXT,
            tr("Sin PDFs sin texto", "No textless PDFs"),
            tr(
                "Todos los documentos ya tienen capa de texto o OCR.",
                "All documents already have a text layer or OCR.",
            ),
        );
    }
    if view.reading_list.is_some() {
        return (
            icons::LIST_BULLETS,
            tr("Esta lista está vacía", "This list is empty"),
            tr(
                "Añade documentos desde clic derecho o el panel de Detalles.",
                "Add documents from the context menu or Details panel.",
            ),
        );
    }
    if view.tag.is_some() {
        return (
            icons::TAG,
            tr(
                "Sin documentos con esta etiqueta",
                "No documents with this tag",
            ),
            tr(
                "Etiqueta cualquier PDF desde el panel de Detalles.",
                "Tag any PDF from the Details panel.",
            ),
        );
    }
    match view.filter {
        DocumentScope::Favorites => (
            icons::STAR,
            tr("Aún no tienes favoritos", "No favorites yet"),
            tr(
                "Marca un documento con la estrella desde Detalles o clic derecho para tenerlo a mano.",
                "Star a document from Details or the context menu to keep it handy.",
            ),
        ),
        DocumentScope::Unread => (
            icons::CHECK,
            tr("Todo al día", "All caught up"),
            tr(
                "Ya leíste todos los documentos de tu biblioteca.",
                "You have read every document in your library.",
            ),
        ),
        DocumentScope::Recent => (
            icons::CLOCK,
            tr("Sin lecturas recientes", "No recent reads"),
            tr(
                "Abre cualquier documento para retomarlo aquí.",
                "Open any document to pick it up here.",
            ),
        ),
        DocumentScope::All => (
            icons::MAGNIFYING_GLASS,
            tr(
                "No hay documentos en este filtro",
                "No documents match this filter",
            ),
            tr(
                "Prueba con otro filtro o limpia la selección.",
                "Try a different filter or clear the selection.",
            ),
        ),
    }
}

/// Etiqueta visible del criterio de orden.
///
/// Vive en la UI, igual que [`status_label`], porque es texto de interfaz.
#[must_use]
pub fn sort_label(sort: SortKey) -> &'static str {
    match sort {
        SortKey::RecentActivity => tr("Más recientes", "Most recent"),
        SortKey::Title => tr("Título (A-Z)", "Title (A-Z)"),
        SortKey::PageCount => tr("Más páginas", "Most pages"),
        SortKey::Size => tr("Tamaño", "Size"),
        SortKey::AddedAt => tr("Fecha de alta", "Date added"),
    }
}

/// Etiqueta visible del estado de un documento.
///
/// La comparten la biblioteca y la CLI: un mismo estado no debe llamarse de dos
/// formas según por dónde se mire.
#[must_use]
pub fn status_label(status: DocumentStatus) -> &'static str {
    match status {
        DocumentStatus::Pending => tr("Pendiente", "Pending"),
        DocumentStatus::Extracting => tr("Indexando", "Indexing"),
        DocumentStatus::Ready => tr("Listo", "Ready"),
        DocumentStatus::Failed => tr("No se pudo leer", "Failed to read"),
        DocumentStatus::Missing => tr("Archivo faltante", "Missing file"),
        DocumentStatus::Stale => tr("Desactualizado", "Stale"),
    }
}

/// Abrevia un hash hexadecimal largo conservando prefijo y sufijo legibles.
fn short_hash(hash: &str) -> String {
    let chars: Vec<char> = hash.chars().collect();
    if chars.len() <= 24 {
        return hash.to_owned();
    }
    let head: String = chars.iter().take(12).collect();
    let tail: String = chars.iter().skip(chars.len() - 8).collect();
    format!("{head}…{tail}")
}

pub(crate) fn status_style(status: DocumentStatus) -> (Color32, &'static str) {
    let color = match status {
        DocumentStatus::Pending => Theme::text_muted(),
        DocumentStatus::Extracting => Theme::warning(),
        DocumentStatus::Ready => Theme::success(),
        DocumentStatus::Failed => Theme::danger(),
        DocumentStatus::Missing => Theme::danger(),
        DocumentStatus::Stale => Theme::warning(),
    };
    (color, status_label(status))
}

#[derive(Clone, Copy)]
pub(crate) struct Tint {
    pub(crate) spine: Color32,
    pub(crate) paper: Color32,
}

/// Seis tintes de portada del estudio, asignados de forma estable por id.
///
/// `spine` se pinta como tinta sobre `paper` (el lomo y las líneas del
/// facsímil), así que cada par tiene que cumplir AA (≥ 4,5:1). Se conserva el
/// matiz y la saturación del estudio; solo se bajó la luminosidad del lomo
/// hasta que la tinta resultó legible sobre su papel.
const TINTS: [Tint; 6] = [
    Tint {
        spine: Color32::from_rgb(0x86, 0x61, 0x32),
        paper: Color32::from_rgb(0xf4, 0xec, 0xd9),
    },
    Tint {
        spine: Color32::from_rgb(0x5d, 0x70, 0x52),
        paper: Color32::from_rgb(0xee, 0xf1, 0xe6),
    },
    Tint {
        spine: Color32::from_rgb(0x51, 0x6c, 0x84),
        paper: Color32::from_rgb(0xea, 0xef, 0xf3),
    },
    Tint {
        spine: Color32::from_rgb(0x8f, 0x5a, 0x47),
        paper: Color32::from_rgb(0xf5, 0xe9, 0xe2),
    },
    Tint {
        spine: Color32::from_rgb(0x84, 0x5c, 0x72),
        paper: Color32::from_rgb(0xf2, 0xea, 0xf0),
    },
    Tint {
        spine: Color32::from_rgb(0x75, 0x68, 0x44),
        paper: Color32::from_rgb(0xf3, 0xed, 0xdf),
    },
];

pub(crate) fn tint_for(id: &str) -> Tint {
    // FNV-1a de 64 bits: estable entre ejecuciones y sin dependencias.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in id.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    TINTS[(hash % TINTS.len() as u64) as usize]
}

pub(crate) fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let value = bytes as f64;
    let text = if value < KB {
        format!("{bytes} B")
    } else if value < MB {
        format!("{:.0} KB", value / KB)
    } else if value < GB {
        format!("{:.1} MB", value / MB)
    } else {
        format!("{:.1} GB", value / GB)
    };
    text.replace('.', ",")
}

#[cfg(test)]
mod tests;
