//! Shell y retícula de la biblioteca.
//!
//! La UI no lee archivos ni conoce el catálogo: recibe documentos ya cargados y
//! devuelve acciones. El estado efímero (filtro, búsqueda, modo) vive aquí.

mod details;
mod sidebar;

#[cfg(test)]
use details::render_bulk_details;
use details::render_details;
use sidebar::render_sidebar;

use egui::{Align, Color32, Layout, Rect, RichText, Rounding, Stroke, Vec2};
use woffices_core::{DocumentScope, DocumentStatus, OcrJobStatus, SortKey, TextSource};

use crate::i18n::tr;
use crate::icons;
use crate::settings::UiThemePreference;
use crate::theme::Theme;

const SIDEBAR_WIDTH: f32 = 248.0;
const SIDEBAR_RAIL_WIDTH: f32 = 76.0;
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
const CARD_TEXT_HEIGHT: f32 = 62.0;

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
    pub ocr_jobs: std::collections::HashMap<String, OcrJobStatus>,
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
            ocr_jobs: std::collections::HashMap::new(),
        }
    }
}

/// Acción que la biblioteca delega al anfitrión.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LibraryAction {
    Open(String),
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
    thumbnails: &std::collections::HashMap<String, egui::TextureId>,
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
                    let short = if title.chars().count() > 28 {
                        let mut t: String = title.chars().take(27).collect();
                        t.push('…');
                        t
                    } else {
                        title.to_owned()
                    };
                    format!(
                        "{}  {}: {short}",
                        icons::ARROW_LEFT,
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

/// Botón primario de la barra superior con altura unificada (`CONTROL_HEIGHT`).
fn topbar_primary_button(
    ui: &mut egui::Ui,
    label: &str,
    square_icon: bool,
    enabled: bool,
) -> egui::Response {
    ui.scope(|ui| {
        let visuals = ui.visuals_mut();
        visuals.widgets.inactive.weak_bg_fill = Theme::accent_fill();
        visuals.widgets.inactive.bg_fill = Theme::accent_fill();
        visuals.widgets.hovered.weak_bg_fill = Theme::accent_fill_hover();
        visuals.widgets.hovered.bg_fill = Theme::accent_fill_hover();
        visuals.widgets.active.weak_bg_fill = Theme::accent_fill_hover();
        visuals.widgets.active.bg_fill = Theme::accent_fill_hover();
        let button = egui::Button::new(Theme::semibold(label, 12.5).color(Color32::WHITE))
            .stroke(Stroke::NONE)
            .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
        let min_size = if square_icon {
            Vec2::splat(CONTROL_HEIGHT)
        } else {
            Vec2::new(0.0, CONTROL_HEIGHT)
        };
        let response = ui
            .add_enabled(enabled, button.min_size(min_size))
            .on_hover_cursor(if enabled {
                egui::CursorIcon::PointingHand
            } else {
                egui::CursorIcon::Default
            });
        if response.has_focus() {
            crate::theme::paint_focus_ring(
                ui.painter(),
                response.rect,
                Rounding::same(crate::theme::RADIUS_CONTROL),
            );
        }
        response
    })
    .inner
}

/// Botón fantasma de la barra superior con la misma altura que el buscador (`34 px`).
fn topbar_ghost_button(ui: &mut egui::Ui, label: &str, square_icon: bool) -> egui::Response {
    let min_size = if square_icon {
        Vec2::splat(CONTROL_HEIGHT)
    } else {
        Vec2::new(0.0, CONTROL_HEIGHT)
    };
    let button = egui::Button::new(RichText::new(label).size(12.0).color(Theme::text_primary()))
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(crate::theme::RADIUS_CONTROL))
        .min_size(min_size);
    let response = ui
        .add(button)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.has_focus() {
        crate::theme::paint_focus_ring(
            ui.painter(),
            response.rect,
            Rounding::same(crate::theme::RADIUS_CONTROL),
        );
    }
    response
}

/// Indica si los botones de la barra superior caben con su texto y dejan al
/// buscador al menos [`MIN_SEARCH_WIDTH`] puntos.
///
/// Mide el texto con la fuente real del tema, así que sirve con cualquier
/// tamaño de ventana, escala o traducción de las etiquetas.
fn topbar_theme_chip(theme: UiThemePreference) -> (&'static str, &'static str) {
    match theme {
        UiThemePreference::System => (icons::CIRCLE_HALF, tr("Sistema", "System")),
        UiThemePreference::Dark => (icons::MOON, tr("Obsidiana", "Obsidian")),
        UiThemePreference::WarmDark => (icons::MOON, tr("Noche cálida", "Warm night")),
        UiThemePreference::Light => (icons::SUN, tr("Papel claro", "Warm paper")),
    }
}

fn render_topbar_theme_menu(
    ui: &mut egui::Ui,
    button_text: &str,
    active_label: &str,
    current: UiThemePreference,
    compact: bool,
) -> Option<UiThemePreference> {
    let popup_id = egui::Id::new("topbar_theme_menu");
    let is_open = ui.memory(|mem| mem.is_popup_open(popup_id));
    let tooltip = if crate::i18n::is_english() {
        format!("Interface theme: {active_label}")
    } else {
        format!("Tema de la interfaz: {active_label}")
    };
    let response = topbar_ghost_button(ui, button_text, compact).on_hover_text(tooltip);
    if response.clicked() {
        ui.memory_mut(|mem| mem.toggle_popup(popup_id));
    }
    if !is_open {
        return None;
    }

    const MENU_WIDTH: f32 = 244.0;
    let anchor = egui::pos2(response.rect.right(), response.rect.bottom() + 6.0);
    let mut chosen = None;
    let mut close_menu = false;
    let options = [
        (
            UiThemePreference::System,
            tr("Sistema", "System"),
            tr("Sigue a Windows", "Follows Windows"),
        ),
        (
            UiThemePreference::Dark,
            tr("Obsidiana", "Obsidian"),
            tr("Oscuro neutro", "Neutral dark"),
        ),
        (
            UiThemePreference::WarmDark,
            tr("Noche cálida", "Warm night"),
            tr("Espresso nocturno", "Night espresso"),
        ),
        (
            UiThemePreference::Light,
            tr("Papel claro", "Warm paper"),
            tr("Marfil diurno", "Daylight ivory"),
        ),
    ];

    let area_resp = egui::Area::new(popup_id.with("area"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::RIGHT_TOP)
        .fixed_pos(anchor)
        .constrain_to(ui.ctx().screen_rect())
        .show(ui.ctx(), |ui| {
            let frame = crate::theme::context_menu_frame().show(ui, |ui| {
                ui.set_min_width(MENU_WIDTH);
                ui.set_max_width(MENU_WIDTH);
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    ui.label(
                        Theme::semibold(tr("APARIENCIA", "APPEARANCE"), 9.5)
                            .color(Theme::text_muted()),
                    );
                });
                ui.add_space(2.0);
                for (pref, label, subtitle) in options {
                    if theme_menu_row(ui, pref, label, subtitle, pref == current) {
                        chosen = Some(pref);
                        close_menu = true;
                    }
                }
            });
            crate::theme::paint_top_highlight(
                ui.painter(),
                frame.response.rect,
                crate::theme::RADIUS_CARD,
            );
        });

    let esc_pressed = ui.input(|input| input.key_pressed(egui::Key::Escape));
    let clicked_outside = ui.input(|input| input.pointer.any_pressed())
        && !response.contains_pointer()
        && !area_resp.response.contains_pointer();
    if close_menu || esc_pressed || clicked_outside {
        ui.memory_mut(|mem| mem.close_popup());
    }

    chosen
}

fn theme_menu_row(
    ui: &mut egui::Ui,
    pref: UiThemePreference,
    label: &str,
    subtitle: &str,
    active: bool,
) -> bool {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 40.0), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, active, label)
    });
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let rounding = Rounding::same(crate::theme::RADIUS_SM);
        if active {
            painter.rect_filled(rect, rounding, Theme::accent_subtle());
        } else if response.hovered() {
            painter.rect_filled(rect, rounding, Theme::bg_hover());
        }
        if response.has_focus() {
            crate::theme::paint_focus_ring(painter, rect, rounding);
        }

        let center = egui::pos2(rect.left() + 18.0, rect.center().y);
        let radius = 7.0_f32;
        match pref {
            UiThemePreference::System => {
                // Dos semicírculos (oscuro + claro) para comunicar seguimiento automático del SO.
                let mut left_pts = Vec::with_capacity(14);
                let mut right_pts = Vec::with_capacity(14);
                for i in 0..=12 {
                    let angle =
                        std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * (i as f32 / 12.0);
                    left_pts.push(egui::pos2(
                        center.x + radius * angle.cos(),
                        center.y + radius * angle.sin(),
                    ));
                }
                for i in 0..=12 {
                    let angle =
                        -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * (i as f32 / 12.0);
                    right_pts.push(egui::pos2(
                        center.x + radius * angle.cos(),
                        center.y + radius * angle.sin(),
                    ));
                }
                painter.add(egui::Shape::convex_polygon(
                    left_pts,
                    crate::theme::DARK_TOKENS.bg_canvas,
                    Stroke::NONE,
                ));
                painter.add(egui::Shape::convex_polygon(
                    right_pts,
                    crate::theme::LIGHT_TOKENS.bg_canvas,
                    Stroke::NONE,
                ));
                painter.circle_stroke(center, radius, Stroke::new(1.0_f32, Theme::border_strong()));
            }
            UiThemePreference::Dark => {
                painter.circle_filled(center, radius, crate::theme::DARK_TOKENS.bg_canvas);
                painter.circle_stroke(
                    center,
                    radius,
                    Stroke::new(1.0_f32, crate::theme::DARK_TOKENS.border_strong),
                );
            }
            UiThemePreference::WarmDark => {
                painter.circle_filled(center, radius, crate::theme::WARM_DARK_TOKENS.bg_canvas);
                painter.circle_stroke(
                    center,
                    radius,
                    Stroke::new(1.25_f32, crate::theme::WARM_DARK_TOKENS.accent),
                );
            }
            UiThemePreference::Light => {
                painter.circle_filled(center, radius, crate::theme::LIGHT_TOKENS.bg_canvas);
                painter.circle_stroke(
                    center,
                    radius,
                    Stroke::new(1.0_f32, crate::theme::LIGHT_TOKENS.border_strong),
                );
            }
        }

        let text_left = rect.left() + 34.0;
        painter.text(
            egui::pos2(text_left, rect.top() + 14.0),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(12.0),
            Theme::text_primary(),
        );
        painter.text(
            egui::pos2(text_left, rect.top() + 27.5),
            egui::Align2::LEFT_CENTER,
            subtitle,
            egui::FontId::proportional(10.0),
            Theme::text_muted(),
        );
        if active {
            painter.text(
                egui::pos2(rect.right() - 12.0, rect.center().y),
                egui::Align2::RIGHT_CENTER,
                icons::CHECK,
                egui::FontId::proportional(12.0),
                Theme::accent_text(),
            );
        }
    }
    response.clicked()
}

