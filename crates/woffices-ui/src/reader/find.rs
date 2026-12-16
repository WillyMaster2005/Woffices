//! Barra de búsqueda dentro del documento abierto.
//!
//! La vista solo dibuja y devuelve la acción pedida; el anfitrión guarda la
//! consulta, pide las coincidencias al motor y mueve la página.

use egui::{Color32, Rounding, Stroke};

use crate::icons;
use crate::theme::Theme;

/// Identificador del campo de búsqueda del lector.
pub const FIND_INPUT_ID: &str = "reader_find_input";

/// Ancho del contador, fijo para que la barra no salte al escribir.
const COUNTER_WIDTH: f32 = 96.0;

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

/// Dibuja la barra: campo, contador, anterior, siguiente y cerrar.
///
/// `Intro` salta a la siguiente coincidencia y `Mayús+Intro` a la anterior
/// mientras el campo tiene el foco.
pub fn render_find_bar(ui: &mut egui::Ui, state: &mut FindState) -> Option<FindAction> {
    let mut action = None;

    ui.horizontal(|ui| {
        ui.style_mut().spacing.item_spacing = egui::vec2(6.0, 0.0);

        ui.label(
            egui::RichText::new(icons::MAGNIFYING_GLASS)
                .size(13.0)
                .color(Theme::text_muted()),
        );

        let input = egui::TextEdit::singleline(&mut state.query)
            .id(egui::Id::new(FIND_INPUT_ID))
            .hint_text("Buscar en el documento…")
            .desired_width(210.0);
        ui.add(input);

        if state.focus {
            ui.memory_mut(|memory| memory.request_focus(egui::Id::new(FIND_INPUT_ID)));
            state.focus = false;
        }

        let counter = if state.query.trim().is_empty() {
            String::new()
        } else if state.searching {
            "Buscando…".to_owned()
        } else if state.hits == 0 {
            "Sin resultados".to_owned()
        } else {
            format!("{} de {}", state.active + 1, state.hits)
        };
        ui.add_sized(
            [COUNTER_WIDTH, 18.0],
            egui::Label::new(
                egui::RichText::new(counter)
                    .size(11.5)
                    .color(Theme::text_secondary()),
            )
            .truncate(),
        );

        let enabled = state.hits > 0 && !state.searching;
        if arrow_button(ui, icons::ARROW_UP, enabled)
            .on_hover_text("Coincidencia anterior (Mayús+Intro)")
            .clicked()
        {
            action = Some(FindAction::Previous);
        }
        if arrow_button(ui, icons::ARROW_DOWN, enabled)
            .on_hover_text("Coincidencia siguiente (Intro)")
            .clicked()
        {
            action = Some(FindAction::Next);
        }

        if ui
            .add(
                egui::Button::new(egui::RichText::new(icons::X).size(12.0))
                    .fill(Theme::bg_card())
                    .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                    .rounding(Rounding::same(crate::theme::RADIUS_CONTROL)),
            )
            .on_hover_text("Cerrar la búsqueda (Esc)")
            .clicked()
        {
            action = Some(FindAction::Close);
        }

        let focused = ui.memory(|memory| memory.focused() == Some(egui::Id::new(FIND_INPUT_ID)));
        if focused && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
            let backwards = ui.input(|input| input.modifiers.shift);
            action = Some(if backwards {
                FindAction::Previous
            } else {
                FindAction::Next
            });
        }
    });

    action
}

/// Botón de flecha pequeño, desactivado cuando no hay coincidencias.
fn arrow_button(ui: &mut egui::Ui, icon: &str, enabled: bool) -> egui::Response {
    let button = egui::Button::new(egui::RichText::new(icon).size(12.0).color(if enabled {
        Theme::text_primary()
    } else {
        Color32::from_gray(120)
    }))
    .fill(Theme::bg_card())
    .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
    .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));

    ui.add_enabled(enabled, button)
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
            egui::CentralPanel::default().show(ctx, |ui| {
                let _ = render_find_bar(ui, state);
            });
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
}
