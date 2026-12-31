//! Barra de búsqueda dentro del documento abierto.
//!
//! La vista solo dibuja y devuelve la acción pedida; el anfitrión guarda la
//! consulta, pide las coincidencias al motor y mueve la página.

use egui::{Align, Color32, Margin, Rect, RichText, Rounding, Stroke, Vec2};

use crate::i18n::tr;
use crate::icons;
use crate::theme::{RADIUS_CONTROL, Theme, floating_panel_frame, ghost_button, paint_focus_ring};

/// Identificador del campo de búsqueda del lector.
pub const FIND_INPUT_ID: &str = "reader_find_input";

/// Ancho del contador, fijo para que la barra no salte al escribir.
const COUNTER_WIDTH: f32 = 88.0;

/// Estado de la barra de búsqueda del lector.
#[derive(Clone, Debug, Default)]
pub struct FindState {
    /// La barra está visible.
    pub open: bool,
    pub query: String,
    /// Coincidencias encontradas en el documento.
    pub hits: usize,
    /// Índice de la coincidencia activa, desde cero.
    pub active: usize,
    /// Hay una búsqueda en curso.
    pub searching: bool,
    /// Pide el foco del campo en el siguiente frame.
    pub focus: bool,
}

impl FindState {
    /// Oculta la barra y olvida la consulta y las coincidencias.
    pub fn close(&mut self) {
        self.open = false;
        self.query.clear();
        self.hits = 0;
        self.active = 0;
        self.searching = false;
        self.focus = false;
    }
}

/// Acción pedida desde la barra de búsqueda.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FindAction {
    /// Cierra la barra.
    Close,
    /// Salta a la coincidencia siguiente, con vuelta al principio.
    Next,
    /// Salta a la coincidencia anterior, con vuelta al final.
    Previous,
}

/// Dibuja la cápsula flotante de búsqueda en la esquina superior derecha del lienzo.
///
/// No empuja el documento hacia abajo. `Intro` salta a la siguiente coincidencia
/// y `Mayús+Intro` a la anterior mientras el campo tiene el foco.
pub fn render_find_bar(
    ctx: &egui::Context,
    canvas_rect: Rect,
    state: &mut FindState,
) -> Option<FindAction> {
    if !state.open {
        return None;
    }

    let mut action = None;
    let frame = floating_panel_frame(Margin::symmetric(12.0, 6.0));

    egui::Area::new(egui::Id::new("reader_floating_find"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::RIGHT_TOP, Vec2::new(-16.0, 12.0))
        .constrain_to(canvas_rect)
        .show(ctx, |ui| {
            let panel = frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(5.0, 0.0);

                    let input_frame = egui::Frame::none()
                        .fill(Theme::bg_subtle())
                        .rounding(Rounding::same(RADIUS_CONTROL))
                        .inner_margin(Margin::symmetric(8.0, 4.0))
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.label(
                                RichText::new(icons::MAGNIFYING_GLASS)
                                    .size(13.0)
                                    .color(Theme::text_muted()),
                            );
                            let input = egui::TextEdit::singleline(&mut state.query)
                                .id(egui::Id::new(FIND_INPUT_ID))
                                .frame(false)
                                .hint_text(tr("Buscar en el documento…", "Find in document…"))
                                .desired_width(185.0);
                            ui.add(input)
                        });
                    if input_frame.inner.has_focus() {
                        paint_focus_ring(
                            ui.painter(),
                            input_frame.response.rect,
                            Rounding::same(RADIUS_CONTROL),
                        );
                    }

                    if state.focus {
                        ui.memory_mut(|memory| memory.request_focus(egui::Id::new(FIND_INPUT_ID)));
                        state.focus = false;
                    }

                    let has_query = !state.query.trim().is_empty();
                    let counter = if !has_query {
                        String::new()
                    } else if state.searching {
                        tr("Buscando…", "Searching…").to_owned()
                    } else if state.hits == 0 {
                        tr("Sin resultados", "No results").to_owned()
                    } else if crate::i18n::is_english() {
                        format!("{} of {}", state.active + 1, state.hits)
                    } else {
                        format!("{} de {}", state.active + 1, state.hits)
                    };
                    let counter_color = if !state.searching && has_query && state.hits == 0 {
                        Theme::warning()
                    } else {
                        Theme::text_secondary()
                    };
                    let right_max_w = if has_query {
                        COUNTER_WIDTH + 96.0
                    } else {
                        92.0
                    };
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        ui.set_max_width(right_max_w);
                        ui.spacing_mut().item_spacing.x = 3.0;

                        if ghost_button(ui, icons::X, false)
                            .on_hover_text(tr("Cerrar la búsqueda (Esc)", "Close search (Esc)"))
                            .clicked()
                        {
                            action = Some(FindAction::Close);
                        }

                        let enabled = state.hits > 0 && !state.searching;
                        if arrow_button(ui, icons::ARROW_DOWN, enabled)
                            .on_hover_text(crate::i18n::tr(
                                "Coincidencia siguiente (Intro)",
                                "Next match (Enter)",
                            ))
                            .clicked()
                        {
                            action = Some(FindAction::Next);
                        }
                        if arrow_button(ui, icons::ARROW_UP, enabled)
                            .on_hover_text(crate::i18n::tr(
                                "Coincidencia anterior (Mayús+Intro)",
                                "Previous match (Shift+Enter)",
                            ))
                            .clicked()
                        {
                            action = Some(FindAction::Previous);
                        }

                        if has_query {
                            let (_, sep) = ui.allocate_space(Vec2::new(6.0, 16.0));
                            ui.painter().vline(
                                sep.center().x,
                                sep.y_range(),
                                Stroke::new(1.0_f32, Theme::border_subtle()),
                            );

                            ui.add_sized(
                                [COUNTER_WIDTH, 18.0],
                                egui::Label::new(
                                    RichText::new(counter)
                                        .size(11.0)
                                        .monospace()
                                        .color(counter_color),
                                )
                                .truncate(),
                            );
                        }
                    });

                    let focused =
                        ui.memory(|memory| memory.focused() == Some(egui::Id::new(FIND_INPUT_ID)));
                    if focused && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                        let backwards = ui.input(|input| input.modifiers.shift);
                        action = Some(if backwards {
                            FindAction::Previous
                        } else {
                            FindAction::Next
                        });
                    }
                });
            });
            crate::theme::paint_top_highlight(
                ui.painter(),
                panel.response.rect,
                crate::theme::RADIUS_PANEL,
            );
        });

    action
}