fn topbar_buttons_fit(ui: &egui::Ui, labels: &[String]) -> bool {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let padding = 2.0 * ui.spacing().button_padding.x;
    let spacing = ui.spacing().item_spacing.x;
    let buttons: f32 = labels
        .iter()
        .map(|label| {
            let galley =
                ui.fonts(|fonts| fonts.layout_no_wrap(label.clone(), font.clone(), Color32::WHITE));
            galley.size().x + padding
        })
        .sum();
    let needed = buttons + spacing * labels.len() as f32 + MIN_SEARCH_WIDTH;
    ui.available_width() >= needed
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

/// «1 documento», «2 documentos»: el recuento no deforma el sustantivo.
fn count_label(count: u64, one: &str, many: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else {
        format!("{count} {many}")
    }
}

fn render_status_bar(
    ctx: &egui::Context,
    view: &LibraryView,
    counts: &LibraryCounts,
    visible: usize,
    importing: bool,
    action: &mut Option<LibraryAction>,
) {
    egui::TopBottomPanel::bottom("library_status")
        .show_separator_line(false)
        .frame(
            egui::Frame::none()
                .fill(Theme::bg_canvas())
                .inner_margin(egui::Margin::symmetric(24.0, 8.0)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{} · {} · {}",
                        count_label(
                            counts.all as u64,
                            tr("documento", "document"),
                            tr("documentos", "documents"),
                        ),
                        count_label(counts.pages, tr("página", "page"), tr("páginas", "pages"),),
                        format_bytes(counts.size)
                    ))
                    .size(11.0)
                    .color(Theme::text_secondary()),
                );

                if visible != counts.all {
                    ui.label(
                        RichText::new(if crate::i18n::is_english() {
                            format!("Showing {visible} of {}", counts.all)
                        } else {
                            format!("Mostrando {visible} de {}", counts.all)
                        })
                        .size(11.0)
                        .color(Theme::text_secondary()),
                    );
                }

                if counts.broken() > 0 {
                    ui.label(
                        RichText::new(if crate::i18n::is_english() {
                            format!("{} need attention", counts.broken())
                        } else {
                            format!("{} necesitan atención", counts.broken())
                        })
                        .size(11.0)
                        .color(Theme::danger()),
                    );
                }

                if view.ingest_paused {
                    let bg = crate::theme::lerp_color(Theme::bg_surface(), Theme::warning(), 0.14);
                    let border =
                        crate::theme::lerp_color(Theme::bg_surface(), Theme::warning(), 0.35);
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!(
                                    "{}  {}",
                                    icons::PAUSE,
                                    tr("Ingesta en pausa · Reanudar", "Ingestion paused · Resume")
                                ))
                                .size(10.5)
                                .color(Theme::warning()),
                            )
                            .fill(bg)
                            .stroke(Stroke::new(1.0_f32, border))
                            .rounding(Rounding::same(crate::theme::RADIUS_PILL)),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(tr(
                            "Reanudar vigilancia, reconciliaciones y extracción de texto",
                            "Resume watching, reconciliation, and text extraction",
                        ))
                        .clicked()
                    {
                        *action = Some(LibraryAction::ToggleIngestPaused);
                    }
                } else if importing
                    && ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!(
                                    "{}  {}",
                                    icons::PAUSE,
                                    tr("Pausar ingesta", "Pause ingestion")
                                ))
                                .size(10.5)
                                .color(Theme::text_secondary()),
                            )
                            .fill(Theme::bg_subtle())
                            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                            .rounding(Rounding::same(crate::theme::RADIUS_PILL)),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(tr(
                            "Pausar la ingesta automática en segundo plano",
                            "Pause automatic background ingestion",
                        ))
                        .clicked()
                {
                    *action = Some(LibraryAction::ToggleIngestPaused);
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if status_shortcut_hint(
                        ui,
                        tr("Atajos", "Shortcuts"),
                        "F1",
                        tr("Ver atajos de teclado (F1)", "View keyboard shortcuts (F1)"),
                    ) {
                        *action = Some(LibraryAction::ShowShortcuts);
                    }
                    ui.label(RichText::new("·").size(10.5).color(Theme::text_muted()));
                    if status_shortcut_hint(
                        ui,
                        tr("Comandos", "Commands"),
                        "Ctrl K",
                        tr(
                            "Abrir la paleta de comandos (Ctrl+K)",
                            "Open command palette (Ctrl+K)",
                        ),
                    ) {
                        *action = Some(LibraryAction::OpenPalette);
                    }
                });
            });
        });
}

fn status_shortcut_hint(ui: &mut egui::Ui, label: &str, keys: &str, tooltip: &str) -> bool {
    let label_font = egui::FontId::proportional(10.5);
    let keys_font = egui::FontId::monospace(9.0);
    let gap = 5.0_f32;
    let pad_x = 6.0_f32;
    let label_w = ui
        .fonts(|f| f.layout_no_wrap(label.to_owned(), label_font.clone(), Color32::WHITE))
        .size()
        .x;
    let keys_w = ui
        .fonts(|f| f.layout_no_wrap(keys.to_owned(), keys_font.clone(), Color32::WHITE))
        .size()
        .x;
    let pill_w = keys_w + 8.0;
    let total_w = pad_x + label_w + gap + pill_w + pad_x;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(total_w, 20.0), egui::Sense::click());
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip);

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let rounding = Rounding::same(crate::theme::RADIUS_SM);
        if response.hovered() {
            painter.rect_filled(rect, rounding, Theme::bg_hover());
        }
        if response.has_focus() {
            crate::theme::paint_focus_ring(painter, rect, rounding);
        }
        let text_color = if response.hovered() {
            Theme::text_primary()
        } else {
            Theme::text_muted()
        };
        painter.text(
            egui::pos2(rect.left() + pad_x, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            label_font,
            text_color,
        );
        let pill_rect = Rect::from_center_size(
            egui::pos2(rect.right() - pad_x - pill_w * 0.5, rect.center().y),
            Vec2::new(pill_w, 16.0),
        );
        painter.rect(
            pill_rect,
            Rounding::same(crate::theme::RADIUS_XS),
            Theme::bg_card(),
            Stroke::new(1.0_f32, Theme::border_subtle()),
        );
        painter.text(
            pill_rect.center(),
            egui::Align2::CENTER_CENTER,
            keys,
            keys_font,
            text_color,
        );
    }

    response.clicked()
}

