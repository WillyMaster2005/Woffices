//! Shell y retícula de la biblioteca.
//!
//! La UI no lee archivos ni conoce el catálogo: recibe documentos ya cargados y
//! devuelve acciones. El estado efímero (filtro, búsqueda, modo) vive aquí.

use egui::{Align, Color32, Layout, Rect, RichText, Rounding, Stroke, Vec2};
use woffices_core::{DocumentScope, DocumentStatus, SortKey};

use crate::icons;
use crate::theme::Theme;

const SIDEBAR_WIDTH: f32 = 248.0;
const SIDEBAR_RAIL_WIDTH: f32 = 64.0;
/// Ancho que necesita el buscador para no quedar inservible; si no cabe, los
/// botones de la barra superior pasan a mostrar solo su icono.
const MIN_SEARCH_WIDTH: f32 = 240.0;
/// Ancho máximo del buscador; el resto de la barra queda como separación con
/// los botones anclados a la derecha.
const MAX_SEARCH_WIDTH: f32 = 480.0;
/// Identificador del campo de búsqueda de la barra superior.
pub const LIBRARY_SEARCH_INPUT_ID: &str = "library_search_input";
/// Ancho del panel de detalles, igual que en `04-ui-ux.md` §3.1.
const DETAILS_WIDTH: f32 = 368.0;
/// Identificador del campo para añadir una etiqueta desde los detalles.
pub const TAG_INPUT_ID: &str = "details_tag_input";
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
const fn scope_label(scope: DocumentScope) -> &'static str {
    match scope {
        DocumentScope::All => "Todas",
        DocumentScope::Recent => "Recientes",
        DocumentScope::Favorites => "Favoritos",
        DocumentScope::Unread => "Sin leer",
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
    /// Texto del campo para añadir una etiqueta desde los detalles.
    pub tag_input: String,
    /// `true` si la lista de etiquetas de la barra lateral muestra todas.
    pub show_all_tags: bool,
    /// `true` si el usuario plegó manualmente la barra lateral a raíl de iconos.
    pub sidebar_collapsed: bool,
    /// `true` cuando está activo el filtro lateral de PDFs escaneados («Sin texto»).
    pub only_scanned: bool,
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
            tag_input: String::new(),
            show_all_tags: false,
            sidebar_collapsed: false,
            only_scanned: false,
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
    /// Abre el Explorador del sistema con el archivo seleccionado.
    Reveal(String),
    /// Sustituye las etiquetas del documento por la lista dada.
    SetTags(String, Vec<String>),
    /// Alterna entre modo claro y modo oscuro de la interfaz.
    ToggleUiTheme,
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

    render_sidebar(ctx, view, counts);
    render_details(ctx, view, documents, &counts.tags, thumbnails, &mut action);

    egui::TopBottomPanel::top("library_topbar")
        .frame(
            egui::Frame::none()
                .fill(Theme::bg_surface())
                .inner_margin(egui::Margin::symmetric(16.0, 10.0)),
        )
        .show(ctx, |ui| {
            crate::theme::bottom_rule(ui, Vec2::new(16.0, 10.0));
            // Los botones se anclan al borde derecho en orden inverso; el buscador
            // se coloca al final y toma el espacio que queda a su izquierda.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (theme_icon, theme_label) = if Theme::is_light_mode() {
                    (icons::MOON, "Oscuro")
                } else {
                    (icons::SUN, "Claro")
                };
                let import_label = if importing {
                    "Importando…".to_owned()
                } else {
                    format!("{}  Importar carpeta", icons::FOLDER_PLUS)
                };
                let continue_label = continue_reading.map(|title| {
                    let short = if title.chars().count() > 28 {
                        let mut t: String = title.chars().take(27).collect();
                        t.push('…');
                        t
                    } else {
                        title.to_owned()
                    };
                    format!("{}  Seguir leyendo: {short}", icons::ARROW_LEFT)
                });
                // Solo con el texto completo se sabe si los botones dejan sitio al
                // buscador; si no lo dejan, se muestran como icono con tooltip.
                let mut labels = vec![
                    format!("{theme_icon}  {theme_label}"),
                    format!("{}  Ajustes", icons::GEAR),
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
                    format!("{}  Importar carpeta", icons::FOLDER_PLUS)
                };
                let import = egui::Button::new(
                    RichText::new(label)
                        .size(13.0)
                        .strong()
                        .color(Color32::WHITE),
                )
                .fill(Theme::accent_fill())
                .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
                if ui
                    .add_enabled(!importing, import)
                    .on_hover_text("Importar carpeta")
                    .clicked()
                {
                    action = Some(LibraryAction::Import);
                }

                let settings_text = if compact {
                    icons::GEAR.to_owned()
                } else {
                    format!("{}  Ajustes", icons::GEAR)
                };
                let settings_resp = crate::theme::ghost_button(ui, settings_text, false)
                    .on_hover_text("Ajustes: apariencia, biblioteca y lector");
                if settings_resp.clicked() {
                    action = Some(LibraryAction::OpenSettings);
                }

                let theme_text = if compact {
                    theme_icon.to_owned()
                } else {
                    format!("{theme_icon}  {theme_label}")
                };
                let theme_resp = crate::theme::ghost_button(ui, theme_text, false)
                    .on_hover_text(format!("Cambiar a modo {}", theme_label.to_lowercase()));
                if theme_resp.clicked() {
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
                    let resp = crate::theme::ghost_button(ui, text, false).on_hover_text(tooltip);
                    if resp.clicked() {
                        action = Some(LibraryAction::ContinueReading);
                    }
                }

                // Cápsula de búsqueda unificada tipo Spotlight con icono, limpieza y pista Ctrl K.
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let capsule_width = ui.available_width().clamp(140.0, MAX_SEARCH_WIDTH);
                    let search_id = egui::Id::new(LIBRARY_SEARCH_INPUT_ID);
                    let focused = ui.ctx().memory(|mem| mem.has_focus(search_id));
                    let stroke = if focused {
                        Stroke::new(1.5_f32, Theme::accent())
                    } else {
                        Stroke::new(1.0_f32, Theme::border_subtle())
                    };
                    egui::Frame::none()
                        .fill(Theme::bg_subtle())
                        .stroke(stroke)
                        .rounding(Rounding::same(crate::theme::RADIUS_CONTROL))
                        .inner_margin(egui::Margin::symmetric(10.0, 5.0))
                        .show(ui, |ui| {
                            ui.set_width((capsule_width - 22.0).max(96.0));
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.label(RichText::new(icons::MAGNIFYING_GLASS).size(13.0).color(
                                if focused {
                                    Theme::accent_text()
                                } else {
                                    Theme::text_muted()
                                },
                            ));
                            let has_clear = !view.search.is_empty();
                            let show_kbd = capsule_width > 250.0;
                            let right_reserve = (if show_kbd { 58.0 } else { 0.0 })
                                + (if has_clear { 24.0 } else { 0.0 });
                            let input_w = (ui.available_width() - right_reserve).max(60.0);
                            ui.add(
                                egui::TextEdit::singleline(&mut view.search)
                                    .id(search_id)
                                    .frame(false)
                                    .hint_text("Buscar por título o autor…")
                                    .desired_width(input_w),
                            );
                            if show_kbd || has_clear {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        if show_kbd {
                                            crate::theme::kbd_pill(ui, "Ctrl K");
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
                                                .on_hover_text("Limpiar búsqueda")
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

    render_status_bar(ctx, counts, documents.len());

    egui::CentralPanel::default()
        .frame(
            egui::Frame::none()
                .fill(Theme::bg_canvas())
                .inner_margin(egui::Margin::same(24.0)),
        )
        .show(ctx, |ui| {
            render_header(ui, view, documents);

            ui.add_space(16.0);

            if documents.is_empty() {
                render_empty_library(ui, counts.all == 0, importing, &mut action);
            } else if view.mode == LibraryMode::Grid {
                render_grid(ui, view, documents, thumbnails, &mut action);
            } else {
                render_list(ui, view, documents, thumbnails, &mut action);
            }
        });

    action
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

fn render_sidebar(ctx: &egui::Context, view: &mut LibraryView, counts: &LibraryCounts) {
    let narrow_window = ctx.screen_rect().width() < 920.0;
    let rail = narrow_window || view.sidebar_collapsed;
    let panel_width = if rail {
        SIDEBAR_RAIL_WIDTH
    } else {
        SIDEBAR_WIDTH
    };
    let margin_x = if rail { 10.0 } else { 14.0 };

    egui::SidePanel::left("library_sidebar")
        .resizable(false)
        .exact_width(panel_width)
        .frame(
            egui::Frame::none()
                .fill(Theme::bg_surface())
                .inner_margin(egui::Margin::symmetric(margin_x, 16.0)),
        )
        .show(ctx, |ui| {
            crate::theme::right_rule(ui, Vec2::new(margin_x, 16.0));
            ui.spacing_mut().item_spacing.y = 3.0;

            if rail {
                ui.vertical_centered(|ui| {
                    if let Some(logo) = crate::logo::logo_texture(ui.ctx()) {
                        ui.add(egui::Image::new(&logo).fit_to_exact_size(Vec2::splat(30.0)));
                    }
                    if !narrow_window {
                        ui.add_space(6.0);
                        if crate::theme::ghost_button(ui, icons::SIDEBAR_SIMPLE, false)
                            .on_hover_text("Expandir barra lateral")
                            .clicked()
                        {
                            view.sidebar_collapsed = false;
                        }
                    }
                });
                ui.add_space(16.0);
                for scope in SCOPES {
                    let selected =
                        view.filter == scope && view.status.is_none() && !view.only_scanned;
                    let tip = format!("{} ({})", scope_label(scope), counts.for_scope(scope));
                    if sidebar_rail_item(ui, scope_icon(scope), selected, Theme::text_secondary())
                        .on_hover_text(tip)
                        .clicked()
                    {
                        view.filter = scope;
                        view.status = None;
                        view.only_scanned = false;
                    }
                }
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
                for (status, icon, label, count) in [
                    (
                        DocumentStatus::Failed,
                        icons::X_CIRCLE,
                        "Fallidos",
                        counts.failed,
                    ),
                    (
                        DocumentStatus::Missing,
                        icons::WARNING,
                        "Faltantes",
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
                        view.status = if selected { None } else { Some(status) };
                    }
                }
                let scanned_color = if counts.scanned > 0 {
                    Theme::warning()
                } else {
                    Theme::text_muted()
                };
                if sidebar_rail_item(ui, icons::FILE_TEXT, view.only_scanned, scanned_color)
                    .on_hover_text(format!("Sin texto ({})", counts.scanned))
                    .clicked()
                {
                    view.status = None;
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
                        RichText::new("Documentos")
                            .size(10.0)
                            .strong()
                            .color(Theme::text_muted()),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if crate::theme::ghost_button(ui, icons::SIDEBAR_SIMPLE, false)
                        .on_hover_text("Plegar a raíl de iconos")
                        .clicked()
                    {
                        view.sidebar_collapsed = true;
                    }
                });
            });

            ui.add_space(22.0);
            ui.label(
                RichText::new("BIBLIOTECA")
                    .size(9.5)
                    .strong()
                    .color(Theme::text_muted()),
            );
            ui.add_space(6.0);

            for scope in SCOPES {
                let selected = view.filter == scope && view.status.is_none() && !view.only_scanned;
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
                }
            }

            ui.add_space(22.0);
            ui.label(
                RichText::new("ESTADO")
                    .size(9.5)
                    .strong()
                    .color(Theme::text_muted()),
            );
            ui.add_space(6.0);
            for (status, icon, label, count) in [
                (
                    DocumentStatus::Failed,
                    icons::X_CIRCLE,
                    "Fallidos",
                    counts.failed,
                ),
                (
                    DocumentStatus::Missing,
                    icons::WARNING,
                    "Faltantes",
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
                "Sin texto",
                counts.scanned,
                view.only_scanned,
                scanned_color,
            )
            .clicked()
            {
                view.status = None;
                view.only_scanned = !view.only_scanned;
            }

            if !counts.tags.is_empty() {
                ui.add_space(22.0);
                ui.label(
                    RichText::new("ETIQUETAS")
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
                    let selected = view.tag.as_deref() == Some(tag.as_str());
                    if sidebar_row(
                        ui,
                        icons::TAG,
                        tag,
                        *count,
                        selected,
                        Theme::text_secondary(),
                    )
                    .clicked()
                    {
                        view.tag = if selected { None } else { Some(tag.clone()) };
                    }
                }
                if counts.tags.len() > TAGS_VISIBLE {
                    let label = if view.show_all_tags {
                        "Ver menos".to_owned()
                    } else {
                        format!("Ver {} más", counts.tags.len() - TAGS_VISIBLE)
                    };
                    if ui
                        .selectable_label(
                            false,
                            RichText::new(label).size(11.0).color(Theme::text_muted()),
                        )
                        .clicked()
                    {
                        view.show_all_tags = !view.show_all_tags;
                    }
                }
            }

            ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                ui.label(
                    RichText::new(concat!(env!("CARGO_PKG_VERSION"), " · win-x64"))
                        .size(10.0)
                        .color(Theme::text_muted()),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Local-first · sin telemetría")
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
                        RichText::new(format!(
                            "Indexando texto: {} de {}",
                            counts.indexing_done, counts.indexing_total
                        ))
                        .size(10.5)
                        .color(Theme::text_secondary()),
                    );
                }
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

fn render_status_bar(ctx: &egui::Context, counts: &LibraryCounts, visible: usize) {
    egui::TopBottomPanel::bottom("library_status")
        .frame(
            egui::Frame::none()
                .fill(Theme::bg_surface())
                .inner_margin(egui::Margin::symmetric(16.0, 6.0)),
        )
        .show(ctx, |ui| {
            crate::theme::top_rule(ui, Vec2::new(16.0, 6.0));
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{} · {} · {}",
                        count_label(counts.all as u64, "documento", "documentos"),
                        count_label(counts.pages, "página", "páginas"),
                        format_bytes(counts.size)
                    ))
                    .size(11.0)
                    .color(Theme::text_secondary()),
                );

                if visible != counts.all {
                    ui.label(
                        RichText::new(format!("Mostrando {visible} de {}", counts.all))
                            .size(11.0)
                            .color(Theme::text_secondary()),
                    );
                }

                if counts.broken() > 0 {
                    ui.label(
                        RichText::new(format!("{} necesitan atención", counts.broken()))
                            .size(11.0)
                            .color(Theme::danger()),
                    );
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new("Windows · x64")
                            .size(11.0)
                            .color(Theme::text_muted()),
                    );
                });
            });
        });
}

