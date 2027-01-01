//! Barra superior minimalista, selector de papel con muestras y HUD flotante del lector.

use egui::{Align, Color32, Layout, Margin, Rect, RichText, Rounding, Shadow, Stroke, Vec2};
use woffices_core::ReaderTheme;

use crate::i18n::tr;
use crate::icons;
use crate::theme::{
    RADIUS_CONTROL, RADIUS_PILL, RADIUS_SM, RADIUS_XS, Theme, ghost_button, paint_focus_ring,
    paper_swatch,
};

/// Identificador del campo de salto numérico de página.
pub const PAGE_INPUT_ID: &str = "page_jump_input";

/// Acciones disparadas por la barra superior o el HUD flotante del lector.
pub enum ToolbarAction {
    /// Vuelve a la biblioteca sin cerrar el documento.
    Back,
    /// Retrocede al punto anterior del historial de saltos (`Alt + ←`).
    HistoryBack,
    /// Avanza al siguiente punto del historial de saltos (`Alt + →`).
    HistoryForward,
    /// Añade o quita un marcador personal en la página actual (`Ctrl + B`).
    ToggleBookmark,
    /// Muestra u oculta el panel lateral de índice.
    ToggleSidebar,
    /// Muestra u oculta la barra de búsqueda dentro del documento.
    ToggleFind,
    /// Pasa a la página anterior.
    PrevPage,
    /// Pasa a la página siguiente.
    NextPage,
    /// Salta a la primera página.
    FirstPage,
    /// Salta a la última página.
    LastPage,
    /// Salta a una página concreta (base 0).
    SetPage(usize),
    /// Aumenta el zoom.
    ZoomIn,
    /// Reduce el zoom.
    ZoomOut,
    /// Restablece el zoom al 100 %.
    ResetZoom,
    /// Ajusta el ancho de página al área visible.
    FitWidth,
    /// Cambia el filtro de papel de las hojas.
    ChangeTheme(ReaderTheme),
    /// Activa o desactiva la preservación de imágenes en color en modos oscuros.
    TogglePreserveImages,
    /// Alterna el modo lectura inmersivo en pantalla completa (`F11`).
    ToggleFullscreen,
    /// Alterna el modo presentación a pantalla completa sin HUD (`F5`).
    TogglePresentation,
    /// Alterna la vista dividida del lector (`Ctrl + \`).
    ToggleSplit,
    /// Alterna entre vista de 1 página y vista de 2 páginas lado a lado (`D`).
    ToggleTwoPage,
    /// Alterna el Modo libro / Hojear (`B`).
    ToggleBookMode,
    /// Alterna la portada suelta dentro del Modo libro (`C`).
    ToggleBookCover,
    /// Alterna entre ajuste de pliego completo y ancho de ventana en Modo libro (`F`).
    ToggleBookFit,
    /// Exporta la página actual como imagen PNG (`RF-LEC-07`).
    ExportPage,
    /// Copia un enlace profundo `woffices-docs://` a la página actual.
    CopyPageLink,
    /// Abre el diálogo nativo de impresión (`Ctrl + P`, ADR-0020).
    Print,
    /// Activa o desactiva la barra flotante de edición sobre la hoja.
    ToggleEditMode,
    /// Rota la vista temporalmente +90° en sentido horario sin tocar el PDF (`Ctrl+Shift+R`).
    RotateViewCw,
    /// Restablece la rotación temporal de vista a `0°`.
    ResetViewRotation,
}

/// Metadatos editoriales del documento activo en la cabecera del lector.
#[derive(Clone, Copy, Debug)]
pub struct ReaderDocMeta<'a> {
    pub title: &'a str,
    pub author: Option<&'a str>,
    pub thumbnail: Option<egui::TextureId>,
}

/// Parámetros de estado para la barra superior del lector.
#[derive(Clone, Copy)]
pub struct ToolbarState<'a> {
    pub has_document: bool,
    pub has_tabs: bool,
    pub doc_meta: Option<ReaderDocMeta<'a>>,
    pub current_page: usize,
    pub total_pages: usize,
    pub current_theme: ReaderTheme,
    pub preserve_images: bool,
    pub sidebar_open: bool,
    pub find_open: bool,
    pub fullscreen: bool,
    pub presentation_mode: bool,
    pub split_open: bool,
    pub edit_mode: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub page_bookmarked: bool,
    pub view_rotation_deg: u16,
}

