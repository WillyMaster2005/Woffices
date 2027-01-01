//! Vista de búsqueda estilizada con cápsula Spotlight, ámbitos segmentados y extractos resaltados.

use egui::text::{LayoutJob, TextFormat};
use egui::{Align, Color32, FontId, Layout, Margin, Rect, RichText, Rounding, Stroke, Vec2};
use woffices_core::{SearchField, TextSnippet};

use crate::i18n::tr;
use crate::icons;
use crate::library::{LibraryDocument, format_bytes, paint_cover_or_thumbnail};
use crate::theme::{
    RADIUS_CARD, RADIUS_CONTROL, RADIUS_PILL, RADIUS_SM, RADIUS_XS, Theme, ghost_button, kbd_pill,
    metric_cell, paint_focus_ring, panel_action_row_icon, panel_primary_button_icon, scroll_gutter,
    semantic_pill,
};

/// Identificador del campo de búsqueda, para que el anfitrión le dé el foco.
pub const SEARCH_INPUT_ID: &str = "search_input";

const RESULT_ROW_HEIGHT: f32 = 82.0;

/// Campos que la biblioteca puede buscar.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SearchScope {
    /// Contenido, título, autor y etiquetas.
    #[default]
    All,
    /// Solo texto extraído del contenido.
    Content,
    /// Solo título.
    Title,
    /// Solo autor.
    Author,
}

impl SearchScope {
    /// Campo de la consulta del catálogo equivalente.
    #[must_use]
    pub const fn field(self) -> SearchField {
        match self {
            Self::All | Self::Content => SearchField::All,
            Self::Title => SearchField::Title,
            Self::Author => SearchField::Author,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::All => tr("Todo", "All"),
            Self::Content => tr("Contenido", "Content"),
            Self::Title => tr("Título", "Title"),
            Self::Author => tr("Autor", "Author"),
        }
    }
}

/// Resultado individual mostrado en la vista de búsqueda.
#[derive(Clone, Debug)]
pub struct SearchResultItem {
    /// Ficha del documento en el catálogo.
    pub doc: LibraryDocument,
    /// Página (base 0) de la mejor coincidencia en el contenido, si aplica.
    pub matched_page: Option<u32>,
    /// Extracto contextual centrado en la coincidencia, si existe.
    pub snippet: Option<TextSnippet>,
}

/// Estado efímero de la vista de búsqueda.
#[derive(Clone, Debug)]
pub struct SearchView {
    /// Texto escrito por el usuario.
    pub query: String,
    /// Campo acotado.
    pub scope: SearchScope,
    /// Resultado bajo el cursor de teclado.
    pub active: usize,
    /// Error de sintaxis en la consulta (ayuda contextual, nunca fatal).
    pub query_error: Option<String>,
    /// Historial de consultas recientes (`RF-BUS-07`, más reciente primero).
    pub history: Vec<String>,
    /// Búsquedas guardadas por el usuario (`RF-BUS-08`).
    pub saved: Vec<String>,
    /// Rango de resultados actualmente visibles en el viewport.
    pub visible_doc_range: std::ops::Range<usize>,
}

impl Default for SearchView {
    fn default() -> Self {
        Self {
            query: String::new(),
            scope: SearchScope::All,
            active: 0,
            query_error: None,
            history: Vec::new(),
            saved: Vec::new(),
            visible_doc_range: 0..0,
        }
    }
}

/// Máximo de consultas guardadas en el historial (`RF-BUS-07`).
pub const MAX_SEARCH_HISTORY: usize = 20;

/// Registra una consulta en el historial (sin vacíos, sin duplicados y con tope de 20).
pub fn record_search_history(history: &mut Vec<String>, query: &str) {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return;
    }
    history.retain(|item| !item.eq_ignore_ascii_case(trimmed));
    history.insert(0, trimmed.to_owned());
    history.truncate(MAX_SEARCH_HISTORY);
}

/// Acción que la vista delega al anfitrión.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchAction {
    /// Abre el documento en el lector.
    Open(String),
    /// Abre el documento directamente en la página de la coincidencia (base 0).
    OpenAtPage(String, u32),
    /// Marca o desmarca el favorito.
    ToggleFavorite(String),
    /// Abre el Explorador con el archivo seleccionado.
    Reveal(String),
    /// Limpia el historial de búsquedas recientes.
    ClearHistory,
    /// Guarda la consulta actual como búsqueda guardada (`RF-BUS-08`).
    SaveSearch(String),
    /// Quita una búsqueda guardada (`RF-BUS-08`).
    RemoveSavedSearch(String),
    /// Vuelve a la biblioteca.
    Back,
}

/// Dibuja la vista de búsqueda y devuelve la acción elegida.
pub fn render_search(
    ctx: &egui::Context,
    view: &mut SearchView,
    results: &[SearchResultItem],
    total: usize,
    thumbnails: &rustc_hash::FxHashMap<String, egui::TextureId>,
    suggestions: &[&LibraryDocument],
) -> Option<SearchAction> {
    let mut action = None;
    if view.active >= results.len() {
        view.active = results.len().saturating_sub(1);
    }

    render_top(ctx, view, results.len(), total, &mut action);
    if ctx.screen_rect().width() >= 900.0 {
        render_preview(ctx, view, results, thumbnails, &mut action);
    }
    render_results(ctx, view, results, thumbnails, suggestions, &mut action);

    let enter = ctx.input(|input| input.key_pressed(egui::Key::Enter));
    if enter && let Some(item) = results.get(view.active) {
        action = Some(open_action(item));
    }

    let down =
        ctx.input(|input| input.key_pressed(egui::Key::ArrowDown) && input.modifiers.is_none());
    let up = ctx.input(|input| input.key_pressed(egui::Key::ArrowUp) && input.modifiers.is_none());
    if down && !results.is_empty() {
        view.active = (view.active + 1) % results.len();
    }
    if up && !results.is_empty() {
        view.active = view.active.checked_sub(1).unwrap_or(results.len() - 1);
    }

    action
}