fn render_header(ui: &mut egui::Ui, view: &mut LibraryView, documents: &[LibraryDocument]) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            // Sin antetítulo cuando el título ya dice dónde estás: repetirlo
            // añade una línea que no informa. La etiqueta y el estado sí lo
            // llevan, porque su título es solo el nombre y falta el contexto.
            let (eyebrow, title) = if !view.search.trim().is_empty() {
                (None, "Resultados".to_owned())
            } else if let Some(tag) = view.tag.as_deref() {
                (Some("ETIQUETA"), tag.to_owned())
            } else if view.only_scanned {
                (Some("ESTADO"), "Sin texto".to_owned())
            } else if let Some(status) = view.status {
                (
                    Some("ESTADO"),
                    match status {
                        DocumentStatus::Missing => "Archivos faltantes".to_owned(),
                        other => status_label(other).to_owned(),
                    },
                )
            } else {
                (
                    None,
                    match view.filter {
                        DocumentScope::All => "Biblioteca".to_owned(),
                        other => scope_label(other).to_owned(),
                    },
                )
            };
            if let Some(eyebrow) = eyebrow {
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
            let pages: u64 = documents.iter().map(|doc| u64::from(doc.page_count)).sum();
            ui.label(
                RichText::new(format!(
                    "{} · {} · {}",
                    count_label(documents.len() as u64, "documento", "documentos"),
                    count_label(pages, "página", "páginas"),
                    sort_label(view.sort)
                ))
                .size(11.5)
                .color(Theme::text_secondary()),
            );
        });

        // El orden es una decisión del usuario, no un texto fijo.
        ui.add_space(12.0);
        egui::ComboBox::from_id_salt("library_sort")
            .selected_text(RichText::new(sort_label(view.sort)).size(11.5))
            .width(118.0)
            .show_ui(ui, |ui| {
                for sort in [
                    SortKey::RecentActivity,
                    SortKey::Title,
                    SortKey::PageCount,
                    SortKey::Size,
                    SortKey::AddedAt,
                ] {
                    ui.selectable_value(&mut view.sort, sort, sort_label(sort));
                }
            })
            .response
            .on_hover_text("Orden de la lista");

        ui.add_space(12.0);
        segmented_view_toggle(ui, &mut view.mode);
    });
}