/// Dibuja la barra superior minimalista del lector (contexto a la izquierda y controles a la derecha).
pub fn render_toolbar(ui: &mut egui::Ui, state: ToolbarState<'_>) -> Option<ToolbarAction> {
    let ToolbarState {
        has_document,
        has_tabs,
        doc_meta,
        current_page,
        total_pages,
        current_theme,
        preserve_images,
        sidebar_open,
        find_open,
        fullscreen,
        presentation_mode,
        split_open,
        edit_mode,
        can_go_back,
        can_go_forward,
        page_bookmarked,
        view_rotation_deg,
    } = state;
    let mut action = None;

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 0.0);

        let narrow = ui.available_width() < 560.0;
        let show_back = !has_tabs || fullscreen;
        if show_back {
            let back_label = if narrow {
                icons::ARROW_LEFT.to_owned()
            } else {
                format!("{}  {}", icons::ARROW_LEFT, tr("Biblioteca", "Library"))
            };
            if ghost_button(ui, back_label, false)
                .on_hover_text(tr("Volver a la biblioteca (Esc)", "Back to library (Esc)"))
                .clicked()
            {
                action = Some(ToolbarAction::Back);
            }
        }

        if !has_document {
            return;
        }

        let show_jumps = !narrow && (can_go_back || can_go_forward);
        if show_jumps {
            let back_jump_label = tr("Saltar atrás (Alt ←)", "Jump back (Alt ←)");
            let back_jump_resp = ui
                .add_enabled(
                    can_go_back,
                    egui::Button::new(RichText::new(icons::CARET_LEFT).size(13.0).color(
                        if can_go_back {
                            Theme::text_primary()
                        } else {
                            Theme::text_muted().gamma_multiply(0.5)
                        },
                    ))
                    .fill(Color32::TRANSPARENT)
                    .stroke(Stroke::NONE)
                    .rounding(Rounding::same(RADIUS_CONTROL))
                    .min_size(Vec2::new(24.0, 26.0)),
                )
                .on_hover_text(back_jump_label);
            back_jump_resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, can_go_back, back_jump_label)
            });
            if back_jump_resp.clicked() {
                action = Some(ToolbarAction::HistoryBack);
            }

            let fwd_jump_label = tr("Saltar adelante (Alt →)", "Jump forward (Alt →)");
            let fwd_jump_resp = ui
                .add_enabled(
                    can_go_forward,
                    egui::Button::new(RichText::new(icons::CARET_RIGHT).size(13.0).color(
                        if can_go_forward {
                            Theme::text_primary()
                        } else {
                            Theme::text_muted().gamma_multiply(0.5)
                        },
                    ))
                    .fill(Color32::TRANSPARENT)
                    .stroke(Stroke::NONE)
                    .rounding(Rounding::same(RADIUS_CONTROL))
                    .min_size(Vec2::new(24.0, 26.0)),
                )
                .on_hover_text(fwd_jump_label);
            fwd_jump_resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, can_go_forward, fwd_jump_label)
            });
            if fwd_jump_resp.clicked() {
                action = Some(ToolbarAction::HistoryForward);
            }
        }

        // Separador sutil solo cuando hay botones de navegación a la izquierda.
        if show_back || show_jumps {
            let (_, sep_rect) = ui.allocate_space(Vec2::new(10.0, 18.0));
            ui.painter().vline(
                sep_rect.center().x,
                sep_rect.y_range(),
                Stroke::new(1.0_f32, Theme::border_subtle()),
            );
        }

        // Controles derechos primero en un layout right_to_left para que nunca se salgan
        // de la ventana; el título toma de forma elástica el espacio central restante.
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;

            if ghost_button(ui, icons::CORNERS_OUT, fullscreen)
                .on_hover_text(tr(
                    "Modo lectura inmersivo (F11)",
                    "Immersive reading mode (F11)",
                ))
                .clicked()
            {
                action = Some(ToolbarAction::ToggleFullscreen);
            }

            let pres_btn = ghost_button(ui, icons::PRESENTATION, presentation_mode);
            let pres_label = tr("Modo presentación (F5)", "Presentation mode (F5)");
            pres_btn.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, pres_label)
            });
            if crate::theme::non_interactive_hover_text(pres_btn, pres_label).clicked() {
                action = Some(ToolbarAction::TogglePresentation);
            }

            let split_label = if edit_mode {
                tr(
                    "Sal de Editar para usar Vista dividida",
                    "Exit Edit mode to use Split view",
                )
            } else {
                tr("Vista dividida (Ctrl \\)", "Split view (Ctrl \\)")
            };
            let split_btn = ui
                .add_enabled_ui(!edit_mode, |ui| {
                    ghost_button(ui, icons::COLUMNS, split_open && !edit_mode)
                })
                .inner;
            split_btn.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::Button,
                    !edit_mode,
                    split_open && !edit_mode,
                    split_label,
                )
            });
            if crate::theme::non_interactive_hover_text(split_btn, split_label).clicked()
                && !edit_mode
            {
                action = Some(ToolbarAction::ToggleSplit);
            }

            let idx_label = if narrow {
                icons::LIST.to_owned()
            } else {
                format!("{}  {}", icons::LIST, tr("Índice", "Index"))
            };
            if ghost_button(ui, idx_label, sidebar_open)
                .on_hover_text(tr(
                    "Mostrar u ocultar el índice (I)",
                    "Show or hide outline (I)",
                ))
                .clicked()
            {
                action = Some(ToolbarAction::ToggleSidebar);
            }

            match paper_theme_popover(ui, current_theme, preserve_images, narrow) {
                Some(PaperMenuEvent::Theme(next_theme)) => {
                    action = Some(ToolbarAction::ChangeTheme(next_theme));
                }
                Some(PaperMenuEvent::TogglePreserveImages) => {
                    action = Some(ToolbarAction::TogglePreserveImages);
                }
                None => {}
            }

            if !narrow {
                let (_, sep) = ui.allocate_space(Vec2::new(8.0, 16.0));
                ui.painter().vline(
                    sep.center().x,
                    sep.y_range(),
                    Stroke::new(1.0_f32, Theme::border_subtle()),
                );
            }

            if let Some(more_action) = reader_more_menu(ui, view_rotation_deg, edit_mode) {
                action = Some(more_action);
            }

            let rotated = view_rotation_deg != 0 && !edit_mode;
            let rot_label = if rotated {
                format!("{} {view_rotation_deg}°", icons::ARROW_CLOCKWISE)
            } else {
                icons::ARROW_CLOCKWISE.to_owned()
            };
            let rot_tip = if edit_mode {
                tr(
                    "Sal de Editar para rotar la vista temporalmente",
                    "Exit Edit mode to rotate the view temporarily",
                )
            } else if rotated {
                tr(
                    "Rotación temporal (no modifica el archivo). Clic: +90° · Clic derecho: 0°",
                    "Temporary view rotation (does not modify the file). Click: +90° · Right-click: 0°",
                )
            } else {
                tr(
                    "Rotar vista 90° (Ctrl Shift R)",
                    "Rotate view 90° (Ctrl Shift R)",
                )
            };
            let rot_btn = ui
                .add_enabled_ui(!edit_mode, |ui| ghost_button(ui, rot_label, rotated))
                .inner;
            rot_btn.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Button, !edit_mode, rotated, rot_tip)
            });
            let rot_btn = crate::theme::non_interactive_hover_text(rot_btn, rot_tip);
            if !edit_mode {
                if rot_btn.clicked() {
                    action = Some(ToolbarAction::RotateViewCw);
                } else if rot_btn.secondary_clicked() && rotated {
                    action = Some(ToolbarAction::ResetViewRotation);
                }
            }

            let edit_label = if narrow {
                icons::PENCIL_SIMPLE.to_owned()
            } else {
                format!("{}  {}", icons::PENCIL_SIMPLE, tr("Editar", "Edit"))
            };
            if ghost_button(ui, edit_label, edit_mode)
                .on_hover_text(tr(
                    "Mostrar u ocultar herramientas de edición",
                    "Show or hide editing tools",
                ))
                .clicked()
            {
                action = Some(ToolbarAction::ToggleEditMode);
            }

            let bookmark_label = if page_bookmarked {
                tr("Quitar marcador (Ctrl B)", "Remove bookmark (Ctrl B)")
            } else {
                tr("Añadir marcador (Ctrl B)", "Add bookmark (Ctrl B)")
            };
            let bookmark_resp = ghost_button(ui, icons::BOOKMARK_SIMPLE, page_bookmarked)
                .on_hover_text(bookmark_label);
            bookmark_resp.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::Button,
                    true,
                    page_bookmarked,
                    bookmark_label,
                )
            });
            if bookmark_resp.clicked() {
                action = Some(ToolbarAction::ToggleBookmark);
            }

            let find_label = tr(
                "Buscar en el documento (Ctrl F)",
                "Find in document (Ctrl F)",
            );
            let find_resp =
                ghost_button(ui, icons::MAGNIFYING_GLASS, find_open).on_hover_text(find_label);
            find_resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, find_label)
            });
            if find_resp.clicked() {
                action = Some(ToolbarAction::ToggleFind);
            }

            let remaining = (ui.available_width() - 8.0).max(0.0);
            if let Some(meta) = doc_meta
                && remaining > 72.0
            {
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.set_max_width(remaining);
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if !has_tabs {
                        if let Some(tex_id) = meta.thumbnail {
                            let (thumb_rect, _) =
                                ui.allocate_exact_size(Vec2::new(21.0, 28.0), egui::Sense::hover());
                            let rounding = Rounding::same(RADIUS_XS);
                            ui.painter().add(egui::epaint::RectShape {
                                rect: thumb_rect,
                                rounding,
                                fill: Color32::WHITE,
                                stroke: Stroke::NONE,
                                blur_width: 0.0,
                                fill_texture_id: tex_id,
                                uv: Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            });
                            ui.painter().rect_stroke(
                                thumb_rect,
                                rounding,
                                Stroke::new(1.0_f32, Theme::border_subtle()),
                            );
                        } else {
                            ui.label(
                                RichText::new(icons::FILE_PDF)
                                    .size(14.5)
                                    .color(Theme::accent_text()),
                            );
                        }
                    }
                    let clean_title = crate::display::clean_display_title(meta.title);
                    let author = crate::display::clean_display_author(meta.author);
                    if has_tabs && !fullscreen {
                        let page_unit = if crate::i18n::is_english() {
                            "pp."
                        } else {
                            "pág."
                        };
                        let meta_line = match (author, total_pages > 0) {
                            (Some(a), true) => format!("·  {a}  ·  {total_pages} {page_unit}"),
                            (Some(a), false) => format!("·  {a}"),
                            (None, true) => format!("·  {total_pages} {page_unit}"),
                            (None, false) => String::new(),
                        };
                        ui.add(
                            egui::Label::new(
                                Theme::semibold(clean_title, 12.0).color(Theme::text_secondary()),
                            )
                            .truncate(),
                        );
                        if !meta_line.is_empty() && remaining > 240.0 {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(meta_line)
                                        .size(11.5)
                                        .color(Theme::text_muted()),
                                )
                                .truncate(),
                            );
                        }
                    } else if let Some(author) = author {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.add(
                                egui::Label::new(
                                    Theme::semibold(clean_title, 12.5).color(Theme::text_primary()),
                                )
                                .truncate(),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(author).size(10.0).color(Theme::text_muted()),
                                )
                                .truncate(),
                            );
                        });
                    } else {
                        ui.add(
                            egui::Label::new(
                                Theme::semibold(clean_title, 12.5).color(Theme::text_primary()),
                            )
                            .truncate(),
                        );
                    }
                });
            }
        });
    });

    // Hilo de progreso de lectura (2 px) con carril sutil pegado al borde inferior.
    if has_document && total_pages > 0 {
        let full = ui.max_rect().expand2(Vec2::new(14.0, 8.0));
        let track = Rect::from_min_max(
            egui::pos2(full.left(), full.bottom() - 2.0),
            egui::pos2(full.right(), full.bottom()),
        );
        ui.painter()
            .rect_filled(track, Rounding::ZERO, Theme::border_subtle());
        let progress = ((current_page + 1) as f32 / total_pages as f32).clamp(0.01, 1.0);
        let line = Rect::from_min_max(
            egui::pos2(full.left(), full.bottom() - 2.0),
            egui::pos2(full.left() + full.width() * progress, full.bottom()),
        );
        ui.painter()
            .rect_filled(line, Rounding::same(RADIUS_PILL), Theme::accent());
    }

    action
}