fn render_header(
    ui: &mut egui::Ui,
    view: &mut LibraryView,
    documents: &[LibraryDocument],
    folders: &[FolderNode],
    active_list: Option<&ReadingListSummary>,
    action: &mut Option<LibraryAction>,
) {
    // Buscamos la cabecera; cuando hay una carpeta seleccionada se muestran
    // migas de pan clicables arriba del título.
    let folder_trail = if view.search.trim().is_empty() && active_list.is_none() {
        view.folder
            .as_deref()
            .map(|active| folder_breadcrumbs(active, folders))
    } else {
        None
    };
    let (eyebrow, title) = if !view.search.trim().is_empty() {
        (None, tr("Resultados", "Results").to_owned())
    } else if let Some(list) = active_list {
        (
            Some(tr("LISTA DE LECTURA", "READING LIST")),
            list.name.clone(),
        )
    } else if let Some(trail) = &folder_trail {
        let leaf_title = trail
            .last()
            .map(|(_, label)| label.clone())
            .unwrap_or_default();
        (Some(tr("CARPETA", "FOLDER")), leaf_title)
    } else if let Some(tag) = view.tag.as_deref() {
        (Some(tr("ETIQUETA", "TAG")), tag.to_owned())
    } else if view.only_scanned {
        (
            Some(tr("ESTADO", "STATUS")),
            tr("Sin texto", "No text").to_owned(),
        )
    } else if let Some(status) = view.status {
        (
            Some(tr("ESTADO", "STATUS")),
            match status {
                DocumentStatus::Missing => tr("Archivos faltantes", "Missing files").to_owned(),
                other => status_label(other).to_owned(),
            },
        )
    } else {
        (
            None,
            match view.filter {
                DocumentScope::All => tr("Biblioteca", "Library").to_owned(),
                other => scope_label(other).to_owned(),
            },
        )
    };
    let pages: u64 = documents.iter().map(|doc| u64::from(doc.page_count)).sum();
    let subtitle = if let Some(list) = active_list {
        if list.total == 0 {
            tr(
                "Lista vacía · añade PDFs desde el panel de detalles",
                "Empty list · add PDFs from the details panel",
            )
            .to_owned()
        } else if crate::i18n::is_english() {
            format!(
                "{} / {} read · {}% · {} pages left",
                list.read_count,
                list.total,
                list.progress_percent(),
                list.pages_remaining
            )
        } else {
            format!(
                "{} / {} leídos · {} % · {} pág. restantes",
                list.read_count,
                list.total,
                list.progress_percent(),
                list.pages_remaining
            )
        }
    } else {
        format!(
            "{} · {}",
            count_label(
                documents.len() as u64,
                tr("documento", "document"),
                tr("documentos", "documents"),
            ),
            count_label(pages, tr("página", "page"), tr("páginas", "pages"))
        )
    };
    let stacked = ui.available_width() < if active_list.is_some() { 760.0 } else { 560.0 };
    let show_clear_missing = view.status == Some(DocumentStatus::Missing) && !documents.is_empty();
    let clear_missing_label = format!(
        "{} {} ({})",
        icons::TRASH,
        tr("Quitar faltantes", "Remove missing"),
        documents.len()
    );
    let show_run_ocr_all = view.only_scanned
        && view.ocr_available
        && view.search.trim().is_empty()
        && active_list.is_none()
        && !documents.is_empty();
    let run_ocr_all_label = format!(
        "{}  {} ({})",
        icons::FILE_TEXT,
        tr("Reconocer todos (OCR)", "Recognize all (OCR)"),
        documents.len()
    );

    if stacked {
        header_title_block(
            ui,
            eyebrow,
            &title,
            &subtitle,
            folder_trail.as_deref(),
            view,
        );
        if let Some(list) = active_list {
            render_reading_list_progress_bar(ui, list);
            ui.add_space(10.0);
            render_reading_list_actions(ui, list, documents.len(), action);
        }
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if active_list.is_some() {
                ui.label(
                    RichText::new(tr("Orden manual", "Manual order"))
                        .size(11.0)
                        .color(Theme::text_muted()),
                );
            } else {
                sort_dropdown(ui, &mut view.sort);
            }
            segmented_view_toggle(ui, &mut view.mode);
            if show_run_ocr_all
                && crate::theme::ghost_button(ui, &run_ocr_all_label, false).clicked()
            {
                *action = Some(LibraryAction::RunOcrBatch(
                    documents.iter().map(|d| d.id.clone()).collect(),
                ));
            }
            if show_clear_missing && clear_missing_button(ui, &clear_missing_label) {
                *action = Some(LibraryAction::ClearMissing);
            }
        });
    } else {
        // Anclar la altura evita que `Layout::right_to_left(Align::Center)` consuma
        // todo el alto restante del panel central y empuje la retícula/lista fuera.
        let header_h = if active_list.is_some() {
            88.0
        } else if eyebrow.is_some() || folder_trail.is_some() {
            76.0
        } else {
            56.0
        };
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), header_h),
            Layout::right_to_left(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                segmented_view_toggle(ui, &mut view.mode);
                if active_list.is_some() {
                    ui.label(
                        RichText::new(tr("Orden manual", "Manual order"))
                            .size(11.0)
                            .color(Theme::text_muted()),
                    );
                } else {
                    sort_dropdown(ui, &mut view.sort);
                }
                if show_run_ocr_all
                    && crate::theme::ghost_button(ui, &run_ocr_all_label, false).clicked()
                {
                    *action = Some(LibraryAction::RunOcrBatch(
                        documents.iter().map(|d| d.id.clone()).collect(),
                    ));
                }
                if show_clear_missing && clear_missing_button(ui, &clear_missing_label) {
                    *action = Some(LibraryAction::ClearMissing);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    header_title_block(
                        ui,
                        eyebrow,
                        &title,
                        &subtitle,
                        folder_trail.as_deref(),
                        view,
                    );
                });
            },
        );
        if let Some(list) = active_list {
            render_reading_list_progress_bar(ui, list);
            ui.add_space(10.0);
            render_reading_list_actions(ui, list, documents.len(), action);
        }
    }
}

fn render_reading_list_progress_bar(ui: &mut egui::Ui, list: &ReadingListSummary) {
    if list.total == 0 {
        return;
    }
    let ratio = list.progress_ratio();
    let bar_w = ui.available_width().clamp(120.0, 420.0);
    let (track, _) = ui.allocate_exact_size(Vec2::new(bar_w, 4.0), egui::Sense::hover());
    if ui.is_rect_visible(track) {
        let painter = ui.painter();
        let rounding = Rounding::same(crate::theme::RADIUS_PILL);
        painter.rect_filled(track, rounding, Theme::bg_subtle());
        if ratio > 0.0 {
            let fill_color = if list.read_count >= list.total {
                Theme::success()
            } else {
                Theme::accent_fill()
            };
            painter.rect_filled(
                Rect::from_min_size(track.min, Vec2::new((track.width() * ratio).max(4.0), 4.0)),
                rounding,
                fill_color,
            );
        }
    }
}

fn render_reading_list_actions(
    ui: &mut egui::Ui,
    list: &ReadingListSummary,
    visible_docs: usize,
    action: &mut Option<LibraryAction>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
        let has_docs = visible_docs > 0;
        let continue_label = format!(
            "{}  {}",
            icons::PLAY,
            tr("Continuar lista", "Continue list")
        );
        let continue_resp = ui
            .scope(|ui| {
                let visuals = ui.visuals_mut();
                visuals.widgets.inactive.weak_bg_fill = Theme::accent_fill();
                visuals.widgets.inactive.bg_fill = Theme::accent_fill();
                visuals.widgets.hovered.weak_bg_fill = Theme::accent_fill_hover();
                visuals.widgets.hovered.bg_fill = Theme::accent_fill_hover();
                visuals.widgets.active.weak_bg_fill = Theme::accent_fill_hover();
                visuals.widgets.active.bg_fill = Theme::accent_fill_hover();
                ui.add_enabled(
                    has_docs,
                    egui::Button::new(Theme::semibold(continue_label, 12.0).color(Color32::WHITE))
                        .stroke(Stroke::NONE)
                        .rounding(Rounding::same(crate::theme::RADIUS_CONTROL))
                        .min_size(Vec2::new(0.0, 30.0)),
                )
            })
            .inner
            .on_hover_text(tr(
                "Abre el primer documento no leído en su última página",
                "Opens the first unread document at its last page",
            ));
        if continue_resp.clicked() {
            *action = Some(LibraryAction::ContinueReadingList(list.id.clone()));
        }

        let tabs_label = format!(
            "{}  {}",
            icons::SQUARES_FOUR,
            tr("Abrir en pestañas", "Open in tabs")
        );
        if ui
            .add_enabled(
                has_docs,
                egui::Button::new(
                    RichText::new(tabs_label)
                        .size(12.0)
                        .color(Theme::text_primary()),
                )
                .fill(Theme::bg_card())
                .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                .rounding(Rounding::same(crate::theme::RADIUS_CONTROL))
                .min_size(Vec2::new(0.0, 30.0)),
            )
            .on_hover_text(tr(
                "Abre los documentos de la lista en pestañas en este orden",
                "Opens documents from this list in tabs in this order",
            ))
            .clicked()
        {
            *action = Some(LibraryAction::OpenReadingListInTabs(list.id.clone()));
        }

        let merge_label = format!("{}  {}", icons::FILE_PLUS, tr("Unir en PDF", "Merge PDF"));
        if ui
            .add_enabled(
                visible_docs >= 2,
                egui::Button::new(
                    RichText::new(merge_label)
                        .size(12.0)
                        .color(Theme::text_primary()),
                )
                .fill(Theme::bg_card())
                .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                .rounding(Rounding::same(crate::theme::RADIUS_CONTROL))
                .min_size(Vec2::new(0.0, 30.0)),
            )
            .on_hover_text(tr(
                "Combina los PDFs de la lista en un único archivo siguiendo este orden",
                "Merges the PDFs in this list into one file in this order",
            ))
            .clicked()
        {
            *action = Some(LibraryAction::MergeReadingListPdf(list.id.clone()));
        }
    });
}