/// Selector segmentado en cápsula para alternar entre Cuadrícula y Lista.
fn segmented_view_toggle(ui: &mut egui::Ui, mode: &mut LibraryMode) {
    egui::Frame::none()
        .fill(Theme::bg_subtle())
        .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
        .rounding(Rounding::same(crate::theme::RADIUS_CONTROL))
        .inner_margin(egui::Margin::same(3.0))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (target, icon, label) in [
                (LibraryMode::Grid, icons::SQUARES_FOUR, "Cuadrícula"),
                (LibraryMode::List, icons::LIST, "Lista"),
            ] {
                let active = *mode == target;
                let fill = if active {
                    Theme::bg_card()
                } else {
                    Color32::TRANSPARENT
                };
                let stroke = if active {
                    Stroke::new(1.0_f32, Theme::border_subtle())
                } else {
                    Stroke::NONE
                };
                let color = if active {
                    Theme::text_primary()
                } else {
                    Theme::text_muted()
                };
                let resp = egui::Frame::none()
                    .fill(fill)
                    .stroke(stroke)
                    .rounding(Rounding::same(crate::theme::RADIUS_SM))
                    .inner_margin(egui::Margin::symmetric(9.0, 4.0))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        ui.label(RichText::new(icon).size(12.5).color(color));
                        ui.label(RichText::new(label).size(12.0).color(color));
                    });
                let click = ui
                    .interact(
                        resp.response.rect,
                        ui.id().with(("view_mode_seg", label)),
                        egui::Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if click.has_focus() {
                    crate::theme::paint_focus_ring(
                        ui.painter(),
                        resp.response.rect,
                        Rounding::same(crate::theme::RADIUS_SM),
                    );
                }
                if click.clicked() {
                    *mode = target;
                }
            }
        });
}