enum PaperMenuEvent {
    Theme(ReaderTheme),
    TogglePreserveImages,
}

/// Menú de acciones secundarias del lector (`Exportar PNG`, `Imprimir`, rotación temporal).
fn reader_more_menu(
    ui: &mut egui::Ui,
    view_rotation_deg: u16,
    edit_mode: bool,
) -> Option<ToolbarAction> {
    let popup_id = ui.make_persistent_id("reader_more_menu_popup");
    let is_open = ui.memory(|mem| mem.is_popup_open(popup_id));
    let more_label = tr("Más acciones del documento", "More document actions");
    let resp = ghost_button(ui, icons::DOTS_THREE, is_open).on_hover_text(more_label);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, more_label));
    if resp.clicked() {
        ui.memory_mut(|mem| mem.toggle_popup(popup_id));
    }

    let mut chosen = None;
    let mut close_menu = false;
    crate::theme::styled_popup_below_widget(
        ui,
        popup_id,
        &resp,
        egui::PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
            ui.set_min_width(244.0);
            ui.set_max_width(280.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            if crate::theme::context_menu_item_tipped(
                ui,
                icons::ARROW_CLOCKWISE,
                tr("Rotar vista 90°", "Rotate view 90°"),
                Some("Ctrl Shift R"),
                !edit_mode,
                Some(tr(
                    "Gira solo la vista temporalmente sin modificar el archivo",
                    "Rotates only the view temporarily without modifying the file",
                )),
            ) {
                chosen = Some(ToolbarAction::RotateViewCw);
                close_menu = true;
            }
            if crate::theme::context_menu_item(
                ui,
                icons::ARROW_COUNTER_CLOCKWISE,
                tr("Restablecer rotación (0°)", "Reset rotation (0°)"),
                None,
                view_rotation_deg != 0 && !edit_mode,
            ) {
                chosen = Some(ToolbarAction::ResetViewRotation);
                close_menu = true;
            }
            crate::theme::hairline_divider_spaced(ui, 4.0);
            if crate::theme::context_menu_item_tipped(
                ui,
                icons::LINK_SIMPLE,
                tr("Copiar enlace a esta página", "Copy link to this page"),
                None,
                true,
                Some(tr(
                    "Copia un enlace woffices-docs:// para Obsidian, Notion o apuntes",
                    "Copies a woffices-docs:// link for Obsidian, Notion, or notes",
                )),
            ) {
                chosen = Some(ToolbarAction::CopyPageLink);
                close_menu = true;
            }
            if crate::theme::context_menu_item(
                ui,
                icons::IMAGE,
                tr("Exportar página como PNG", "Export page as PNG"),
                None,
                true,
            ) {
                chosen = Some(ToolbarAction::ExportPage);
                close_menu = true;
            }
            if crate::theme::context_menu_item(
                ui,
                icons::PRINTER,
                tr("Imprimir documento", "Print document"),
                Some("Ctrl P"),
                true,
            ) {
                chosen = Some(ToolbarAction::Print);
                close_menu = true;
            }
        },
    );
    if close_menu {
        ui.memory_mut(|mem| mem.close_popup());
    }
    chosen
}