fn clear_missing_button(ui: &mut egui::Ui, label: &str) -> bool {
    let danger = Theme::danger();
    ui.add(
        egui::Button::new(RichText::new(label).size(12.0).color(danger))
            .fill(danger.gamma_multiply(0.10))
            .stroke(Stroke::new(1.0_f32, danger.gamma_multiply(0.45)))
            .rounding(Rounding::same(crate::theme::RADIUS_CONTROL)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .on_hover_text(tr(
        "Quita del catálogo las referencias faltantes; no borra archivos del disco",
        "Removes missing references from the catalog; does not delete files from disk",
    ))
    .clicked()
}

/// Construye la cadena de migas de pan desde la raíz hasta `active_path`.
fn folder_breadcrumbs(active_path: &str, folders: &[FolderNode]) -> Vec<(String, String)> {
    let mut trail = Vec::new();
    let mut current = Some(active_path.to_owned());
    let mut guard = 0_usize;
    while let Some(target) = current.take() {
        if guard > 32 {
            break;
        }
        guard += 1;
        let key = woffices_core::normalize_folder_key(&target);
        if let Some(node) = folders
            .iter()
            .find(|n| woffices_core::normalize_folder_key(&n.path) == key)
        {
            trail.push((node.path.clone(), node.label.clone()));
            current = node.parent_path.clone();
        } else {
            let fallback = target
                .rsplit(['\\', '/'])
                .find(|s| !s.is_empty())
                .unwrap_or(&target)
                .to_owned();
            trail.push((target, fallback));
        }
    }
    trail.reverse();
    trail
}

fn header_title_block(
    ui: &mut egui::Ui,
    eyebrow: Option<&str>,
    title: &str,
    subtitle: &str,
    folder_trail: Option<&[(String, String)]>,
    view: &mut LibraryView,
) {
    ui.vertical(|ui| {
        if let Some(trail) = folder_trail {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let root_btn = ui
                    .add(
                        egui::Label::new(
                            RichText::new(tr("Biblioteca", "Library"))
                                .size(10.5)
                                .color(Theme::text_muted()),
                        )
                        .sense(egui::Sense::click()),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if root_btn.clicked() {
                    view.folder = None;
                }
                for (idx, (path, label)) in trail.iter().enumerate() {
                    ui.label(RichText::new("›").size(10.5).color(Theme::text_muted()));
                    let is_last = idx + 1 == trail.len();
                    let text = RichText::new(label).size(10.5).color(if is_last {
                        Theme::text_secondary()
                    } else {
                        Theme::text_muted()
                    });
                    if is_last {
                        ui.label(text);
                    } else {
                        let crumb = ui
                            .add(egui::Label::new(text).sense(egui::Sense::click()))
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if crumb.clicked() {
                            view.folder = Some(path.clone());
                        }
                    }
                }
            });
        } else if let Some(eyebrow) = eyebrow {
            ui.label(Theme::semibold(eyebrow, 9.5).color(Theme::text_muted()));
        }
        ui.label(Theme::display_bold(title, 26.0).color(Theme::text_primary()));
        ui.label(
            RichText::new(subtitle)
                .size(11.5)
                .color(Theme::text_secondary()),
        );
    });
}

/// Desplegable de orden con la misma altura (`34 px`), radio y superficie que
/// el selector segmentado de vista.
fn sort_dropdown(ui: &mut egui::Ui, sort: &mut SortKey) {
    let popup_id = ui.make_persistent_id("library_sort_popup");
    let is_open = ui.memory(|mem| mem.is_popup_open(popup_id));
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(SORT_DROPDOWN_WIDTH, CONTROL_HEIGHT),
        egui::Sense::click(),
    );
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tr("Orden de la lista", "Sort order"));
    let hover_t = ui.ctx().animate_bool_with_time(
        response.id.with("hover"),
        response.hovered() || is_open,
        Theme::anim_time(0.12),
    );
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let rounding = Rounding::same(crate::theme::RADIUS_CONTROL);
        let fill = crate::theme::lerp_color(Theme::bg_subtle(), Theme::bg_hover(), hover_t);
        let border = if is_open {
            Theme::border_card()
        } else {
            Theme::border_subtle()
        };
        painter.rect(rect, rounding, fill, Stroke::new(1.0_f32, border));
        if response.has_focus() {
            crate::theme::paint_focus_ring(painter, rect, rounding);
        }
        painter.text(
            egui::pos2(rect.left() + 12.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            sort_label(*sort),
            egui::FontId::proportional(12.0),
            Theme::text_primary(),
        );
        painter.text(
            egui::pos2(rect.right() - 12.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            icons::CARET_DOWN,
            egui::FontId::proportional(11.5),
            Theme::text_muted(),
        );
    }
    if response.clicked() {
        ui.memory_mut(|mem| mem.toggle_popup(popup_id));
    }

    egui::popup::popup_below_widget(
        ui,
        popup_id,
        &response,
        egui::PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
            ui.set_min_width(SORT_DROPDOWN_WIDTH + 12.0);
            ui.set_max_width(SORT_DROPDOWN_WIDTH + 12.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            for option in [
                SortKey::RecentActivity,
                SortKey::Title,
                SortKey::PageCount,
                SortKey::Size,
                SortKey::AddedAt,
            ] {
                let selected = *sort == option;
                let width = ui.available_width();
                let (row_rect, row_resp) =
                    ui.allocate_exact_size(Vec2::new(width, 28.0), egui::Sense::click());
                let row_resp = row_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                if ui.is_rect_visible(row_rect) {
                    let painter = ui.painter();
                    let row_rounding = Rounding::same(crate::theme::RADIUS_SM);
                    if selected {
                        painter.rect_filled(row_rect, row_rounding, Theme::accent_subtle());
                    } else if row_resp.hovered() {
                        painter.rect_filled(row_rect, row_rounding, Theme::bg_hover());
                    }
                    if selected {
                        painter.text(
                            egui::pos2(row_rect.left() + 8.0, row_rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            icons::CHECK,
                            egui::FontId::proportional(11.5),
                            Theme::accent_text(),
                        );
                    }
                    painter.text(
                        egui::pos2(row_rect.left() + 26.0, row_rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        sort_label(option),
                        egui::FontId::proportional(12.0),
                        if selected {
                            Theme::text_primary()
                        } else {
                            Theme::text_secondary()
                        },
                    );
                }
                if row_resp.clicked() {
                    *sort = option;
                    ui.memory_mut(|mem| mem.close_popup());
                }
            }
        },
    );
}

/// Selector segmentado en cápsula (`34 px` exactos) para alternar entre Cuadrícula y Lista.
///
/// Mide sus dos segmentos y los posiciona de izquierda a derecha sobre un único
/// rectángulo fijo para que nunca se estire ni se invierta dentro de `right_to_left`.
fn segmented_view_toggle(ui: &mut egui::Ui, mode: &mut LibraryMode) {
    let items = [
        (
            LibraryMode::Grid,
            icons::SQUARES_FOUR,
            tr("Cuadrícula", "Grid"),
        ),
        (LibraryMode::List, icons::LIST, tr("Lista", "List")),
    ];
    let icon_font = egui::FontId::proportional(12.5);
    let label_font = egui::FontId::proportional(12.0);
    let pad = 3.0_f32;
    let gap = 2.0_f32;
    let seg_pad_x = 10.0_f32;
    let icon_gap = 5.0_f32;
    let inner_h = CONTROL_HEIGHT - pad * 2.0;

    let metrics = items.map(|(_, icon, label)| {
        let icon_w = ui
            .fonts(|f| f.layout_no_wrap(icon.to_owned(), icon_font.clone(), Color32::WHITE))
            .size()
            .x;
        let label_w = ui
            .fonts(|f| f.layout_no_wrap(label.to_owned(), label_font.clone(), Color32::WHITE))
            .size()
            .x;
        let seg_w = seg_pad_x + icon_w + icon_gap + label_w + seg_pad_x;
        (icon_w, seg_w)
    });

    let total_w = pad * 2.0 + metrics.iter().map(|(_, w)| *w).sum::<f32>() + gap;
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(total_w, CONTROL_HEIGHT), egui::Sense::hover());

    if ui.is_rect_visible(rect) {
        ui.painter().rect(
            rect,
            Rounding::same(crate::theme::RADIUS_CONTROL),
            Theme::bg_subtle(),
            Stroke::new(1.0_f32, Theme::border_subtle()),
        );
    }

    let mut x = rect.left() + pad;
    for ((target, icon, label), (icon_w, seg_w)) in items.into_iter().zip(metrics) {
        let seg_rect =
            Rect::from_min_size(egui::pos2(x, rect.top() + pad), Vec2::new(seg_w, inner_h));
        x += seg_w + gap;

        let click = ui
            .interact(
                seg_rect,
                ui.id().with(("view_mode_seg", label)),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);

        if ui.is_rect_visible(seg_rect) {
            let active = *mode == target;
            let painter = ui.painter();
            let rounding = Rounding::same(crate::theme::RADIUS_SM);
            if active {
                painter.rect(
                    seg_rect,
                    rounding,
                    Theme::bg_card(),
                    Stroke::new(1.0_f32, Theme::border_subtle()),
                );
            } else if click.hovered() {
                painter.rect_filled(seg_rect, rounding, Theme::bg_hover());
            }
            if click.has_focus() {
                crate::theme::paint_focus_ring(painter, seg_rect, rounding);
            }
            let color = if active {
                Theme::text_primary()
            } else if click.hovered() {
                Theme::text_secondary()
            } else {
                Theme::text_muted()
            };
            painter.text(
                egui::pos2(seg_rect.left() + seg_pad_x, seg_rect.center().y),
                egui::Align2::LEFT_CENTER,
                icon,
                icon_font.clone(),
                color,
            );
            painter.text(
                egui::pos2(
                    seg_rect.left() + seg_pad_x + icon_w + icon_gap,
                    seg_rect.center().y,
                ),
                egui::Align2::LEFT_CENTER,
                label,
                label_font.clone(),
                color,
            );
        }

        if click.clicked() {
            *mode = target;
        }
    }
}

/// Métricas de la retícula según la densidad elegida (sin cambiar tipografía).
const fn grid_metrics(compact: bool) -> (f32, f32, f32, f32) {
    if compact {
        (6.0, 12.0, 152.0, 56.0)
    } else {
        (CARD_PAD, GRID_GAP, MIN_CELL, CARD_TEXT_HEIGHT)
    }
}

/// Métricas de la lista según la densidad elegida (sin cambiar tipografía).
const fn list_metrics(compact: bool) -> (f32, f32, f32, f32) {
    if compact {
        (58.0, 4.0, 32.0, 42.0)
    } else {
        (67.0, 6.0, 40.0, 52.0)
    }
}

fn render_grid(
    ui: &mut egui::Ui,
    view: &mut LibraryView,
    documents: &[LibraryDocument],
    thumbnails: &std::collections::HashMap<String, egui::TextureId>,
    reading_list_id: Option<&str>,
    action: &mut Option<LibraryAction>,
) {
    let (card_pad, grid_gap, min_cell, text_height) = grid_metrics(Theme::is_compact_density());
    let available = ui.available_width();
    let columns = (((available + grid_gap) / (min_cell + grid_gap)).floor() as usize).max(1);
    let cell_width =
        ((available - grid_gap * (columns as f32 - 1.0)) / columns as f32).max(min_cell);
    let cover_height = (cell_width - card_pad * 2.0) * COVER_RATIO;
    let card_height = card_pad + cover_height + 8.0 + text_height + card_pad;

    ui.spacing_mut().item_spacing = Vec2::new(grid_gap, grid_gap);
    let rows = documents.len().div_ceil(columns);

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show_rows(ui, card_height, rows, |ui, range| {
            for row in range {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = grid_gap;
                    let start = row * columns;
                    let end = (start + columns).min(documents.len());
                    // Las filas incompletas se centran: con pocos documentos,
                    // una tarjeta suelta pegada a la izquierda deja un vacío
                    // que parece un fallo de carga.
                    let count = (end - start) as f32;
                    let row_width = cell_width * count + grid_gap * (count - 1.0).max(0.0);
                    ui.add_space(((ui.available_width() - row_width) / 2.0).max(0.0));

                    for (offset, doc) in documents[start..end].iter().enumerate() {
                        let order_pos = reading_list_id.map(|_| start + offset);
                        let selected = view.selection.iter().any(|id| id == &doc.id);
                        let response = document_card(
                            ui,
                            doc,
                            CardMetrics {
                                width: cell_width,
                                cover_height,
                                height: card_height,
                                card_pad,
                                ocr_job: view.ocr_jobs.get(&doc.id),
                            },
                            selected,
                            order_pos,
                            thumbnails.get(&doc.id).copied(),
                        );
                        // Un clic abre los detalles; doble clic abre el PDF,
                        // como en el prototipo. Ctrl+clic suma a la selección.
                        handle_document_response(&response, ui, view, doc, action);
                        response.context_menu(|ui| {
                            document_context_menu(
                                ui,
                                view,
                                doc,
                                reading_list_id,
                                order_pos,
                                documents.len(),
                                action,
                            );
                        });
                        response.on_hover_text(doc.path.as_str());
                    }
                });
            }
        });
}

