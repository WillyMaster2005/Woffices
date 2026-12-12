use egui::{Color32, Margin, Rounding, Stroke};
use woffices_core::ReaderTheme;

use crate::icons;
use crate::theme::Theme;

pub const PAGE_INPUT_ID: &str = "page_jump_input";

/// Ancho aproximado que ocupa un separador vertical con su espaciado.
const GROUP_SEPARATOR: f32 = 13.0;

pub enum ToolbarAction {
    /// Vuelve a la biblioteca sin cerrar el documento.
    Back,
    OpenFile,
    ToggleSidebar,
    /// Muestra u oculta la barra de búsqueda del documento.
    ToggleFind,
    PrevPage,
    NextPage,
    FirstPage,
    LastPage,
    SetPage(usize),
    ZoomIn,
    ZoomOut,
    ResetZoom,
    FitWidth,
    ChangeTheme(ReaderTheme),
}

/// Bloques que se reparten en filas cuando la ventana es estrecha.
///
/// El nombre del archivo no es un bloque: se dibuja al final de la última fila
/// solo si sobra sitio, porque es informativo y no una acción.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Docs,
    Pager,
    Zoom,
    Themes,
}

/// Datos que necesitan los bloques para dibujarse.
struct ToolbarInput<'a> {
    doc_name: Option<&'a str>,
    current_page: usize,
    total_pages: usize,
    zoom: f32,
    current_theme: ReaderTheme,
    sidebar_open: bool,
    page_input: &'a mut String,
}

#[allow(clippy::too_many_arguments)]
pub fn render_toolbar(
    ui: &mut egui::Ui,
    has_document: bool,
    doc_name: Option<&str>,
    current_page: usize,
    total_pages: usize,
    zoom: f32,
    current_theme: ReaderTheme,
    sidebar_open: bool,
    page_input: &mut String,
) -> Option<ToolbarAction> {
    let mut action = None;

    if !has_document {
        ui.horizontal(|ui| {
            ui.style_mut().spacing.item_spacing = egui::vec2(8.0, 0.0);
            keep(&mut action, back_button(ui));
            keep(&mut action, open_button(ui));
        });
        return action;
    }

    let mut input = ToolbarInput {
        doc_name,
        current_page,
        total_pages,
        zoom,
        current_theme,
        sidebar_open,
        page_input,
    };

    // Los bloques se colocan en filas de izquierda a derecha. Con ventana ancha
    // cabe todo en una; al estrecharse, el último bloque pasa a la fila de
    // abajo en vez de salirse del borde.
    // Margen de seguridad: el ancho de cada bloque es una estimación y un
    // borde justo se ve como un botón cortado.
    let available = ui.available_width() - 8.0;
    let mut rows: Vec<Vec<Group>> = Vec::new();
    let mut row: Vec<Group> = Vec::new();
    let mut used = 0.0;
    for group in [Group::Docs, Group::Pager, Group::Zoom, Group::Themes] {
        let width = group_width(ui, group, &input);
        let needed = if row.is_empty() {
            width
        } else {
            used + GROUP_SEPARATOR + width
        };
        if !row.is_empty() && needed > available {
            rows.push(std::mem::take(&mut row));
            row.push(group);
            used = width;
        } else {
            row.push(group);
            used = needed;
        }
    }
    if !row.is_empty() {
        rows.push(row);
    }

    let last_row = rows.len().saturating_sub(1);
    for (index, groups) in rows.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.style_mut().spacing.item_spacing = egui::vec2(8.0, 0.0);
            for (position, group) in groups.iter().enumerate() {
                if position > 0 {
                    ui.add(egui::Separator::default().vertical());
                }
                keep(&mut action, render_group(ui, *group, &mut input));
            }
            if index == last_row
                && let Some(name) = input.doc_name
            {
                let badge = doc_badge_width(ui, name) + 8.0;
                let slack = ui.available_width();
                if slack >= badge {
                    ui.add_space(slack - badge);
                    doc_badge(ui, name);
                }
            }
        });
        if index != last_row {
            ui.add_space(6.0);
        }
    }

    action
}

/// Guarda la acción nueva; en un frame solo se ejecuta la última pulsada.
fn keep(action: &mut Option<ToolbarAction>, next: Option<ToolbarAction>) {
    if next.is_some() {
        *action = next;
    }
}

fn render_group(
    ui: &mut egui::Ui,
    group: Group,
    input: &mut ToolbarInput<'_>,
) -> Option<ToolbarAction> {
    match group {
        Group::Docs => {
            let mut action = back_button(ui);
            keep(&mut action, open_button(ui));
            keep(&mut action, sidebar_button(ui, input.sidebar_open));
            keep(&mut action, find_button(ui));
            action
        }
        Group::Pager => pager(ui, input.current_page, input.total_pages, input.page_input),
        Group::Zoom => zoom_buttons(ui, input.zoom),
        Group::Themes => theme_buttons(ui, input.current_theme),
    }
}