/// Botón compacto con muestra circular del color del papel y menú desplegable.
fn paper_theme_popover(
    ui: &mut egui::Ui,
    current: ReaderTheme,
    preserve_images: bool,
    compact: bool,
) -> Option<PaperMenuEvent> {
    let mut chosen = None;
    let (paper_fill, paper_border) = paper_swatch(current);
    let label = short_theme_label(current);

    let text_w = if compact {
        0.0
    } else {
        ui.fonts(|f| {
            f.layout_no_wrap(
                label.to_owned(),
                egui::FontId::proportional(12.0),
                Color32::WHITE,
            )
            .size()
            .x
        }) + 6.0
    };
    let width = 18.0 + 14.0 + text_w + 14.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 28.0), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let popup_id = ui.make_persistent_id("reader_paper_theme_popup");
    let is_open = ui.memory(|mem| mem.is_popup_open(popup_id));

    if response.clicked() {
        ui.memory_mut(|mem| mem.toggle_popup(popup_id));
    }

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let fill = if is_open || response.hovered() {
            Theme::bg_hover()
        } else {
            Theme::bg_subtle()
        };
        let stroke = if is_open {
            Stroke::new(1.0_f32, Theme::accent())
        } else {
            Stroke::new(1.0_f32, Theme::border_subtle())
        };
        painter.rect(rect, Rounding::same(RADIUS_CONTROL), fill, stroke);
        if is_open || response.hovered() {
            crate::theme::paint_top_highlight(painter, rect, RADIUS_CONTROL);
        }
        if response.has_focus() {
            paint_focus_ring(painter, rect, Rounding::same(RADIUS_CONTROL));
        }

        let swatch_center = egui::pos2(rect.left() + 14.0, rect.center().y);
        painter.circle(
            swatch_center,
            5.5,
            paper_fill,
            Stroke::new(1.0_f32, paper_border),
        );

        if !compact {
            painter.text(
                egui::pos2(rect.left() + 26.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                label,
                egui::FontId::proportional(12.0),
                Theme::text_primary(),
            );
        }
        painter.text(
            egui::pos2(rect.right() - 11.0, rect.center().y),
            egui::Align2::CENTER_CENTER,
            icons::CARET_DOWN,
            egui::FontId::proportional(10.5),
            Theme::text_muted(),
        );
    }

    response
        .clone()
        .on_hover_text(tr("Apariencia del papel", "Paper appearance"));

    if is_open {
        const MENU_WIDTH: f32 = 216.0;
        let anchor = egui::pos2(response.rect.right(), response.rect.bottom() + 6.0);
        let mut close_menu = false;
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
                            Theme::semibold(tr("Apariencia de hoja", "Paper appearance"), 10.5)
                                .color(Theme::text_muted()),
                        );
                    });
                    ui.add_space(2.0);
                    for (variant, title) in reader_themes() {
                        let active = variant == current;
                        let (sw_fill, sw_border) = paper_swatch(variant);
                        let (row_rect, row_resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 32.0),
                            egui::Sense::click(),
                        );
                        let row_resp = row_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        row_resp.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::WidgetType::RadioButton,
                                true,
                                active,
                                title,
                            )
                        });
                        if ui.is_rect_visible(row_rect) {
                            let p = ui.painter();
                            let rounding = Rounding::same(RADIUS_SM);
                            if active || row_resp.hovered() {
                                p.rect_filled(
                                    row_rect,
                                    rounding,
                                    if active {
                                        Theme::accent_subtle()
                                    } else {
                                        Theme::bg_hover()
                                    },
                                );
                            }
                            if row_resp.has_focus() {
                                paint_focus_ring(p, row_rect, rounding);
                            }
                            let c = egui::pos2(row_rect.left() + 14.0, row_rect.center().y);
                            p.circle(c, 6.0, sw_fill, Stroke::new(1.0_f32, sw_border));
                            p.text(
                                egui::pos2(row_rect.left() + 28.0, row_rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                title,
                                egui::FontId::proportional(12.0),
                                if active {
                                    Theme::accent_text()
                                } else {
                                    Theme::text_primary()
                                },
                            );
                            if active {
                                p.text(
                                    egui::pos2(row_rect.right() - 12.0, row_rect.center().y),
                                    egui::Align2::CENTER_CENTER,
                                    icons::CHECK,
                                    egui::FontId::proportional(12.0),
                                    Theme::accent_text(),
                                );
                            }
                        }
                        if row_resp.clicked() {
                            if !active {
                                chosen = Some(PaperMenuEvent::Theme(variant));
                            }
                            close_menu = true;
                        }
                    }
                    if !matches!(current, ReaderTheme::Light) {
                        crate::theme::hairline_divider_spaced(ui, 4.0);
                        let (toggle_rect, toggle_resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 32.0),
                            egui::Sense::click(),
                        );
                        let hover_tip = if matches!(current, ReaderTheme::Sepia) {
                            tr(
                                "Conserva colores de fotos y capturas en modo Sepia (los escaneos completos y diagramas monocromos mantienen el tono cálido).",
                                "Keeps colors of photos and screenshots in Sepia mode (full-page scans and monochrome diagrams keep the warm tone).",
                            )
                        } else {
                            tr(
                                "Conserva colores de fotos y capturas en Oscuro suave y Oscuro invertido (los escaneos completos se siguen invirtiendo).",
                                "Keeps colors of photos and screenshots in Dark Soft and Dark Inverted (full-page scans remain inverted).",
                            )
                        };
                        let toggle_resp = toggle_resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(hover_tip);
                        let toggle_label = tr("Conservar imágenes", "Preserve images");
                        toggle_resp.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::WidgetType::Checkbox,
                                true,
                                preserve_images,
                                toggle_label,
                            )
                        });
                        if ui.is_rect_visible(toggle_rect) {
                            let p = ui.painter();
                            let rounding = Rounding::same(RADIUS_SM);
                            if toggle_resp.hovered() {
                                p.rect_filled(toggle_rect, rounding, Theme::bg_hover());
                            }
                            if toggle_resp.has_focus() {
                                paint_focus_ring(p, toggle_rect, rounding);
                            }
                            let icon_color = if preserve_images {
                                Theme::accent_text()
                            } else {
                                Theme::text_muted()
                            };
                            p.text(
                                egui::pos2(toggle_rect.left() + 14.0, toggle_rect.center().y),
                                egui::Align2::CENTER_CENTER,
                                icons::IMAGE,
                                egui::FontId::proportional(13.0),
                                icon_color,
                            );
                            p.text(
                                egui::pos2(toggle_rect.left() + 28.0, toggle_rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                toggle_label,
                                egui::FontId::proportional(11.5),
                                Theme::text_primary(),
                            );
                            if preserve_images {
                                p.text(
                                    egui::pos2(toggle_rect.right() - 12.0, toggle_rect.center().y),
                                    egui::Align2::CENTER_CENTER,
                                    icons::CHECK,
                                    egui::FontId::proportional(12.0),
                                    icon_color,
                                );
                            }
                        }
                        if toggle_resp.clicked() {
                            chosen = Some(PaperMenuEvent::TogglePreserveImages);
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
    }

    chosen
}