/// Botón de flecha *ghost*, desactivado cuando no hay coincidencias.
fn arrow_button(ui: &mut egui::Ui, icon: &str, enabled: bool) -> egui::Response {
    let button = egui::Button::new(RichText::new(icon).size(12.5).color(if enabled {
        Theme::text_primary()
    } else {
        Theme::text_muted()
    }))
    .fill(Color32::TRANSPARENT)
    .stroke(Stroke::NONE)
    .rounding(Rounding::same(RADIUS_CONTROL));

    ui.add_enabled(enabled, button)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dibuja la barra sin ventana y devuelve los textos visibles.
    fn drawn_texts(state: &mut FindState) -> Vec<String> {
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(800.0, 400.0),
            )),
            ..egui::RawInput::default()
        };
        let mut draw = |ctx: &egui::Context| {
            let canvas_rect =
                egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 400.0));
            let _ = render_find_bar(ctx, canvas_rect, state);
        };
        let _ = ctx.run(input(), &mut draw);
        let output = ctx.run(input(), &mut draw);

        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.job.text.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_find_bar_counts_matches() {
        let mut state = FindState {
            open: true,
            query: "clase".to_owned(),
            hits: 5,
            active: 1,
            ..FindState::default()
        };
        assert!(
            drawn_texts(&mut state).iter().any(|text| text == "2 de 5"),
            "falta el contador de coincidencias"
        );
    }

    #[test]
    fn the_find_bar_says_when_there_is_no_result() {
        let mut state = FindState {
            open: true,
            query: "zzz".to_owned(),
            ..FindState::default()
        };
        assert!(
            drawn_texts(&mut state)
                .iter()
                .any(|text| text == "Sin resultados"),
            "falta el aviso de «Sin resultados»"
        );
    }

    #[test]
    fn the_find_bar_reports_a_search_in_progress() {
        let mut state = FindState {
            open: true,
            query: "clase".to_owned(),
            searching: true,
            ..FindState::default()
        };
        assert!(
            drawn_texts(&mut state)
                .iter()
                .any(|text| text == "Buscando…"),
            "falta el aviso de búsqueda en curso"
        );
    }

    #[test]
    fn the_find_bar_translates_status_in_english() {
        crate::i18n::set_locale(crate::i18n::Locale::En);
        let mut searching = FindState {
            open: true,
            query: "audit".to_owned(),
            searching: true,
            ..FindState::default()
        };
        assert!(
            drawn_texts(&mut searching)
                .iter()
                .any(|t| t == "Searching…")
        );

        let mut empty = FindState {
            open: true,
            query: "zzz".to_owned(),
            ..FindState::default()
        };
        assert!(drawn_texts(&mut empty).iter().any(|t| t == "No results"));

        let mut hits = FindState {
            open: true,
            query: "audit".to_owned(),
            hits: 3,
            active: 0,
            ..FindState::default()
        };
        assert!(drawn_texts(&mut hits).iter().any(|t| t == "1 of 3"));
        crate::i18n::set_locale(crate::i18n::Locale::Es);
    }
}
