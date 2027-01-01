//! Diálogo modal unificado para guardar, restaurar y gestionar sesiones de estudio.
//!
//! La vista no lee ni escribe disco: recibe las sesiones guardadas y devuelve
//! una [`StudySessionAction`] para que la capa de aplicación la ejecute.

use egui::{Align, Color32, FontId, Layout, Margin, RichText, Rounding, Stroke, Vec2};

use crate::i18n::{is_english, tr};
use crate::icons;
use crate::scroll::smooth_scroll_show;
use crate::theme::{
    ModalConfig, ModalTone, RADIUS_CONTROL, RADIUS_SM, Theme, ghost_button, modal_body,
    modal_dialog, modal_footer, modal_primary_button, non_interactive_hover_text,
};

/// ID persistente del campo de nombre para enfocarlo al abrir en modo guardado.
pub const SESSION_NAME_INPUT_ID: &str = "study_session_name_input";

/// Resumen de solo lectura de una sesión de estudio guardada.
pub struct StudySessionItem<'a> {
    /// Identificador estable.
    pub id: &'a str,
    /// Nombre visible elegido por el usuario.
    pub name: &'a str,
    /// Fecha de última actualización (RFC 3339 o YYYY-MM-DD).
    pub updated_at: &'a str,
    /// Cantidad total de pestañas en la sesión.
    pub tab_count: usize,
    /// Cantidad de pestañas fijadas incluidas.
    pub pinned_count: usize,
}

/// Estado efímero de la ventana de sesiones de estudio.
#[derive(Clone, Debug)]
pub struct StudySessionsState {
    /// Si el diálogo modal está abierto.
    pub open: bool,
    /// Borrador para crear una nueva sesión.
    pub new_name: String,
    /// Si se conservan las pestañas fijadas actuales al restaurar una sesión.
    pub keep_pinned: bool,
    /// Sesión actualmente en modo renombrado inline (`id`).
    pub renaming_id: Option<String>,
    /// Borrador del nombre durante el renombrado.
    pub rename_draft: String,
    /// Solicita enfocar el campo de nombre en el siguiente frame.
    pub focus_name_input: bool,
}

impl Default for StudySessionsState {
    fn default() -> Self {
        Self {
            open: false,
            new_name: String::new(),
            keep_pinned: true,
            renaming_id: None,
            rename_draft: String::new(),
            focus_name_input: false,
        }
    }
}

impl StudySessionsState {
    /// Abre el diálogo listo para guardar las pestañas actuales.
    pub fn open_for_save(&mut self) {
        self.open = true;
        self.renaming_id = None;
        self.rename_draft.clear();
        self.focus_name_input = true;
    }

    /// Abre el diálogo enfocado en la gestión y restauración de sesiones.
    pub fn open_manager(&mut self) {
        self.open = true;
        self.renaming_id = None;
        self.rename_draft.clear();
        self.focus_name_input = false;
    }

    /// Cierra el diálogo limpiando estados transitorios de renombrado.
    pub fn close(&mut self) {
        self.open = false;
        self.renaming_id = None;
        self.rename_draft.clear();
        self.focus_name_input = false;
    }
}

/// Acción emitida por el diálogo de sesiones de estudio.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StudySessionAction {
    /// Guarda las pestañas actuales como nueva sesión con ese nombre.
    SaveNew(String),
    /// Restaura la sesión indicada (`keep_pinned` indica si conservar fijadas actuales).
    Restore { id: String, keep_pinned: bool },
    /// Sobrescribe una sesión existente con las pestañas actuales.
    Overwrite(String),
    /// Renombra la sesión indicada.
    Rename { id: String, name: String },
    /// Elimina la sesión indicada.
    Delete(String),
}