fn render_top(
    ctx: &egui::Context,
    view: &mut SearchView,
    found: usize,
    total: usize,
    action: &mut Option<SearchAction>,
) {
    egui::TopBottomPanel::top("search_top")
        .show_separator_line(true)
        .frame(egui::Frame::none().fill(Theme::bg_canvas()).inner_margin(
            Margin {
                left: 24.0,
                right: 20.0,
                top: 14.0,
                bottom: 10.0,
            },
        ))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ghost_button(
                    ui,
                    format!("{}  {}", icons::ARROW_LEFT, tr("Biblioteca", "Library")),
                    false,
                )
                    .on_hover_text(tr("Volver a la biblioteca (Esc)", "Back to library (Esc)"))
                    .clicked()
                {
                    *action = Some(SearchAction::Back);
                }

                ui.add_space(6.0);

                // Cápsula de búsqueda Spotlight unificada.
                let search_id = egui::Id::new(SEARCH_INPUT_ID);
                let focused = ui.ctx().memory(|mem| mem.has_focus(search_id));
                let capsule_w = (ui.available_width() - 180.0).max(200.0);
                let stroke = if focused {
                    Stroke::new(1.5_f32, Theme::accent())
                } else {
                    Stroke::new(1.0_f32, Theme::border_subtle())
                };
                egui::Frame::none()
                    .fill(Theme::bg_subtle())
                    .stroke(stroke)
                    .rounding(Rounding::same(RADIUS_CONTROL))
                    .inner_margin(Margin::symmetric(10.0, 5.0))
                    .show(ui, |ui| {
                        ui.set_width((capsule_w - 22.0).max(150.0));
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(
                            RichText::new(icons::MAGNIFYING_GLASS)
                                .size(13.5)
                                .color(if focused {
                                    Theme::accent_text()
                                } else {
                                    Theme::text_muted()
                                }),
                        );
                        let has_clear = !view.query.is_empty();
                        let reserve = (if has_clear { 24.0 } else { 0.0 }) + 44.0;
                        let input_w = (ui.available_width() - reserve).max(80.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut view.query)
                                .id(search_id)
                                .frame(false)
                                .hint_text(tr(
                                    "Buscar en contenido, título o autor… (p. ej. \"cláusula\" tag:Legal)",
                                    "Search content, title, or author… (e.g. \"clause\" tag:Legal)",
                                ))
                                .desired_width(input_w),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            kbd_pill(ui, "Esc");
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
                                    .on_hover_text(tr("Limpiar consulta", "Clear query"))
                                    .clicked()
                            {
                                view.query.clear();
                            }
                        });
                    });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(if crate::i18n::is_english() {
                            format!("{found} of {total} docs")
                        } else {
                            format!("{found} de {total} docs")
                        })
                            .size(11.0)
                            .monospace()
                            .color(Theme::text_secondary()),
                    );
                });
            });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(Theme::semibold(tr("Ámbito", "Scope"), 11.0).color(Theme::text_muted()));
                ui.add_space(4.0);

                // Control segmentado para ámbitos de búsqueda.
                egui::Frame::none()
                    .fill(Theme::bg_subtle())
                    .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                    .rounding(Rounding::same(RADIUS_CONTROL))
                    .inner_margin(Margin::same(2.5))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for scope in [
                            SearchScope::All,
                            SearchScope::Content,
                            SearchScope::Title,
                            SearchScope::Author,
                        ] {
                            let selected = view.scope == scope;
                            let resp = egui::Frame::none()
                                .fill(if selected {
                                    Theme::bg_card()
                                } else {
                                    Color32::TRANSPARENT
                                })
                                .stroke(if selected {
                                    Stroke::new(1.0_f32, Theme::border_subtle())
                                } else {
                                    Stroke::NONE
                                })
                                .rounding(Rounding::same(RADIUS_SM))
                                .inner_margin(Margin::symmetric(10.0, 3.0))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(scope.label()).size(11.5).color(if selected {
                                            Theme::text_primary()
                                        } else {
                                            Theme::text_muted()
                                        }),
                                    );
                                });
                            let click = ui
                                .interact(
                                    resp.response.rect,
                                    ui.id().with(("search_scope_seg", scope.label())),
                                    egui::Sense::click(),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if click.clicked() {
                                view.scope = scope;
                            }
                        }
                    });

                ui.add_space(6.0);
                if let Some(error) = &view.query_error {
                    ui.label(
                        RichText::new(format!("{}  {error}", icons::WARNING))
                            .size(11.0)
                            .color(Theme::warning()),
                    );
                } else {
                    ui.label(
                        RichText::new(tr(
                            "· Índice local · privado en este equipo",
                            "· Local index · private on this device",
                        ))
                            .size(10.5)
                            .color(Theme::text_muted()),
                    );
                }

                let trimmed_query = view.query.trim();
                if !trimmed_query.is_empty() {
                    let is_saved = view
                        .saved
                        .iter()
                        .any(|item| item.eq_ignore_ascii_case(trimmed_query));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (label, fill, stroke, color, tip) = if is_saved {
                            (
                                format!("{}  {}", icons::BOOKMARK_SIMPLE, tr("Guardada", "Saved")),
                                Theme::accent_subtle(),
                                Stroke::new(1.0_f32, Theme::accent()),
                                Theme::accent_text(),
                                tr(
                                    "Quitar de búsquedas guardadas",
                                    "Remove from saved searches",
                                ),
                            )
                        } else {
                            (
                                format!(
                                    "{}  {}",
                                    icons::BOOKMARK_SIMPLE,
                                    tr("Guardar búsqueda", "Save search")
                                ),
                                Theme::bg_card(),
                                Stroke::new(1.0_f32, Theme::border_subtle()),
                                Theme::text_secondary(),
                                tr(
                                    "Fijar en la barra lateral de la biblioteca",
                                    "Pin to the library sidebar",
                                ),
                            )
                        };
                        let btn = egui::Button::new(RichText::new(label).size(10.5).color(color))
                            .fill(fill)
                            .stroke(stroke)
                            .rounding(Rounding::same(RADIUS_PILL));
                        if ui
                            .add(btn)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(tip)
                            .clicked()
                        {
                            *action = Some(if is_saved {
                                SearchAction::RemoveSavedSearch(trimmed_query.to_owned())
                            } else {
                                SearchAction::SaveSearch(trimmed_query.to_owned())
                            });
                        }
                    });
                }
            });
        });
}

