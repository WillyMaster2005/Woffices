//! Shell y retícula de la biblioteca.
//!
//! La UI no lee archivos ni conoce el catálogo: recibe documentos ya cargados y
//! devuelve acciones. El estado efímero (filtro, búsqueda, modo) vive aquí.

use egui::{Align, Color32, Layout, Rect, RichText, Rounding, Stroke, Vec2};
use woffices_core::{DocumentScope, DocumentStatus, SortKey};

use crate::i18n::tr;
use crate::icons;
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
            folder: None,
            expanded_folders: std::collections::HashSet::new(),
            folders_initialized: false,
            tag_input: String::new(),
            bulk_tag_input: String::new(),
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
        }
    }
}

/// Acción que la biblioteca delega al anfitrión.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LibraryAction {
    Open(String),
    /// Abre el documento en una pestaña nueva del lector.
    OpenInNewTab(String),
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
    /// Alterna entre modo claro y modo oscuro de la interfaz.
    ToggleUiTheme,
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
    render_details(ctx, view, documents, &counts.tags, thumbnails, &mut action);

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
                let (theme_icon, theme_label) = if Theme::is_light_mode() {
                    (icons::MOON, tr("Oscuro", "Dark"))
                } else {
                    (icons::SUN, tr("Claro", "Light"))
                };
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
                    format!("{theme_icon}  {theme_label}"),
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
                    format!("{theme_icon}  {theme_label}")
                };
                if topbar_ghost_button(ui, &theme_text, compact)
                    .on_hover_text(format!("Cambiar a modo {}", theme_label.to_lowercase()))
                    .clicked()
                {
                    action = Some(LibraryAction::ToggleUiTheme);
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
            render_header(ui, view, documents, &counts.folders, &mut action);

            ui.add_space(16.0);

            if documents.is_empty() {
                render_empty_library(ui, view, counts.all == 0, importing, &mut action);
            } else if view.mode == LibraryMode::Grid {
                render_grid(ui, view, documents, thumbnails, &mut action);
            } else {
                render_list(ui, view, documents, thumbnails, &mut action);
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
        let button = egui::Button::new(
            RichText::new(label)
                .size(12.5)
                .strong()
                .color(Color32::WHITE),
        )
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

fn render_sidebar(
    ctx: &egui::Context,
    view: &mut LibraryView,
    counts: &LibraryCounts,
    action: &mut Option<LibraryAction>,
) {
    let narrow_window = ctx.screen_rect().width() < 920.0;
    let rail = narrow_window || view.sidebar_collapsed;
    let panel_width = if rail {
        SIDEBAR_RAIL_WIDTH
    } else {
        SIDEBAR_WIDTH
    };
    let margin_x = if rail { 8.0 } else { 14.0 };
    let card_frame = crate::theme::floating_panel_frame(egui::Margin::symmetric(margin_x, 16.0));

    egui::SidePanel::left("library_sidebar")
        .resizable(false)
        .show_separator_line(false)
        .exact_width(panel_width)
        .frame(
            egui::Frame::none()
                .fill(Theme::bg_canvas())
                .inner_margin(egui::Margin {
                    left: 12.0,
                    right: 8.0,
                    top: 12.0,
                    bottom: 12.0,
                }),
        )
        .show(ctx, |ui| {
            card_frame.show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                ui.spacing_mut().item_spacing.y = 3.0;

                if rail {
                    ui.vertical_centered(|ui| {
                        if let Some(logo) = crate::logo::logo_texture(ui.ctx()) {
                            ui.add(egui::Image::new(&logo).fit_to_exact_size(Vec2::splat(30.0)));
                        }
                        if !narrow_window {
                            ui.add_space(6.0);
                            if crate::theme::ghost_button(ui, icons::SIDEBAR_SIMPLE, false)
                                .on_hover_text(tr("Expandir barra lateral", "Expand sidebar"))
                                .clicked()
                            {
                                view.sidebar_collapsed = false;
                            }
                        }
                    });
                    ui.add_space(16.0);
                    for scope in SCOPES {
                        let selected = view.filter == scope
                            && view.status.is_none()
                            && !view.only_scanned
                            && view.folder.is_none()
                            && view.tag.is_none();
                        let tip = format!("{} ({})", scope_label(scope), counts.for_scope(scope));
                        if sidebar_rail_item(
                            ui,
                            scope_icon(scope),
                            selected,
                            Theme::text_secondary(),
                        )
                        .on_hover_text(tip)
                        .clicked()
                        {
                            view.filter = scope;
                            view.status = None;
                            view.only_scanned = false;
                            view.folder = None;
                            view.tag = None;
                        }
                    }
                    crate::theme::hairline_divider_spaced(ui, 6.0);
                    for (status, icon, label, count) in [
                        (
                            DocumentStatus::Failed,
                            icons::X_CIRCLE,
                            tr("Fallidos", "Failed"),
                            counts.failed,
                        ),
                        (
                            DocumentStatus::Missing,
                            icons::WARNING,
                            tr("Faltantes", "Missing"),
                            counts.missing,
                        ),
                    ] {
                        let selected = view.status == Some(status);
                        let color = if count > 0 {
                            Theme::danger()
                        } else {
                            Theme::text_muted()
                        };
                        if sidebar_rail_item(ui, icon, selected, color)
                            .on_hover_text(format!("{label} ({count})"))
                            .clicked()
                        {
                            view.only_scanned = false;
                            view.folder = None;
                            view.status = if selected { None } else { Some(status) };
                        }
                    }
                    let scanned_color = if counts.scanned > 0 {
                        Theme::warning()
                    } else {
                        Theme::text_muted()
                    };
                    if sidebar_rail_item(ui, icons::FILE_TEXT, view.only_scanned, scanned_color)
                        .on_hover_text(format!(
                            "{} ({})",
                            tr("Sin texto", "No text"),
                            counts.scanned
                        ))
                        .clicked()
                    {
                        view.status = None;
                        view.folder = None;
                        view.only_scanned = !view.only_scanned;
                    }
                    return;
                }

                ui.horizontal(|ui| {
                    if let Some(logo) = crate::logo::logo_texture(ui.ctx()) {
                        ui.add(egui::Image::new(&logo).fit_to_exact_size(Vec2::splat(34.0)));
                        ui.add_space(4.0);
                    }
                    ui.vertical(|ui| {
                        ui.label(
                            Theme::display("Woffices", 20.0)
                                .strong()
                                .color(Theme::text_primary()),
                        );
                        ui.label(
                            RichText::new(tr("Documentos", "Documents"))
                                .size(10.0)
                                .strong()
                                .color(Theme::text_muted()),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if crate::theme::ghost_button(ui, icons::SIDEBAR_SIMPLE, false)
                            .on_hover_text(tr("Plegar a raíl de iconos", "Collapse to icon rail"))
                            .clicked()
                        {
                            view.sidebar_collapsed = true;
                        }
                    });
                });

                ui.add_space(18.0);
                let footer_reserve = if counts.indexing_total > counts.indexing_done {
                    82.0
                } else {
                    54.0
                };
                let nav_height = (ui.available_height() - footer_reserve).max(60.0);
                egui::ScrollArea::vertical()
                    .id_salt("library_sidebar_scroll")
                    .auto_shrink([false, false])
                    .max_height(nav_height)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.label(
                            RichText::new(tr("BIBLIOTECA", "LIBRARY"))
                                .size(9.5)
                                .strong()
                                .color(Theme::text_muted()),
                        );
                        ui.add_space(6.0);

                        for scope in SCOPES {
                            let selected = view.filter == scope
                                && view.status.is_none()
                                && !view.only_scanned
                                && view.folder.is_none()
                                && view.tag.is_none();
                            if sidebar_row(
                                ui,
                                scope_icon(scope),
                                scope_label(scope),
                                counts.for_scope(scope),
                                selected,
                                Theme::text_secondary(),
                            )
                            .clicked()
                            {
                                view.filter = scope;
                                view.status = None;
                                view.only_scanned = false;
                                view.folder = None;
                                view.tag = None;
                            }
                        }

                        ui.add_space(22.0);
                        ui.label(
                            RichText::new(tr("ESTADO", "STATUS"))
                                .size(9.5)
                                .strong()
                                .color(Theme::text_muted()),
                        );
                        ui.add_space(6.0);
                        for (status, icon, label, count) in [
                            (
                                DocumentStatus::Failed,
                                icons::X_CIRCLE,
                                tr("Fallidos", "Failed"),
                                counts.failed,
                            ),
                            (
                                DocumentStatus::Missing,
                                icons::WARNING,
                                tr("Faltantes", "Missing"),
                                counts.missing,
                            ),
                        ] {
                            let selected = view.status == Some(status);
                            let color = if count > 0 {
                                Theme::danger()
                            } else {
                                Theme::text_muted()
                            };
                            if sidebar_row(ui, icon, label, count, selected, color).clicked() {
                                view.only_scanned = false;
                                view.folder = None;
                                view.status = if selected { None } else { Some(status) };
                            }
                        }
                        let scanned_color = if counts.scanned > 0 {
                            Theme::warning()
                        } else {
                            Theme::text_muted()
                        };
                        if sidebar_row(
                            ui,
                            icons::FILE_TEXT,
                            tr("Sin texto", "No text"),
                            counts.scanned,
                            view.only_scanned,
                            scanned_color,
                        )
                        .clicked()
                        {
                            view.status = None;
                            view.folder = None;
                            view.only_scanned = !view.only_scanned;
                        }

                        if !counts.folders.is_empty() {
                            render_folders_section(ui, view, &counts.folders, action);
                        }

                        if !counts.tags.is_empty() {
                            ui.add_space(22.0);
                            ui.label(
                                RichText::new(tr("ETIQUETAS", "TAGS"))
                                    .size(9.5)
                                    .strong()
                                    .color(Theme::text_muted()),
                            );
                            ui.add_space(6.0);
                            let limit = if view.show_all_tags {
                                counts.tags.len()
                            } else {
                                TAGS_VISIBLE.min(counts.tags.len())
                            };
                            for (tag, count) in counts.tags.iter().take(limit) {
                                let is_renaming =
                                    view.renaming_tag.as_deref() == Some(tag.as_str());
                                if is_renaming {
                                    let response = ui
                                        .scope(|ui| {
                                            let visuals = ui.visuals_mut();
                                            visuals.extreme_bg_color = Theme::bg_subtle();
                                            visuals.widgets.inactive.bg_stroke =
                                                Stroke::new(1.0_f32, Theme::accent());
                                            visuals.widgets.inactive.rounding =
                                                Rounding::same(crate::theme::RADIUS_CONTROL);
                                            visuals.widgets.active.rounding =
                                                Rounding::same(crate::theme::RADIUS_CONTROL);
                                            ui.add(
                                                egui::TextEdit::singleline(
                                                    &mut view.rename_tag_input,
                                                )
                                                .id(ui.id().with(("rename_tag_input", tag)))
                                                .margin(egui::Margin::symmetric(8.0, 5.0))
                                                .desired_width(ui.available_width()),
                                            )
                                        })
                                        .inner;
                                    if view.rename_tag_focus {
                                        response.request_focus();
                                        view.rename_tag_focus = false;
                                    }
                                    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                                    let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
                                    if escape {
                                        view.renaming_tag = None;
                                    } else if response.lost_focus() && enter {
                                        let next = view.rename_tag_input.trim().to_owned();
                                        if !next.is_empty() && next != *tag {
                                            *action = Some(LibraryAction::RenameTag {
                                                old: tag.clone(),
                                                new: next,
                                            });
                                        }
                                        view.renaming_tag = None;
                                    }
                                    continue;
                                }

                                let selected = view.tag.as_deref() == Some(tag.as_str());
                                let resp = sidebar_row(
                                    ui,
                                    icons::TAG,
                                    tag,
                                    *count,
                                    selected,
                                    Theme::text_secondary(),
                                );
                                if resp.clicked() {
                                    view.folder = None;
                                    view.tag = if selected { None } else { Some(tag.clone()) };
                                }
                                resp.context_menu(|ui| {
                                    ui.set_min_width(224.0);
                                    ui.set_max_width(224.0);
                                    if crate::theme::context_menu_item(
                                        ui,
                                        icons::PENCIL_SIMPLE,
                                        tr("Renombrar etiqueta", "Rename tag"),
                                        None,
                                        true,
                                    ) {
                                        view.renaming_tag = Some(tag.clone());
                                        view.rename_tag_input.clone_from(tag);
                                        view.rename_tag_focus = true;
                                        ui.close_menu();
                                    }
                                    crate::theme::hairline_divider_spaced(ui, 4.0);
                                    if crate::theme::context_menu_item(
                                        ui,
                                        icons::X,
                                        tr("Eliminar etiqueta", "Delete tag"),
                                        None,
                                        true,
                                    ) {
                                        *action = Some(LibraryAction::DeleteTag(tag.clone()));
                                        ui.close_menu();
                                    }
                                });
                            }
                            if counts.tags.len() > TAGS_VISIBLE {
                                let label = if view.show_all_tags {
                                    tr("Ver menos", "Show less").to_owned()
                                } else if crate::i18n::is_english() {
                                    format!("Show {} more", counts.tags.len() - TAGS_VISIBLE)
                                } else {
                                    format!("Ver {} más", counts.tags.len() - TAGS_VISIBLE)
                                };
                                let width = ui.available_width();
                                let (rect, resp) = ui.allocate_exact_size(
                                    Vec2::new(width, 24.0),
                                    egui::Sense::click(),
                                );
                                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                if ui.is_rect_visible(rect) {
                                    let painter = ui.painter();
                                    let rounding = Rounding::same(crate::theme::RADIUS_CONTROL);
                                    if resp.hovered() {
                                        painter.rect_filled(rect, rounding, Theme::bg_hover());
                                    }
                                    if resp.has_focus() {
                                        crate::theme::paint_focus_ring(painter, rect, rounding);
                                    }
                                    painter.text(
                                        egui::pos2(rect.left() + 10.0, rect.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        label,
                                        egui::FontId::proportional(11.0),
                                        if resp.hovered() {
                                            Theme::text_primary()
                                        } else {
                                            Theme::text_muted()
                                        },
                                    );
                                }
                                if resp.clicked() {
                                    view.show_all_tags = !view.show_all_tags;
                                }
                            }
                        }

                        if !rail && !view.saved_searches.is_empty() {
                            ui.add_space(16.0);
                            ui.label(
                                RichText::new(tr("GUARDADAS", "SAVED"))
                                    .size(9.5)
                                    .strong()
                                    .color(Theme::text_muted()),
                            );
                            ui.add_space(6.0);
                            let mut remove_saved = None;
                            for query in view.saved_searches.iter().take(6) {
                                let width = ui.available_width();
                                let (rect, resp) = ui.allocate_exact_size(
                                    Vec2::new(width, 28.0),
                                    egui::Sense::click(),
                                );
                                let resp = resp
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(if crate::i18n::is_english() {
                                        format!("Search “{query}”")
                                    } else {
                                        format!("Buscar «{query}»")
                                    });
                                let remove_rect = Rect::from_center_size(
                                    egui::pos2(rect.right() - 14.0, rect.center().y),
                                    Vec2::splat(18.0),
                                );
                                let remove_resp = ui
                                    .interact(
                                        remove_rect,
                                        ui.id().with(("remove_saved_search", query)),
                                        egui::Sense::click(),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(tr(
                                        "Quitar búsqueda guardada",
                                        "Remove saved search",
                                    ));
                                if ui.is_rect_visible(rect) {
                                    let painter = ui.painter();
                                    let hovered = resp.hovered() || remove_resp.hovered();
                                    if hovered {
                                        painter.rect_filled(
                                            rect,
                                            Rounding::same(crate::theme::RADIUS_SM),
                                            Theme::bg_hover(),
                                        );
                                    }
                                    if resp.has_focus() {
                                        crate::theme::paint_focus_ring(
                                            painter,
                                            rect,
                                            Rounding::same(crate::theme::RADIUS_SM),
                                        );
                                    }
                                    let text_color = if hovered {
                                        Theme::text_primary()
                                    } else {
                                        Theme::text_secondary()
                                    };
                                    painter.text(
                                        egui::pos2(rect.left() + 8.0, rect.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        icons::BOOKMARK_SIMPLE,
                                        egui::FontId::proportional(12.0),
                                        text_color,
                                    );
                                    let shown = ellipsize_two_lines(query, 20);
                                    painter.text(
                                        egui::pos2(rect.left() + 26.0, rect.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        shown,
                                        egui::FontId::proportional(11.5),
                                        text_color,
                                    );
                                    if hovered {
                                        painter.text(
                                            remove_rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            icons::X,
                                            egui::FontId::proportional(10.0),
                                            if remove_resp.hovered() {
                                                Theme::danger()
                                            } else {
                                                Theme::text_muted()
                                            },
                                        );
                                    }
                                }
                                if remove_resp.clicked() {
                                    remove_saved = Some(query.clone());
                                } else if resp.clicked() {
                                    *action = Some(LibraryAction::DeepSearch(query.clone()));
                                }
                            }
                            if let Some(query) = remove_saved {
                                *action = Some(LibraryAction::RemoveSavedSearch(query));
                            }
                        }
                    });

                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    ui.label(
                        RichText::new(concat!(env!("CARGO_PKG_VERSION"), " · win-x64"))
                            .size(10.0)
                            .color(Theme::text_muted()),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(tr(
                            "Local-first · sin telemetría",
                            "Local-first · no telemetry",
                        ))
                        .size(10.0)
                        .color(Theme::text_muted()),
                    );
                    if counts.indexing_total > counts.indexing_done {
                        ui.add_space(10.0);
                        let ratio = (counts.indexing_done as f32 / counts.indexing_total as f32)
                            .clamp(0.02, 1.0);
                        let bar_w = ui.available_width().max(40.0);
                        let (bar_rect, _) =
                            ui.allocate_exact_size(Vec2::new(bar_w, 3.0), egui::Sense::hover());
                        if ui.is_rect_visible(bar_rect) {
                            let painter = ui.painter();
                            painter.rect_filled(
                                bar_rect,
                                Rounding::same(crate::theme::RADIUS_PILL),
                                Theme::bg_subtle(),
                            );
                            let fill_rect = Rect::from_min_size(
                                bar_rect.min,
                                Vec2::new(bar_rect.width() * ratio, bar_rect.height()),
                            );
                            painter.rect_filled(
                                fill_rect,
                                Rounding::same(crate::theme::RADIUS_PILL),
                                Theme::accent(),
                            );
                        }
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(if crate::i18n::is_english() {
                                format!(
                                    "Indexing text: {} of {}",
                                    counts.indexing_done, counts.indexing_total
                                )
                            } else {
                                format!(
                                    "Indexando texto: {} de {}",
                                    counts.indexing_done, counts.indexing_total
                                )
                            })
                            .size(10.5)
                            .color(Theme::text_secondary()),
                        );
                    }
                });
            });
        });
}