fn render_grid(
    ui: &mut egui::Ui,
    view: &mut LibraryView,
    documents: &[LibraryDocument],
    thumbnails: &std::collections::HashMap<String, egui::TextureId>,
    action: &mut Option<LibraryAction>,
) {
    let available = ui.available_width();
    let columns = (((available + GRID_GAP) / (MIN_CELL + GRID_GAP)).floor() as usize).max(1);
    let cell_width =
        ((available - GRID_GAP * (columns as f32 - 1.0)) / columns as f32).max(MIN_CELL);
    let cover_height = (cell_width - CARD_PAD * 2.0) * COVER_RATIO;
    let card_height = CARD_PAD + cover_height + 8.0 + CARD_TEXT_HEIGHT + CARD_PAD;

    ui.spacing_mut().item_spacing = Vec2::new(GRID_GAP, GRID_GAP);
    let rows = documents.len().div_ceil(columns);

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show_rows(ui, card_height, rows, |ui, range| {
            for row in range {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GRID_GAP;
                    let start = row * columns;
                    let end = (start + columns).min(documents.len());
                    // Las filas incompletas se centran: con pocos documentos,
                    // una tarjeta suelta pegada a la izquierda deja un vacío
                    // que parece un fallo de carga.
                    let count = (end - start) as f32;
                    let row_width = cell_width * count + GRID_GAP * (count - 1.0).max(0.0);
                    ui.add_space(((ui.available_width() - row_width) / 2.0).max(0.0));

                    for doc in &documents[start..end] {
                        let selected = view.selection.iter().any(|id| id == &doc.id);
                        let response = document_card(
                            ui,
                            doc,
                            cell_width,
                            cover_height,
                            card_height,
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

fn document_card(
    ui: &mut egui::Ui,
    doc: &LibraryDocument,
    width: f32,
    cover_height: f32,
    height: f32,
    selected: bool,
    thumbnail: Option<egui::TextureId>,
) -> egui::Response {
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
            rect.min + Vec2::new(CARD_PAD, CARD_PAD + lift),
            Vec2::new(width - CARD_PAD * 2.0, cover_height),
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
            if let Some(reading_page) = doc.reading_page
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
                painter.rect_filled(fill_rect, track_rounding, Theme::accent());
            }
        }

        let text_rect = Rect::from_min_max(
            egui::pos2(
                rect.left() + CARD_PAD,
                rect.min.y + CARD_PAD + cover_height + 9.0,
            ),
            egui::pos2(rect.right() - CARD_PAD, rect.bottom() - 4.0),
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

        let author = doc.author.as_deref().unwrap_or("Sin autor");
        text_ui.add(
            egui::Label::new(
                RichText::new(format!("{author} · {} pág.", doc.page_count))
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
                    RichText::new("Sin texto")
                        .size(10.5)
                        .color(Theme::warning()),
                );
            });
        } else if let Some(page) = doc.reading_page {
            let shown = page.min(doc.page_count.max(1));
            text_ui.label(
                RichText::new(format!("Pág. {shown}"))
                    .size(10.0)
                    .monospace()
                    .color(Theme::accent_text()),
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
    ui.spacing_mut().item_spacing.y = 6.0;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show_rows(ui, 67.0, documents.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 6.0;
            for idx in range {
                let doc = &documents[idx];
                let selected = view.selection.iter().any(|id| id == &doc.id);
                let response = list_row(ui, doc, selected, thumbnails.get(&doc.id).copied());
                handle_document_response(&response, ui, view, doc, action);
                response.context_menu(|ui| {
                    document_context_menu(ui, view, doc, action);
                });
                response.on_hover_text(doc.path.as_str());
            }
        });
}

/// Panel de detalles del documento seleccionado (368 px, a la derecha).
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
        render_bulk_details(ctx, view, documents, action);
        return;
    }
    let selected_id = view.selection[0].clone();
    let Some(selected) = documents.iter().find(|doc| doc.id == selected_id) else {
        return;
    };

    let mut close = false;
    egui::SidePanel::right("library_details")
        .resizable(false)
        .exact_width(DETAILS_WIDTH)
        .frame(
            egui::Frame::none()
                .fill(Theme::bg_surface())
                .inner_margin(egui::Margin::symmetric(18.0, 16.0)),
        )
        .show(ctx, |ui| {
            crate::theme::left_rule(ui, Vec2::new(18.0, 16.0));
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("DETALLES")
                        .size(9.5)
                        .strong()
                        .color(Theme::text_muted()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if crate::theme::ghost_button(ui, format!("{}  Cerrar", icons::X), false)
                        .on_hover_text("Cerrar los detalles")
                        .clicked()
                    {
                        close = true;
                    }
                });
            });

            // La ventana puede ser baja: el contenido se desplaza.
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add_space(12.0);
                    let cover_width = 132.0_f32;
                    let (cover, _) = ui.allocate_exact_size(
                        Vec2::new(cover_width, cover_width * COVER_RATIO),
                        egui::Sense::hover(),
                    );
                    {
                        let painter = ui.painter();
                        paint_cover_or_thumbnail(
                            painter,
                            cover,
                            Rounding::same(crate::theme::RADIUS_SM),
                            &selected.id,
                            7.0,
                            thumbnails.get(&selected.id).copied(),
                        );
                    }

                    ui.add_space(12.0);
                    ui.add(
                        egui::Label::new(
                            Theme::display(&selected.title, 17.0)
                                .strong()
                                .color(Theme::text_primary()),
                        )
                        .wrap(),
                    );
                    ui.label(
                        RichText::new(selected.author.as_deref().unwrap_or("Sin autor"))
                            .size(11.5)
                            .color(Theme::text_secondary()),
                    );

                    ui.add_space(8.0);
                    let (status_color, status_text) = status_style(selected.status);
                    ui.horizontal(|ui| {
                        let (dot, _) =
                            ui.allocate_exact_size(Vec2::splat(8.0), egui::Sense::hover());
                        ui.painter().circle_filled(dot.center(), 3.0, status_color);
                        ui.label(RichText::new(status_text).size(11.0).color(status_color));
                    });

                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(8.0);

                    detail_field(ui, "RUTA", &selected.path);
                    detail_field(ui, "PÁGINAS", &selected.page_count.to_string());
                    detail_field(ui, "TAMAÑO", &format_bytes(selected.size_bytes));
                    detail_field(ui, "AÑADIDO", &date_only(&selected.added_at));
                    detail_field(ui, "ÚLTIMO ACCESO", &opened_on(selected));

                    // Antes de abrir, el panel dice en qué página se quedó la
                    // lectura. Se limita al total conocido y la página 1 no
                    // aporta nada: no se muestra.
                    let continue_page = selected
                        .reading_page
                        .map(|page| page.min(selected.page_count.max(1)))
                        .filter(|page| *page > 1);
                    if let Some(page) = continue_page {
                        ui.add_space(8.0);
                        // Enlace de verdad: abre el documento, que recupera la
                        // posición guardada (página, zoom y desplazamiento).
                        let link = egui::Link::new(format!("Continuar en la página {page}"));
                        if ui
                            .add(link)
                            .on_hover_text("Abrir el documento y seguir en esa página")
                            .clicked()
                        {
                            *action = Some(LibraryAction::Open(selected.id.clone()));
                        }
                    }

                    ui.add_space(8.0);
                    let width = ui.available_width().min(DETAILS_WIDTH - 36.0);
                    let open = egui::Button::new(
                        RichText::new(format!("{}  Abrir documento", icons::FILE_PDF))
                            .size(12.5)
                            .strong()
                            .color(Color32::WHITE),
                    )
                    .fill(Theme::accent_fill())
                    .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
                    if ui.add_sized([width, 30.0], open).clicked() {
                        *action = Some(LibraryAction::Open(selected.id.clone()));
                    }
                    ui.add_space(6.0);

                    let new_tab = egui::Button::new(
                        RichText::new(format!("{}  Abrir en pestaña nueva", icons::PLUS))
                            .size(12.0)
                            .color(Theme::text_primary()),
                    )
                    .fill(Theme::bg_card())
                    .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                    .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
                    if ui.add_sized([width, 28.0], new_tab).clicked() {
                        *action = Some(LibraryAction::OpenInNewTab(selected.id.clone()));
                    }
                    ui.add_space(6.0);

                    let secondary = egui::Button::new(
                        RichText::new(format!("{}  Copiar ruta", icons::CLIPBOARD))
                            .size(12.0)
                            .color(Theme::text_primary()),
                    )
                    .fill(Theme::bg_card())
                    .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                    .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
                    if ui.add_sized([width, 28.0], secondary).clicked() {
                        ui.ctx().copy_text(selected.path.clone());
                    }
                    ui.add_space(6.0);

                    let reveal = egui::Button::new(
                        RichText::new(format!("{}  Mostrar en el Explorador", icons::FOLDER_OPEN))
                            .size(12.0)
                            .color(Theme::text_primary()),
                    )
                    .fill(Theme::bg_card())
                    .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                    .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
                    if ui.add_sized([width, 28.0], reveal).clicked() {
                        *action = Some(LibraryAction::Reveal(selected.id.clone()));
                    }
                    ui.add_space(6.0);

                    let favorite_label = if selected.favorite {
                        format!("{}  Quitar de favoritos", icons::STAR)
                    } else {
                        format!("{}  Añadir a favoritos", icons::STAR)
                    };
                    let favorite = egui::Button::new(
                        RichText::new(favorite_label)
                            .size(12.0)
                            .color(Theme::text_primary()),
                    )
                    .fill(Theme::bg_card())
                    .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                    .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
                    if ui.add_sized([width, 28.0], favorite).clicked() {
                        *action = Some(LibraryAction::ToggleFavorite(selected.id.clone()));
                    }
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(8.0);
                    // Las etiquetas van después de las acciones: así el botón
                    // «Abrir documento» no queda bajo el pliegue en ventanas
                    // bajas (ver nota en `04-ui-ux.md`).
                    tags_field(ui, selected, view, available_tags, action);
                });
        });

    if close {
        view.selection.clear();
    }
}