fn back_button(ui: &mut egui::Ui) -> Option<ToolbarAction> {
    let button = egui::Button::new(
        egui::RichText::new(format!("{}  Biblioteca", icons::ARROW_LEFT))
            .size(12.0)
            .color(Theme::text_primary()),
    )
    .fill(Theme::bg_card())
    .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
    .rounding(Rounding::same(6.0));
    ui.add(button)
        .on_hover_text("Volver a la biblioteca (Esc)")
        .clicked()
        .then_some(ToolbarAction::Back)
}

fn open_button(ui: &mut egui::Ui) -> Option<ToolbarAction> {
    let button = egui::Button::new(
        egui::RichText::new("Abrir PDF")
            .size(13.0)
            .color(Color32::WHITE)
            .strong(),
    )
    .fill(Theme::accent_fill())
    .rounding(Rounding::same(6.0));
    ui.add(button)
        .on_hover_text("Abrir archivo PDF (Ctrl+O)")
        .clicked()
        .then_some(ToolbarAction::OpenFile)
}

fn sidebar_button(ui: &mut egui::Ui, sidebar_open: bool) -> Option<ToolbarAction> {
    let fill = if sidebar_open {
        Theme::accent_subtle()
    } else {
        Theme::bg_card()
    };
    let stroke = if sidebar_open {
        Stroke::new(1.0_f32, Theme::accent())
    } else {
        Stroke::new(1.0_f32, Theme::border_subtle())
    };
    let label = if sidebar_open {
        "Ocultar índice"
    } else {
        "Índice"
    };
    let text_color = if sidebar_open {
        Theme::accent_text()
    } else {
        Theme::text_primary()
    };

    let button = egui::Button::new(
        egui::RichText::new(format!("{}  {label}", icons::LIST))
            .size(12.0)
            .color(text_color),
    )
    .fill(fill)
    .stroke(stroke)
    .rounding(Rounding::same(6.0));

    ui.add(button)
        .clicked()
        .then_some(ToolbarAction::ToggleSidebar)
}

/// Abre la búsqueda dentro del documento. Solo icono: la barra ya va llena.
fn find_button(ui: &mut egui::Ui) -> Option<ToolbarAction> {
    let button = egui::Button::new(
        egui::RichText::new(icons::MAGNIFYING_GLASS)
            .size(13.0)
            .color(Theme::text_primary()),
    )
    .fill(Theme::bg_card())
    .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
    .rounding(Rounding::same(6.0));

    ui.add(button)
        .on_hover_text("Buscar en el documento (Ctrl F)")
        .clicked()
        .then_some(ToolbarAction::ToggleFind)
}

/// Navegación de páginas con salto numérico directo.
fn pager(
    ui: &mut egui::Ui,
    current_page: usize,
    total_pages: usize,
    page_input: &mut String,
) -> Option<ToolbarAction> {
    let mut action = None;

    ui.scope(|ui| {
        ui.style_mut().spacing.item_spacing = egui::vec2(2.0, 0.0);

        let first = egui::Button::new(icons::CARET_DOUBLE_LEFT)
            .fill(Theme::bg_card())
            .rounding(Rounding::same(4.0));
        if ui
            .add_enabled(current_page > 0, first)
            .on_hover_text("Primera página (Home)")
            .clicked()
        {
            action = Some(ToolbarAction::FirstPage);
        }

        let previous = egui::Button::new(icons::CARET_LEFT)
            .fill(Theme::bg_card())
            .rounding(Rounding::same(4.0));
        if ui
            .add_enabled(current_page > 0, previous)
            .on_hover_text("Página anterior (← / RePág)")
            .clicked()
        {
            action = Some(ToolbarAction::PrevPage);
        }

        let badge = egui::Frame::none()
            .fill(Theme::bg_card())
            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
            .rounding(Rounding::same(5.0))
            .inner_margin(Margin::symmetric(8.0, 3.0));

        badge.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.style_mut().spacing.item_spacing = egui::vec2(2.0, 0.0);
                let input = egui::TextEdit::singleline(page_input)
                    .id(egui::Id::new(PAGE_INPUT_ID))
                    .desired_width(30.0)
                    .char_limit(5)
                    .font(egui::TextStyle::Monospace);
                let response = ui.add(input);
                let commit = response.lost_focus()
                    || (response.has_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter)));

                if commit {
                    if let Ok(number) = page_input.trim().parse::<usize>()
                        && (1..=total_pages).contains(&number)
                    {
                        action = Some(ToolbarAction::SetPage(number - 1));
                    }
                    response.surrender_focus();
                }

                ui.label(
                    egui::RichText::new(format!("/ {total_pages}"))
                        .size(12.0)
                        .monospace()
                        .color(Theme::text_muted()),
                );
            });
        });

        let next = egui::Button::new(icons::CARET_RIGHT)
            .fill(Theme::bg_card())
            .rounding(Rounding::same(4.0));
        if ui
            .add_enabled(current_page + 1 < total_pages, next)
            .on_hover_text("Página siguiente (→ / AvPág)")
            .clicked()
        {
            action = Some(ToolbarAction::NextPage);
        }

        let last = egui::Button::new(icons::CARET_DOUBLE_RIGHT)
            .fill(Theme::bg_card())
            .rounding(Rounding::same(4.0));
        if ui
            .add_enabled(current_page + 1 < total_pages, last)
            .on_hover_text("Última página (End)")
            .clicked()
        {
            action = Some(ToolbarAction::LastPage);
        }
    });

    action
}