fn sidebar_rail_item(
    ui: &mut egui::Ui,
    icon: &str,
    selected: bool,
    icon_color: Color32,
) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 34.0), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if selected || response.hovered() {
            let fill = if selected {
                Theme::accent_subtle()
            } else {
                Theme::bg_hover()
            };
            painter.rect_filled(rect, Rounding::same(crate::theme::RADIUS_CONTROL), fill);
        }
        if selected {
            painter.rect_filled(
                Rect::from_min_size(
                    egui::pos2(rect.left(), rect.top() + 8.0),
                    Vec2::new(3.0, rect.height() - 16.0),
                ),
                Rounding::same(crate::theme::RADIUS_XS),
                Theme::accent(),
            );
        }
        let color = if selected {
            Theme::accent_text()
        } else {
            icon_color
        };
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            icon,
            egui::FontId::proportional(15.0),
            color,
        );
        if response.has_focus() {
            crate::theme::paint_focus_ring(
                painter,
                rect,
                Rounding::same(crate::theme::RADIUS_CONTROL),
            );
        }
    }
    response
}

/// Recorta un texto por caracteres respetando UTF-8.
fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Árbol colapsable de carpetas importadas estilo explorador (`[library].roots`).
fn render_folders_section(
    ui: &mut egui::Ui,
    view: &mut LibraryView,
    folders: &[FolderNode],
    action: &mut Option<LibraryAction>,
) {
    const INDENT_STEP: f32 = 14.0;
    ui.add_space(22.0);
    ui.label(
        RichText::new(tr("CARPETAS", "FOLDERS"))
            .size(9.5)
            .strong()
            .color(Theme::text_muted()),
    );
    ui.add_space(6.0);

    let active_key = view
        .folder
        .as_deref()
        .map(woffices_core::normalize_folder_key);
    let mut hidden_below_depth: Option<usize> = None;

    for node in folders {
        if let Some(limit) = hidden_below_depth {
            if node.depth <= limit {
                hidden_below_depth = None;
            } else {
                continue;
            }
        }
        let key = woffices_core::normalize_folder_key(&node.path);
        let is_expanded = node.has_children && view.expanded_folders.contains(&key);
        let selected = active_key.as_deref() == Some(key.as_str());

        let width = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 28.0), egui::Sense::click());
        let resp = resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(&node.path);

        let x0 = rect.left() + 8.0;
        let indent = node.depth as f32 * INDENT_STEP;
        let base_x = x0 + indent;
        let chevron_rect = Rect::from_min_size(
            egui::pos2(base_x - 2.0, rect.top()),
            Vec2::new(18.0, rect.height()),
        );
        let chevron_resp = if node.has_children {
            Some(
                ui.interact(
                    chevron_rect,
                    ui.id().with(("folder_chevron", key.as_str())),
                    egui::Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand),
            )
        } else {
            None
        };

        if ui.is_rect_visible(rect) {
            let hovered =
                resp.hovered() || chevron_resp.as_ref().is_some_and(egui::Response::hovered);
            let painter = ui.painter();
            if selected || hovered {
                let fill = if selected {
                    Theme::accent_subtle()
                } else {
                    Theme::bg_hover()
                };
                painter.rect_filled(rect, Rounding::same(crate::theme::RADIUS_CONTROL), fill);
            }
            if selected {
                painter.rect_filled(
                    Rect::from_min_size(
                        egui::pos2(rect.left(), rect.top() + 6.0),
                        Vec2::new(3.0, rect.height() - 12.0),
                    ),
                    Rounding::same(crate::theme::RADIUS_XS),
                    Theme::accent(),
                );
            }
            if resp.has_focus() {
                crate::theme::paint_focus_ring(
                    painter,
                    rect,
                    Rounding::same(crate::theme::RADIUS_CONTROL),
                );
            }

            // Guías verticales discretas estilo VS Code Explorer.
            let guide_stroke = Stroke::new(1.0_f32, Theme::border_subtle());
            for col in 0..node.depth {
                let gx = x0 + 6.0 + col as f32 * INDENT_STEP;
                painter.line_segment(
                    [egui::pos2(gx, rect.top()), egui::pos2(gx, rect.bottom())],
                    guide_stroke,
                );
            }

            if let Some(ch_resp) = &chevron_resp {
                let glyph = if is_expanded {
                    icons::CARET_DOWN
                } else {
                    icons::CARET_RIGHT
                };
                let color = if ch_resp.hovered() {
                    Theme::text_primary()
                } else {
                    Theme::text_muted()
                };
                painter.text(
                    egui::pos2(base_x + 6.0, rect.center().y),
                    egui::Align2::CENTER_CENTER,
                    glyph,
                    egui::FontId::proportional(10.5),
                    color,
                );
            }

            let icon = if selected || is_expanded {
                icons::FOLDER_OPEN
            } else {
                icons::FOLDER
            };
            let text_color = if selected {
                Theme::text_primary()
            } else {
                Theme::text_secondary()
            };
            painter.text(
                egui::pos2(base_x + 17.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                icon,
                egui::FontId::proportional(13.0),
                if selected {
                    Theme::accent_text()
                } else {
                    text_color
                },
            );

            let count_galley = painter.layout_no_wrap(
                node.count.to_string(),
                egui::FontId::monospace(10.5),
                if selected {
                    Theme::accent_text()
                } else {
                    Theme::text_muted()
                },
            );
            let pill_w = (count_galley.size().x + 10.0).max(20.0);
            let pill_rect = Rect::from_center_size(
                egui::pos2(rect.right() - 6.0 - pill_w * 0.5, rect.center().y),
                Vec2::new(pill_w, 17.0),
            );
            painter.rect_filled(
                pill_rect,
                Rounding::same(crate::theme::RADIUS_PILL),
                if selected {
                    Theme::bg_card()
                } else {
                    Theme::bg_subtle()
                },
            );
            painter.galley(
                pill_rect.center() - count_galley.size() * 0.5,
                count_galley,
                Color32::WHITE,
            );

            let text_left = base_x + 35.0;
            let text_max_w = (pill_rect.left() - 6.0 - text_left).max(24.0);
            let max_chars = ((text_max_w / 6.6).floor() as usize).max(6);
            let shown = truncate_chars(&node.label, max_chars);
            painter.text(
                egui::pos2(text_left, rect.center().y),
                egui::Align2::LEFT_CENTER,
                shown,
                egui::FontId::proportional(12.0),
                text_color,
            );
        }

        let mut toggled_expand = false;
        if chevron_resp.is_some_and(|ch| ch.clicked())
            || (resp.double_clicked() && node.has_children)
        {
            toggled_expand = true;
        } else if resp.clicked() {
            if selected {
                view.folder = None;
            } else {
                view.folder = Some(node.path.clone());
                view.tag = None;
                view.status = None;
                view.only_scanned = false;
                view.filter = DocumentScope::All;
            }
        }

        resp.context_menu(|ui| {
            ui.set_min_width(224.0);
            ui.set_max_width(224.0);
            if crate::theme::context_menu_item(
                ui,
                icons::ARROW_SQUARE_OUT,
                tr("Abrir en el Explorador", "Open in Explorer"),
                None,
                true,
            ) {
                *action = Some(LibraryAction::RevealFolder(node.path.clone()));
                ui.close_menu();
            }
            if node.has_children {
                let (icon, label) = if is_expanded {
                    (icons::CARET_RIGHT, tr("Contraer", "Collapse"))
                } else {
                    (icons::CARET_DOWN, tr("Expandir", "Expand"))
                };
                if crate::theme::context_menu_item(ui, icon, label, None, true) {
                    toggled_expand = true;
                    ui.close_menu();
                }
            }
            if selected {
                crate::theme::hairline_divider_spaced(ui, 4.0);
                if crate::theme::context_menu_item(
                    ui,
                    icons::X,
                    tr("Quitar filtro", "Clear filter"),
                    None,
                    true,
                ) {
                    view.folder = None;
                    ui.close_menu();
                }
            }
        });

        if toggled_expand {
            if is_expanded {
                view.expanded_folders.remove(&key);
            } else {
                view.expanded_folders.insert(key);
            }
        }

        if node.has_children && !is_expanded {
            hidden_below_depth = Some(node.depth);
        }
    }
}

