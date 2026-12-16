//! Barra de pestañas del lector.
//!
//! Dibuja una pestaña por documento abierto y devuelve la acción elegida. La
//! UI no conoce rutas ni el documento: solo recibe títulos y decide qué hacer.

use egui::{Align2, Color32, FontId, Rounding, Sense, Stroke};

use crate::icons;
use crate::theme::Theme;

/// Ancho máximo del título antes de recortarlo.
const TITLE_MAX_CHARS: usize = 26;
/// Margen interior de cada pestaña.
const TAB_PADDING: f32 = 10.0;
/// Lado del botón de cerrar.
const CLOSE_SIZE: f32 = 16.0;
/// Máximo de recientes que se muestran en el menú del `+`.
const MAX_RECENT_MENU_ITEMS: usize = 5;

/// Acción pedida desde la barra de pestañas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabAction {
    /// Activa la pestaña de esa posición.
    Select(usize),
    /// Cierra la pestaña de esa posición.
    Close(usize),
    /// Abre el diálogo para elegir un archivo.
    OpenFile,
    /// Abre un reciente por su índice en la lista entregada.
    OpenRecent(usize),
    /// Vuelve a la biblioteca.
    GoLibrary,
}

/// Lo que la barra necesita saber de cada pestaña.
pub struct TabView<'a> {
    /// Nombre corto que se dibuja.
    pub title: &'a str,
    /// Texto del tooltip: la ruta completa.
    pub path: &'a str,
}

/// Entrada de reciente para el menú del botón `+`.
pub struct RecentTabItem<'a> {
    /// Nombre corto del archivo.
    pub title: &'a str,
    /// Ruta completa, usada como tooltip.
    pub path: &'a str,
}

/// Dibuja la barra y devuelve la acción, si la hay.
///
/// Las pestañas se desplazan en horizontal cuando no caben; el botón de abrir
/// queda siempre a la derecha, fuera del desplazamiento.
#[must_use]
pub fn render_tabs(
    ui: &mut egui::Ui,
    tabs: &[TabView<'_>],
    active: usize,
    recents: &[RecentTabItem<'_>],
) -> Option<TabAction> {
    let mut action = None;
    let scroll_width = (ui.available_width() - 40.0).max(120.0);

    ui.horizontal(|ui| {
        ui.style_mut().spacing.item_spacing = egui::vec2(2.0, 0.0);

        egui::ScrollArea::horizontal()
            .id_salt("reader_tabs_scroll")
            .max_width(scroll_width)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.style_mut().spacing.item_spacing = egui::vec2(2.0, 0.0);
                    for (index, tab) in tabs.iter().enumerate() {
                        if let Some(next) = tab_button(ui, index, tab, index == active) {
                            action = Some(next);
                        }
                    }
                });
            });

        ui.add_space(4.0);
        if let Some(next) = open_button(ui, recents) {
            action = Some(next);
        }
    });

    action
}