/// Parámetros de estado para la píldora flotante de paginación y zoom.
#[derive(Clone, Copy)]
pub struct ReaderHudState<'a> {
    pub canvas_rect: Rect,
    pub has_document: bool,
    pub is_loading: bool,
    pub error_message: Option<&'a str>,
    pub current_page: usize,
    pub total_pages: usize,
    pub zoom: f32,
    pub two_page: bool,
    pub book_mode: bool,
    pub book_standalone_cover: bool,
    pub book_fit_width: bool,
    pub fullscreen: bool,
    pub hud_opacity: f32,
}

/// Píldora HUD flotante centrada en la parte inferior del lector (paginación + zoom).
pub fn render_reader_hud(
    ctx: &egui::Context,
    state: ReaderHudState<'_>,
    page_input: &mut String,
) -> Option<ToolbarAction> {
    let ReaderHudState {
        canvas_rect,
        has_document,
        is_loading,
        error_message,
        current_page,
        total_pages,
        zoom,
        two_page,
        book_mode,
        hud_opacity,
        ..
    } = state;
    if let Some(error) = error_message {
        egui::Area::new(egui::Id::new("reader_hud_status"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -18.0))
            .constrain_to(canvas_rect)
            .show(ctx, |ui| {
                hud_pill_frame().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(
                            RichText::new(icons::WARNING)
                                .size(13.0)
                                .color(Theme::danger()),
                        );
                        ui.label(RichText::new(error).size(11.5).color(Theme::danger()));
                    });
                });
            });
        return None;
    }

    if is_loading {
        egui::Area::new(egui::Id::new("reader_hud_loading"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -18.0))
            .constrain_to(canvas_rect)
            .show(ctx, |ui| {
                hud_pill_frame().show(ui, |ui| {
                    ui.label(
                        RichText::new(tr("Abriendo documento…", "Opening document…"))
                            .size(11.5)
                            .color(Theme::text_secondary()),
                    );
                });
            });
        return None;
    }

    if !has_document || total_pages == 0 || hud_opacity <= 0.02 {
        return None;
    }

    if book_mode {
        return render_book_hud(ctx, state);
    }

    let mut action = None;
    egui::Area::new(egui::Id::new("reader_floating_hud"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -18.0))
        .constrain_to(canvas_rect)
        .show(ctx, |ui| {
            ui.set_opacity(hud_opacity.clamp(0.0, 1.0));
            let pill = hud_pill_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(3.0, 0.0);
                    if let Some(a) =
                        render_pager_controls(ui, current_page, total_pages, page_input)
                    {
                        action = Some(a);
                    }
                    draw_toolbar_divider(ui);
                    if let Some(a) = render_zoom_controls(ui, zoom) {
                        action = Some(a);
                    }
                    if let Some(a) = render_view_mode_toggles(ui, two_page, book_mode, false) {
                        action = Some(a);
                    }
                });
            });
            crate::theme::paint_top_highlight(ui.painter(), pill.response.rect, RADIUS_PILL);
        });

    action
}

fn draw_toolbar_divider(ui: &mut egui::Ui) {
    let (_, sep) = ui.allocate_space(Vec2::new(10.0, 16.0));
    ui.painter().vline(
        sep.center().x,
        sep.y_range(),
        Stroke::new(1.0_f32, Theme::border_subtle()),
    );
}

fn render_pager_controls(
    ui: &mut egui::Ui,
    current_page: usize,
    total_pages: usize,
    page_input: &mut String,
) -> Option<ToolbarAction> {
    let mut action = None;
    let prev_enabled = current_page > 0;
    let prev_label = tr("Página anterior (← / RePág)", "Previous page (← / PgUp)");
    let prev_resp = ui
        .add_enabled(
            prev_enabled,
            egui::Button::new(
                RichText::new(icons::CARET_LEFT)
                    .size(13.0)
                    .color(if prev_enabled {
                        Theme::text_primary()
                    } else {
                        Theme::text_muted()
                    }),
            )
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .rounding(Rounding::same(RADIUS_PILL)),
        )
        .on_hover_text(prev_label);
    prev_resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, prev_enabled, prev_label)
    });
    if prev_resp.clicked() {
        action = Some(ToolbarAction::PrevPage);
    }

    egui::Frame::none()
        .fill(Theme::bg_subtle())
        .rounding(Rounding::same(RADIUS_SM))
        .inner_margin(Margin::symmetric(6.0, 2.0))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let input = egui::TextEdit::singleline(page_input)
                .id(egui::Id::new(PAGE_INPUT_ID))
                .frame(false)
                .desired_width(28.0)
                .char_limit(5)
                .font(egui::TextStyle::Monospace);
            let response = ui.add(input);
            let commit = response.lost_focus()
                || (response.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
            if commit {
                if let Ok(number) = page_input.trim().parse::<usize>()
                    && (1..=total_pages).contains(&number)
                {
                    action = Some(ToolbarAction::SetPage(number - 1));
                }
                response.surrender_focus();
            }
            ui.label(
                RichText::new(format!("/ {total_pages}"))
                    .size(11.5)
                    .monospace()
                    .color(Theme::text_muted()),
            );
        });

    let next_enabled = current_page + 1 < total_pages;
    let next_label = tr("Página siguiente (→ / AvPág)", "Next page (→ / PgDn)");
    let next_resp = ui
        .add_enabled(
            next_enabled,
            egui::Button::new(RichText::new(icons::CARET_RIGHT).size(13.0).color(
                if next_enabled {
                    Theme::text_primary()
                } else {
                    Theme::text_muted()
                },
            ))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .rounding(Rounding::same(RADIUS_PILL)),
        )
        .on_hover_text(next_label);
    next_resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, next_enabled, next_label)
    });
    if next_resp.clicked() {
        action = Some(ToolbarAction::NextPage);
    }
    action
}