/// Elemento de la barra lateral: etiqueta a la izquierda, píldora de recuento a la derecha.
fn sidebar_row(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    count: usize,
    selected: bool,
    text_color: Color32,
) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 30.0), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let painter = ui.painter();
        if selected || hovered {
            let fill = if selected {
                Theme::accent_subtle()
            } else {
                Theme::bg_hover()
            };
            painter.rect_filled(rect, Rounding::same(crate::theme::RADIUS_CONTROL), fill);
        }
        if selected {
            painter.rect_filled(
                Rect::from_min_size(
                    egui::pos2(rect.left(), rect.top() + 7.0),
                    Vec2::new(3.0, rect.height() - 14.0),
                ),
                Rounding::same(crate::theme::RADIUS_XS),
                Theme::accent(),
            );
        }
        let text = if selected {
            Theme::text_primary()
        } else {
            text_color
        };
        painter.text(
            egui::pos2(rect.left() + 10.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            icon,
            egui::FontId::proportional(13.5),
            if selected { Theme::accent_text() } else { text },
        );
        painter.text(
            egui::pos2(rect.left() + 30.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(12.5),
            text,
        );

        let count_str = count.to_string();
        let count_galley = painter.layout_no_wrap(
            count_str,
            egui::FontId::monospace(10.5),
            if selected {
                Theme::accent_text()
            } else {
                Theme::text_muted()
            },
        );
        let pill_w = (count_galley.size().x + 10.0).max(20.0);
        let pill_rect = Rect::from_center_size(
            egui::pos2(rect.right() - 6.0 - pill_w * 0.5, rect.center().y),
            Vec2::new(pill_w, 17.0),
        );
        painter.rect_filled(
            pill_rect,
            Rounding::same(crate::theme::RADIUS_PILL),
            if selected {
                Theme::bg_card()
            } else {
                Theme::bg_subtle()
            },
        );
        painter.galley(
            pill_rect.center() - count_galley.size() * 0.5,
            count_galley,
            Color32::WHITE,
        );
        if response.has_focus() {
            crate::theme::paint_focus_ring(
                painter,
                rect,
                Rounding::same(crate::theme::RADIUS_CONTROL),
            );
        }
    }
    response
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
    action: &mut Option<LibraryAction>,
) {
    // Buscamos la cabecera; cuando hay una carpeta seleccionada se muestran
    // migas de pan clicables arriba del título.
    let folder_trail = if view.search.trim().is_empty() {
        view.folder
            .as_deref()
            .map(|active| folder_breadcrumbs(active, folders))
    } else {
        None
    };
    let (eyebrow, title) = if !view.search.trim().is_empty() {
        (None, tr("Resultados", "Results").to_owned())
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
    let subtitle = format!(
        "{} · {}",
        count_label(
            documents.len() as u64,
            tr("documento", "document"),
            tr("documentos", "documents"),
        ),
        count_label(pages, tr("página", "page"), tr("páginas", "pages"))
    );
    let stacked = ui.available_width() < 560.0;
    let show_clear_missing = view.status == Some(DocumentStatus::Missing) && !documents.is_empty();
    let clear_missing_label = format!(
        "{} {} ({})",
        icons::TRASH,
        tr("Quitar faltantes", "Remove missing"),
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
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            sort_dropdown(ui, &mut view.sort);
            segmented_view_toggle(ui, &mut view.mode);
            if show_clear_missing && clear_missing_button(ui, &clear_missing_label) {
                *action = Some(LibraryAction::ClearMissing);
            }
        });
    } else {
        // Anclar la altura evita que `Layout::right_to_left(Align::Center)` consuma
        // todo el alto restante del panel central y empuje la retícula/lista fuera.
        let header_h = if eyebrow.is_some() || folder_trail.is_some() {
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
                sort_dropdown(ui, &mut view.sort);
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
    }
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
            ui.label(
                RichText::new(eyebrow)
                    .size(9.5)
                    .strong()
                    .color(Theme::text_muted()),
            );
        }
        ui.label(
            Theme::display(title, 26.0)
                .strong()
                .color(Theme::text_primary()),
        );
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

                    for doc in &documents[start..end] {
                        let selected = view.selection.iter().any(|id| id == &doc.id);
                        let response = document_card(
                            ui,
                            doc,
                            CardMetrics {
                                width: cell_width,
                                cover_height,
                                height: card_height,
                                card_pad,
                            },
                            selected,
                            thumbnails.get(&doc.id).copied(),
                        );
                        // Un clic abre los detalles; doble clic abre el PDF,
                        // como en el prototipo. Ctrl+clic suma a la selección.
                        handle_document_response(&response, ui, view, doc, action);
                        response.context_menu(|ui| {
                            document_context_menu(ui, view, doc, action);
                        });
                        response.on_hover_text(doc.path.as_str());
                    }
                });
            }
        });
}

#[derive(Clone, Copy)]
struct CardMetrics {
    width: f32,
    cover_height: f32,
    height: f32,
    card_pad: f32,
}

fn document_card(
    ui: &mut egui::Ui,
    doc: &LibraryDocument,
    metrics: CardMetrics,
    selected: bool,
    thumbnail: Option<egui::TextureId>,
) -> egui::Response {
    let CardMetrics {
        width,
        cover_height,
        height,
        card_pad,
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

            // Sombra ambiental calibrada bajo el objeto portada (marrón cálido en claro, negro suave en oscuro).
            let shadow_color = if Theme::is_light_mode() {
                Color32::from_rgba_unmultiplied(46, 38, 26, (26.0 + 16.0 * hover_t) as u8)
            } else {
                Color32::from_black_alpha((95.0 + 35.0 * hover_t) as u8)
            };
            let shadow_rect = cover.translate(Vec2::new(0.0, 3.0 + 2.0 * hover_t));
            painter.rect_filled(
                shadow_rect,
                Rounding::same(crate::theme::RADIUS_SM),
                shadow_color,
            );

            paint_cover_or_thumbnail(
                painter,
                cover,
                Rounding::same(crate::theme::RADIUS_SM),
                &doc.id,
                6.0,
                thumbnail,
            );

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
            egui::Label::new(
                RichText::new(title_text)
                    .size(12.5)
                    .strong()
                    .color(Theme::text_primary()),
            )
            .wrap(),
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
        painter.rect_stroke(
            cover,
            rounding,
            Stroke::new(1.0_f32, Theme::border_subtle()),
        );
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
                let response = list_row(
                    ui,
                    doc,
                    selected,
                    thumbnails.get(&doc.id).copied(),
                    ListRowMetrics {
                        compact,
                        row_height,
                        thumb_w,
                        thumb_h,
                    },
                );
                handle_document_response(&response, ui, view, doc, action);
                response.context_menu(|ui| {
                    document_context_menu(ui, view, doc, action);
                });
                response.on_hover_text(doc.path.as_str());
            }
        });
}