#[derive(Clone, Copy)]
struct CardMetrics<'a> {
    width: f32,
    cover_height: f32,
    height: f32,
    card_pad: f32,
    ocr_job: Option<&'a OcrJobStatus>,
}

fn document_card(
    ui: &mut egui::Ui,
    doc: &LibraryDocument,
    metrics: CardMetrics<'_>,
    selected: bool,
    order_pos: Option<usize>,
    thumbnail: Option<egui::TextureId>,
) -> egui::Response {
    let CardMetrics {
        width,
        cover_height,
        height,
        card_pad,
        ocr_job,
    } = metrics;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hovered = response.hovered();
    let rounding = Rounding::same(crate::theme::RADIUS_CARD);
    let hover_t = ui.ctx().animate_bool_with_time(
        response.id.with("hover"),
        hovered,
        crate::theme::Theme::anim_time(0.14),
    );
    let select_t = ui.ctx().animate_bool_with_time(
        response.id.with("selected"),
        selected,
        crate::theme::Theme::anim_time(0.16),
    );

    if ui.is_rect_visible(rect) {
        let lift = -2.0 * hover_t;
        let cover = Rect::from_min_size(
            rect.min + Vec2::new(card_pad, card_pad + lift),
            Vec2::new(width - card_pad * 2.0, cover_height),
        );
        {
            let painter = ui.painter();
            // Galería «Object-First»: sin caja gris en reposo; halo suave al pasar o seleccionar.
            if hover_t > 0.001 || select_t > 0.001 {
                let hover_fill = crate::theme::lerp_color(
                    Color32::TRANSPARENT,
                    Theme::bg_hover(),
                    hover_t * 0.65,
                );
                let fill = crate::theme::lerp_color(hover_fill, Theme::accent_subtle(), select_t);
                painter.rect_filled(rect, rounding, fill);
            }
            if select_t > 0.001 {
                let stroke =
                    crate::theme::lerp_color(Color32::TRANSPARENT, Theme::accent(), select_t);
                painter.rect_stroke(rect, rounding, Stroke::new(1.5_f32, stroke));
            } else if hover_t > 0.01 {
                let stroke = crate::theme::lerp_color(
                    Color32::TRANSPARENT,
                    Theme::border_subtle(),
                    hover_t * 0.8,
                );
                painter.rect_stroke(rect, rounding, Stroke::new(1.0_f32, stroke));
            }
            if response.has_focus() {
                crate::theme::paint_focus_ring(painter, rect, rounding);
            }

            // Doble sombra ambiental calibrada bajo el objeto portada (difusión + contacto).
            let (contact_shadow, ambient_shadow) = if Theme::is_light_mode() {
                (
                    Color32::from_rgba_unmultiplied(46, 38, 26, (22.0 + 12.0 * hover_t) as u8),
                    Color32::from_rgba_unmultiplied(46, 38, 26, (16.0 + 14.0 * hover_t) as u8),
                )
            } else if Theme::is_warm_dark() {
                (
                    Color32::from_rgba_unmultiplied(10, 6, 2, (92.0 + 28.0 * hover_t) as u8),
                    Color32::from_rgba_unmultiplied(8, 5, 2, (58.0 + 30.0 * hover_t) as u8),
                )
            } else {
                (
                    Color32::from_black_alpha((82.0 + 28.0 * hover_t) as u8),
                    Color32::from_black_alpha((54.0 + 26.0 * hover_t) as u8),
                )
            };
            let cover_rounding = Rounding::same(crate::theme::RADIUS_SM);
            painter.rect_filled(
                cover
                    .translate(Vec2::new(0.0, 5.0 + 3.0 * hover_t))
                    .expand2(Vec2::new(1.5, 0.5)),
                cover_rounding,
                ambient_shadow,
            );
            painter.rect_filled(
                cover.translate(Vec2::new(0.0, 2.0 + 1.0 * hover_t)),
                cover_rounding,
                contact_shadow,
            );

            paint_cover_or_thumbnail(
                painter,
                cover,
                Rounding::same(crate::theme::RADIUS_SM),
                &doc.id,
                6.0,
                thumbnail,
            );

            if let Some(pos) = order_pos {
                let text = format!("#{}", pos + 1);
                let galley = painter.layout_no_wrap(
                    text,
                    egui::FontId::monospace(10.0),
                    Theme::text_primary(),
                );
                let badge_size = Vec2::new((galley.size().x + 10.0).max(22.0), 18.0);
                let badge_rect = Rect::from_min_size(
                    egui::pos2(cover.left() + 8.0, cover.top() + 8.0),
                    badge_size,
                );
                painter.rect_filled(
                    badge_rect,
                    Rounding::same(crate::theme::RADIUS_PILL),
                    Theme::bg_surface().gamma_multiply(0.90),
                );
                painter.rect_stroke(
                    badge_rect,
                    Rounding::same(crate::theme::RADIUS_PILL),
                    Stroke::new(1.0_f32, Theme::border_subtle()),
                );
                painter.galley(
                    badge_rect.center() - galley.size() * 0.5,
                    galley,
                    Theme::text_primary(),
                );
            }

            // Insignia discreta de favorito en la esquina superior derecha de la portada.
            if doc.favorite {
                let badge = Rect::from_center_size(
                    egui::pos2(cover.right() - 12.0, cover.top() + 12.0),
                    Vec2::splat(18.0),
                );
                painter.circle_filled(
                    badge.center(),
                    9.0,
                    Theme::bg_surface().gamma_multiply(0.88),
                );
                painter.text(
                    badge.center(),
                    egui::Align2::CENTER_CENTER,
                    icons::STAR,
                    egui::FontId::proportional(10.5),
                    Theme::warning(),
                );
            }

            // Barra de progreso de lectura (2.5 px) integrada al pie de la portada,
            // retraída lo justo para no invadir el radio de las esquinas inferiores.
            if !doc.read
                && let Some(reading_page) = doc.reading_page
                && doc.page_count > 0
            {
                let progress = (reading_page as f32 / doc.page_count as f32).clamp(0.04, 1.0);
                let inset_x = crate::theme::RADIUS_SM;
                let track = Rect::from_min_max(
                    egui::pos2(cover.left() + inset_x, cover.bottom() - 6.0),
                    egui::pos2(cover.right() - inset_x, cover.bottom() - 3.5),
                );
                let track_rounding = Rounding::same(crate::theme::RADIUS_PILL);
                painter.rect_filled(track, track_rounding, Color32::from_black_alpha(45));
                let fill_rect = Rect::from_min_max(
                    track.min,
                    egui::pos2(track.left() + track.width() * progress, track.max.y),
                );
                let bar_color = crate::theme::lerp_color(
                    crate::theme::lerp_color(Theme::text_secondary(), Theme::accent(), 0.35),
                    Theme::accent(),
                    hover_t.max(select_t),
                );
                painter.rect_filled(fill_rect, track_rounding, bar_color);
            }
        }

        let text_rect = Rect::from_min_max(
            egui::pos2(
                rect.left() + card_pad,
                rect.min.y + card_pad + cover_height + 9.0,
            ),
            egui::pos2(rect.right() - card_pad, rect.bottom() - 4.0),
        );
        let mut text_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(text_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        text_ui.spacing_mut().item_spacing.y = 2.0;

        // Título de hasta 2 líneas limpias antes de truncar.
        let title_text = ellipsize_two_lines(&doc.title, 44);
        text_ui.add(
            egui::Label::new(Theme::semibold(title_text, 12.5).color(Theme::text_primary())).wrap(),
        );

        let author = doc
            .author
            .as_deref()
            .unwrap_or_else(|| tr("Sin autor", "Unknown author"));
        text_ui.add(
            egui::Label::new(
                RichText::new(if crate::i18n::is_english() {
                    format!("{author} · {} pp.", doc.page_count)
                } else {
                    format!("{author} · {} pág.", doc.page_count)
                })
                .size(10.5)
                .color(Theme::text_secondary()),
            )
            .truncate(),
        );

        // Estado silencioso cuando está sano (`Ready`); solo habla si aporta progreso o alerta.
        if doc.status != DocumentStatus::Ready {
            let (color, icon, label) = status_badge(doc.status);
            text_ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(RichText::new(icon).size(10.5).color(color));
                ui.add(egui::Label::new(RichText::new(label).size(10.5).color(color)).truncate());
            });
        } else if let Some(job) = ocr_job {
            let (icon, label, color) = ocr_job_compact_label(job);
            text_ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(RichText::new(icon).size(10.5).color(color));
                ui.add(egui::Label::new(RichText::new(label).size(10.5).color(color)).truncate());
            });
        } else if doc.scanned {
            text_ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(
                    RichText::new(icons::FILE_TEXT)
                        .size(10.5)
                        .color(Theme::warning()),
                );
                ui.label(
                    RichText::new(tr("Sin texto", "No text"))
                        .size(10.5)
                        .color(Theme::warning()),
                );
            });
        } else if doc.text_source == TextSource::Ocr {
            text_ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(
                    RichText::new(icons::FILE_TEXT)
                        .size(10.5)
                        .color(Theme::accent_text()),
                );
                ui.label(RichText::new("OCR").size(10.5).color(Theme::accent_text()));
            });
        } else if doc.read {
            text_ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(
                    RichText::new(icons::CHECK)
                        .size(10.5)
                        .color(Theme::success()),
                );
                ui.label(
                    RichText::new(tr("Leído", "Read"))
                        .size(10.5)
                        .color(Theme::success()),
                );
            });
        } else if let Some(page) = doc.reading_page {
            let shown = page.min(doc.page_count.max(1));
            let page_color = crate::theme::lerp_color(
                Theme::text_muted(),
                Theme::accent_text(),
                hover_t.max(select_t),
            );
            text_ui.label(
                RichText::new(if crate::i18n::is_english() {
                    format!("Page {shown}")
                } else {
                    format!("Pág. {shown}")
                })
                .size(10.0)
                .monospace()
                .color(page_color),
            );
        }
    }

    response
}