fn render_preview(
    ctx: &egui::Context,
    view: &SearchView,
    results: &[SearchResultItem],
    thumbnails: &rustc_hash::FxHashMap<String, egui::TextureId>,
    action: &mut Option<SearchAction>,
) {
    egui::SidePanel::right("search_preview")
        .resizable(false)
        .show_separator_line(false)
        .exact_width(348.0)
        .frame(egui::Frame::none().fill(Theme::bg_canvas()))
        .show(ctx, |ui| {
            let full = ui.max_rect();
            egui::Frame::none()
                .inner_margin(Margin {
                    left: 16.0,
                    right: 4.0,
                    top: 14.0,
                    bottom: 14.0,
                })
                .show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    scroll_gutter(ui, |ui| {
                        ui.label(
                            Theme::semibold(tr("Vista previa", "Preview"), 12.0)
                                .color(Theme::text_primary()),
                        );
                    });
                    ui.add_space(8.0);

                    let Some(item) = results.get(view.active) else {
                        scroll_gutter(ui, |ui| {
                            ui.add_space(36.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new(icons::MAGNIFYING_GLASS)
                                        .size(22.0)
                                        .color(Theme::text_muted()),
                                );
                                ui.add_space(8.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(tr(
                                            "Selecciona un resultado para ver su ficha y contexto.",
                                            "Select a result to view its details and context.",
                                        ))
                                        .size(12.0)
                                        .color(Theme::text_secondary()),
                                    )
                                    .wrap(),
                                );
                            });
                        });
                        return;
                    };
                    let doc = &item.doc;

                    crate::scroll::smooth_scroll_show(
                        ui,
                        "search_preview_scroll",
                        egui::ScrollArea::vertical().auto_shrink([false, false]),
                        |ui| {
                            scroll_gutter(ui, |ui| {
                                let content_width = ui.available_width().max(180.0);
                                ui.add_space(4.0);

                                // Cabecera editorial compacta alineada con el panel de detalles.
                                let cover_width = 82.0_f32;
                                let cover_slot = Vec2::new(cover_width, cover_width * 1.38);
                                let doc_thumb = thumbnails.get(&doc.id).copied();
                                let cover_size = doc_thumb
                                    .and_then(|id| crate::library::texture_size(ui.ctx(), id))
                                    .map_or(cover_slot, |size| {
                                        crate::library::fit_cover_rect(
                                            Rect::from_min_size(egui::Pos2::ZERO, cover_slot),
                                            size,
                                            false,
                                        )
                                        .size()
                                    });
                                let cover_rounding = Rounding::same(RADIUS_SM);
                                let text_width = (content_width - cover_size.x - 14.0).max(120.0);
                                let cover_shadow = Theme::shadow_color(34, 130);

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
                                            let (cover, _) = ui.allocate_exact_size(
                                                cover_size,
                                                egui::Sense::hover(),
                                            );
                                            paint_cover_or_thumbnail(
                                                ui.painter(),
                                                cover,
                                                cover_rounding,
                                                &doc.id,
                                                5.0,
                                                doc_thumb,
                                            );
                                        });

                                    ui.allocate_ui_with_layout(
                                        Vec2::new(text_width, cover_size.y),
                                        Layout::top_down(Align::Min),
                                        |ui| {
                                            ui.set_max_width(text_width);
                                            ui.add(
                                                egui::Label::new(
                                                    Theme::display_bold(
                                                        crate::display::clean_display_title(
                                                            &doc.title,
                                                        ),
                                                        17.0,
                                                    )
                                                    .color(Theme::text_primary()),
                                                )
                                                .wrap(),
                                            );
                                            ui.add_space(4.0);
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(
                                                        crate::display::clean_display_author(
                                                            doc.author.as_deref(),
                                                        )
                                                        .unwrap_or_else(|| {
                                                            tr("Sin autor", "Unknown author")
                                                        }),
                                                    )
                                                    .size(12.0)
                                                    .color(Theme::text_secondary()),
                                                )
                                                .wrap(),
                                            );
                                            if doc.scanned {
                                                ui.add_space(10.0);
                                                semantic_pill(
                                                    ui,
                                                    icons::WARNING,
                                                    tr("Sin texto", "No text"),
                                                    Theme::warning(),
                                                );
                                            }
                                        },
                                    );
                                });

                                if let Some(snippet) = &item.snippet {
                                    ui.add_space(14.0);
                                    let inner_w = (content_width - 24.0).max(120.0);
                                    egui::Frame::none()
                                        .fill(Theme::bg_subtle())
                                        .rounding(Rounding::same(RADIUS_CONTROL))
                                        .inner_margin(Margin::symmetric(12.0, 10.0))
                                        .show(ui, |ui| {
                                            ui.set_min_width(inner_w);
                                            ui.set_max_width(inner_w);
                                            if let Some(page) = item.matched_page {
                                                ui.label(
                                                    Theme::semibold(
                                                        if crate::i18n::is_english() {
                                                            format!("Match on page {}", page + 1)
                                                        } else {
                                                            format!(
                                                                "Coincidencia en página {}",
                                                                page + 1
                                                            )
                                                        },
                                                        10.0,
                                                    )
                                                    .color(Theme::accent_text()),
                                                );
                                                ui.add_space(4.0);
                                            }
                                            ui.add(
                                                egui::Label::new(snippet_layout_job(snippet, 11.5))
                                                    .wrap(),
                                            );
                                        });
                                }

                                ui.add_space(14.0);
                                let open_label: std::borrow::Cow<'static, str> =
                                    match item.matched_page {
                                        Some(page) => {
                                            std::borrow::Cow::Owned(if crate::i18n::is_english() {
                                                format!("Open on page {}", page + 1)
                                            } else {
                                                format!("Abrir en página {}", page + 1)
                                            })
                                        }
                                        None => std::borrow::Cow::Borrowed(tr(
                                            "Abrir documento",
                                            "Open document",
                                        )),
                                    };
                                if panel_primary_button_icon(
                                    ui,
                                    content_width,
                                    icons::FILE_PDF,
                                    &open_label,
                                ) {
                                    *action = Some(open_action(item));
                                }

                                ui.add_space(8.0);
                                let (favorite_label, favorite_color) = if doc.favorite {
                                    (
                                        tr("Quitar de favoritos", "Remove from favorites"),
                                        Theme::warning(),
                                    )
                                } else {
                                    (
                                        tr("Añadir a favoritos", "Add to favorites"),
                                        Theme::text_secondary(),
                                    )
                                };
                                if panel_action_row_icon(
                                    ui,
                                    content_width,
                                    icons::STAR,
                                    favorite_label,
                                    favorite_color,
                                ) {
                                    *action = Some(SearchAction::ToggleFavorite(doc.id.clone()));
                                }
                                let copy_id = egui::Id::new("search_path_copied_at").with(&doc.id);
                                let now = ctx.input(|input| input.time);
                                let copied_recently = ctx
                                    .data(|data| data.get_temp::<f64>(copy_id))
                                    .is_some_and(|at| now >= at && now - at < 1.6);
                                if copied_recently {
                                    ctx.request_repaint_after(std::time::Duration::from_millis(
                                        120,
                                    ));
                                }
                                let (copy_icon, copy_label, copy_color) = if copied_recently {
                                    (
                                        icons::CHECK,
                                        tr("Ruta copiada", "Path copied"),
                                        Theme::success(),
                                    )
                                } else {
                                    (
                                        icons::CLIPBOARD,
                                        tr("Copiar ruta", "Copy path"),
                                        Theme::text_secondary(),
                                    )
                                };
                                if panel_action_row_icon(
                                    ui,
                                    content_width,
                                    copy_icon,
                                    copy_label,
                                    copy_color,
                                ) {
                                    ui.ctx().copy_text(doc.path.clone());
                                    ctx.data_mut(|data| data.insert_temp(copy_id, now));
                                }
                                if panel_action_row_icon(
                                    ui,
                                    content_width,
                                    icons::FOLDER_OPEN,
                                    tr("Mostrar en el Explorador", "Show in Explorer"),
                                    Theme::text_secondary(),
                                ) {
                                    *action = Some(SearchAction::Reveal(doc.id.clone()));
                                }

                                crate::theme::hairline_divider_spaced(ui, 10.0);

                                let col_gap = 14.0_f32;
                                let col_width = ((content_width - col_gap) * 0.5).max(80.0);
                                ui.horizontal_top(|ui| {
                                    ui.spacing_mut().item_spacing.x = col_gap;
                                    metric_cell(
                                        ui,
                                        col_width,
                                        tr("PÁGINAS", "PAGES"),
                                        &doc.page_count.to_string(),
                                        true,
                                    );
                                    metric_cell(
                                        ui,
                                        col_width,
                                        tr("TAMAÑO", "SIZE"),
                                        &format_bytes(doc.size_bytes),
                                        true,
                                    );
                                });

                                ui.add_space(12.0);
                                ui.label(
                                    Theme::semibold(tr("Ruta", "Path"), 10.5)
                                        .color(Theme::text_muted()),
                                );
                                ui.add_space(4.0);
                                let path_inner_w = (content_width - 20.0).max(120.0);
                                egui::Frame::none()
                                    .fill(Theme::bg_subtle())
                                    .rounding(Rounding::same(RADIUS_SM))
                                    .inner_margin(Margin::symmetric(10.0, 8.0))
                                    .show(ui, |ui| {
                                        ui.set_min_width(path_inner_w);
                                        ui.set_max_width(path_inner_w);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&doc.path)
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
                            });
                        },
                    );
                });
            ui.painter().vline(
                full.left() + 0.5,
                full.y_range(),
                Stroke::new(1.0_f32, Theme::border_subtle()),
            );
        });
}