/// Dibuja el diálogo modal de sesiones de estudio cuando `state.open` es `true`.
#[must_use]
pub fn render_study_sessions_dialog(
    ctx: &egui::Context,
    state: &mut StudySessionsState,
    sessions: &[StudySessionItem<'_>],
    current_tab_count: usize,
) -> Option<StudySessionAction> {
    if !state.open {
        return None;
    }

    let mut action = None;
    let mut keep_open = state.open;
    let title = tr("Sesiones de estudio", "Study sessions");
    let subtitle = tr(
        "Guarda grupos de pestañas con su página exacta para retomarlos de golpe.",
        "Save tab groups with their exact pages to resume a topic at once.",
    );

    let close_requested = modal_dialog(
        ctx,
        ModalConfig {
            id: "study_sessions_modal",
            title,
            icon: icons::STACK,
            tone: ModalTone::Accent,
            width: 520.0,
        },
        |ui| {
            modal_body(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                ui.label(
                    RichText::new(subtitle)
                        .size(12.0)
                        .color(Theme::text_secondary()),
                );

                // Zona superior: guardar sesión actual.
                egui::Frame::none()
                    .fill(Theme::bg_subtle())
                    .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                    .rounding(Rounding::same(RADIUS_CONTROL))
                    .inner_margin(Margin::symmetric(12.0, 10.0))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        let heading = if is_english() {
                            format!("Save current tabs ({current_tab_count})")
                        } else {
                            format!("Guardar pestañas actuales ({current_tab_count})")
                        };
                        ui.label(Theme::semibold(heading, 12.0).color(Theme::text_primary()));

                        let can_save = current_tab_count > 0 && !state.new_name.trim().is_empty();
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let input_w = (ui.available_width() - 104.0).max(140.0);
                            let resp = ui.add_sized(
                                [input_w, 30.0],
                                egui::TextEdit::singleline(&mut state.new_name)
                                    .id(egui::Id::new(SESSION_NAME_INPUT_ID))
                                    .desired_width(input_w)
                                    .hint_text(tr(
                                        "Ej. Examen de Auditoría TI",
                                        "e.g. IT Audit Exam",
                                    ))
                                    .font(FontId::proportional(12.5))
                                    .text_color(Theme::text_primary()),
                            );
                            if state.focus_name_input {
                                resp.request_focus();
                                state.focus_name_input = false;
                            }
                            let submitted =
                                resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            if submitted && can_save {
                                action = Some(StudySessionAction::SaveNew(
                                    state.new_name.trim().to_owned(),
                                ));
                                state.new_name.clear();
                            }

                            let save_label =
                                format!("{}  {}", icons::STACK_PLUS, tr("Guardar", "Save"));
                            let clicked = ui
                                .add_enabled_ui(can_save, |ui| {
                                    modal_primary_button(ui, &save_label)
                                })
                                .inner;
                            if clicked {
                                action = Some(StudySessionAction::SaveNew(
                                    state.new_name.trim().to_owned(),
                                ));
                                state.new_name.clear();
                            }
                        });
                    });

                ui.checkbox(
                    &mut state.keep_pinned,
                    RichText::new(tr(
                        "Conservar pestañas fijadas actuales al abrir una sesión",
                        "Keep currently pinned tabs when opening a session",
                    ))
                    .size(12.0)
                    .color(Theme::text_secondary()),
                );

                crate::theme::hairline_divider(ui);

                if sessions.is_empty() {
                    ui.add_space(10.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(icons::STACK)
                                .size(22.0)
                                .color(Theme::text_muted()),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(tr(
                                "Aún no tienes sesiones guardadas",
                                "No saved sessions yet",
                            ))
                            .size(12.5)
                            .color(Theme::text_secondary()),
                        );
                    });
                    ui.add_space(10.0);
                } else {
                    let max_h = 260.0_f32;
                    smooth_scroll_show(
                        ui,
                        "study_sessions_list_scroll",
                        egui::ScrollArea::vertical()
                            .max_height(max_h)
                            .auto_shrink([false, true]),
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 6.0;
                            for session in sessions {
                                if let Some(next) =
                                    render_session_row(ui, state, session, current_tab_count > 0)
                                {
                                    action = Some(next);
                                }
                            }
                        },
                    );
                }
            });

            modal_footer(
                ui,
                |_ui| {},
                |ui| {
                    if ghost_button(ui, tr("Cerrar", "Close"), false).clicked() {
                        keep_open = false;
                    }
                },
            );
        },
    );

    if close_requested || !keep_open {
        state.close();
    }
    action
}