fn ellipsize_two_lines(title: &str, max_chars: usize) -> String {
    if title.chars().count() <= max_chars {
        return title.to_owned();
    }
    let mut out: String = title.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn ocr_job_compact_label(job: &OcrJobStatus) -> (&'static str, String, Color32) {
    match job {
        OcrJobStatus::Queued => (
            icons::CLOCK,
            tr("OCR · en cola", "OCR · queued").to_owned(),
            Theme::text_secondary(),
        ),
        OcrJobStatus::Running { done, total } => (
            icons::FILE_TEXT,
            format!("OCR {done}/{total}"),
            Theme::accent_text(),
        ),
        OcrJobStatus::Paused { done, total } => (
            icons::PAUSE,
            if crate::i18n::is_english() {
                format!("OCR {done}/{total} · paused")
            } else {
                format!("OCR {done}/{total} · pausado")
            },
            Theme::warning(),
        ),
        OcrJobStatus::Failed { .. } => (
            icons::WARNING,
            tr("OCR · error", "OCR · failed").to_owned(),
            Theme::danger(),
        ),
    }
}

fn status_badge(status: DocumentStatus) -> (Color32, &'static str, &'static str) {
    let (color, label) = status_style(status);
    let icon = match status {
        DocumentStatus::Ready => icons::CHECK,
        DocumentStatus::Extracting | DocumentStatus::Pending | DocumentStatus::Stale => {
            icons::CLOCK
        }
        DocumentStatus::Failed => icons::X_CIRCLE,
        DocumentStatus::Missing => icons::WARNING,
    };
    (color, icon, label)
}

pub(crate) fn paint_cover_or_thumbnail(
    painter: &egui::Painter,
    cover: Rect,
    rounding: Rounding,
    doc_id: &str,
    spine_width: f32,
    thumbnail: Option<egui::TextureId>,
) {
    if let Some(tex_id) = thumbnail {
        // `RectShape` con `fill_texture_id` recorta la textura al mismo radio
        // que el borde para que las esquinas cuadradas de la miniatura no sobresalgan.
        painter.add(egui::epaint::RectShape {
            rect: cover,
            rounding,
            fill: Color32::WHITE,
            stroke: Stroke::NONE,
            blur_width: 0.0,
            fill_texture_id: tex_id,
            uv: Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        });
        // Pliegue discreto de encuadernación + borde superior sutil en miniaturas reales.
        if cover.width() >= 36.0 {
            let spine_x = cover.left() + spine_width.min(5.0);
            painter.vline(
                spine_x,
                (cover.top() + rounding.nw)..=(cover.bottom() - rounding.sw),
                Stroke::new(1.0_f32, Color32::from_black_alpha(26)),
            );
            painter.vline(
                spine_x + 1.0,
                (cover.top() + rounding.nw)..=(cover.bottom() - rounding.sw),
                Stroke::new(1.0_f32, Color32::from_white_alpha(22)),
            );
        }
        painter.rect_stroke(
            cover,
            rounding,
            Stroke::new(1.0_f32, Theme::border_subtle()),
        );
        crate::theme::paint_top_highlight(painter, cover, rounding.nw);
    } else {
        let tint = tint_for(doc_id);
        painter.rect_filled(cover, rounding, tint.paper);
        painter.rect_filled(
            Rect::from_min_size(cover.min, Vec2::new(spine_width, cover.height())),
            Rounding {
                nw: rounding.nw,
                sw: rounding.sw,
                ne: 0.0,
                se: 0.0,
            },
            tint.spine,
        );
        // Pliegue sutil de encuadernación junto al lomo.
        painter.vline(
            cover.left() + spine_width + 0.5,
            cover.y_range(),
            Stroke::new(1.0_f32, Color32::from_black_alpha(18)),
        );
        painter.rect_stroke(
            cover,
            rounding,
            Stroke::new(1.0_f32, Color32::from_black_alpha(24)),
        );
        paint_cover_facsimile(painter, cover, tint.spine, doc_id);
    }
}

pub(crate) fn paint_cover_facsimile(
    painter: &egui::Painter,
    cover: Rect,
    ink: Color32,
    doc_id: &str,
) {
    let left = cover.left() + 18.0;
    let right = cover.right() - 14.0;
    let width = right - left;
    if width <= 8.0 {
        return;
    }

    let variant = doc_id
        .bytes()
        .fold(0_u8, |acc, b| acc.wrapping_mul(31).wrapping_add(b))
        % 3;

    // Paspartú interior fino estilo editorial.
    let mat = Rect::from_min_max(
        egui::pos2(cover.left() + 13.0, cover.top() + 12.0),
        egui::pos2(cover.right() - 10.0, cover.bottom() - 12.0),
    );
    if variant == 1 && mat.width() > 16.0 && mat.height() > 24.0 {
        painter.rect_stroke(
            mat,
            Rounding::same(crate::theme::RADIUS_XS),
            Stroke::new(1.0_f32, ink.gamma_multiply(0.22)),
        );
    }

    let kicker_y = cover.top() + 22.0;
    painter.line_segment(
        [
            egui::pos2(left, kicker_y),
            egui::pos2(left + width * 0.36, kicker_y),
        ],
        Stroke::new(2.0_f32, ink.gamma_multiply(0.85)),
    );

    let title_y = cover.top() + cover.height() * 0.33;
    let title_stroke = Stroke::new(1.5_f32, ink);
    let ratios: &[f32] = match variant {
        0 => &[0.82, 0.64],
        1 => &[0.74, 0.52, 0.60],
        _ => &[0.88, 0.45],
    };
    for (idx, ratio) in ratios.iter().enumerate() {
        let y = title_y + idx as f32 * 8.5;
        painter.line_segment(
            [egui::pos2(left, y), egui::pos2(left + width * ratio, y)],
            title_stroke,
        );
    }

    let rule_y = cover.bottom() - 38.0;
    painter.line_segment(
        [egui::pos2(left, rule_y), egui::pos2(right, rule_y)],
        Stroke::new(1.0_f32, ink.gamma_multiply(0.30)),
    );
    for (idx, factor) in [0.54_f32, 0.34].into_iter().enumerate() {
        let y = rule_y + 8.0 + idx as f32 * 8.0;
        painter.line_segment(
            [egui::pos2(left, y), egui::pos2(left + width * factor, y)],
            Stroke::new(1.0_f32, ink.gamma_multiply(0.24)),
        );
    }
}

fn render_list(
    ui: &mut egui::Ui,
    view: &mut LibraryView,
    documents: &[LibraryDocument],
    thumbnails: &std::collections::HashMap<String, egui::TextureId>,
    reading_list_id: Option<&str>,
    action: &mut Option<LibraryAction>,
) {
    let compact = Theme::is_compact_density();
    let (row_height, row_gap, thumb_w, thumb_h) = list_metrics(compact);
    ui.spacing_mut().item_spacing.y = row_gap;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show_rows(ui, row_height, documents.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = row_gap;
            for idx in range {
                let doc = &documents[idx];
                let selected = view.selection.iter().any(|id| id == &doc.id);
                let order_pos = reading_list_id.map(|_| idx);
                let (response, list_action) = list_row(
                    ui,
                    doc,
                    selected,
                    order_pos,
                    documents.len(),
                    thumbnails.get(&doc.id).copied(),
                    ListRowMetrics {
                        compact,
                        row_height,
                        thumb_w,
                        thumb_h,
                        ocr_job: view.ocr_jobs.get(&doc.id),
                    },
                );
                if let (Some(list_id), Some(row_act)) = (reading_list_id, list_action) {
                    *action = Some(match row_act {
                        ListRowAction::MoveUp => LibraryAction::MoveInReadingList {
                            list_id: list_id.to_owned(),
                            doc_id: doc.id.clone(),
                            delta: -1,
                        },
                        ListRowAction::MoveDown => LibraryAction::MoveInReadingList {
                            list_id: list_id.to_owned(),
                            doc_id: doc.id.clone(),
                            delta: 1,
                        },
                        ListRowAction::Remove => LibraryAction::RemoveFromReadingList {
                            list_id: list_id.to_owned(),
                            ids: vec![doc.id.clone()],
                        },
                    });
                } else {
                    handle_document_response(&response, ui, view, doc, action);
                }
                response.context_menu(|ui| {
                    document_context_menu(
                        ui,
                        view,
                        doc,
                        reading_list_id,
                        order_pos,
                        documents.len(),
                        action,
                    );
                });
                response.on_hover_text(doc.path.as_str());
            }
        });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ListRowAction {
    MoveUp,
    MoveDown,
    Remove,
}

/// Qué hacer con el clic sobre una tarjeta o fila.
fn handle_document_response(
    response: &egui::Response,
    ui: &egui::Ui,
    view: &mut LibraryView,
    doc: &LibraryDocument,
    action: &mut Option<LibraryAction>,
) {
    if response.hovered() {
        view.hovered = Some(doc.id.clone());
    }

    let additive = ui.input(|input| input.modifiers.ctrl || input.modifiers.command);
    if response.clicked() {
        if additive {
            if let Some(index) = view.selection.iter().position(|id| id == &doc.id) {
                view.selection.remove(index);
            } else {
                view.selection.push(doc.id.clone());
            }
        } else {
            view.selection = vec![doc.id.clone()];
        }
    }
    if response.double_clicked() {
        *action = Some(LibraryAction::Open(doc.id.clone()));
    }
}

/// Menú contextual de una tarjeta o fila.
fn document_context_menu(
    ui: &mut egui::Ui,
    view: &mut LibraryView,
    doc: &LibraryDocument,
    reading_list_id: Option<&str>,
    order_pos: Option<usize>,
    total_in_list: usize,
    action: &mut Option<LibraryAction>,
) {
    ui.set_min_width(228.0);
    ui.set_max_width(260.0);
    ui.add_space(2.0);
    ui.add(
        egui::Label::new(Theme::semibold(&doc.title, 11.0).color(Theme::text_muted())).truncate(),
    );
    ui.add_space(2.0);
    crate::theme::hairline_divider_spaced(ui, 4.0);

    let mut close = false;
    if crate::theme::context_menu_item(
        ui,
        icons::FILE_PDF,
        tr("Abrir", "Open"),
        Some("Intro"),
        true,
    ) {
        *action = Some(LibraryAction::Open(doc.id.clone()));
        close = true;
    }
    if crate::theme::context_menu_item(
        ui,
        icons::INFO,
        tr("Ver detalles", "View details"),
        Some("Espacio"),
        true,
    ) {
        view.selection = vec![doc.id.clone()];
        close = true;
    }
    crate::theme::hairline_divider_spaced(ui, 4.0);
    let fav_label = if doc.favorite {
        tr("Quitar de favoritos", "Remove from favorites")
    } else {
        tr("Añadir a favoritos", "Add to favorites")
    };
    if crate::theme::context_menu_item(ui, icons::STAR, fav_label, None, true) {
        *action = Some(LibraryAction::ToggleFavorite(doc.id.clone()));
        close = true;
    }
    let (read_icon, read_label) = if doc.read {
        (
            icons::BOOK_OPEN,
            tr("Marcar como no leído", "Mark as unread"),
        )
    } else {
        (icons::CHECK, tr("Marcar como leído", "Mark as read"))
    };
    if crate::theme::context_menu_item(ui, read_icon, read_label, None, true) {
        *action = Some(LibraryAction::ToggleRead(doc.id.clone()));
        close = true;
    }
    if crate::theme::context_menu_item(
        ui,
        icons::CLIPBOARD,
        tr("Copiar ruta", "Copy path"),
        None,
        true,
    ) {
        ui.ctx().copy_text(doc.path.clone());
        close = true;
    }
    if crate::theme::context_menu_item(
        ui,
        icons::FOLDER_OPEN,
        tr("Mostrar en el Explorador", "Show in Explorer"),
        None,
        true,
    ) {
        *action = Some(LibraryAction::Reveal(doc.id.clone()));
        close = true;
    }
    if doc.status == DocumentStatus::Ready
        && doc.page_count > 0
        && crate::theme::context_menu_item(
            ui,
            icons::PRINTER,
            tr("Imprimir…", "Print…"),
            None,
            true,
        )
    {
        *action = Some(LibraryAction::Print(doc.id.clone()));
        close = true;
    }
    if crate::theme::context_menu_item(
        ui,
        icons::ARROW_SQUARE_OUT,
        tr("Abrir con otra app…", "Open with another app…"),
        None,
        true,
    ) {
        *action = Some(LibraryAction::OpenExternal(doc.id.clone()));
        close = true;
    }
    if crate::theme::context_menu_item(
        ui,
        icons::PENCIL_SIMPLE,
        tr("Editar título y autor", "Edit title and author"),
        None,
        true,
    ) {
        view.selection = vec![doc.id.clone()];
        view.editing_doc_id = Some(doc.id.clone());
        view.edit_title.clone_from(&doc.title);
        view.edit_author = doc.author.clone().unwrap_or_default();
        close = true;
    }
    if matches!(doc.status, DocumentStatus::Failed | DocumentStatus::Stale)
        && crate::theme::context_menu_item(
            ui,
            icons::ARROWS_CLOCKWISE,
            tr("Reintentar análisis", "Retry analysis"),
            None,
            true,
        )
    {
        *action = Some(LibraryAction::Retry(doc.id.clone()));
        close = true;
    }
    if doc.status == DocumentStatus::Missing
        && crate::theme::context_menu_item(
            ui,
            icons::FOLDER_OPEN,
            tr("Reubicar archivo…", "Relocate file…"),
            None,
            true,
        )
    {
        *action = Some(LibraryAction::RelocateMissing(doc.id.clone()));
        close = true;
    }
    if doc.status == DocumentStatus::Missing
        && crate::theme::context_menu_item(
            ui,
            icons::TRASH,
            tr("Quitar de la biblioteca", "Remove from library"),
            None,
            true,
        )
    {
        *action = Some(LibraryAction::RemoveMissing(doc.id.clone()));
        close = true;
    }
    if let (Some(list_id), Some(pos)) = (reading_list_id, order_pos) {
        crate::theme::hairline_divider_spaced(ui, 4.0);
        if pos > 0
            && crate::theme::context_menu_item(
                ui,
                icons::ARROW_UP,
                tr("Subir en la lista", "Move up in list"),
                None,
                true,
            )
        {
            *action = Some(LibraryAction::MoveInReadingList {
                list_id: list_id.to_owned(),
                doc_id: doc.id.clone(),
                delta: -1,
            });
            close = true;
        }
        if pos + 1 < total_in_list
            && crate::theme::context_menu_item(
                ui,
                icons::ARROW_DOWN,
                tr("Bajar en la lista", "Move down in list"),
                None,
                true,
            )
        {
            *action = Some(LibraryAction::MoveInReadingList {
                list_id: list_id.to_owned(),
                doc_id: doc.id.clone(),
                delta: 1,
            });
            close = true;
        }
        if crate::theme::context_menu_item(
            ui,
            icons::X,
            tr("Quitar de la lista", "Remove from list"),
            None,
            true,
        ) {
            *action = Some(LibraryAction::RemoveFromReadingList {
                list_id: list_id.to_owned(),
                ids: vec![doc.id.clone()],
            });
            close = true;
        }
    }
    if close {
        ui.close_menu();
    }
}

/// Marco flotante redondeado compartido por los paneles de detalles simple y múltiple.
fn show_details_panel(ctx: &egui::Context, add_contents: impl FnOnce(&mut egui::Ui)) {
    let card_frame = crate::theme::floating_panel_frame(egui::Margin {
        left: 18.0,
        right: 6.0,
        top: 16.0,
        bottom: 16.0,
    });
    egui::SidePanel::right("library_details")
        .resizable(false)
        .show_separator_line(false)
        .exact_width(DETAILS_WIDTH)
        .frame(
            egui::Frame::none()
                .fill(Theme::bg_canvas())
                .inner_margin(egui::Margin {
                    left: 8.0,
                    right: 12.0,
                    top: 12.0,
                    bottom: 12.0,
                }),
        )
        .show(ctx, |ui| {
            let panel = card_frame.show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                add_contents(ui);
            });
            crate::theme::paint_top_highlight(
                ui.painter(),
                panel.response.rect,
                crate::theme::RADIUS_PANEL,
            );
        });
}