fn render_results(
    ctx: &egui::Context,
    view: &mut SearchView,
    results: &[SearchResultItem],
    thumbnails: &rustc_hash::FxHashMap<String, egui::TextureId>,
    suggestions: &[&LibraryDocument],
    action: &mut Option<SearchAction>,
) {
    egui::CentralPanel::default()
        .frame(
            egui::Frame::none()
                .fill(Theme::bg_canvas())
                .inner_margin(Margin::same(24.0)),
        )
        .show(ctx, |ui| {
            if view.query.trim().is_empty() {
                ui.add_space((ui.available_height() * 0.16).max(24.0));
                ui.vertical_centered(|ui| {
                    ui.label(
                        Theme::display_bold(
                            tr("Buscar en la biblioteca", "Search the library"),
                            24.0,
                        )
                        .color(Theme::text_primary()),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(tr(
                            "Busca palabras sueltas, \"frases exactas\" dentro de cualquier página o combina filtros.",
                            "Search words, \"exact phrases\" inside any page, or combine filters.",
                        ))
                        .size(12.5)
                        .color(Theme::text_secondary()),
                    );
                    ui.add_space(16.0);
                    let suggested_chips: [&str; 4] = [
                        tr("\"cláusula\"", "\"clause\""),
                        "is:favorite",
                        "is:unread",
                        "is:scanned",
                    ];
                    ui.horizontal(|ui| {
                        let total_w = 340.0_f32.min(ui.available_width());
                        ui.add_space(((ui.available_width() - total_w) * 0.5).max(0.0));
                        for chip in suggested_chips {
                            let btn = egui::Button::new(
                                RichText::new(chip)
                                    .size(11.0)
                                    .monospace()
                                    .color(Theme::text_secondary()),
                            )
                            .fill(Theme::bg_card())
                            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                            .rounding(Rounding::same(RADIUS_PILL));
                            if ui
                                .add(btn)
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                view.query = chip.to_owned();
                            }
                        }
                    });
                    if !view.saved.is_empty() {
                        ui.add_space(20.0);
                        let box_w = 420.0_f32.min(ui.available_width().max(200.0));
                        let mut picked = None;
                        let mut removed = None;
                        egui::Frame::none()
                            .fill(Theme::bg_surface())
                            .stroke(Stroke::new(1.0_f32, Theme::border_card()))
                            .rounding(Rounding::same(RADIUS_CARD))
                            .inner_margin(Margin::symmetric(14.0, 12.0))
                            .show(ui, |ui| {
                                ui.set_width((box_w - 28.0).max(160.0));
                                ui.label(
                                    Theme::semibold(tr("Guardadas", "Saved"), 11.0)
                                        .color(Theme::text_muted()),
                                );
                                ui.add_space(6.0);
                                let row_w = (ui.available_width() - 26.0).max(100.0);
                                for entry in &view.saved {
                                    ui.horizontal(|ui| {
                                        if panel_action_row_icon(
                                            ui,
                                            row_w,
                                            icons::BOOKMARK_SIMPLE,
                                            entry,
                                            Theme::text_primary(),
                                        ) {
                                            picked = Some(entry.clone());
                                        }
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(icons::X)
                                                        .size(10.5)
                                                        .color(Theme::text_muted()),
                                                )
                                                .frame(false),
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text(tr(
                                                "Quitar búsqueda guardada",
                                                "Remove saved search",
                                            ))
                                            .clicked()
                                        {
                                            removed = Some(entry.clone());
                                        }
                                    });
                                }
                            });
                        if let Some(query) = picked {
                            view.query = query;
                        } else if let Some(query) = removed {
                            *action = Some(SearchAction::RemoveSavedSearch(query));
                        }
                    }
                    let recent_filtered: Vec<&String> = view
                        .history
                        .iter()
                        .filter(|entry| {
                            !suggested_chips
                                .iter()
                                .any(|chip| entry.eq_ignore_ascii_case(chip))
                        })
                        .take(12)
                        .collect();
                    if !recent_filtered.is_empty() {
                        ui.add_space(22.0);
                        let row_w = 460.0_f32.min(ui.available_width().max(200.0));
                        let mut picked = None;
                        let mut clear = false;
                        ui.allocate_ui(Vec2::new(row_w, 0.0), |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    Theme::semibold(tr("Recientes", "Recent"), 11.0)
                                        .color(Theme::text_muted()),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(tr("Limpiar", "Clear"))
                                                    .size(10.5)
                                                    .color(Theme::text_muted()),
                                            )
                                            .frame(false),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        clear = true;
                                    }
                                });
                            });
                            ui.add_space(8.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                for entry in recent_filtered {
                                    let btn = egui::Button::new(
                                        RichText::new(format!("{}  {entry}", icons::CLOCK))
                                            .size(11.0)
                                            .color(Theme::text_secondary()),
                                    )
                                    .fill(Theme::bg_subtle())
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        Theme::border_subtle().gamma_multiply(0.6),
                                    ))
                                    .rounding(Rounding::same(RADIUS_PILL));
                                    if ui
                                        .add(btn)
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        picked = Some(entry.clone());
                                    }
                                }
                            });
                        });
                        if let Some(query) = picked {
                            view.query = query;
                        } else if clear {
                            *action = Some(SearchAction::ClearHistory);
                        }
                    }
                });
                return;
            }

            if results.is_empty() {
                ui.add_space(if suggestions.is_empty() {
                    (ui.available_height() * 0.18).max(24.0)
                } else {
                    24.0
                });
                ui.vertical_centered(|ui| {
                    ui.label(
                        Theme::display_bold(tr("Sin coincidencias", "No matches"), 24.0)
                            .color(Theme::text_primary()),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(tr(
                            "Nada en la biblioteca coincide con esa búsqueda. Prueba sin comillas o cambia el ámbito.",
                            "Nothing in the library matches this search. Try removing quotes or changing the scope.",
                        ))
                        .size(12.5)
                        .color(Theme::text_secondary()),
                    );
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        let show_all_btn = view.scope != SearchScope::All;
                        let btns_w = if show_all_btn { 268.0_f32 } else { 130.0_f32 }
                            .min(ui.available_width());
                        ui.add_space(((ui.available_width() - btns_w) * 0.5).max(0.0));
                        let clear_btn = egui::Button::new(
                            RichText::new(format!(
                                "{}  {}",
                                icons::X,
                                tr("Limpiar búsqueda", "Clear search")
                            ))
                            .size(11.5)
                            .color(Theme::text_primary()),
                        )
                        .fill(Theme::bg_card())
                        .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                        .rounding(Rounding::same(RADIUS_PILL));
                        if ui
                            .add(clear_btn)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            view.query.clear();
                        }
                        if show_all_btn {
                            let scope_btn = egui::Button::new(
                                RichText::new(tr("Buscar en «Todo»", "Search in “All”"))
                                    .size(11.5)
                                    .color(Theme::accent_text()),
                            )
                            .fill(Theme::accent_subtle())
                            .stroke(Stroke::new(1.0_f32, Theme::accent()))
                            .rounding(Rounding::same(RADIUS_PILL));
                            if ui
                                .add(scope_btn)
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                view.scope = SearchScope::All;
                            }
                        }
                    });
                });

                if !suggestions.is_empty() {
                    ui.add_space(28.0);
                    ui.label(
                        Theme::semibold(tr("Recientes y favoritos", "Recent and favorites"), 11.0)
                            .color(Theme::text_muted()),
                    );
                    ui.add_space(10.0);
                    let columns = if ui.available_width() >= 560.0 { 2 } else { 1 };
                    let gap = 12.0;
                    let card_w = ((ui.available_width() - gap * (columns - 1) as f32)
                        / columns as f32)
                        .max(200.0);
                    for chunk in suggestions.iter().take(4).copied().collect::<Vec<_>>().chunks(columns) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for doc in chunk {
                                if suggestion_card(
                                    ui,
                                    doc,
                                    thumbnails.get(&doc.id).copied(),
                                    card_w,
                                )
                                .clicked()
                                {
                                    *action = Some(SearchAction::Open(doc.id.clone()));
                                }
                            }
                        });
                        ui.add_space(10.0);
                    }
                }
                return;
            }

            ui.label(Theme::semibold(tr("Resultados", "Results"), 11.0).color(Theme::text_muted()));
            ui.add_space(8.0);

            ui.spacing_mut().item_spacing.y = 6.0;
            view.visible_doc_range = 0..0;
            crate::scroll::smooth_scroll_show_rows(
                ui,
                "search_results_scroll",
                egui::ScrollArea::vertical().auto_shrink([false, false]),
                RESULT_ROW_HEIGHT,
                results.len(),
                |ui, range| {
                    view.visible_doc_range = range.clone();
                    ui.spacing_mut().item_spacing.y = 6.0;
                    for index in range {
                        let item = &results[index];
                        let response = result_row(
                            ui,
                            item,
                            index == view.active,
                            thumbnails.get(&item.doc.id).copied(),
                        );
                        if response.clicked() {
                            view.active = index;
                        }
                        if response.double_clicked() {
                            *action = Some(open_action(item));
                        }
                        let response =
                            crate::theme::non_interactive_hover_text(response, item.doc.path.as_str());
                        response.context_menu(|ui| {
                            ui.set_min_width(224.0);
                            ui.set_max_width(224.0);
                            if crate::theme::context_menu_item(
                                ui,
                                icons::FILE_PDF,
                                tr("Abrir", "Open"),
                                Some(tr("Intro", "Enter")),
                                true,
                            ) {
                                *action = Some(open_action(item));
                                ui.close_menu();
                            }
                            if crate::theme::context_menu_item(
                                ui,
                                icons::FOLDER_OPEN,
                                tr("Mostrar en el Explorador", "Show in Explorer"),
                                None,
                                true,
                            ) {
                                *action = Some(SearchAction::Reveal(item.doc.id.clone()));
                                ui.close_menu();
                            }
                            crate::theme::hairline_divider_spaced(ui, 4.0);
                            if crate::theme::context_menu_item(
                                ui,
                                icons::CLIPBOARD,
                                tr("Copiar ruta", "Copy path"),
                                None,
                                true,
                            ) {
                                ui.ctx().copy_text(item.doc.path.clone());
                                ui.close_menu();
                            }
                        });
                    }
                },
            );
        });
}