fn render_session_row(
    ui: &mut egui::Ui,
    state: &mut StudySessionsState,
    session: &StudySessionItem<'_>,
    can_overwrite: bool,
) -> Option<StudySessionAction> {
    let mut action = None;
    let is_renaming = state.renaming_id.as_deref() == Some(session.id);

    egui::Frame::none()
        .fill(Theme::bg_card())
        .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
        .rounding(Rounding::same(RADIUS_CONTROL))
        .inner_margin(Margin::symmetric(12.0, 9.0))
        .show(ui, |ui| {
            if is_renaming {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let w = (ui.available_width() - 128.0).max(120.0);
                    let edit = ui.add_sized(
                        [w, 28.0],
                        egui::TextEdit::singleline(&mut state.rename_draft)
                            .font(FontId::proportional(12.5))
                            .text_color(Theme::text_primary()),
                    );
                    let valid = !state.rename_draft.trim().is_empty();
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (enter
                        || ui
                            .add_enabled(
                                valid,
                                egui::Button::new(tr("OK", "OK")).min_size(Vec2::new(40.0, 26.0)),
                            )
                            .clicked())
                        && valid
                    {
                        action = Some(StudySessionAction::Rename {
                            id: session.id.to_owned(),
                            name: state.rename_draft.trim().to_owned(),
                        });
                        state.renaming_id = None;
                        state.rename_draft.clear();
                    }
                    if ghost_button(ui, tr("Cancelar", "Cancel"), false).clicked() {
                        state.renaming_id = None;
                        state.rename_draft.clear();
                    }
                });
                return;
            }

            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;

                    let del_tip = tr("Eliminar sesión", "Delete session");
                    let del_btn =
                        icon_action_button(ui, icons::TRASH, true, del_tip, Theme::danger());
                    if del_btn.clicked() {
                        action = Some(StudySessionAction::Delete(session.id.to_owned()));
                    }

                    let rename_tip = tr("Renombrar sesión", "Rename session");
                    if icon_action_button(
                        ui,
                        icons::PENCIL_SIMPLE,
                        true,
                        rename_tip,
                        Theme::text_secondary(),
                    )
                    .clicked()
                    {
                        state.renaming_id = Some(session.id.to_owned());
                        state.rename_draft = session.name.to_owned();
                    }

                    let upd_tip = tr(
                        "Actualizar con las pestañas abiertas actuales",
                        "Update with currently open tabs",
                    );
                    if icon_action_button(
                        ui,
                        icons::ARROWS_CLOCKWISE,
                        can_overwrite,
                        upd_tip,
                        Theme::text_secondary(),
                    )
                    .clicked()
                    {
                        action = Some(StudySessionAction::Overwrite(session.id.to_owned()));
                    }

                    let open_btn = egui::Button::new(
                        RichText::new(tr("Abrir", "Open"))
                            .size(11.5)
                            .color(Theme::text_primary()),
                    )
                    .fill(Theme::bg_hover())
                    .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                    .rounding(Rounding::same(RADIUS_SM))
                    .min_size(Vec2::new(56.0, 26.0));
                    if ui
                        .add(open_btn)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        action = Some(StudySessionAction::Restore {
                            id: session.id.to_owned(),
                            keep_pinned: state.keep_pinned,
                        });
                    }

                    let text_w = (ui.available_width() - 8.0).max(80.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(text_w, 34.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.add(
                                egui::Label::new(
                                    Theme::semibold(session.name, 12.5)
                                        .color(Theme::text_primary()),
                                )
                                .truncate(),
                            );
                            let meta = format_session_meta(session);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(meta).size(10.5).color(Theme::text_muted()),
                                )
                                .truncate(),
                            );
                        },
                    );
                });
            });
        });

    action
}

fn icon_action_button(
    ui: &mut egui::Ui,
    icon: &str,
    enabled: bool,
    tip: &str,
    color: Color32,
) -> egui::Response {
    let fg = if enabled {
        color
    } else {
        Theme::text_muted().gamma_multiply(0.45)
    };
    let resp = ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(icon).size(12.5).color(fg))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .rounding(Rounding::same(RADIUS_SM))
            .min_size(Vec2::new(26.0, 26.0)),
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, tip));
    non_interactive_hover_text(resp, tip)
}

fn format_session_meta(session: &StudySessionItem<'_>) -> String {
    let tabs_label = if is_english() {
        if session.tab_count == 1 {
            "1 tab".to_owned()
        } else {
            format!("{} tabs", session.tab_count)
        }
    } else if session.tab_count == 1 {
        "1 pestaña".to_owned()
    } else {
        format!("{} pestañas", session.tab_count)
    };
    let day = session.updated_at.get(..10).unwrap_or(session.updated_at);
    if session.pinned_count > 0 {
        let pin_label = if is_english() {
            format!("{} pinned", session.pinned_count)
        } else {
            format!("{} fij.", session.pinned_count)
        };
        if day.is_empty() {
            format!("{tabs_label} · {pin_label}")
        } else {
            format!("{tabs_label} · {pin_label} · {day}")
        }
    } else if day.is_empty() {
        tabs_label
    } else {
        format!("{tabs_label} · {day}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_sessions() -> Vec<StudySessionItem<'static>> {
        vec![StudySessionItem {
            id: "s1",
            name: "Examen Auditoría TI",
            updated_at: "2026-12-31T19:00:00Z",
            tab_count: 4,
            pinned_count: 1,
        }]
    }

    #[test]
    fn study_sessions_dialog_renders_in_es_and_en() {
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let sessions = sample_sessions();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1024.0, 720.0));

        let render_texts = |locale: crate::i18n::Locale| -> Vec<String> {
            crate::i18n::set_locale(locale);
            let mut state = StudySessionsState::default();
            state.open_manager();
            let mut shapes = Vec::new();
            for _ in 0..2 {
                let out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ctx| {
                        let _ = render_study_sessions_dialog(ctx, &mut state, &sessions, 3);
                    },
                );
                shapes = out.shapes;
            }
            shapes
                .into_iter()
                .filter_map(|c| match c.shape {
                    egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
                    _ => None,
                })
                .collect()
        };

        let es = render_texts(crate::i18n::Locale::Es);
        assert!(es.iter().any(|t| t.contains("Sesiones de estudio")));
        assert!(es.iter().any(|t| t.contains("Examen Auditoría TI")));
        assert!(es.iter().any(|t| t.contains("4 pestañas")));
        assert!(es.iter().any(|t| t.contains("Abrir")));

        let en = render_texts(crate::i18n::Locale::En);
        assert!(en.iter().any(|t| t.contains("Study sessions")));
        assert!(en.iter().any(|t| t.contains("4 tabs")));
        assert!(en.iter().any(|t| t.contains("Open")));
        crate::i18n::set_locale(crate::i18n::Locale::Es);
    }
}