/// Una pestaña: título, cierre y subrayado si está activa.
fn tab_button(
    ui: &mut egui::Ui,
    index: usize,
    tab: &TabView<'_>,
    active: bool,
) -> Option<TabAction> {
    let mut action = None;
    let font = FontId::proportional(12.0);
    let title = shorten(tab.title, TITLE_MAX_CHARS);
    let text_width = ui
        .painter()
        .layout_no_wrap(title.clone(), font.clone(), Theme::text_primary())
        .size()
        .x;
    let width = (text_width + TAB_PADDING * 2.0 + CLOSE_SIZE + 6.0).max(96.0);

    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 26.0), Sense::click());
    let hovered = response.hovered();
    let hover_t = ui.ctx().animate_bool_with_time(
        ui.id().with(("reader_tab_hover", index)),
        hovered || active,
        crate::theme::Theme::anim_time(0.14),
    );
    let fill = crate::theme::lerp_color(Color32::TRANSPARENT, Theme::bg_card(), hover_t);
    let stroke = if active {
        Stroke::new(1.0_f32, Theme::border_subtle())
    } else {
        Stroke::new(
            1.0_f32,
            crate::theme::lerp_color(Color32::TRANSPARENT, Theme::border_subtle(), hover_t * 0.5),
        )
    };
    ui.painter().rect(
        rect,
        Rounding::same(crate::theme::RADIUS_CONTROL),
        fill,
        stroke,
    );

    let close_rect = egui::Rect::from_center_size(
        egui::pos2(
            rect.right() - TAB_PADDING - CLOSE_SIZE / 2.0,
            rect.center().y,
        ),
        egui::vec2(CLOSE_SIZE, CLOSE_SIZE),
    );
    let close = ui.interact(
        close_rect,
        ui.id().with(("reader_tab_close", index)),
        Sense::click(),
    );

    // El título se corta contra el hueco del botón de cerrar.
    let text_color = if active {
        Theme::text_primary()
    } else {
        Theme::text_muted()
    };
    let clip = egui::Rect::from_min_max(
        egui::pos2(rect.left() + TAB_PADDING, rect.top()),
        egui::pos2(close_rect.left() - 4.0, rect.bottom()),
    );
    ui.painter().with_clip_rect(clip).text(
        egui::pos2(rect.left() + TAB_PADDING, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        font,
        text_color,
    );

    ui.painter().text(
        close_rect.center(),
        Align2::CENTER_CENTER,
        icons::X,
        FontId::proportional(11.0),
        if close.hovered() {
            Theme::text_primary()
        } else {
            Theme::text_muted()
        },
    );

    if active {
        // Subrayado de acento: el estado no depende solo del color de fondo.
        let line = egui::Rect::from_min_max(
            egui::pos2(rect.left() + 6.0, rect.bottom() - 2.0),
            egui::pos2(rect.right() - 6.0, rect.bottom()),
        );
        ui.painter().rect_filled(
            line,
            Rounding::same(crate::theme::RADIUS_XS),
            Theme::accent(),
        );
    }

    if close.clicked() {
        action = Some(TabAction::Close(index));
    } else if response.clicked() {
        action = Some(TabAction::Select(index));
    }

    response.on_hover_text(tab.path);
    if close.hovered() {
        close.on_hover_text("Cerrar pestaña");
    }

    action
}

/// Botón `+` con menú para abrir un archivo, un reciente o la biblioteca.
fn open_button(ui: &mut egui::Ui, recents: &[RecentTabItem<'_>]) -> Option<TabAction> {
    let mut action = None;

    ui.style_mut().spacing.button_padding = egui::vec2(7.0, 5.0);
    let button = ui
        .menu_button(
            egui::RichText::new(icons::PLUS)
                .size(12.0)
                .color(Theme::text_primary()),
            |ui| {
                ui.set_min_width(240.0);

                let open = ui
                    .button(format!("{}  Abrir archivo…", icons::FOLDER_OPEN))
                    .on_hover_text("Elegir un PDF del equipo (Ctrl+O)");
                if open.clicked() {
                    action = Some(TabAction::OpenFile);
                    ui.close_menu();
                }

                if !recents.is_empty() {
                    ui.separator();
                    ui.label(
                        egui::RichText::new("Recientes")
                            .size(11.0)
                            .color(Theme::text_muted()),
                    );
                    for (index, item) in recents.iter().take(MAX_RECENT_MENU_ITEMS).enumerate() {
                        let label = shorten(item.title, 34);
                        let response = ui
                            .button(format!("{}  {label}", icons::FILE_PDF))
                            .on_hover_text(item.path);
                        if response.clicked() {
                            action = Some(TabAction::OpenRecent(index));
                            ui.close_menu();
                        }
                    }
                }

                ui.separator();
                let library = ui
                    .button(format!("{}  Ir a la biblioteca", icons::HOUSE))
                    .on_hover_text("Ver todos los documentos");
                if library.clicked() {
                    action = Some(TabAction::GoLibrary);
                    ui.close_menu();
                }
            },
        )
        .response
        .on_hover_text("Nueva pestaña");

    // El `menu_button` ya dibuja su propio marco; solo ajustamos el
    // realce de foco/hover para que no desentone con la barra.
    let visuals = ui.style().interact(&button);
    if button.hovered() || button.has_focus() {
        ui.painter().rect_stroke(
            button.rect,
            Rounding::same(crate::theme::RADIUS_CONTROL),
            Stroke::new(1.0_f32, visuals.bg_stroke.color),
        );
    }

    action
}

/// Recorta un título largo con puntos suspensivos.
fn shorten(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    let mut short: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    short.push('…');
    short
}