fn render_zoom_controls(ui: &mut egui::Ui, zoom: f32) -> Option<ToolbarAction> {
    let mut action = None;
    let zoom_out_label = tr("Reducir zoom (Ctrl −)", "Zoom out (Ctrl −)");
    let zoom_out_resp = ghost_button(ui, icons::MINUS, false).on_hover_text(zoom_out_label);
    zoom_out_resp
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, zoom_out_label));
    if zoom_out_resp.clicked() {
        action = Some(ToolbarAction::ZoomOut);
    }

    let zoom_percent = (zoom * 100.0).round() as i32;
    let reset_btn = egui::Button::new(
        RichText::new(format!("{zoom_percent}%"))
            .size(11.5)
            .monospace()
            .color(Theme::text_primary()),
    )
    .fill(Color32::TRANSPARENT)
    .stroke(Stroke::NONE)
    .rounding(Rounding::same(RADIUS_SM));
    if ui
        .add(reset_btn)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tr(
            "Restablecer zoom al 100 % (Ctrl 0)",
            "Reset zoom to 100% (Ctrl 0)",
        ))
        .clicked()
    {
        action = Some(ToolbarAction::ResetZoom);
    }

    let zoom_in_label = tr("Aumentar zoom (Ctrl +)", "Zoom in (Ctrl +)");
    let zoom_in_resp = ghost_button(ui, icons::PLUS, false).on_hover_text(zoom_in_label);
    zoom_in_resp
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, zoom_in_label));
    if zoom_in_resp.clicked() {
        action = Some(ToolbarAction::ZoomIn);
    }

    let fit_label = tr("Ajustar al ancho de la ventana", "Fit to window width");
    let fit_resp = ghost_button(ui, icons::ARROWS_HORIZONTAL, false).on_hover_text(fit_label);
    fit_resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, fit_label));
    if fit_resp.clicked() {
        action = Some(ToolbarAction::FitWidth);
    }
    action
}

fn render_view_mode_toggles(
    ui: &mut egui::Ui,
    two_page: bool,
    book_mode: bool,
    show_labels: bool,
) -> Option<ToolbarAction> {
    let mut action = None;
    let two_page_text = if show_labels {
        format!("{}  {}", icons::BOOK_OPEN, tr("Doble", "Spread"))
    } else {
        icons::BOOK_OPEN.to_owned()
    };
    let two_page_label = tr("Vista a doble página (D)", "Two-page view (D)");
    let two_page_resp = ghost_button(ui, two_page_text, two_page);
    two_page_resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, two_page, two_page_label)
    });
    if crate::theme::non_interactive_hover_text(two_page_resp, two_page_label).clicked() {
        action = Some(ToolbarAction::ToggleTwoPage);
    }

    let book_text = if show_labels {
        format!("{}  {}", icons::BOOK, tr("Libro", "Book"))
    } else {
        icons::BOOK.to_owned()
    };
    let book_label = tr("Modo libro / hojear (B)", "Book mode / flip (B)");
    let book_resp = ghost_button(ui, book_text, book_mode);
    book_resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, book_mode, book_label)
    });
    if crate::theme::non_interactive_hover_text(book_resp, book_label).clicked() {
        action = Some(ToolbarAction::ToggleBookMode);
    }
    action
}

#[derive(Clone, Copy)]
struct BookHudControls {
    current_page: usize,
    total_pages: usize,
    standalone_cover: bool,
    fit_width: bool,
    fullscreen: bool,
    include_fullscreen: bool,
    show_labels: bool,
}