/// Etiquetas del documento: pastillas activas, entrada redondeada y sugerencias.
fn tags_field(
    ui: &mut egui::Ui,
    document: &LibraryDocument,
    view: &mut LibraryView,
    available_tags: &[(String, usize)],
    content_width: f32,
    action: &mut Option<LibraryAction>,
) {
    ui.horizontal(|ui| {
        ui.label(Theme::semibold(tr("ETIQUETAS", "TAGS"), 9.5).color(Theme::text_muted()));
        if !document.tags.is_empty() {
            ui.label(
                RichText::new(document.tags.len().to_string())
                    .size(9.5)
                    .monospace()
                    .color(Theme::text_muted()),
            );
        }
    });
    ui.add_space(6.0);

    let mut remove = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        if document.tags.is_empty() {
            ui.label(
                RichText::new(tr("Sin etiquetas", "No tags"))
                    .size(11.0)
                    .color(Theme::text_muted()),
            );
        }
        let chip_border = crate::theme::lerp_color(Theme::bg_surface(), Theme::accent(), 0.35);
        for tag in &document.tags {
            let chip = egui::Button::new(
                RichText::new(format!("{tag}  ×"))
                    .size(11.0)
                    .color(Theme::accent_text()),
            )
            .fill(Theme::accent_subtle())
            .stroke(Stroke::new(1.0_f32, chip_border))
            .rounding(Rounding::same(crate::theme::RADIUS_PILL));
            if ui
                .add(chip)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(tr("Quitar la etiqueta", "Remove tag"))
                .clicked()
            {
                remove = Some(tag.clone());
            }
        }
    });
    if let Some(tag) = remove {
        let tags: Vec<String> = document
            .tags
            .iter()
            .filter(|candidate| **candidate != tag)
            .cloned()
            .collect();
        *action = Some(LibraryAction::SetTags(document.id.clone(), tags));
        return;
    }

    ui.add_space(8.0);
    let response = ui
        .scope(|ui| {
            let visuals = ui.visuals_mut();
            visuals.extreme_bg_color = Theme::bg_subtle();
            visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Theme::border_subtle());
            visuals.widgets.inactive.rounding = Rounding::same(crate::theme::RADIUS_CONTROL);
            visuals.widgets.hovered.rounding = Rounding::same(crate::theme::RADIUS_CONTROL);
            visuals.widgets.active.rounding = Rounding::same(crate::theme::RADIUS_CONTROL);
            ui.add(
                egui::TextEdit::singleline(&mut view.tag_input)
                    .id(egui::Id::new(TAG_INPUT_ID))
                    .hint_text(tr("Añadir etiqueta…", "Add tag…"))
                    .margin(egui::Margin::symmetric(10.0, 7.0))
                    .desired_width(content_width),
            )
        })
        .inner;
    if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
        let candidate = view.tag_input.trim().to_owned();
        if !candidate.is_empty()
            && !document
                .tags
                .iter()
                .any(|tag| tag.eq_ignore_ascii_case(&candidate))
        {
            let mut tags = document.tags.clone();
            tags.push(candidate);
            *action = Some(LibraryAction::SetTags(document.id.clone(), tags));
        }
        view.tag_input.clear();
    }

    let typed = view.tag_input.trim().to_lowercase();
    let suggestions: Vec<&str> = available_tags
        .iter()
        .map(|(tag, _)| tag.as_str())
        .filter(|tag| {
            !document.tags.iter().any(|t| t.eq_ignore_ascii_case(tag))
                && (typed.is_empty() || tag.to_lowercase().contains(&typed))
        })
        .take(8)
        .collect();
    if !suggestions.is_empty() {
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            for tag in suggestions {
                let chip = egui::Button::new(
                    RichText::new(format!("+ {tag}"))
                        .size(10.5)
                        .color(Theme::text_secondary()),
                )
                .fill(Theme::bg_subtle())
                .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                .rounding(Rounding::same(crate::theme::RADIUS_PILL));
                if ui
                    .add(chip)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    let mut tags = document.tags.clone();
                    tags.push(tag.to_owned());
                    *action = Some(LibraryAction::SetTags(document.id.clone(), tags));
                    view.tag_input.clear();
                }
            }
        });
    }
    ui.add_space(8.0);
}