fn suggestion_card(
    ui: &mut egui::Ui,
    doc: &LibraryDocument,
    thumbnail: Option<egui::TextureId>,
    width: f32,
) -> egui::Response {
    let height = 78.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hover_t = crate::theme::animate_bool_smooth(
        ui.ctx(),
        response.id.with("hover"),
        response.hovered(),
        Theme::anim_time(0.12),
    );
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let rounding = Rounding::same(RADIUS_CARD);
        painter.rect(
            rect,
            rounding,
            crate::theme::lerp_color(Theme::bg_card(), Theme::bg_hover(), hover_t),
            Stroke::new(
                1.0_f32,
                crate::theme::lerp_color(Theme::border_subtle(), Theme::border_card(), hover_t),
            ),
        );
        if response.has_focus() {
            paint_focus_ring(painter, rect, rounding);
        }

        let cover = Rect::from_min_size(
            egui::pos2(rect.left() + 10.0, rect.top() + 9.0),
            Vec2::new(44.0, 60.0),
        );
        paint_cover_or_thumbnail(
            painter,
            cover,
            Rounding::same(RADIUS_XS),
            &doc.id,
            4.0,
            thumbnail,
        );

        let text_left = cover.right() + 12.0;
        let max_w = (rect.right() - 12.0 - text_left).max(40.0);
        let mut title_job = egui::text::LayoutJob::simple(
            crate::display::clean_display_title(&doc.title).to_owned(),
            FontId::proportional(12.5),
            Theme::text_primary(),
            max_w,
        );
        title_job.wrap.max_rows = 2;
        title_job.wrap.break_anywhere = false;
        let title_galley = painter.layout_job(title_job);
        painter.galley(
            egui::pos2(text_left, rect.top() + 14.0),
            title_galley,
            Theme::text_primary(),
        );

        let author = crate::display::clean_display_author(doc.author.as_deref())
            .unwrap_or_else(|| tr("Sin autor", "Unknown author"));
        let meta = if doc.page_count > 0 {
            let unit = if crate::i18n::is_english() {
                "pp."
            } else {
                "pág."
            };
            format!("{author} · {} {unit}", doc.page_count)
        } else {
            author.to_owned()
        };
        let mut meta_job = egui::text::LayoutJob::simple(
            meta,
            FontId::proportional(10.5),
            Theme::text_muted(),
            max_w,
        );
        meta_job.wrap.max_rows = 1;
        let meta_galley = painter.layout_job(meta_job);
        painter.galley(
            egui::pos2(text_left, rect.bottom() - 22.0),
            meta_galley,
            Theme::text_muted(),
        );
    }
    response
}

