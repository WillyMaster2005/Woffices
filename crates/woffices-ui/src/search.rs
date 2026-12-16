//! Vista de búsqueda.
//!
//! El catálogo de M1 guarda título y autor, así que la vista busca sobre esos
//! campos y lo dice sin rodeos: la búsqueda por contenido llegará con el índice
//! de texto (M2). No se inventan fragmentos ni páginas que el motor todavía no
//! puede dar.

use egui::{Align, Color32, Layout, Rect, RichText, Rounding, Stroke, Vec2};
use woffices_core::{DocumentStatus, SearchField};

use crate::library::{LibraryDocument, format_bytes, status_style, tint_for};
use crate::theme::Theme;

/// Identificador del campo de búsqueda, para que el anfitrión le dé el foco.
pub const SEARCH_INPUT_ID: &str = "search_input";

/// Campos que la biblioteca puede buscar hoy.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SearchScope {
    /// Título y autor.
    #[default]
    All,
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
            Self::All => SearchField::All,
            Self::Title => SearchField::Title,
            Self::Author => SearchField::Author,
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::All => "Título y autor",
            Self::Title => "Título",
            Self::Author => "Autor",
        }
    }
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
}

impl Default for SearchView {
    fn default() -> Self {
        Self {
            query: String::new(),
            scope: SearchScope::All,
            active: 0,
        }
    }
}

/// Acción que la vista delega al anfitrión.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchAction {
    /// Abre el documento en el lector.
    Open(String),
    /// Marca o desmarca el favorito.
    ToggleFavorite(String),
    /// Abre el Explorador con el archivo seleccionado.
    Reveal(String),
    /// Vuelve a la biblioteca.
    Back,
}

/// Dibuja la vista de búsqueda y devuelve la acción elegida.
///
/// `results` llega ya consultado por el catálogo; `total` es el tamaño de la
/// biblioteca completa, para el recuento del encabezado.
pub fn render_search(
    ctx: &egui::Context,
    view: &mut SearchView,
    results: &[LibraryDocument],
    total: usize,
    thumbnails: &std::collections::HashMap<String, egui::TextureId>,
) -> Option<SearchAction> {
    let mut action = None;
    if view.active >= results.len() {
        view.active = results.len().saturating_sub(1);
    }

    render_top(ctx, view, results.len(), total, &mut action);
    render_preview(ctx, view, results, thumbnails, &mut action);
    render_results(ctx, view, results, &mut action);

    // «Enter» abre el resultado activo; el campo sigue teniendo el foco.
    let enter = ctx.input(|input| input.key_pressed(egui::Key::Enter));
    if enter && let Some(doc) = results.get(view.active) {
        action = Some(SearchAction::Open(doc.id.clone()));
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
        .frame(
            egui::Frame::none()
                .fill(Theme::bg_surface())
                .inner_margin(egui::Margin::symmetric(20.0, 12.0)),
        )
        .show(ctx, |ui| {
            crate::theme::bottom_rule(ui, egui::vec2(20.0, 12.0));
            ui.horizontal(|ui| {
                let back = egui::Button::new(
                    RichText::new("‹ Biblioteca")
                        .size(12.0)
                        .color(Theme::text_primary()),
                )
                .fill(Theme::bg_card())
                .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
                if ui
                    .add(back)
                    .on_hover_text("Volver a la biblioteca (Esc)")
                    .clicked()
                {
                    *action = Some(SearchAction::Back);
                }

                ui.add_space(6.0);
                ui.add(
                    egui::TextEdit::singleline(&mut view.query)
                        .id(egui::Id::new(SEARCH_INPUT_ID))
                        .hint_text("Buscar por título o autor…")
                        .desired_width((ui.available_width() - 260.0).max(240.0)),
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{found} de {total} documentos"))
                            .size(11.0)
                            .color(Theme::text_secondary()),
                    );
                });
            });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("BUSCAR EN")
                        .size(9.0)
                        .strong()
                        .color(Theme::text_muted()),
                );
                for scope in [SearchScope::All, SearchScope::Title, SearchScope::Author] {
                    let selected = view.scope == scope;
                    if ui
                        .selectable_label(selected, RichText::new(scope.label()).size(12.0))
                        .clicked()
                    {
                        view.scope = scope;
                    }
                }
                ui.label(
                    RichText::new("· El contenido completo llegará con el índice local")
                        .size(10.5)
                        .color(Theme::text_muted()),
                );
            });
        });
}