/// Panel de detalles del documento seleccionado (368 px, tarjeta flotante a la derecha).
///
/// Muestra lo que ya está en el catálogo y las acciones básicas. Copiar la ruta
/// lo hace la propia vista; abrir y cambiar el favorito se delegan al anfitrión.
fn render_details(
    ctx: &egui::Context,
    view: &mut LibraryView,
    documents: &[LibraryDocument],
    available_tags: &[(String, usize)],
    thumbnails: &std::collections::HashMap<String, egui::TextureId>,
    action: &mut Option<LibraryAction>,
) {
    // Un documento puede desaparecer de la lista por un filtro o por la
    // reconciliación: los identificadores que ya no se ven se descartan.
    view.selection
        .retain(|id| documents.iter().any(|doc| &doc.id == id));
    if view.selection.is_empty() {
        return;
    }
    if view.selection.len() > 1 {
        render_bulk_details(ctx, view, documents, available_tags, action);
        return;
    }
    let selected_id = view.selection[0].clone();
    let Some(selected) = documents.iter().find(|doc| doc.id == selected_id) else {
        return;
    };

    let mut close = false;
    show_details_panel(ctx, |ui| {
        crate::theme::scroll_gutter(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(tr("DETALLES", "DETAILS"))
                        .size(10.0)
                        .strong()
                        .color(Theme::text_muted()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if crate::theme::close_icon_button(ui, "Cerrar los detalles") {
                        close = true;
                    }
                });
            });
        });

        ui.add_space(6.0);

        // La ventana puede ser baja: el contenido se desplaza dentro de la tarjeta.
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                crate::theme::scroll_gutter(ui, |ui| {
                    let content_width = ui.available_width().max(180.0);
                    ui.add_space(6.0);

                    // Cabecera editorial compacta: portada con sombra sutil + título,
                    // autor y estado en pastilla (color + icono + texto).
                    let cover_width = 88.0_f32;
                    let cover_size = Vec2::new(cover_width, cover_width * COVER_RATIO);
                    let cover_rounding = Rounding::same(crate::theme::RADIUS_SM);
                    let text_width = (content_width - cover_width - 14.0).max(120.0);
                    let cover_shadow = if Theme::is_light_mode() {
                        Color32::from_rgba_unmultiplied(36, 30, 22, 34)
                    } else {
                        Color32::from_black_alpha(130)
                    };

                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 14.0;
                        egui::Frame::none()
                            .fill(Theme::bg_card())
                            .rounding(cover_rounding)
                            .shadow(egui::Shadow {
                                offset: egui::vec2(0.0, 4.0),
                                blur: 12.0,
                                spread: 0.0,
                                color: cover_shadow,
                            })
                            .show(ui, |ui| {
                                let (cover, _) =
                                    ui.allocate_exact_size(cover_size, egui::Sense::hover());
                                paint_cover_or_thumbnail(
                                    ui.painter(),
                                    cover,
                                    cover_rounding,
                                    &selected.id,
                                    6.0,
                                    thumbnails.get(&selected.id).copied(),
                                );
                            });

                        ui.allocate_ui_with_layout(
                            Vec2::new(text_width, cover_size.y),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_max_width(text_width);
                                ui.add(
                                    egui::Label::new(
                                        Theme::display(&selected.title, 17.5)
                                            .strong()
                                            .color(Theme::text_primary()),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(4.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(
                                            selected.author.as_deref().unwrap_or_else(|| {
                                                tr("Sin autor", "Unknown author")
                                            }),
                                        )
                                        .size(12.0)
                                        .color(Theme::text_secondary()),
                                    )
                                    .wrap(),
                                );
                                // Estado silencioso cuando está sano (`Ready`); solo
                                // muestra pastilla si hay alerta, «Sin texto» o «Leído».
                                if selected.status != DocumentStatus::Ready
                                    || selected.scanned
                                    || selected.read
                                {
                                    ui.add_space(10.0);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                        if selected.status != DocumentStatus::Ready {
                                            let (status_color, status_icon, status_text) =
                                                status_badge(selected.status);
                                            crate::theme::semantic_pill(
                                                ui,
                                                status_icon,
                                                status_text,
                                                status_color,
                                            );
                                        }
                                        if selected.scanned {
                                            crate::theme::semantic_pill(
                                                ui,
                                                icons::WARNING,
                                                tr("Sin texto", "No text"),
                                                Theme::warning(),
                                            );
                                        }
                                        if selected.read {
                                            crate::theme::semantic_pill(
                                                ui,
                                                icons::CHECK,
                                                tr("Leído", "Read"),
                                                Theme::success(),
                                            );
                                        }
                                    });
                                }
                            },
                        );
                    });

                    // Antes de abrir, el panel indica el progreso y en qué página se
                    // quedó la lectura. Se limita al total conocido; la página 1 no
                    // aporta contexto adicional.
                    let continue_page = selected
                        .reading_page
                        .map(|page| page.min(selected.page_count.max(1)))
                        .filter(|page| *page > 1);
                    if let Some(page) = continue_page {
                        ui.add_space(14.0);
                        let total = selected.page_count.max(1);
                        let ratio = (page as f32 / total as f32).clamp(0.0, 1.0);
                        let percent = (ratio * 100.0).round() as u32;
                        let progress_inner_w = (content_width - 24.0).max(120.0);
                        egui::Frame::none()
                            .fill(Theme::bg_subtle())
                            .rounding(Rounding::same(crate::theme::RADIUS_CONTROL))
                            .inner_margin(egui::Margin::symmetric(12.0, 10.0))
                            .show(ui, |ui| {
                                ui.set_min_width(progress_inner_w);
                                ui.set_max_width(progress_inner_w);
                                ui.horizontal(|ui| {
                                    let link = egui::Link::new(
                                        RichText::new(if crate::i18n::is_english() {
                                            format!("Continue on page {page}")
                                        } else {
                                            format!("Continuar en la página {page}")
                                        })
                                        .size(12.0)
                                        .strong()
                                        .color(Theme::accent_text()),
                                    );
                                    if ui
                                        .add(link)
                                        .on_hover_text(tr(
                                            "Abrir el documento y seguir en esa página",
                                            "Open the document and resume at this page",
                                        ))
                                        .clicked()
                                    {
                                        *action = Some(LibraryAction::Open(selected.id.clone()));
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(
                                            RichText::new(format!("{percent}%"))
                                                .size(11.0)
                                                .monospace()
                                                .color(Theme::text_muted()),
                                        );
                                    });
                                });
                                ui.add_space(7.0);
                                let (bar_rect, _) = ui.allocate_exact_size(
                                    Vec2::new(progress_inner_w, 4.0),
                                    egui::Sense::hover(),
                                );
                                let track_rounding = Rounding::same(crate::theme::RADIUS_PILL);
                                ui.painter().rect_filled(
                                    bar_rect,
                                    track_rounding,
                                    Theme::border_subtle(),
                                );
                                let fill_rect = Rect::from_min_size(
                                    bar_rect.min,
                                    Vec2::new(
                                        (bar_rect.width() * ratio).max(4.0),
                                        bar_rect.height(),
                                    ),
                                );
                                ui.painter().rect_filled(
                                    fill_rect,
                                    track_rounding,
                                    Theme::accent(),
                                );
                            });
                    }

                    ui.add_space(14.0);
                    if crate::theme::panel_primary_button(
                        ui,
                        content_width,
                        &format!(
                            "{}  {}",
                            icons::FILE_PDF,
                            tr("Abrir documento", "Open document")
                        ),
                    ) {
                        *action = Some(LibraryAction::Open(selected.id.clone()));
                    }
                    ui.add_space(8.0);
                    if crate::theme::panel_secondary_button(
                        ui,
                        content_width,
                        &format!(
                            "{}  {}",
                            icons::PLUS,
                            tr("Abrir en pestaña nueva", "Open in new tab")
                        ),
                    ) {
                        *action = Some(LibraryAction::OpenInNewTab(selected.id.clone()));
                    }

                    ui.add_space(8.0);
                    let copy_id = egui::Id::new("details_path_copied_at").with(&selected.id);
                    let now = ctx.input(|input| input.time);
                    let copied_recently = ctx
                        .data(|data| data.get_temp::<f64>(copy_id))
                        .is_some_and(|at| now >= at && now - at < 1.6);
                    if copied_recently {
                        ctx.request_repaint_after(std::time::Duration::from_millis(120));
                    }
                    let (copy_label, copy_color) = if copied_recently {
                        (
                            format!("{}  {}", icons::CHECK, tr("Ruta copiada", "Path copied")),
                            Theme::success(),
                        )
                    } else {
                        (
                            format!("{}  {}", icons::CLIPBOARD, tr("Copiar ruta", "Copy path")),
                            Theme::text_secondary(),
                        )
                    };
                    if crate::theme::panel_action_row(ui, content_width, &copy_label, copy_color) {
                        ui.ctx().copy_text(selected.path.clone());
                        ctx.data_mut(|data| data.insert_temp(copy_id, now));
                    }
                    if crate::theme::panel_action_row(
                        ui,
                        content_width,
                        &format!(
                            "{}  {}",
                            icons::FOLDER_OPEN,
                            tr("Mostrar en el Explorador", "Show in Explorer")
                        ),
                        Theme::text_secondary(),
                    ) {
                        *action = Some(LibraryAction::Reveal(selected.id.clone()));
                    }
                    if crate::theme::panel_action_row(
                        ui,
                        content_width,
                        &format!(
                            "{}  {}",
                            icons::ARROW_SQUARE_OUT,
                            tr("Abrir con otra app…", "Open with another app…")
                        ),
                        Theme::text_secondary(),
                    ) {
                        *action = Some(LibraryAction::OpenExternal(selected.id.clone()));
                    }
                    if matches!(
                        selected.status,
                        DocumentStatus::Failed | DocumentStatus::Stale
                    ) {
                        if let Some(reason) = selected.failure.as_deref()
                            && !reason.trim().is_empty()
                        {
                            ui.add_space(4.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(reason).size(10.5).color(Theme::danger()),
                                )
                                .wrap(),
                            );
                        }
                        if crate::theme::panel_action_row(
                            ui,
                            content_width,
                            &format!(
                                "{}  {}",
                                icons::ARROWS_CLOCKWISE,
                                tr("Reintentar análisis", "Retry analysis")
                            ),
                            Theme::accent_text(),
                        ) {
                            *action = Some(LibraryAction::Retry(selected.id.clone()));
                        }
                    }
                    if selected.status == DocumentStatus::Ready
                        && selected.page_count > 0
                        && crate::theme::panel_action_row(
                            ui,
                            content_width,
                            &format!("{}  {}", icons::PRINTER, tr("Imprimir…", "Print…")),
                            Theme::text_secondary(),
                        )
                    {
                        *action = Some(LibraryAction::Print(selected.id.clone()));
                    }
                    if selected.status == DocumentStatus::Missing
                        && crate::theme::panel_action_row(
                            ui,
                            content_width,
                            &format!(
                                "{}  {}",
                                icons::FOLDER_OPEN,
                                tr("Reubicar archivo…", "Relocate file…")
                            ),
                            Theme::accent(),
                        )
                    {
                        *action = Some(LibraryAction::RelocateMissing(selected.id.clone()));
                    }
                    if selected.status == DocumentStatus::Missing
                        && crate::theme::panel_action_row(
                            ui,
                            content_width,
                            &format!(
                                "{}  {}",
                                icons::TRASH,
                                tr("Quitar de la biblioteca", "Remove from library")
                            ),
                            Theme::danger(),
                        )
                    {
                        *action = Some(LibraryAction::RemoveMissing(selected.id.clone()));
                    }
                    let editing_this = view.editing_doc_id.as_deref() == Some(selected.id.as_str());
                    if !editing_this
                        && crate::theme::panel_action_row(
                            ui,
                            content_width,
                            &format!(
                                "{}  {}",
                                icons::PENCIL_SIMPLE,
                                tr("Editar título y autor", "Edit title and author")
                            ),
                            Theme::text_secondary(),
                        )
                    {
                        view.editing_doc_id = Some(selected.id.clone());
                        view.edit_title.clone_from(&selected.title);
                        view.edit_author = selected.author.clone().unwrap_or_default();
                    }
                    if editing_this {
                        ui.add_space(6.0);
                        egui::Frame::none()
                            .fill(Theme::bg_subtle())
                            .stroke(Stroke::new(1.0_f32, Theme::border_card()))
                            .rounding(Rounding::same(crate::theme::RADIUS_CONTROL))
                            .inner_margin(egui::Margin::same(10.0))
                            .show(ui, |ui| {
                                ui.set_width((content_width - 20.0).max(120.0));
                                ui.label(
                                    RichText::new(tr("TÍTULO", "TITLE"))
                                        .size(9.0)
                                        .strong()
                                        .color(Theme::text_muted()),
                                );
                                ui.add_space(2.0);
                                let title_resp = ui.add(
                                    egui::TextEdit::singleline(&mut view.edit_title)
                                        .desired_width(f32::INFINITY),
                                );
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(tr("AUTOR", "AUTHOR"))
                                        .size(9.0)
                                        .strong()
                                        .color(Theme::text_muted()),
                                );
                                ui.add_space(2.0);
                                let author_resp = ui.add(
                                    egui::TextEdit::singleline(&mut view.edit_author)
                                        .hint_text(tr("Opcional", "Optional"))
                                        .desired_width(f32::INFINITY),
                                );
                                let trimmed_title = view.edit_title.trim().to_owned();
                                let can_save = !trimmed_title.is_empty();
                                let pressed_enter = (title_resp.lost_focus()
                                    || author_resp.lost_focus())
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                let pressed_esc = ui.input(|i| i.key_pressed(egui::Key::Escape));

                                ui.add_space(8.0);
                                let mut save_now = pressed_enter && can_save;
                                let mut cancel_now = pressed_esc;
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let save_btn = ui.add_enabled(
                                        can_save,
                                        egui::Button::new(
                                            RichText::new(tr("Guardar", "Save"))
                                                .size(11.5)
                                                .strong()
                                                .color(Color32::WHITE),
                                        )
                                        .fill(Theme::accent_fill())
                                        .stroke(Stroke::NONE)
                                        .rounding(Rounding::same(crate::theme::RADIUS_SM)),
                                    );
                                    if save_btn.clicked() {
                                        save_now = true;
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(tr("Cancelar", "Cancel"))
                                                    .size(11.5)
                                                    .color(Theme::text_secondary()),
                                            )
                                            .fill(Theme::bg_card())
                                            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                                            .rounding(Rounding::same(crate::theme::RADIUS_SM)),
                                        )
                                        .clicked()
                                    {
                                        cancel_now = true;
                                    }
                                });

                                if save_now {
                                    let trimmed_author = view.edit_author.trim();
                                    let author = (!trimmed_author.is_empty())
                                        .then(|| trimmed_author.to_owned());
                                    *action = Some(LibraryAction::UpdateMetadata {
                                        id: selected.id.clone(),
                                        title: trimmed_title,
                                        author,
                                    });
                                    view.editing_doc_id = None;
                                } else if cancel_now {
                                    view.editing_doc_id = None;
                                }
                            });
                    }
                    let (favorite_label, favorite_color) = if selected.favorite {
                        (
                            format!(
                                "{}  {}",
                                icons::STAR,
                                tr("Quitar de favoritos", "Remove from favorites")
                            ),
                            Theme::warning(),
                        )
                    } else {
                        (
                            format!(
                                "{}  {}",
                                icons::STAR,
                                tr("Añadir a favoritos", "Add to favorites")
                            ),
                            Theme::text_secondary(),
                        )
                    };
                    if crate::theme::panel_action_row(
                        ui,
                        content_width,
                        &favorite_label,
                        favorite_color,
                    ) {
                        *action = Some(LibraryAction::ToggleFavorite(selected.id.clone()));
                    }
                    let (read_label, read_color) = if selected.read {
                        (
                            format!(
                                "{}  {}",
                                icons::BOOK_OPEN,
                                tr("Marcar como no leído", "Mark as unread")
                            ),
                            Theme::text_secondary(),
                        )
                    } else {
                        (
                            format!(
                                "{}  {}",
                                icons::CHECK,
                                tr("Marcar como leído", "Mark as read")
                            ),
                            Theme::success(),
                        )
                    };
                    if crate::theme::panel_action_row(ui, content_width, &read_label, read_color) {
                        *action = Some(LibraryAction::ToggleRead(selected.id.clone()));
                    }

                    crate::theme::hairline_divider(ui);

                    ui.label(
                        RichText::new(tr("INFORMACIÓN", "DETAILS"))
                            .size(9.5)
                            .strong()
                            .color(Theme::text_muted()),
                    );
                    ui.add_space(8.0);
                    let col_gap = 14.0_f32;
                    let col_width = ((content_width - col_gap) * 0.5).max(80.0);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = col_gap;
                        crate::theme::metric_cell(
                            ui,
                            col_width,
                            tr("PÁGINAS", "PAGES"),
                            &selected.page_count.to_string(),
                            true,
                        );
                        crate::theme::metric_cell(
                            ui,
                            col_width,
                            tr("TAMAÑO", "SIZE"),
                            &format_bytes(selected.size_bytes),
                            true,
                        );
                    });
                    ui.add_space(10.0);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = col_gap;
                        crate::theme::metric_cell(
                            ui,
                            col_width,
                            tr("AÑADIDO", "ADDED"),
                            &date_only(&selected.added_at),
                            false,
                        );
                        crate::theme::metric_cell(
                            ui,
                            col_width,
                            tr("ÚLTIMO ACCESO", "LAST OPENED"),
                            &opened_on(selected),
                            false,
                        );
                    });

                    ui.add_space(12.0);
                    ui.label(
                        RichText::new(tr("RUTA", "PATH"))
                            .size(9.0)
                            .strong()
                            .color(Theme::text_muted()),
                    );
                    ui.add_space(4.0);
                    let path_inner_w = (content_width - 20.0).max(120.0);
                    egui::Frame::none()
                        .fill(Theme::bg_subtle())
                        .rounding(Rounding::same(crate::theme::RADIUS_SM))
                        .inner_margin(egui::Margin::symmetric(10.0, 8.0))
                        .show(ui, |ui| {
                            ui.set_min_width(path_inner_w);
                            ui.set_max_width(path_inner_w);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&selected.path)
                                        .size(10.5)
                                        .monospace()
                                        .color(Theme::text_secondary()),
                                )
                                .wrap(),
                            )
                            .on_hover_text(tr(
                                "Ubicación local del archivo PDF",
                                "Local path to the PDF file",
                            ));
                        });

                    if !selected.content_hash.is_empty() {
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new(tr("HASH BLAKE3", "BLAKE3 HASH"))
                                .size(9.0)
                                .strong()
                                .color(Theme::text_muted()),
                        );
                        ui.add_space(4.0);
                        let hash_copy_id =
                            egui::Id::new(("details_hash_copied_at", selected.id.as_str()));
                        let hash_copied = ctx
                            .data(|data| data.get_temp::<f64>(hash_copy_id))
                            .is_some_and(|at| now >= at && now - at < 1.6);
                        if hash_copied {
                            ctx.request_repaint_after(std::time::Duration::from_millis(120));
                        }
                        let short = short_hash(&selected.content_hash);
                        egui::Frame::none()
                            .fill(Theme::bg_subtle())
                            .rounding(Rounding::same(crate::theme::RADIUS_SM))
                            .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                            .show(ui, |ui| {
                                ui.set_min_width(path_inner_w);
                                ui.set_max_width(path_inner_w);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&short)
                                            .size(10.5)
                                            .monospace()
                                            .color(Theme::text_secondary()),
                                    )
                                    .on_hover_text(&selected.content_hash);
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let (label, color) = if hash_copied {
                                            (
                                                format!(
                                                    "{} {}",
                                                    icons::CHECK,
                                                    tr("Hash copiado", "Hash copied")
                                                ),
                                                Theme::success(),
                                            )
                                        } else {
                                            (
                                                format!(
                                                    "{} {}",
                                                    icons::CLIPBOARD,
                                                    tr("Copiar hash", "Copy hash")
                                                ),
                                                Theme::text_muted(),
                                            )
                                        };
                                        let btn = egui::Button::new(
                                            RichText::new(label).size(10.5).color(color),
                                        )
                                        .frame(false);
                                        if ui
                                            .add(btn)
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text(tr(
                                                "Copiar huella BLAKE3 completa",
                                                "Copy full BLAKE3 digest",
                                            ))
                                            .clicked()
                                        {
                                            ui.ctx().copy_text(selected.content_hash.clone());
                                            ctx.data_mut(|data| {
                                                data.insert_temp(hash_copy_id, now);
                                            });
                                        }
                                    });
                                });
                            });
                    }

                    crate::theme::hairline_divider(ui);

                    // Las etiquetas van al final para que las acciones principales
                    // sigan visibles sobre el pliegue en ventanas bajas.
                    tags_field(ui, selected, view, available_tags, content_width, action);
                });
            });
    });

    if close {
        view.selection.clear();
    }
}