/// Resumen cuando hay más de un documento seleccionado.
///
/// Reutiliza el mismo ancho que los detalles para que la retícula no salte al
/// pasar de una selección a otra. La acción principal abre el primero, que es
/// el que el usuario seleccionó antes.
fn render_bulk_details(
    ctx: &egui::Context,
    view: &mut LibraryView,
    documents: &[LibraryDocument],
    action: &mut Option<LibraryAction>,
) {
    let selected: Vec<&LibraryDocument> = documents
        .iter()
        .filter(|doc| view.selection.iter().any(|id| id == &doc.id))
        .collect();
    let Some(first) = selected.first() else {
        return;
    };
    let pages: u64 = selected.iter().map(|doc| u64::from(doc.page_count)).sum();
    let size: u64 = selected.iter().map(|doc| doc.size_bytes).sum();
    let mut close = false;

    egui::SidePanel::right("library_details")
        .resizable(false)
        .exact_width(DETAILS_WIDTH)
        .frame(
            egui::Frame::none()
                .fill(Theme::bg_surface())
                .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                .inner_margin(egui::Margin::symmetric(18.0, 16.0)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{} DOCUMENTOS", selected.len()))
                        .size(9.5)
                        .strong()
                        .color(Theme::text_muted()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!("{}  Cerrar", icons::X)).size(10.5),
                            )
                            .frame(false),
                        )
                        .on_hover_text("Quitar la selección")
                        .clicked()
                    {
                        close = true;
                    }
                });
            });

            ui.add_space(12.0);
            ui.label(
                Theme::display(
                    format!(
                        "{} seleccionados",
                        count_label(selected.len() as u64, "documento", "documentos")
                    ),
                    17.0,
                )
                .strong()
                .color(Theme::text_primary()),
            );
            ui.label(
                RichText::new(format!(
                    "{} · {}",
                    count_label(pages, "página", "páginas"),
                    format_bytes(size)
                ))
                .size(11.5)
                .color(Theme::text_secondary()),
            );

            ui.add_space(12.0);
            ui.separator();
            ui.add_space(8.0);

            egui::ScrollArea::vertical()
                .max_height(220.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for doc in &selected {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&doc.title)
                                    .size(11.5)
                                    .color(Theme::text_primary()),
                            )
                            .truncate(),
                        );
                    }
                });

            ui.add_space(12.0);
            let width = ui.available_width().min(DETAILS_WIDTH - 36.0);
            let open = egui::Button::new(
                RichText::new(format!("{}  Abrir el primero", icons::FILE_PDF))
                    .size(12.5)
                    .strong()
                    .color(Color32::WHITE),
            )
            .fill(Theme::accent_fill())
            .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
            if ui.add_sized([width, 30.0], open).clicked() {
                *action = Some(LibraryAction::Open(first.id.clone()));
                close = true;
            }

            ui.add_space(6.0);
            let clear = egui::Button::new(
                RichText::new(format!("{}  Quitar selección", icons::X))
                    .size(12.0)
                    .color(Theme::text_primary()),
            )
            .fill(Theme::bg_card())
            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
            .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
            if ui.add_sized([width, 28.0], clear).clicked() {
                close = true;
            }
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
    if response.secondary_clicked() && !view.selection.iter().any(|id| id == &doc.id) {
        view.selection = vec![doc.id.clone()];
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
    ui.separator();

    let mut close = false;
    if crate::theme::context_menu_item(ui, icons::FILE_PDF, "Abrir", Some("Intro"), true) {
        *action = Some(LibraryAction::Open(doc.id.clone()));
        close = true;
    }
    if crate::theme::context_menu_item(ui, icons::PLUS, "Abrir en pestaña nueva", None, true) {
        *action = Some(LibraryAction::OpenInNewTab(doc.id.clone()));
        close = true;
    }
    if crate::theme::context_menu_item(ui, icons::INFO, "Ver detalles", Some("Espacio"), true) {
        view.selection = vec![doc.id.clone()];
        close = true;
    }
    ui.separator();
    let fav_label = if doc.favorite {
        "Quitar de favoritos"
    } else {
        "Añadir a favoritos"
    };
    if crate::theme::context_menu_item(ui, icons::STAR, fav_label, None, true) {
        *action = Some(LibraryAction::ToggleFavorite(doc.id.clone()));
        close = true;
    }
    if crate::theme::context_menu_item(ui, icons::CLIPBOARD, "Copiar ruta", None, true) {
        ui.ctx().copy_text(doc.path.clone());
        close = true;
    }
    if crate::theme::context_menu_item(
        ui,
        icons::FOLDER_OPEN,
        "Mostrar en el Explorador",
        None,
        true,
    ) {
        *action = Some(LibraryAction::Reveal(doc.id.clone()));
        close = true;
    }
    if close {
        ui.close_menu();
    }
}