fn render_book_controls(ui: &mut egui::Ui, ctrl: BookHudControls) -> Option<ToolbarAction> {
    let spread_idx =
        crate::reader::book_page_spread(ctrl.current_page, ctrl.total_pages, ctrl.standalone_cover);
    let spread_count = crate::reader::book_spread_count(ctrl.total_pages, ctrl.standalone_cover);
    let spread =
        crate::reader::book_spread_pages(spread_idx, ctrl.total_pages, ctrl.standalone_cover);
    let range_text = match (spread.left, spread.right) {
        (Some(l), Some(r)) => format!("{}–{} / {}", l + 1, r + 1, ctrl.total_pages),
        (Some(p), None) | (None, Some(p)) => format!("{} / {}", p + 1, ctrl.total_pages),
        (None, None) => format!("0 / {}", ctrl.total_pages),
    };

    let mut action = None;
    let prev_enabled = spread_idx > 0;
    let prev_label = tr("Pliego anterior (← / RePág)", "Previous spread (← / PgUp)");
    let prev_resp = ui.add_enabled(
        prev_enabled,
        egui::Button::new(
            RichText::new(icons::CARET_LEFT)
                .size(13.0)
                .color(if prev_enabled {
                    Theme::text_primary()
                } else {
                    Theme::text_muted()
                }),
        )
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(RADIUS_PILL)),
    );
    prev_resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, prev_enabled, prev_label)
    });
    if crate::theme::non_interactive_hover_text(prev_resp, prev_label).clicked() {
        action = Some(ToolbarAction::PrevPage);
    }

    ui.label(
        RichText::new(range_text)
            .size(11.5)
            .monospace()
            .color(Theme::text_primary()),
    );

    let next_enabled = spread_idx + 1 < spread_count;
    let next_label = tr("Pliego siguiente (→ / AvPág)", "Next spread (→ / PgDn)");
    let next_resp =
        ui.add_enabled(
            next_enabled,
            egui::Button::new(RichText::new(icons::CARET_RIGHT).size(13.0).color(
                if next_enabled {
                    Theme::text_primary()
                } else {
                    Theme::text_muted()
                },
            ))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .rounding(Rounding::same(RADIUS_PILL)),
        );
    next_resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, next_enabled, next_label)
    });
    if crate::theme::non_interactive_hover_text(next_resp, next_label).clicked() {
        action = Some(ToolbarAction::NextPage);
    }

    draw_toolbar_divider(ui);

    let fit_text = if ctrl.show_labels {
        format!(
            "{}  {}",
            icons::ARROWS_HORIZONTAL,
            if ctrl.fit_width {
                tr("Pliego", "Spread")
            } else {
                tr("Ancho", "Width")
            }
        )
    } else {
        icons::ARROWS_HORIZONTAL.to_owned()
    };
    let fit_tip = tr(
        "Alternar entre pliego completo y ancho para ampliar texto (F)",
        "Toggle between full spread and width fit for larger text (F)",
    );
    let fit_resp = ghost_button(ui, fit_text, ctrl.fit_width);
    fit_resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, ctrl.fit_width, fit_tip)
    });
    if crate::theme::non_interactive_hover_text(fit_resp, fit_tip).clicked() {
        action = Some(ToolbarAction::ToggleBookFit);
    }

    let cover_text = if ctrl.show_labels {
        format!("{}  {}", icons::BOOK, tr("Portada", "Cover"))
    } else {
        icons::BOOK.to_owned()
    };
    let cover_tip = tr(
        "Mostrar primera página sola (C)",
        "Show first page alone (C)",
    );
    let cover_resp = ghost_button(ui, cover_text, ctrl.standalone_cover);
    cover_resp.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Button,
            true,
            ctrl.standalone_cover,
            cover_tip,
        )
    });
    if crate::theme::non_interactive_hover_text(cover_resp, cover_tip).clicked() {
        action = Some(ToolbarAction::ToggleBookCover);
    }

    if ctrl.include_fullscreen {
        let fs_tip = tr(
            "Pantalla completa sin barras (F11)",
            "Fullscreen without bars (F11)",
        );
        let fs_resp = ghost_button(ui, icons::CORNERS_OUT, ctrl.fullscreen);
        fs_resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Button, true, ctrl.fullscreen, fs_tip)
        });
        if crate::theme::non_interactive_hover_text(fs_resp, fs_tip).clicked() {
            action = Some(ToolbarAction::ToggleFullscreen);
        }
    }

    let exit_tip = tr("Salir del modo libro (B / Esc)", "Exit book mode (B / Esc)");
    let exit_resp = ghost_button(ui, icons::X, false);
    exit_resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, exit_tip));
    if crate::theme::non_interactive_hover_text(exit_resp, exit_tip).clicked() {
        action = Some(ToolbarAction::ToggleBookMode);
    }
    action
}

fn render_book_hud(ctx: &egui::Context, state: ReaderHudState<'_>) -> Option<ToolbarAction> {
    let ReaderHudState {
        canvas_rect,
        current_page,
        total_pages,
        book_standalone_cover: standalone_cover,
        book_fit_width: fit_width,
        fullscreen,
        hud_opacity,
        ..
    } = state;

    let mut action = None;
    egui::Area::new(egui::Id::new("reader_book_hud"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -18.0))
        .constrain_to(canvas_rect)
        .show(ctx, |ui| {
            ui.set_opacity(hud_opacity.clamp(0.0, 1.0));
            let pill = hud_pill_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 0.0);
                    action = render_book_controls(
                        ui,
                        BookHudControls {
                            current_page,
                            total_pages,
                            standalone_cover,
                            fit_width,
                            fullscreen,
                            include_fullscreen: true,
                            show_labels: true,
                        },
                    );
                });
            });
            crate::theme::paint_top_highlight(ui.painter(), pill.response.rect, RADIUS_PILL);
        });

    action
}

fn hud_pill_frame() -> egui::Frame {
    let shadow_color = Theme::shadow_color(34, 135);
    egui::Frame::none()
        .fill(Theme::bg_surface())
        .stroke(Stroke::new(1.0_f32, Theme::border_card()))
        .rounding(Rounding::same(RADIUS_PILL))
        .shadow(Shadow {
            offset: Vec2::new(0.0, 6.0),
            blur: 20.0,
            spread: 0.0,
            color: shadow_color,
        })
        .inner_margin(Margin::symmetric(10.0, 4.0))
}

fn short_theme_label(theme: ReaderTheme) -> &'static str {
    match theme {
        ReaderTheme::Light => tr("Original", "Light"),
        ReaderTheme::Sepia => "Sepia",
        ReaderTheme::DarkSoft => tr("Oscuro", "Dark"),
        ReaderTheme::DarkInverted => tr("Invertido", "Inverted"),
    }
}