fn open_action(item: &SearchResultItem) -> SearchAction {
    match item.matched_page {
        Some(page) => SearchAction::OpenAtPage(item.doc.id.clone(), page),
        None => SearchAction::Open(item.doc.id.clone()),
    }
}

fn result_row(
    ui: &mut egui::Ui,
    item: &SearchResultItem,
    active: bool,
    thumbnail: Option<egui::TextureId>,
) -> egui::Response {
    let doc = &item.doc;
    let width = ui.available_width();
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, RESULT_ROW_HEIGHT), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hovered = response.hovered();
    let hover_t = crate::theme::animate_bool_smooth(
        ui.ctx(),
        response.id.with("hover"),
        hovered,
        Theme::anim_time(0.12),
    );
    if !ui.is_rect_visible(rect) {
        return response;
    }

    let thumb = Rect::from_min_size(
        egui::pos2(rect.left() + 12.0, rect.top() + 13.0),
        Vec2::new(42.0, 56.0),
    );
    {
        let painter = ui.painter();
        let fill = if active {
            Theme::accent_subtle()
        } else {
            crate::theme::lerp_color(Theme::bg_card(), Theme::bg_hover(), hover_t)
        };
        painter.rect_filled(rect, Rounding::same(RADIUS_CARD), fill);
        let stroke = if active {
            Stroke::new(1.5_f32, Theme::accent())
        } else {
            Stroke::new(
                1.0_f32,
                crate::theme::lerp_color(Theme::border_subtle(), Theme::border_card(), hover_t),
            )
        };
        painter.rect_stroke(rect, Rounding::same(RADIUS_CARD), stroke);
        if active {
            painter.rect_filled(
                Rect::from_min_size(
                    egui::pos2(rect.left() + 2.5, rect.top() + 14.0),
                    Vec2::new(3.0, (rect.height() - 28.0).max(12.0)),
                ),
                Rounding::same(RADIUS_PILL),
                Theme::accent(),
            );
        }
        if response.has_focus() {
            paint_focus_ring(painter, rect, Rounding::same(RADIUS_CARD));
        }
        paint_cover_or_thumbnail(
            painter,
            thumb,
            Rounding::same(RADIUS_XS),
            &doc.id,
            4.0,
            thumbnail,
        );
    }

    let text_left = thumb.right() + 14.0;
    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_max(
                egui::pos2(text_left, rect.top() + 10.0),
                egui::pos2(rect.right() - 14.0, rect.bottom() - 8.0),
            ))
            .layout(Layout::top_down(Align::Min)),
    );
    text_ui.spacing_mut().item_spacing.y = 3.0;

    text_ui.horizontal(|ui| {
        if let Some(page) = item.matched_page {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                egui::Frame::none()
                    .fill(Theme::bg_subtle())
                    .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                    .rounding(Rounding::same(RADIUS_PILL))
                    .inner_margin(Margin::symmetric(8.0, 1.5))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!("Pág. {}", page + 1))
                                .size(10.0)
                                .monospace()
                                .color(Theme::accent_text()),
                        );
                    });
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(
                        egui::Label::new(
                            Theme::semibold(crate::display::clean_display_title(&doc.title), 13.0)
                                .color(Theme::text_primary()),
                        )
                        .truncate(),
                    );
                });
            });
        } else {
            ui.add(
                egui::Label::new(
                    Theme::semibold(crate::display::clean_display_title(&doc.title), 13.0)
                        .color(Theme::text_primary()),
                )
                .truncate(),
            );
        }
    });

    if let Some(snippet) = &item.snippet {
        text_ui.add(egui::Label::new(snippet_layout_job(snippet, 11.0)).truncate());
    } else {
        text_ui.add(
            egui::Label::new(
                RichText::new(&doc.path)
                    .size(10.0)
                    .monospace()
                    .color(Theme::text_muted()),
            )
            .truncate(),
        );
    }

    text_ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(
            RichText::new(format!(
                "{} · {} {} · {}",
                crate::display::clean_display_author(doc.author.as_deref())
                    .unwrap_or_else(|| tr("Sin autor", "Unknown author")),
                doc.page_count,
                if crate::i18n::is_english() {
                    "pp."
                } else {
                    "pág."
                },
                format_bytes(doc.size_bytes)
            ))
            .size(10.5)
            .color(Theme::text_secondary()),
        );
        if doc.scanned {
            ui.label(
                RichText::new(format!(
                    "{} {}",
                    icons::FILE_TEXT,
                    tr("Sin texto", "No text")
                ))
                .size(10.0)
                .color(Theme::warning()),
            );
        }
    });

    response
}