/// Una pareja etiqueta/valor del panel de detalles.
fn detail_field(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.label(
        RichText::new(label)
            .size(9.0)
            .strong()
            .color(Theme::text_muted()),
    );
    ui.add(
        egui::Label::new(
            RichText::new(value)
                .size(10.5)
                .monospace()
                .color(Theme::text_secondary()),
        )
        .wrap(),
    );
    ui.add_space(8.0);
}

/// Etiquetas del documento: una ficha por etiqueta y campo para añadir.
fn tags_field(
    ui: &mut egui::Ui,
    document: &LibraryDocument,
    view: &mut LibraryView,
    available_tags: &[(String, usize)],
    action: &mut Option<LibraryAction>,
) {
    ui.label(
        RichText::new("ETIQUETAS")
            .size(9.0)
            .strong()
            .color(Theme::text_muted()),
    );
    ui.add_space(3.0);

    let mut remove = None;
    ui.horizontal_wrapped(|ui| {
        if document.tags.is_empty() {
            ui.label(
                RichText::new("Sin etiquetas")
                    .size(10.5)
                    .color(Theme::text_muted()),
            );
        }
        for tag in &document.tags {
            let chip = egui::Button::new(
                RichText::new(format!("{tag}  ×"))
                    .size(10.5)
                    .color(Theme::text_secondary()),
            )
            .fill(Theme::bg_card())
            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
            .rounding(Rounding::same(crate::theme::RADIUS_CARD));
            if ui.add(chip).on_hover_text("Quitar la etiqueta").clicked() {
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

    ui.add_space(4.0);
    let width = ui.available_width().min(DETAILS_WIDTH - 36.0);
    let response = ui.add(
        egui::TextEdit::singleline(&mut view.tag_input)
            .id(egui::Id::new(TAG_INPUT_ID))
            .hint_text("Añadir etiqueta…")
            .desired_width(width),
    );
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
        ui.add_space(6.0);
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

fn list_row(
    ui: &mut egui::Ui,
    doc: &LibraryDocument,
    selected: bool,
    thumbnail: Option<egui::TextureId>,
) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 67.0), egui::Sense::click());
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

    // Miniatura 40 × 52.
    let thumb = Rect::from_min_size(
        egui::pos2(rect.left() + 10.0, rect.top() + 8.0),
        Vec2::new(40.0, 52.0),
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

    let text_left = thumb.right() + 14.0;
    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_max(
                egui::pos2(text_left, rect.top() + 9.0),
                egui::pos2(rect.right() - 12.0, rect.bottom() - 7.0),
            ))
            .layout(Layout::top_down(Align::Min)),
    );
    text_ui.spacing_mut().item_spacing.y = 2.0;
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
                RichText::new(format!("{} Sin texto", icons::FILE_TEXT))
                    .size(10.5)
                    .color(Theme::warning()),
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
    library_is_empty: bool,
    importing: bool,
    action: &mut Option<LibraryAction>,
) {
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.22);
        ui.label(
            RichText::new(if library_is_empty {
                "Tu biblioteca está en calma"
            } else {
                "No hay documentos en este filtro"
            })
            .size(19.0)
            .strong()
            .color(Theme::text_primary()),
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new(if library_is_empty {
                "Añade una carpeta con PDFs. Woffices los referencia en su sitio, sin copiarlos."
            } else {
                "Prueba con otro filtro o limpia la búsqueda."
            })
            .size(12.0)
            .color(Theme::text_secondary()),
        );
        ui.add_space(18.0);
        let label = if importing {
            "Importando…".to_owned()
        } else {
            format!("{}  Importar carpeta", icons::FOLDER_PLUS)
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
pub const fn sort_label(sort: SortKey) -> &'static str {
    match sort {
        SortKey::RecentActivity => "Más recientes",
        SortKey::Title => "Título (A-Z)",
        SortKey::PageCount => "Más páginas",
        SortKey::Size => "Tamaño",
        SortKey::AddedAt => "Fecha de alta",
    }
}

/// Etiqueta visible del estado de un documento.
///
/// La comparten la biblioteca y la CLI: un mismo estado no debe llamarse de dos
/// formas según por dónde se mire.
#[must_use]
pub const fn status_label(status: DocumentStatus) -> &'static str {
    match status {
        DocumentStatus::Pending => "Pendiente",
        DocumentStatus::Extracting => "Indexando",
        DocumentStatus::Ready => "Listo",
        DocumentStatus::Failed => "No se pudo leer",
        DocumentStatus::Missing => "Archivo faltante",
        DocumentStatus::Stale => "Desactualizado",
    }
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
                .show(ctx, |ui| render_header(ui, &mut view, &documents));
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

            let search_label = "Buscar por título o autor…";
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
}