fn reader_themes() -> [(ReaderTheme, &'static str); 4] {
    [
        (ReaderTheme::Light, tr("Papel original", "Original paper")),
        (ReaderTheme::Sepia, tr("Sepia cálido", "Warm sepia")),
        (ReaderTheme::DarkSoft, tr("Hoja oscura", "Dark paper")),
        (
            ReaderTheme::DarkInverted,
            tr("Alto contraste", "High contrast"),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toolbar_texts(size: Vec2) -> Vec<(String, f32)> {
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), size)),
            ..egui::RawInput::default()
        };
        let mut page_input = String::from("1");
        let mut draw = |ctx: &egui::Context| {
            egui::TopBottomPanel::top("test_toolbar").show(ctx, |ui| {
                let _ = render_toolbar(
                    ui,
                    ToolbarState {
                        has_document: true,
                        has_tabs: true,
                        doc_meta: Some(ReaderDocMeta {
                            title: "CLASE 5.pdf",
                            author: Some("Autor de prueba"),
                            thumbnail: None,
                        }),
                        current_page: 0,
                        total_pages: 13,
                        current_theme: ReaderTheme::Light,
                        preserve_images: true,
                        sidebar_open: true,
                        find_open: false,
                        fullscreen: false,
                        presentation_mode: false,
                        split_open: false,
                        edit_mode: false,
                        can_go_back: true,
                        can_go_forward: false,
                        page_bookmarked: false,
                        view_rotation_deg: 0,
                    },
                );
            });
            let rect = ctx.screen_rect();
            let _ = render_reader_hud(
                ctx,
                ReaderHudState {
                    canvas_rect: rect,
                    has_document: true,
                    is_loading: false,
                    error_message: None,
                    current_page: 0,
                    total_pages: 13,
                    zoom: 1.64,
                    two_page: false,
                    book_mode: false,
                    book_standalone_cover: true,
                    book_fit_width: false,
                    fullscreen: false,
                    hud_opacity: 1.0,
                },
                &mut page_input,
            );
        };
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

    #[test]
    fn the_reader_toolbar_and_hud_fit_inside_the_window() {
        for size in [
            Vec2::new(1400.0, 900.0),
            Vec2::new(1000.0, 700.0),
            Vec2::new(640.0, 500.0),
        ] {
            let texts = toolbar_texts(size);
            for (label, right) in &texts {
                assert!(
                    *right <= size.x,
                    "«{label}» se sale de la ventana a {size:?}: {right} > {}",
                    size.x
                );
            }
            assert!(
                texts.iter().any(|(text, _)| text == "164%"),
                "falta el indicador de zoom en el HUD a {size:?}: {texts:?}"
            );
            assert!(
                texts.iter().any(|(text, _)| text == "Original"),
                "falta la etiqueta unificada 'Original' en {size:?}: {texts:?}"
            );
            assert!(
                texts.iter().any(|(text, _)| text == "/ 13"),
                "falta el total de páginas en el HUD a {size:?}: {texts:?}"
            );
        }
    }

    #[test]
    fn split_button_is_disabled_while_editing() {
        let ctx = egui::Context::default();
        crate::theme::Theme::apply(&ctx);
        let input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(1280.0, 720.0),
            )),
            ..Default::default()
        };
        let mut emitted = None;
        let mut draw = |ctx: &egui::Context| {
            egui::TopBottomPanel::top("tb_edit_split_test").show(ctx, |ui| {
                emitted = render_toolbar(
                    ui,
                    ToolbarState {
                        has_document: true,
                        has_tabs: true,
                        doc_meta: None,
                        current_page: 0,
                        total_pages: 4,
                        current_theme: ReaderTheme::Light,
                        preserve_images: true,
                        sidebar_open: false,
                        find_open: false,
                        fullscreen: false,
                        presentation_mode: false,
                        split_open: false,
                        edit_mode: true,
                        can_go_back: false,
                        can_go_forward: false,
                        page_bookmarked: false,
                        view_rotation_deg: 0,
                    },
                );
            });
        };
        let out = ctx.run(input(), &mut draw);
        let split_center = out
            .shapes
            .iter()
            .find_map(|c| match &c.shape {
                egui::Shape::Text(t) if t.galley.job.text == icons::COLUMNS => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .expect("no se encontró el botón Vista dividida");
        let click_input = |pressed| egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(1280.0, 720.0),
            )),
            events: vec![
                egui::Event::PointerMoved(split_center),
                egui::Event::PointerButton {
                    pos: split_center,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        };
        let _ = ctx.run(click_input(true), &mut draw);
        let _ = ctx.run(click_input(false), &mut draw);
        assert!(
            emitted.is_none(),
            "Vista dividida no debe disparar ToolbarAction::ToggleSplit en edit_mode"
        );
    }

    #[test]
    fn overflow_menu_exposes_export_and_print_actions() {
        let ctx = egui::Context::default();
        crate::theme::Theme::apply(&ctx);
        let input = |events| egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(1000.0, 700.0),
            )),
            events,
            ..Default::default()
        };
        let mut last_action = None;
        let mut draw = |ctx: &egui::Context| {
            egui::TopBottomPanel::top("top_toolbar_test").show(ctx, |ui| {
                if let Some(action) = reader_more_menu(ui, 0, false) {
                    last_action = Some(action);
                }
            });
        };

        let first = ctx.run(input(vec![]), &mut draw);
        let btn_center = first
            .shapes
            .iter()
            .find_map(|c| match &c.shape {
                egui::Shape::Text(t) if t.galley.job.text == icons::DOTS_THREE => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .expect("no se encontró el botón ⋯");
        let _ = ctx.run(
            input(vec![
                egui::Event::PointerMoved(btn_center),
                egui::Event::PointerButton {
                    pos: btn_center,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ]),
            &mut draw,
        );
        let _ = ctx.run(
            input(vec![egui::Event::PointerButton {
                pos: btn_center,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }]),
            &mut draw,
        );
        let out = ctx.run(input(vec![]), &mut draw);
        let labels: Vec<String> = out
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
                _ => None,
            })
            .collect();
        assert!(
            labels.iter().any(|l| l.contains("Exportar")),
            "falta Exportar en menú ⋯: {labels:?}"
        );
        assert!(
            labels.iter().any(|l| l.contains("Imprimir")),
            "falta Imprimir en menú ⋯: {labels:?}"
        );
        let export_center = out
            .shapes
            .iter()
            .find_map(|c| match &c.shape {
                egui::Shape::Text(t) if t.galley.job.text.contains("Exportar") => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .expect("no se encontró Exportar");
        let _ = ctx.run(
            input(vec![
                egui::Event::PointerMoved(export_center),
                egui::Event::PointerButton {
                    pos: export_center,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ]),
            &mut draw,
        );
        let _ = ctx.run(
            input(vec![egui::Event::PointerButton {
                pos: export_center,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }]),
            &mut draw,
        );
        assert!(
            matches!(last_action, Some(ToolbarAction::ExportPage)),
            "clic en Exportar no devolvió ToolbarAction::ExportPage"
        );
    }

    #[test]
    fn book_hud_renders_spread_label_and_cover_toggle_in_es_and_en() {
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let screen = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1000.0, 700.0));
        let run_hud = |locale: crate::i18n::Locale, current_page: usize, cover: bool| {
            crate::i18n::set_locale(locale);
            let mut page_input = "1".to_owned();
            let mut draw = |ctx: &egui::Context| {
                let _ = render_reader_hud(
                    ctx,
                    ReaderHudState {
                        canvas_rect: screen,
                        has_document: true,
                        is_loading: false,
                        error_message: None,
                        current_page,
                        total_pages: 10,
                        zoom: 1.0,
                        two_page: false,
                        book_mode: true,
                        book_standalone_cover: cover,
                        book_fit_width: false,
                        fullscreen: false,
                        hud_opacity: 1.0,
                    },
                    &mut page_input,
                );
            };
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                &mut draw,
            );
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                &mut draw,
            );
            out.shapes
                .iter()
                .filter_map(|c| match &c.shape {
                    egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };

        let es_cover = run_hud(crate::i18n::Locale::Es, 0, true);
        assert!(es_cover.iter().any(|t| t.contains("1 / 10")));
        assert!(es_cover.iter().any(|t| t.contains("Portada")));

        let en_spread = run_hud(crate::i18n::Locale::En, 1, true);
        assert!(en_spread.iter().any(|t| t.contains("2–3 / 10")));
        assert!(en_spread.iter().any(|t| t.contains("Cover")));
        crate::i18n::set_locale(crate::i18n::Locale::Es);
    }
}