fn render_preview(
    ctx: &egui::Context,
    view: &SearchView,
    results: &[LibraryDocument],
    thumbnails: &std::collections::HashMap<String, egui::TextureId>,
    action: &mut Option<SearchAction>,
) {
    egui::SidePanel::right("search_preview")
        .resizable(false)
        .exact_width(340.0)
        .frame(
            egui::Frame::none()
                .fill(Theme::bg_surface())
                .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                .inner_margin(egui::Margin::symmetric(18.0, 16.0)),
        )
        .show(ctx, |ui| {
            let Some(doc) = results.get(view.active) else {
                ui.label(
                    RichText::new("Selecciona un resultado para ver su ficha.")
                        .size(11.5)
                        .color(Theme::text_secondary()),
                );
                return;
            };

            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let cover_width = 116.0_f32;
                    let (cover, _) = ui.allocate_exact_size(
                        Vec2::new(cover_width, cover_width * 1.3),
                        egui::Sense::hover(),
                    );
                    {
                        let painter = ui.painter();
                        crate::library::paint_cover_or_thumbnail(
                            painter,
                            cover,
                            Rounding::same(crate::theme::RADIUS_SM),
                            &doc.id,
                            6.0,
                            thumbnails.get(&doc.id).copied(),
                        );
                    }

                    ui.add_space(12.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(&doc.title)
                                .size(16.0)
                                .strong()
                                .color(Theme::text_primary()),
                        )
                        .wrap(),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{} · {} páginas",
                            doc.author.as_deref().unwrap_or("Sin autor"),
                            doc.page_count
                        ))
                        .size(11.5)
                        .color(Theme::text_secondary()),
                    );

                    ui.add_space(10.0);
                    let width = ui.available_width();
                    let open = egui::Button::new(
                        RichText::new("Abrir")
                            .size(12.5)
                            .strong()
                            .color(Color32::WHITE),
                    )
                    .fill(Theme::accent_fill())
                    .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
                    if ui.add_sized([width, 30.0], open).clicked() {
                        *action = Some(SearchAction::Open(doc.id.clone()));
                    }

                    ui.add_space(6.0);
                    let favorite_label = if doc.favorite {
                        "Quitar de favoritos"
                    } else {
                        "Añadir a favoritos"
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
                        *action = Some(SearchAction::ToggleFavorite(doc.id.clone()));
                    }

                    ui.add_space(6.0);
                    let reveal = egui::Button::new(
                        RichText::new("Mostrar en el Explorador")
                            .size(12.0)
                            .color(Theme::text_primary()),
                    )
                    .fill(Theme::bg_card())
                    .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                    .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
                    if ui.add_sized([width, 28.0], reveal).clicked() {
                        *action = Some(SearchAction::Reveal(doc.id.clone()));
                    }

                    ui.add_space(14.0);
                    ui.separator();
                    ui.add_space(8.0);

                    ui.label(
                        RichText::new("RUTA")
                            .size(9.0)
                            .strong()
                            .color(Theme::text_muted()),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new(&doc.path)
                                .size(10.5)
                                .monospace()
                                .color(Theme::text_secondary()),
                        )
                        .wrap(),
                    );
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("TAMAÑO")
                            .size(9.0)
                            .strong()
                            .color(Theme::text_muted()),
                    );
                    ui.label(
                        RichText::new(format_bytes(doc.size_bytes))
                            .size(10.5)
                            .monospace()
                            .color(Theme::text_secondary()),
                    );

                    ui.add_space(12.0);
                    ui.label(
                        RichText::new(
                            "La búsqueda es local: el texto nunca sale del equipo. \
                             Los fragmentos de contenido aparecerán cuando el índice esté disponible.",
                        )
                        .size(10.5)
                        .color(Theme::text_muted()),
                    );
                });
        });
}