fn zoom_buttons(ui: &mut egui::Ui, zoom: f32) -> Option<ToolbarAction> {
    let mut action = None;

    ui.scope(|ui| {
        ui.style_mut().spacing.item_spacing = egui::vec2(2.0, 0.0);

        let zoom_out = egui::Button::new(icons::MINUS)
            .fill(Theme::bg_card())
            .rounding(Rounding::same(4.0));
        if ui
            .add(zoom_out)
            .on_hover_text("Reducir zoom (Ctrl −)")
            .clicked()
        {
            action = Some(ToolbarAction::ZoomOut);
        }

        let zoom_percent = (zoom * 100.0).round() as i32;
        let reset = egui::Button::new(
            egui::RichText::new(format!("{zoom_percent} %"))
                .size(12.0)
                .monospace()
                .color(Theme::text_primary()),
        )
        .fill(Theme::bg_card())
        .rounding(Rounding::same(4.0));
        if ui
            .add(reset)
            .on_hover_text("Restablecer zoom al 100 % (Ctrl 0)")
            .clicked()
        {
            action = Some(ToolbarAction::ResetZoom);
        }

        let zoom_in = egui::Button::new(icons::PLUS)
            .fill(Theme::bg_card())
            .rounding(Rounding::same(4.0));
        if ui
            .add(zoom_in)
            .on_hover_text("Aumentar zoom (Ctrl +)")
            .clicked()
        {
            action = Some(ToolbarAction::ZoomIn);
        }

        // Solo icono: la barra lleva páginas, zoom, temas y el nombre del
        // archivo; con texto, «Sepia» quedaba tapado.
        let fit = egui::Button::new(egui::RichText::new(icons::ARROWS_HORIZONTAL).size(13.0))
            .fill(Theme::bg_card())
            .rounding(Rounding::same(4.0));
        if ui
            .add(fit)
            .on_hover_text("Ajustar al ancho de la ventana")
            .clicked()
        {
            action = Some(ToolbarAction::FitWidth);
        }
    });

    action
}

fn theme_buttons(ui: &mut egui::Ui, current_theme: ReaderTheme) -> Option<ToolbarAction> {
    let mut action = None;

    ui.scope(|ui| {
        ui.style_mut().spacing.item_spacing = egui::vec2(3.0, 0.0);

        for (theme_variant, label) in reader_themes() {
            let is_active = current_theme == theme_variant;
            let (fill, stroke, text_color) = if is_active {
                (
                    Theme::accent_fill(),
                    Stroke::new(1.0_f32, Theme::accent()),
                    Color32::WHITE,
                )
            } else {
                (
                    Theme::bg_card(),
                    Stroke::new(1.0_f32, Theme::border_subtle()),
                    Theme::text_secondary(),
                )
            };

            let button = egui::Button::new(
                egui::RichText::new(label)
                    .size(12.0)
                    .strong()
                    .color(text_color),
            )
            .fill(fill)
            .stroke(stroke)
            .rounding(Rounding::same(6.0));

            if ui.add(button).clicked() && !is_active {
                action = Some(ToolbarAction::ChangeTheme(theme_variant));
            }
        }
    });

    action
}

fn doc_badge(ui: &mut egui::Ui, name: &str) {
    let frame = egui::Frame::none()
        .fill(Theme::bg_card())
        .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
        .rounding(Rounding::same(6.0))
        .inner_margin(Margin::symmetric(10.0, 4.0));

    frame.show(ui, |ui| {
        ui.label(
            egui::RichText::new(name)
                .size(12.0)
                .color(Theme::text_muted()),
        );
    });
}