/// Resumen cuando hay más de un documento seleccionado.
///
/// Reutiliza el mismo marco flotante y ancho que los detalles individuales para
/// que la retícula no salte al cambiar el tamaño de la selección.
fn render_bulk_details(
    ctx: &egui::Context,
    view: &mut LibraryView,
    documents: &[LibraryDocument],
    available_tags: &[(String, usize)],
    action: &mut Option<LibraryAction>,
) {
    let selected: Vec<&LibraryDocument> = documents
        .iter()
        .filter(|doc| view.selection.iter().any(|id| id == &doc.id))
        .collect();
    let Some(first) = selected.first() else {
        return;
    };
    let ids: Vec<String> = selected.iter().map(|doc| doc.id.clone()).collect();
    let all_favorite = selected.iter().all(|doc| doc.favorite);
    let all_read = selected.iter().all(|doc| doc.read);
    let mut present_tags: std::collections::BTreeMap<String, String> =
        std::collections::BTreeMap::new();
    for doc in &selected {
        for tag in &doc.tags {
            present_tags
                .entry(tag.to_lowercase())
                .or_insert_with(|| tag.clone());
        }
    }
    let pages: u64 = selected.iter().map(|doc| u64::from(doc.page_count)).sum();
    let size: u64 = selected.iter().map(|doc| doc.size_bytes).sum();
    let mut close = false;

    show_details_panel(ctx, |ui| {
        let mut content_width = 180.0_f32;
        crate::theme::scroll_gutter(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(if crate::i18n::is_english() {
                        format!("{} DOCUMENTS", selected.len())
                    } else {
                        format!("{} DOCUMENTOS", selected.len())
                    })
                    .size(10.0)
                    .strong()
                    .color(Theme::text_muted()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if crate::theme::close_icon_button(
                        ui,
                        tr("Quitar la selección", "Clear selection"),
                    ) {
                        close = true;
                    }
                });
            });

            ui.add_space(14.0);
            content_width = ui.available_width().max(180.0);
            ui.label(
                Theme::display(
                    if crate::i18n::is_english() {
                        format!(
                            "{} selected",
                            count_label(selected.len() as u64, "document", "documents")
                        )
                    } else {
                        format!(
                            "{} seleccionados",
                            count_label(selected.len() as u64, "documento", "documentos")
                        )
                    },
                    18.5,
                )
                .strong()
                .color(Theme::text_primary()),
            );
            ui.add_space(12.0);
            let col_gap = 14.0_f32;
            let col_width = ((content_width - col_gap) * 0.5).max(80.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = col_gap;
                crate::theme::metric_cell(
                    ui,
                    col_width,
                    tr("PÁGINAS TOTALES", "TOTAL PAGES"),
                    &pages.to_string(),
                    true,
                );
                crate::theme::metric_cell(
                    ui,
                    col_width,
                    tr("TAMAÑO TOTAL", "TOTAL SIZE"),
                    &format_bytes(size),
                    true,
                );
            });

            crate::theme::hairline_divider(ui);

            ui.label(
                RichText::new(tr("ACCIONES EN LOTE", "BULK ACTIONS"))
                    .size(9.5)
                    .strong()
                    .color(Theme::text_muted()),
            );
            ui.add_space(6.0);
            let (read_label, read_color, next_read) = if all_read {
                (
                    format!(
                        "{}  {}",
                        icons::BOOK_OPEN,
                        tr("Marcar todos como no leídos", "Mark all as unread")
                    ),
                    Theme::text_secondary(),
                    false,
                )
            } else {
                (
                    format!(
                        "{}  {}",
                        icons::CHECK,
                        tr("Marcar todos como leídos", "Mark all as read")
                    ),
                    Theme::success(),
                    true,
                )
            };
            if crate::theme::panel_action_row(ui, content_width, &read_label, read_color) {
                *action = Some(LibraryAction::BulkSetRead {
                    ids: ids.clone(),
                    read: next_read,
                });
            }
            let (fav_label, fav_color, next_fav) = if all_favorite {
                (
                    format!(
                        "{}  {}",
                        icons::STAR,
                        tr("Quitar todos de favoritos", "Remove all from favorites")
                    ),
                    Theme::warning(),
                    false,
                )
            } else {
                (
                    format!(
                        "{}  {}",
                        icons::STAR,
                        tr("Añadir todos a favoritos", "Add all to favorites")
                    ),
                    Theme::text_secondary(),
                    true,
                )
            };
            if crate::theme::panel_action_row(ui, content_width, &fav_label, fav_color) {
                *action = Some(LibraryAction::BulkSetFavorite {
                    ids: ids.clone(),
                    favorite: next_fav,
                });
            }

            crate::theme::hairline_divider(ui);

            ui.label(
                RichText::new(tr("ETIQUETAS", "TAGS"))
                    .size(9.5)
                    .strong()
                    .color(Theme::text_muted()),
            );
            ui.add_space(6.0);
            let mut remove_tag = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                if present_tags.is_empty() {
                    ui.label(
                        RichText::new(tr("Sin etiquetas", "No tags"))
                            .size(11.0)
                            .color(Theme::text_muted()),
                    );
                }
                let chip_border =
                    crate::theme::lerp_color(Theme::bg_surface(), Theme::accent(), 0.35);
                for tag in present_tags.values() {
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
                        .on_hover_text(tr("Quitar de los seleccionados", "Remove from selected"))
                        .clicked()
                    {
                        remove_tag = Some(tag.clone());
                    }
                }
            });
            if let Some(tag) = remove_tag {
                *action = Some(LibraryAction::BulkRemoveTag {
                    ids: ids.clone(),
                    tag,
                });
            }

            ui.add_space(8.0);
            let response = ui
                .scope(|ui| {
                    let visuals = ui.visuals_mut();
                    visuals.extreme_bg_color = Theme::bg_subtle();
                    visuals.widgets.inactive.bg_stroke =
                        Stroke::new(1.0_f32, Theme::border_subtle());
                    visuals.widgets.inactive.rounding =
                        Rounding::same(crate::theme::RADIUS_CONTROL);
                    visuals.widgets.hovered.rounding = Rounding::same(crate::theme::RADIUS_CONTROL);
                    visuals.widgets.active.rounding = Rounding::same(crate::theme::RADIUS_CONTROL);
                    ui.add(
                        egui::TextEdit::singleline(&mut view.bulk_tag_input)
                            .id(egui::Id::new(BULK_TAG_INPUT_ID))
                            .hint_text(tr("Añadir etiqueta a todos…", "Add tag to all…"))
                            .margin(egui::Margin::symmetric(10.0, 7.0))
                            .desired_width(content_width),
                    )
                })
                .inner;
            if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                let candidate = view.bulk_tag_input.trim().to_owned();
                if !candidate.is_empty() {
                    *action = Some(LibraryAction::BulkAddTag {
                        ids: ids.clone(),
                        tag: candidate,
                    });
                }
                view.bulk_tag_input.clear();
            }

            let typed = view.bulk_tag_input.trim().to_lowercase();
            let suggestions: Vec<&str> = available_tags
                .iter()
                .map(|(tag, _)| tag.as_str())
                .filter(|tag| {
                    let missing_on_some = selected
                        .iter()
                        .any(|doc| !doc.tags.iter().any(|t| t.eq_ignore_ascii_case(tag)));
                    missing_on_some && (typed.is_empty() || tag.to_lowercase().contains(&typed))
                })
                .take(6)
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
                            *action = Some(LibraryAction::BulkAddTag {
                                ids: ids.clone(),
                                tag: tag.to_owned(),
                            });
                            view.bulk_tag_input.clear();
                        }
                    }
                });
            }

            crate::theme::hairline_divider(ui);
        });

        egui::ScrollArea::vertical()
            .max_height(180.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                crate::theme::scroll_gutter(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    for doc in &selected {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(icons::FILE_PDF)
                                    .size(12.0)
                                    .color(Theme::text_muted()),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&doc.title)
                                        .size(11.5)
                                        .color(Theme::text_primary()),
                                )
                                .truncate(),
                            );
                        });
                    }
                });
            });

        crate::theme::scroll_gutter(ui, |ui| {
            ui.add_space(16.0);
            if crate::theme::panel_primary_button(
                ui,
                content_width,
                &format!(
                    "{}  {}",
                    icons::FILE_PDF,
                    tr("Abrir el primero", "Open first")
                ),
            ) {
                *action = Some(LibraryAction::Open(first.id.clone()));
                close = true;
            }
            ui.add_space(6.0);
            if crate::theme::panel_action_row(
                ui,
                content_width,
                &format!(
                    "{}  {}",
                    icons::X,
                    tr("Quitar selección", "Clear selection")
                ),
                Theme::text_secondary(),
            ) {
                close = true;
            }
        });
    });

    if close {
        view.selection.clear();
    }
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
    action: &mut Option<LibraryAction>,
) {
    ui.set_min_width(228.0);
    ui.set_max_width(260.0);
    ui.add_space(2.0);
    ui.add(
        egui::Label::new(
            RichText::new(&doc.title)
                .size(11.0)
                .strong()
                .color(Theme::text_muted()),
        )
        .truncate(),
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
        icons::PLUS,
        tr("Abrir en pestaña nueva", "Open in new tab"),
        None,
        true,
    ) {
        *action = Some(LibraryAction::OpenInNewTab(doc.id.clone()));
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
            card_frame.show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                add_contents(ui);
            });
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
        ui.label(
            RichText::new(tr("ETIQUETAS", "TAGS"))
                .size(9.5)
                .strong()
                .color(Theme::text_muted()),
        );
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
struct ListRowMetrics {
    compact: bool,
    row_height: f32,
    thumb_w: f32,
    thumb_h: f32,
}