fn render_results(
    ctx: &egui::Context,
    view: &mut SearchView,
    results: &[LibraryDocument],
    action: &mut Option<SearchAction>,
) {
    egui::CentralPanel::default()
        .frame(
            egui::Frame::none()
                .fill(Theme::bg_canvas())
                .inner_margin(egui::Margin::same(24.0)),
        )
        .show(ctx, |ui| {
            ui.label(
                RichText::new("RESULTADOS")
                    .size(9.5)
                    .strong()
                    .color(Theme::text_muted()),
            );
            ui.add_space(4.0);

            if view.query.trim().is_empty() {
                ui.add_space(ui.available_height() * 0.18);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("Encuentra cualquier palabra del título o del autor")
                            .size(18.0)
                            .strong()
                            .color(Theme::text_primary()),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "Escribe arriba para filtrar la biblioteca. \
                             La búsqueda por contenido se activará con el índice de texto.",
                        )
                        .size(11.5)
                        .color(Theme::text_secondary()),
                    );
                });
                return;
            }

            if results.is_empty() {
                ui.add_space(ui.available_height() * 0.18);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("No hay documentos que coincidan")
                            .size(18.0)
                            .strong()
                            .color(Theme::text_primary()),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Prueba con otra palabra o cambia el campo de búsqueda.")
                            .size(11.5)
                            .color(Theme::text_secondary()),
                    );
                });
                return;
            }

            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for (index, doc) in results.iter().enumerate() {
                        let response = result_row(ui, doc, index == view.active);
                        if response.clicked() {
                            view.active = index;
                            if response.double_clicked() {
                                *action = Some(SearchAction::Open(doc.id.clone()));
                            }
                        }
                        response.on_hover_text(doc.path.as_str());
                        ui.add_space(6.0);
                    }
                });
        });
}

fn result_row(ui: &mut egui::Ui, doc: &LibraryDocument, active: bool) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 72.0), egui::Sense::click());
    let hovered = response.hovered();
    if !ui.is_rect_visible(rect) {
        return response;
    }

    let thumb = Rect::from_min_size(
        egui::pos2(rect.left() + 10.0, rect.top() + 10.0),
        Vec2::new(40.0, 52.0),
    );
    let tint = tint_for(&doc.id);
    {
        let painter = ui.painter();
        let fill = if active {
            Theme::accent_subtle()
        } else if hovered {
            Theme::bg_hover()
        } else {
            Theme::bg_card()
        };
        painter.rect_filled(rect, Rounding::same(crate::theme::RADIUS_CARD), fill);
        let stroke = if active {
            Theme::accent()
        } else {
            Theme::border_subtle()
        };
        painter.rect_stroke(
            rect,
            Rounding::same(crate::theme::RADIUS_CARD),
            Stroke::new(1.0_f32, stroke),
        );
        painter.rect_filled(thumb, Rounding::same(crate::theme::RADIUS_XS), tint.paper);
        painter.rect_filled(
            Rect::from_min_size(thumb.min, Vec2::new(4.0, 52.0)),
            Rounding::ZERO,
            tint.spine,
        );
    }

    let text_left = thumb.right() + 14.0;
    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_max(
                egui::pos2(text_left, rect.top() + 10.0),
                egui::pos2(rect.right() - 12.0, rect.bottom() - 8.0),
            ))
            .layout(Layout::top_down(Align::Min)),
    );
    text_ui.spacing_mut().item_spacing.y = 2.0;
    text_ui.add(
        egui::Label::new(
            RichText::new(&doc.title)
                .size(12.5)
                .strong()
                .color(Theme::text_primary()),
        )
        .truncate(),
    );
    text_ui.add(
        egui::Label::new(
            RichText::new(format!(
                "{} · {} páginas · {}",
                doc.author.as_deref().unwrap_or("Sin autor"),
                doc.page_count,
                format_bytes(doc.size_bytes)
            ))
            .size(10.5)
            .color(Theme::text_secondary()),
        )
        .truncate(),
    );
    text_ui.add(
        egui::Label::new(
            RichText::new(&doc.path)
                .size(10.0)
                .color(Theme::text_muted()),
        )
        .truncate(),
    );

    response
}

/// Estado visible de un documento, con su color y su texto.
#[must_use]
pub fn search_status(status: DocumentStatus) -> (Color32, &'static str) {
    status_style(status)
}