/// Fecha del último acceso (`AAAA-MM-DD`) o un guion.
fn opened_on(document: &LibraryDocument) -> String {
    document
        .last_opened_at
        .as_deref()
        .map(date_only)
        .unwrap_or_else(|| "—".to_owned())
}

/// Parte de fecha (`AAAA-MM-DD`) de un sello RFC 3339; un guion si está vacío.
fn date_only(stamp: &str) -> String {
    let date: String = stamp.chars().take(10).collect();
    if date.is_empty() {
        "—".to_owned()
    } else {
        date
    }
}

#[derive(Clone, Copy)]
struct ListRowMetrics<'a> {
    compact: bool,
    row_height: f32,
    thumb_w: f32,
    thumb_h: f32,
    ocr_job: Option<&'a OcrJobStatus>,
}

fn list_row(
    ui: &mut egui::Ui,
    doc: &LibraryDocument,
    selected: bool,
    order_pos: Option<usize>,
    total_in_list: usize,
    thumbnail: Option<egui::TextureId>,
    metrics: ListRowMetrics<'_>,
) -> (egui::Response, Option<ListRowAction>) {
    let ListRowMetrics {
        compact,
        row_height,
        thumb_w,
        thumb_h,
        ocr_job,
    } = metrics;
    let width = ui.available_width();
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, row_height), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hovered = response.hovered();
    let hover_t = ui.ctx().animate_bool_with_time(
        response.id.with("hover"),
        hovered,
        crate::theme::Theme::anim_time(0.14),
    );
    let select_t = ui.ctx().animate_bool_with_time(
        response.id.with("selected"),
        selected,
        crate::theme::Theme::anim_time(0.16),
    );
    if !ui.is_rect_visible(rect) {
        return (response, None);
    }

    let order_gutter = if order_pos.is_some() { 30.0 } else { 0.0 };
    let pad_y = (row_height - thumb_h) * 0.5;
    let thumb = Rect::from_min_size(
        egui::pos2(rect.left() + 10.0 + order_gutter, rect.top() + pad_y),
        Vec2::new(thumb_w, thumb_h),
    );
    {
        let painter = ui.painter();
        let base = crate::theme::lerp_color(Theme::bg_card(), Theme::bg_hover(), hover_t * 0.55);
        let fill = crate::theme::lerp_color(base, Theme::accent_subtle(), select_t);
        painter.rect_filled(rect, Rounding::same(crate::theme::RADIUS_CARD), fill);
        let border_base =
            crate::theme::lerp_color(Theme::border_subtle(), Theme::border_card(), hover_t);
        let stroke = crate::theme::lerp_color(border_base, Theme::accent(), select_t);
        painter.rect_stroke(
            rect,
            Rounding::same(crate::theme::RADIUS_CARD),
            Stroke::new(if selected { 1.5_f32 } else { 1.0_f32 }, stroke),
        );
        if select_t > 0.05 {
            painter.rect_filled(
                Rect::from_min_size(
                    egui::pos2(rect.left() + 2.5, rect.top() + 12.0),
                    Vec2::new(3.0, (rect.height() - 24.0).max(12.0)),
                ),
                Rounding::same(crate::theme::RADIUS_PILL),
                Theme::accent().gamma_multiply(select_t),
            );
        }
        if response.has_focus() {
            crate::theme::paint_focus_ring(
                painter,
                rect,
                Rounding::same(crate::theme::RADIUS_CARD),
            );
        }
        if let Some(pos) = order_pos {
            let num_text = format!("{}", pos + 1);
            painter.text(
                egui::pos2(rect.left() + 22.0, rect.center().y),
                egui::Align2::CENTER_CENTER,
                num_text,
                egui::FontId::monospace(11.0),
                Theme::text_muted(),
            );
        }
        paint_cover_or_thumbnail(
            painter,
            thumb,
            Rounding::same(crate::theme::RADIUS_XS),
            &doc.id,
            4.0,
            thumbnail,
        );
    }

    let right_gutter = if order_pos.is_some() { 96.0 } else { 16.0 };
    let text_left = thumb.right() + if compact { 12.0 } else { 14.0 };
    let text_top = if compact { 6.0 } else { 9.0 };
    let text_bottom = if compact { 5.0 } else { 7.0 };
    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_max(
                egui::pos2(text_left, rect.top() + text_top),
                egui::pos2(rect.right() - right_gutter, rect.bottom() - text_bottom),
            ))
            .layout(Layout::top_down(Align::Min)),
    );
    text_ui.spacing_mut().item_spacing.y = if compact { 1.0 } else { 2.0 };
    text_ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if doc.favorite {
            ui.label(
                RichText::new(icons::STAR)
                    .size(11.0)
                    .color(Theme::warning()),
            );
        }
        ui.add(
            egui::Label::new(Theme::semibold(&doc.title, 12.5).color(Theme::text_primary()))
                .truncate(),
        );
    });
    text_ui.add(
        egui::Label::new(
            RichText::new(&doc.path)
                .size(10.0)
                .monospace()
                .color(Theme::text_muted()),
        )
        .truncate(),
    );
    text_ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if doc.status != DocumentStatus::Ready {
            let (color, icon, label) = status_badge(doc.status);
            ui.label(RichText::new(icon).size(10.5).color(color));
            ui.label(RichText::new(label).size(10.5).color(color));
        } else if let Some(job) = ocr_job {
            let (icon, label, color) = ocr_job_compact_label(job);
            ui.label(
                RichText::new(format!("{icon} {label}"))
                    .size(10.5)
                    .color(color),
            );
        } else if doc.scanned {
            ui.label(
                RichText::new(format!(
                    "{} {}",
                    icons::FILE_TEXT,
                    tr("Sin texto", "No text")
                ))
                .size(10.5)
                .color(Theme::warning()),
            );
        } else if doc.text_source == TextSource::Ocr {
            ui.label(
                RichText::new(format!("{} OCR", icons::FILE_TEXT))
                    .size(10.5)
                    .color(Theme::accent_text()),
            );
        } else if doc.read {
            ui.label(
                RichText::new(format!("{} {}", icons::CHECK, tr("Leído", "Read")))
                    .size(10.5)
                    .color(Theme::success()),
            );
        }
        ui.label(
            RichText::new(if crate::i18n::is_english() {
                format!("{} pp. · {}", doc.page_count, format_bytes(doc.size_bytes))
            } else {
                format!("{} pág. · {}", doc.page_count, format_bytes(doc.size_bytes))
            })
            .size(10.5)
            .monospace()
            .color(Theme::text_secondary()),
        );
        for tag in doc.tags.iter().take(3) {
            egui::Frame::none()
                .fill(Theme::bg_subtle())
                .rounding(Rounding::same(crate::theme::RADIUS_PILL))
                .inner_margin(egui::Margin::symmetric(6.0, 1.0))
                .show(ui, |ui| {
                    ui.label(RichText::new(tag).size(9.5).color(Theme::text_secondary()));
                });
        }
    });

    let mut row_action = None;
    if let Some(pos) = order_pos {
        let btn_size = 24.0_f32;
        let gap = 4.0_f32;
        let y = rect.center().y - btn_size * 0.5;
        let x_remove = rect.right() - 12.0 - btn_size;
        let x_down = x_remove - gap - btn_size;
        let x_up = x_down - gap - btn_size;
        let specs = [
            (
                x_up,
                "up",
                icons::ARROW_UP,
                pos > 0,
                ListRowAction::MoveUp,
                tr("Subir en la lista", "Move up in list"),
            ),
            (
                x_down,
                "down",
                icons::ARROW_DOWN,
                pos + 1 < total_in_list,
                ListRowAction::MoveDown,
                tr("Bajar en la lista", "Move down in list"),
            ),
            (
                x_remove,
                "remove",
                icons::X,
                true,
                ListRowAction::Remove,
                tr("Quitar de la lista", "Remove from list"),
            ),
        ];
        for (x, tag, icon, enabled, kind, tip) in specs {
            let b_rect = Rect::from_min_size(egui::pos2(x, y), Vec2::splat(btn_size));
            let b_resp = ui
                .interact(
                    b_rect,
                    response.id.with(("list_btn", tag)),
                    egui::Sense::click(),
                )
                .on_hover_text(tip);
            let painter = ui.painter();
            if enabled && b_resp.hovered() {
                painter.rect_filled(
                    b_rect,
                    Rounding::same(crate::theme::RADIUS_SM),
                    Theme::bg_hover(),
                );
            }
            let color = if !enabled {
                Theme::text_muted().gamma_multiply(0.35)
            } else if b_resp.hovered() {
                Theme::text_primary()
            } else {
                Theme::text_secondary()
            };
            painter.text(
                b_rect.center(),
                egui::Align2::CENTER_CENTER,
                icon,
                egui::FontId::proportional(12.5),
                color,
            );
            if enabled && b_resp.clicked() {
                row_action = Some(kind);
            }
        }
    }

    (response, row_action)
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
        ui.label(
            Theme::display_bold(
                if library_is_empty {
                    tr("Tu biblioteca está en calma", "Your library is quiet")
                } else {
                    tr(
                        "No hay documentos en este filtro",
                        "No documents match this filter",
                    )
                },
                20.0,
            )
            .color(Theme::text_primary()),
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new(if library_is_empty {
                tr(
                    "Añade una carpeta con PDFs. Woffices los referencia en su sitio, sin copiarlos.",
                    "Add a folder with PDFs. Woffices references them in place without copying.",
                )
            } else {
                tr(
                    "Prueba con otro filtro o limpia la búsqueda.",
                    "Try a different filter or clear the search.",
                )
            })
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
    });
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