/// Construye un `LayoutJob` que resalta `snippet.matched` sin usar HTML.
fn snippet_layout_job(snippet: &TextSnippet, font_size: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let normal = TextFormat {
        font_id: FontId::proportional(font_size),
        color: Theme::text_secondary(),
        ..TextFormat::default()
    };
    let highlighted = TextFormat {
        font_id: FontId::proportional(font_size),
        color: Theme::accent_text(),
        background: Theme::accent_subtle(),
        underline: Stroke::new(1.0_f32, Theme::accent()),
        ..TextFormat::default()
    };
    if !snippet.before.is_empty() {
        job.append(&snippet.before, 0.0, normal.clone());
    }
    if !snippet.matched.is_empty() {
        job.append(&snippet.matched, 0.0, highlighted);
    }
    if !snippet.after.is_empty() {
        job.append(&snippet.after, 0.0, normal);
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_history_deduplicates_moves_to_front_and_caps_at_twenty() {
        let mut history = Vec::new();
        record_search_history(&mut history, "  ");
        assert!(history.is_empty());

        for idx in 0..25 {
            record_search_history(&mut history, &format!("consulta-{idx}"));
        }
        assert_eq!(history.len(), MAX_SEARCH_HISTORY);
        assert_eq!(history[0], "consulta-24");

        record_search_history(&mut history, "CONSULTA-10");
        assert_eq!(history.len(), MAX_SEARCH_HISTORY);
        assert_eq!(history[0], "CONSULTA-10");
        assert_eq!(
            history
                .iter()
                .filter(|q| q.eq_ignore_ascii_case("consulta-10"))
                .count(),
            1
        );
    }

    #[test]
    fn search_preview_renders_flat_and_translated_in_es_and_en() {
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let thumbs = rustc_hash::FxHashMap::default();
        let input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(1200.0, 720.0),
            )),
            ..egui::RawInput::default()
        };

        for (locale, expected_preview, expected_empty, expected_scope) in [
            (
                crate::i18n::Locale::Es,
                "Vista previa",
                "Selecciona un resultado para ver su ficha y contexto.",
                "Ámbito",
            ),
            (
                crate::i18n::Locale::En,
                "Preview",
                "Select a result to view its details and context.",
                "Scope",
            ),
        ] {
            crate::i18n::set_locale(locale);
            let mut view = SearchView::default();
            let _ = ctx.run(input(), |ctx| {
                let _ = render_search(ctx, &mut view, &[], 0, &thumbs, &[]);
            });
            let out = ctx.run(input(), |ctx| {
                let _ = render_search(ctx, &mut view, &[], 0, &thumbs, &[]);
            });
            let texts: Vec<&str> = out
                .shapes
                .iter()
                .filter_map(|c| match &c.shape {
                    egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                    _ => None,
                })
                .collect();
            for expected in [expected_preview, expected_empty, expected_scope] {
                assert!(
                    texts.contains(&expected),
                    "faltó «{expected}» en búsqueda ({locale:?}): {texts:?}"
                );
            }
            for legacy in ["VISTA PREVIA", "ÁMBITO", "RUTA"] {
                assert!(
                    !texts.contains(&legacy),
                    "quedó cabecera en mayúsculas «{legacy}» ({locale:?})"
                );
            }
        }

        for (locale, expected_btn) in [
            (crate::i18n::Locale::Es, "Buscar en «Todo»"),
            (crate::i18n::Locale::En, "Search in “All”"),
        ] {
            crate::i18n::set_locale(locale);
            let mut view = SearchView {
                query: "zzznomatch".to_owned(),
                scope: SearchScope::Title,
                ..SearchView::default()
            };
            let _ = ctx.run(input(), |ctx| {
                let _ = render_search(ctx, &mut view, &[], 0, &thumbs, &[]);
            });
            let out = ctx.run(input(), |ctx| {
                let _ = render_search(ctx, &mut view, &[], 0, &thumbs, &[]);
            });
            let texts: Vec<&str> = out
                .shapes
                .iter()
                .filter_map(|c| match &c.shape {
                    egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                    _ => None,
                })
                .collect();
            assert!(
                texts.iter().any(|t| t.contains(expected_btn)),
                "faltó «{expected_btn}» ({locale:?}): {texts:?}"
            );
        }
        crate::i18n::set_locale(crate::i18n::Locale::Es);
    }
}