/// Temas de hoja con su etiqueta visible, en el orden de la barra.
fn reader_themes() -> [(ReaderTheme, &'static str); 4] {
    [
        (ReaderTheme::DarkSoft, "Oscuro"),
        (ReaderTheme::Light, "Claro"),
        (ReaderTheme::DarkInverted, "Invertido"),
        (ReaderTheme::Sepia, "Sepia"),
    ]
}

/// Ancho del texto con la fuente real del tema.
fn text_width(ui: &egui::Ui, text: &str, size: f32) -> f32 {
    let galley = ui.fonts(|fonts| {
        fonts.layout_no_wrap(
            text.to_owned(),
            egui::FontId::proportional(size),
            Color32::WHITE,
        )
    });
    galley.size().x
}

/// Ancho de una fila de botones con texto, con su relleno.
fn text_buttons_width(ui: &egui::Ui, labels: &[&str], size: f32) -> f32 {
    let padding = 2.0 * ui.spacing().button_padding.x;
    let spacing = ui.spacing().item_spacing.x;
    let buttons: f32 = labels
        .iter()
        .map(|label| text_width(ui, label, size) + padding)
        .sum();
    buttons + spacing * labels.len().saturating_sub(1) as f32
}

/// Ancho de los botones de solo icono.
fn icon_buttons_width(ui: &egui::Ui, count: usize) -> f32 {
    ui.spacing().interact_size.x * count as f32 + 2.0 * count.saturating_sub(1) as f32
}

/// Ancho que necesita un bloque para decidir si cabe en la fila.
fn group_width(ui: &egui::Ui, group: Group, input: &ToolbarInput<'_>) -> f32 {
    match group {
        Group::Docs => {
            let back = format!("{}  Biblioteca", icons::ARROW_LEFT);
            let outline = format!("{}  Índice", icons::LIST);
            text_buttons_width(ui, &[&back, "Abrir PDF", &outline], 12.5)
                + icon_buttons_width(ui, 1)
                + 16.0
        }
        Group::Pager => {
            let badge = format!("/ {}", input.total_pages);
            icon_buttons_width(ui, 4) + text_width(ui, &badge, 12.0) + 30.0 + 16.0
        }
        Group::Zoom => {
            let percent = format!("{} %", (input.zoom * 100.0).round() as i32);
            icon_buttons_width(ui, 3) + text_width(ui, &percent, 12.0) + 40.0
        }
        Group::Themes => {
            let labels: Vec<&str> = reader_themes().iter().map(|(_, label)| *label).collect();
            text_buttons_width(ui, &labels, 12.0)
        }
    }
}

/// Ancho del nombre del archivo, con su marco.
fn doc_badge_width(ui: &egui::Ui, name: &str) -> f32 {
    text_width(ui, name, 12.0) + 20.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Rect, Vec2};

    /// Dibuja la barra sin ventana y devuelve cada texto con su borde derecho.
    fn toolbar_texts(size: Vec2) -> Vec<(String, f32)> {
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), size)),
            ..egui::RawInput::default()
        };
        let mut page_input = String::from("1");
        let mut draw = |ctx: &egui::Context| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let _ = render_toolbar(
                    ui,
                    true,
                    Some("CLASE 5.pdf"),
                    0,
                    13,
                    1.64,
                    ReaderTheme::Light,
                    true,
                    &mut page_input,
                );
            });
        };
        // Dos pasadas: la primera fija el tamaño de los widgets.
        let _ = ctx.run(input(), &mut draw);
        let output = ctx.run(input(), &mut draw);

        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some((
                    text.galley.job.text.clone(),
                    text.visual_bounding_rect().max.x,
                )),
                _ => None,
            })
            .collect()
    }

    /// A 1000 puntos (1500 px al 150 %) la barra no cabe en una fila. Los cuatro
    /// temas de hoja deben seguir dentro de la ventana, en una fila o en dos.
    #[test]
    fn the_reader_toolbar_keeps_every_theme_inside_the_window() {
        for size in [Vec2::new(1400.0, 900.0), Vec2::new(1000.0, 700.0)] {
            let texts = toolbar_texts(size);
            for (_, label) in reader_themes() {
                let Some((_, right)) = texts.iter().find(|(text, _)| text == label) else {
                    panic!("falta «{label}» a {size:?}")
                };
                assert!(
                    *right <= size.x,
                    "«{label}» se sale de la ventana a {size:?}: {right} > {}",
                    size.x
                );
            }
            assert!(
                texts.iter().any(|(text, _)| text == "CLASE 5.pdf"),
                "falta el nombre del archivo a {size:?}"
            );
        }
    }
}