fn list_row(
    ui: &mut egui::Ui,
    doc: &LibraryDocument,
    selected: bool,
    thumbnail: Option<egui::TextureId>,
    metrics: ListRowMetrics,
) -> egui::Response {
    let ListRowMetrics {
        compact,
        row_height,
        thumb_w,
        thumb_h,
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
        return response;
    }

    let pad_y = (row_height - thumb_h) * 0.5;
    let thumb = Rect::from_min_size(
        egui::pos2(rect.left() + 10.0, rect.top() + pad_y),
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
        if response.has_focus() {
            crate::theme::paint_focus_ring(
                painter,
                rect,
                Rounding::same(crate::theme::RADIUS_CARD),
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

    let text_left = thumb.right() + if compact { 12.0 } else { 14.0 };
    let text_top = if compact { 6.0 } else { 9.0 };
    let text_bottom = if compact { 5.0 } else { 7.0 };
    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_max(
                egui::pos2(text_left, rect.top() + text_top),
                egui::pos2(rect.right() - 12.0, rect.bottom() - text_bottom),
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
            egui::Label::new(
                RichText::new(&doc.title)
                    .size(12.5)
                    .strong()
                    .color(Theme::text_primary()),
            )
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
        } else if doc.read {
            ui.label(
                RichText::new(format!("{} {}", icons::CHECK, tr("Leído", "Read")))
                    .size(10.5)
                    .color(Theme::success()),
            );
        }
        ui.label(
            RichText::new(format!(
                "{} pág. · {}",
                doc.page_count,
                format_bytes(doc.size_bytes)
            ))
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

    response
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
                RichText::new(tr(
                    "Sin coincidencias en título o autor",
                    "No matches in title or author",
                ))
                .size(19.0)
                .strong()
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
                RichText::new(if crate::i18n::is_english() {
                    format!("{}  Search “{query}” in content", icons::MAGNIFYING_GLASS)
                } else {
                    format!("{}  Buscar «{query}» en contenido", icons::MAGNIFYING_GLASS)
                })
                .size(13.0)
                .strong()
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
            RichText::new(if library_is_empty {
                tr("Tu biblioteca está en calma", "Your library is quiet")
            } else {
                tr(
                    "No hay documentos en este filtro",
                    "No documents match this filter",
                )
            })
            .size(19.0)
            .strong()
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
        let import = egui::Button::new(
            RichText::new(label)
                .size(13.0)
                .strong()
                .color(Color32::WHITE),
        )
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
mod tests {
    use super::*;

    /// Documento de prueba con una ruta de Windows.
    fn sample_document() -> LibraryDocument {
        LibraryDocument {
            id: "doc-1".to_owned(),
            title: "Presupuesto".to_owned(),
            author: None,
            path: r"C:\docs\presupuesto.pdf".to_owned(),
            page_count: 3,
            size_bytes: 1024,
            status: DocumentStatus::Ready,
            favorite: false,
            last_opened_at: None,
            added_at: "2026-12-01T10:00:00Z".to_owned(),
            tags: vec!["Impuestos".to_owned()],
            reading_page: None,
            scanned: false,
            failure: None,
            read: false,
            content_hash: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                .to_owned(),
        }
    }

    #[test]
    fn every_sort_order_has_a_label() {
        for sort in [
            SortKey::RecentActivity,
            SortKey::Title,
            SortKey::PageCount,
            SortKey::Size,
            SortKey::AddedAt,
        ] {
            assert!(!sort_label(sort).is_empty());
        }
    }

    #[test]
    fn compact_density_tightens_grid_and_list_metrics() {
        let (comf_pad, comf_gap, comf_min, comf_text) = grid_metrics(false);
        let (comp_pad, comp_gap, comp_min, comp_text) = grid_metrics(true);
        assert!(comp_pad < comf_pad);
        assert!(comp_gap < comf_gap);
        assert!(comp_min < comf_min);
        assert!(comp_text <= comf_text);

        let (comf_h, comf_row_gap, comf_tw, comf_th) = list_metrics(false);
        let (comp_h, comp_row_gap, comp_tw, comp_th) = list_metrics(true);
        assert!(comp_h < comf_h);
        assert!(comp_row_gap < comf_row_gap);
        assert!(comp_tw < comf_tw && comp_th < comf_th);
    }

    /// Dibuja sin ventana y devuelve los textos que quedan dentro del recorte.
    fn drawn_texts(draw: impl FnMut(&egui::Context)) -> Vec<String> {
        drawn_texts_sized(Vec2::new(1200.0, 800.0), draw)
    }

    /// Igual que [`drawn_texts`], con un tamaño de ventana concreto.
    fn drawn_texts_sized(size: Vec2, mut draw: impl FnMut(&egui::Context)) -> Vec<String> {
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), size)),
            ..egui::RawInput::default()
        };
        let output = ctx.run(input, &mut draw);

        output
            .shapes
            .into_iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text)
                    if clipped.clip_rect.intersects(text.visual_bounding_rect()) =>
                {
                    Some(text.galley.job.text.clone())
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_header_offers_both_view_modes() {
        let mut view = LibraryView::default();
        let documents = [sample_document()];
        let texts = drawn_texts(|ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::none().inner_margin(egui::Margin::same(24.0)))
                .show(ctx, |ui| {
                    let mut action = None;
                    render_header(ui, &mut view, &documents, &[], &mut action);
                });
        });

        assert!(
            texts.iter().any(|text| text == "Lista"),
            "faltó «Lista»: {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text == "Cuadrícula"),
            "faltó «Cuadrícula»: {texts:?}"
        );
    }

    #[test]
    fn the_header_controls_keep_order_and_compact_width() {
        let mut view = LibraryView::default();
        let documents = [sample_document()];
        let size = Vec2::new(1200.0, 800.0);
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), size)),
            ..egui::RawInput::default()
        };
        let mut draw = |ctx: &egui::Context| {
            egui::CentralPanel::default()
                .frame(egui::Frame::none().inner_margin(egui::Margin::same(24.0)))
                .show(ctx, |ui| {
                    let mut action = None;
                    render_header(ui, &mut view, &documents, &[], &mut action);
                });
        };
        let _ = ctx.run(input(), &mut draw);
        let output = ctx.run(input(), &mut draw);

        let rect_of = |label: &str| {
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.job.text == label => {
                        Some(text.visual_bounding_rect())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("no se dibujó «{label}»"))
        };

        let title_rect = rect_of("Biblioteca");
        let sort_rect = rect_of("Más recientes");
        let grid_rect = rect_of("Cuadrícula");
        let list_rect = rect_of("Lista");

        assert!(
            title_rect.right() < sort_rect.left(),
            "el título y el orden se solapan o invierten: {title_rect:?} vs {sort_rect:?}"
        );
        assert!(
            sort_rect.right() < grid_rect.left(),
            "el orden y «Cuadrícula» se solapan o invierten: {sort_rect:?} vs {grid_rect:?}"
        );
        assert!(
            grid_rect.right() < list_rect.left(),
            "«Cuadrícula» y «Lista» se solapan o invierten: {grid_rect:?} vs {list_rect:?}"
        );
        assert!(
            list_rect.right() <= size.x,
            "el selector se sale de la ventana: {list_rect:?}"
        );
        assert!(
            (list_rect.right() - grid_rect.left()) < 220.0,
            "el selector segmentado se estiró demasiado: grid={grid_rect:?}, list={list_rect:?}"
        );
        assert!(
            title_rect.bottom() < 120.0 && grid_rect.bottom() < 120.0,
            "la cabecera creció verticalmente: title={title_rect:?}, grid={grid_rect:?}"
        );
    }

    #[test]
    fn the_list_view_shows_the_document_path() {
        let mut view = LibraryView {
            mode: LibraryMode::List,
            ..LibraryView::default()
        };
        let documents = [sample_document()];
        let counts = LibraryCounts {
            all: 1,
            unread: 1,
            ..LibraryCounts::default()
        };
        let texts = drawn_texts(|ctx| {
            let _ = render_library(
                ctx,
                &mut view,
                &documents,
                &counts,
                false,
                &std::collections::HashMap::new(),
                None,
            );
        });

        assert!(
            texts.iter().any(|text| text == r"C:\docs\presupuesto.pdf"),
            "la fila no muestra la ruta: {texts:?}"
        );
    }

    #[test]
    fn the_details_panel_shows_the_selected_document() {
        let mut view = LibraryView {
            selection: vec!["doc-1".to_owned()],
            ..LibraryView::default()
        };
        let documents = [sample_document()];
        let counts = LibraryCounts {
            all: 1,
            unread: 1,
            ..LibraryCounts::default()
        };
        // Ventana alta: las etiquetas van tras las acciones y en una ventana
        // baja se alcanzan con el scroll.
        let texts = drawn_texts_sized(Vec2::new(1200.0, 1080.0), |ctx| {
            let _ = render_library(
                ctx,
                &mut view,
                &documents,
                &counts,
                false,
                &std::collections::HashMap::new(),
                None,
            );
        });

        // Los botones llevan el icono del juego Phosphor delante del texto.
        for expected in [
            "DETALLES".to_owned(),
            "Presupuesto".to_owned(),
            "Sin autor".to_owned(),
            r"C:\docs\presupuesto.pdf".to_owned(),
            "PÁGINAS".to_owned(),
            "TAMAÑO".to_owned(),
            format!("{}  Abrir documento", icons::FILE_PDF),
            format!("{}  Copiar ruta", icons::CLIPBOARD),
            format!("{}  Mostrar en el Explorador", icons::FOLDER_OPEN),
            format!("{}  Imprimir…", icons::PRINTER),
            format!("{}  Añadir a favoritos", icons::STAR),
            "ETIQUETAS".to_owned(),
            "Impuestos  ×".to_owned(),
            "Añadir etiqueta…".to_owned(),
        ] {
            assert!(
                texts.iter().any(|text| text == &expected),
                "faltó «{expected}»: {texts:?}"
            );
        }
    }

    #[test]
    fn the_topbar_offers_the_settings_screen() {
        let mut view = LibraryView::default();
        let documents: [LibraryDocument; 0] = [];
        let counts = LibraryCounts::default();
        let texts = drawn_texts(|ctx| {
            let _ = render_library(
                ctx,
                &mut view,
                &documents,
                &counts,
                false,
                &std::collections::HashMap::new(),
                None,
            );
        });

        assert!(
            texts.iter().any(|text| text.contains(icons::GEAR)),
            "faltó el botón de ajustes: {texts:?}"
        );
    }

    /// Anchos de referencia del arreglo de la barra superior: uno ancho y otro
    /// estrecho. Ninguno debe empujar botones fuera de la ventana.
    #[test]
    fn the_topbar_fits_wide_and_narrow_windows() {
        for (size, full_labels) in [
            (Vec2::new(1400.0, 900.0), true),
            (Vec2::new(1060.0, 800.0), true),
            (Vec2::new(560.0, 700.0), false),
        ] {
            let mut view = LibraryView::default();
            let documents: [LibraryDocument; 0] = [];
            let counts = LibraryCounts::default();
            let ctx = egui::Context::default();
            Theme::apply(&ctx);
            let input = || egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), size)),
                ..egui::RawInput::default()
            };
            let mut draw = |ctx: &egui::Context| {
                let _ = render_library(
                    ctx,
                    &mut view,
                    &documents,
                    &counts,
                    false,
                    &std::collections::HashMap::new(),
                    None,
                );
            };
            // Dos pasadas: la primera fija el tamaño de los widgets.
            let _ = ctx.run(input(), &mut draw);
            let output = ctx.run(input(), &mut draw);

            let search_label = "Filtrar o buscar en contenido…";
            // Solo la barra superior: la pantalla vacía repite el texto de importar.
            let topbar_texts: Vec<&str> = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.visual_bounding_rect().min.y < 80.0 => {
                        Some(text.galley.job.text.as_str())
                    }
                    _ => None,
                })
                .collect();
            assert!(
                topbar_texts.contains(&search_label),
                "faltó el buscador a {size:?}: {topbar_texts:?}"
            );
            let import_label = format!("{}  Importar carpeta", icons::FOLDER_PLUS);
            assert_eq!(
                topbar_texts.contains(&import_label.as_str()),
                full_labels,
                "el botón de importar no cambió de forma a {size:?}: {topbar_texts:?}"
            );

            let right = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.visual_bounding_rect().min.y < 80.0 => {
                        Some(text.visual_bounding_rect().right())
                    }
                    _ => None,
                })
                .fold(0.0_f32, f32::max);
            assert!(
                right <= size.x,
                "la barra superior se sale de la ventana a {size:?}: {right} > {}",
                size.x
            );
        }
    }

    #[test]
    fn the_details_panel_says_where_to_continue() {
        let mut view = LibraryView {
            selection: vec!["doc-1".to_owned()],
            ..LibraryView::default()
        };
        // La página guardada supera el total: se muestra el total, no un
        // número imposible.
        let mut document = sample_document();
        document.reading_page = Some(12);
        let documents = [document];
        let counts = LibraryCounts {
            all: 1,
            unread: 1,
            ..LibraryCounts::default()
        };
        let texts = drawn_texts_sized(Vec2::new(1200.0, 1000.0), |ctx| {
            let _ = render_library(
                ctx,
                &mut view,
                &documents,
                &counts,
                false,
                &std::collections::HashMap::new(),
                None,
            );
        });

        assert!(
            texts.iter().any(|text| text == "Continuar en la página 3"),
            "faltó la página de continuación: {texts:?}"
        );
    }

    #[test]
    fn empty_filter_with_query_offers_deep_search() {
        let mut view = LibraryView {
            search: "cláusula".to_owned(),
            ..LibraryView::default()
        };
        let documents: [LibraryDocument; 0] = [];
        let counts = LibraryCounts {
            all: 5,
            ..LibraryCounts::default()
        };
        let texts = drawn_texts_sized(Vec2::new(1200.0, 800.0), |ctx| {
            let _ = render_library(
                ctx,
                &mut view,
                &documents,
                &counts,
                false,
                &std::collections::HashMap::new(),
                None,
            );
        });

        for expected in [
            "Sin coincidencias en título o autor".to_owned(),
            format!(
                "{}  Buscar «cláusula» en contenido",
                icons::MAGNIFYING_GLASS
            ),
            format!(
                "{} {}",
                tr("En contenido", "In content"),
                icons::ARROW_RIGHT
            ),
            "Limpiar filtro".to_owned(),
        ] {
            assert!(
                texts.iter().any(|text| text == &expected),
                "faltó «{expected}»: {texts:?}"
            );
        }
    }

    #[test]
    fn failed_document_details_show_reason_and_retry() {
        let mut view = LibraryView {
            selection: vec!["doc-1".to_owned()],
            ..LibraryView::default()
        };
        let mut document = sample_document();
        document.status = DocumentStatus::Failed;
        document.failure = Some("Archivo PDF dañado".to_owned());
        let documents = [document];
        let counts = LibraryCounts {
            all: 1,
            failed: 1,
            ..LibraryCounts::default()
        };
        let texts = drawn_texts_sized(Vec2::new(1200.0, 1000.0), |ctx| {
            let _ = render_library(
                ctx,
                &mut view,
                &documents,
                &counts,
                false,
                &std::collections::HashMap::new(),
                None,
            );
        });

        for expected in [
            "Archivo PDF dañado".to_owned(),
            format!("{}  Abrir con otra app…", icons::ARROW_SQUARE_OUT),
            format!("{}  Editar título y autor", icons::PENCIL_SIMPLE),
            format!("{}  Reintentar análisis", icons::ARROWS_CLOCKWISE),
        ] {
            assert!(
                texts.iter().any(|text| text == &expected),
                "faltó «{expected}»: {texts:?}"
            );
        }
    }

    #[test]
    fn missing_document_details_and_header_offer_removal() {
        let mut view = LibraryView {
            status: Some(DocumentStatus::Missing),
            selection: vec!["doc-1".to_owned()],
            ..LibraryView::default()
        };
        let mut document = sample_document();
        document.status = DocumentStatus::Missing;
        let documents = [document];
        let counts = LibraryCounts {
            all: 1,
            missing: 1,
            ..LibraryCounts::default()
        };
        let texts = drawn_texts_sized(Vec2::new(1200.0, 1000.0), |ctx| {
            let _ = render_library(
                ctx,
                &mut view,
                &documents,
                &counts,
                false,
                &std::collections::HashMap::new(),
                None,
            );
        });

        for expected in [
            format!("{} Quitar faltantes (1)", icons::TRASH),
            format!("{}  Reubicar archivo…", icons::FOLDER_OPEN),
            format!("{}  Quitar de la biblioteca", icons::TRASH),
        ] {
            assert!(
                texts.iter().any(|text| text == &expected),
                "faltó «{expected}»: {texts:?}"
            );
        }
    }

    /// El enlace de continuar informa y además abre el documento.
    #[test]
    fn the_continue_link_opens_the_document() {
        let mut view = LibraryView {
            selection: vec!["doc-1".to_owned()],
            ..LibraryView::default()
        };
        let mut document = sample_document();
        document.reading_page = Some(3);
        let documents = [document];
        let counts = LibraryCounts {
            all: 1,
            unread: 1,
            ..LibraryCounts::default()
        };

        let size = Vec2::new(1200.0, 1000.0);
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let input = |events: Vec<egui::Event>| egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), size)),
            events,
            ..egui::RawInput::default()
        };
        let empty = || std::collections::HashMap::new();

        // Primera pasada: dibujar y localizar el texto del enlace.
        let mut draw = |ctx: &egui::Context| {
            let _ = render_library(ctx, &mut view, &documents, &counts, false, &empty(), None);
        };
        let _ = ctx.run(input(Vec::new()), &mut draw);
        let output = ctx.run(input(Vec::new()), &mut draw);
        let center = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.job.text == "Continuar en la página 3" => {
                    Some(text.visual_bounding_rect().center())
                }
                _ => None,
            });
        let Some(center) = center else {
            panic!("no se dibujó el enlace de continuar")
        };

        // Pulsar sobre el enlace y soltar en el frame siguiente.
        let press = egui::Event::PointerButton {
            pos: center,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::default(),
        };
        let release = egui::Event::PointerButton {
            pos: center,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::default(),
        };
        let _ = ctx.run(
            input(vec![egui::Event::PointerMoved(center), press]),
            &mut draw,
        );

        let mut action = None;
        let mut click = |ctx: &egui::Context| {
            action = render_library(ctx, &mut view, &documents, &counts, false, &empty(), None);
        };
        let _ = ctx.run(input(vec![release]), &mut click);

        assert!(
            matches!(&action, Some(LibraryAction::Open(id)) if id == "doc-1"),
            "el enlace no abrió el documento"
        );
    }

    #[test]
    fn closing_the_details_panel_clears_the_selection() {
        let mut view = LibraryView {
            selection: vec!["doc-1".to_owned()],
            ..LibraryView::default()
        };
        // Sin el documento en la lista, el panel se cierra solo.
        let mut action = None;
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            render_details(
                ctx,
                &mut view,
                &[],
                &[],
                &std::collections::HashMap::new(),
                &mut action,
            );
        });
        assert!(view.selection.is_empty());
    }

    #[test]
    fn tint_is_stable_and_within_palette() {
        let a = tint_for("doc-abc");
        let b = tint_for("doc-abc");
        assert_eq!(a.paper, b.paper);
        assert_eq!(a.spine, b.spine);
        assert!(TINTS.iter().any(|t| t.paper == a.paper));
    }

    #[test]
    fn formats_bytes_with_spanish_decimal() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1024 * 1024), "1,0 MB");
    }

    #[test]
    fn cover_tints_keep_readable_ink_contrast() {
        for tint in TINTS {
            let ratio = crate::theme::contrast_ratio(tint.spine, tint.paper);
            assert!(ratio >= 4.5, "tinte con contraste {ratio:.2}:1");
        }
    }

    #[test]
    fn sidebar_shows_saved_searches_when_present() {
        let mut view = LibraryView {
            saved_searches: vec!["arquitectura hexagonal".to_owned()],
            ..LibraryView::default()
        };
        let counts = LibraryCounts::default();
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                Vec2::new(1200.0, 800.0),
            )),
            ..egui::RawInput::default()
        };
        let mut action = None;
        let output = ctx.run(input, |ctx| {
            render_sidebar(ctx, &mut view, &counts, &mut action);
        });
        let texts: Vec<&str> = output
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                _ => None,
            })
            .collect();
        assert!(texts.contains(&"GUARDADAS"), "faltó GUARDADAS: {texts:?}");
        assert!(
            texts.iter().any(|t| t.contains("arquitectura")),
            "faltó la búsqueda guardada: {texts:?}"
        );
    }

    #[test]
    fn details_panel_shows_read_pill_and_toggle_label() {
        let mut unread = sample_document();
        unread.read = false;
        let mut read = sample_document();
        read.read = true;

        let render_texts = |doc: LibraryDocument| {
            let mut view = LibraryView {
                selection: vec![doc.id.clone()],
                ..LibraryView::default()
            };
            let ctx = egui::Context::default();
            Theme::apply(&ctx);
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    Vec2::new(1200.0, 900.0),
                )),
                ..egui::RawInput::default()
            };
            let mut action = None;
            let docs = [doc];
            let output = ctx.run(input, |ctx| {
                render_details(
                    ctx,
                    &mut view,
                    &docs,
                    &[],
                    &std::collections::HashMap::new(),
                    &mut action,
                );
            });
            output
                .shapes
                .into_iter()
                .filter_map(|c| match c.shape {
                    egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };

        let unread_texts = render_texts(unread);
        assert!(
            unread_texts.iter().any(|t| t.contains("Marcar como leído")),
            "faltó botón Marcar como leído: {unread_texts:?}"
        );
        assert!(!unread_texts.iter().any(|t| t.trim() == "Leído"));

        let read_texts = render_texts(read);
        assert!(
            read_texts
                .iter()
                .any(|t| t.contains("Leído") && !t.contains("no leído")),
            "faltó pastilla Leído: {read_texts:?}"
        );
        assert!(
            read_texts
                .iter()
                .any(|t| t.contains("Marcar como no leído")),
            "faltó botón Marcar como no leído: {read_texts:?}"
        );
    }

    #[test]
    fn status_bar_shows_paused_ingest_resume_pill() {
        let view = LibraryView {
            ingest_paused: true,
            ..LibraryView::default()
        };
        let counts = LibraryCounts::default();
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                Vec2::new(1200.0, 800.0),
            )),
            ..egui::RawInput::default()
        };
        let mut action = None;
        let output = ctx.run(input, |ctx| {
            render_status_bar(ctx, &view, &counts, 0, false, &mut action);
        });
        let texts: Vec<&str> = output
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                _ => None,
            })
            .collect();
        assert!(
            texts.iter().any(|t| t.contains("Ingesta en pausa")),
            "faltó pastilla Ingesta en pausa: {texts:?}"
        );
    }

    #[test]
    fn status_bar_and_sidebar_render_in_english() {
        crate::i18n::set_locale(crate::i18n::Locale::En);
        let mut view = LibraryView {
            ingest_paused: true,
            ..LibraryView::default()
        };
        let counts = LibraryCounts {
            folders: vec![FolderNode {
                path: r"C:\Docs".to_owned(),
                label: "Docs".to_owned(),
                depth: 0,
                has_children: false,
                is_root: true,
                count: 4,
                parent_path: None,
            }],
            ..LibraryCounts::default()
        };
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                Vec2::new(1200.0, 800.0),
            )),
            ..egui::RawInput::default()
        };
        let mut action = None;
        let output = ctx.run(input, |ctx| {
            render_sidebar(ctx, &mut view, &counts, &mut action);
            render_status_bar(ctx, &view, &counts, 0, false, &mut action);
        });
        crate::i18n::set_locale(crate::i18n::Locale::Es);

        let texts: Vec<&str> = output
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                _ => None,
            })
            .collect();
        for expected in [
            "LIBRARY",
            "STATUS",
            "FOLDERS",
            "All",
            "Unread",
            "Commands",
            "Shortcuts",
            "Local-first · no telemetry",
        ] {
            assert!(
                texts.contains(&expected),
                "faltó «{expected}» en inglés: {texts:?}"
            );
        }
        assert!(
            texts.iter().any(|t| t.contains("Ingestion paused")),
            "faltó Ingestion paused en inglés: {texts:?}"
        );
    }

    #[test]
    fn sidebar_renders_folder_tree_and_breadcrumbs() {
        let root = r"C:\Users\Ana\Documents".to_owned();
        let child = r"C:\Users\Ana\Documents\Universidad\Redes".to_owned();
        let folders = vec![
            FolderNode {
                path: root.clone(),
                label: "Documents".to_owned(),
                depth: 0,
                has_children: true,
                is_root: true,
                count: 5,
                parent_path: None,
            },
            FolderNode {
                path: child.clone(),
                label: "Universidad / Redes".to_owned(),
                depth: 1,
                has_children: false,
                is_root: false,
                count: 3,
                parent_path: Some(root.clone()),
            },
        ];
        let mut view = LibraryView {
            folder: Some(child),
            folders_initialized: true,
            expanded_folders: std::collections::HashSet::from([
                woffices_core::normalize_folder_key(&root),
            ]),
            ..LibraryView::default()
        };
        let counts = LibraryCounts {
            folders: folders.clone(),
            ..LibraryCounts::default()
        };
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                Vec2::new(1200.0, 800.0),
            )),
            ..egui::RawInput::default()
        };
        let mut action = None;
        let output = ctx.run(input, |ctx| {
            render_sidebar(ctx, &mut view, &counts, &mut action);
            egui::CentralPanel::default().show(ctx, |ui| {
                render_header(ui, &mut view, &[], &folders, &mut action);
            });
        });

        let texts: Vec<&str> = output
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                _ => None,
            })
            .collect();
        for expected in ["CARPETAS", "Documents", "Universidad / Redes", "Biblioteca"] {
            assert!(
                texts.contains(&expected),
                "faltó «{expected}» en árbol/migas: {texts:?}"
            );
        }

        // Contraer la raíz oculta la carpeta hija.
        view.expanded_folders.clear();
        let output_collapsed = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    Vec2::new(1200.0, 800.0),
                )),
                ..egui::RawInput::default()
            },
            |ctx| {
                render_sidebar(ctx, &mut view, &counts, &mut action);
            },
        );
        let collapsed_texts: Vec<&str> = output_collapsed
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                _ => None,
            })
            .collect();
        assert!(collapsed_texts.contains(&"Documents"));
        assert!(!collapsed_texts.contains(&"Universidad / Redes"));
    }

    #[test]
    fn bulk_details_renders_batch_actions_and_tag_controls() {
        let mut doc1 = sample_document();
        doc1.id = "doc-1".to_owned();
        doc1.title = "Primero".to_owned();
        let mut doc2 = sample_document();
        doc2.id = "doc-2".to_owned();
        doc2.title = "Segundo".to_owned();
        doc2.tags = vec!["Archivo".to_owned()];

        let mut view = LibraryView {
            selection: vec!["doc-1".to_owned(), "doc-2".to_owned()],
            ..LibraryView::default()
        };
        let docs = [doc1, doc2];
        let available_tags = [
            ("Impuestos".to_owned(), 1),
            ("Archivo".to_owned(), 1),
            ("Urgente".to_owned(), 2),
        ];
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                Vec2::new(1200.0, 900.0),
            )),
            ..egui::RawInput::default()
        };
        let mut action = None;
        let output = ctx.run(input, |ctx| {
            render_bulk_details(ctx, &mut view, &docs, &available_tags, &mut action);
        });
        let texts: Vec<&str> = output
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                _ => None,
            })
            .collect();
        for expected in [
            "ACCIONES EN LOTE",
            "ETIQUETAS",
            "Impuestos  ×",
            "Archivo  ×",
            "+ Urgente",
        ] {
            assert!(
                texts.contains(&expected),
                "faltó «{expected}» en acciones en lote: {texts:?}"
            );
        }
        assert!(
            texts.iter().any(|t| t.contains("Marcar todos como leídos")),
            "faltó marcar todos como leídos: {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t.contains("Añadir todos a favoritos")),
            "faltó añadir todos a favoritos: {texts:?}"
        );
    }

    #[test]
    fn details_panel_shows_short_blake3_hash_and_copy_button() {
        let doc = sample_document();
        let mut view = LibraryView {
            selection: vec![doc.id.clone()],
            ..LibraryView::default()
        };
        let docs = [doc];
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                Vec2::new(1200.0, 1000.0),
            )),
            ..egui::RawInput::default()
        };
        let mut action = None;
        let output = ctx.run(input, |ctx| {
            render_details(
                ctx,
                &mut view,
                &docs,
                &[],
                &std::collections::HashMap::new(),
                &mut action,
            );
        });
        let texts: Vec<&str> = output
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                _ => None,
            })
            .collect();
        assert!(
            texts.contains(&"HASH BLAKE3"),
            "faltó HASH BLAKE3: {texts:?}"
        );
        assert!(
            texts.contains(&"0123456789ab…89abcdef"),
            "faltó hash abreviado: {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t.contains("Copiar hash")),
            "faltó Copiar hash: {texts:?}"
        );
    }
}
