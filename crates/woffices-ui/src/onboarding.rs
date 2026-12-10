//! Primera ejecución: elegir carpetas, indexar y entrar.
//!
//! El recorrido no simula progreso: mientras el hilo de importación trabaja se
//! muestra un indicador indeterminado y el anfitrión cambia a «Listo» cuando el
//! catálogo ya tiene las referencias. Las cifras de la última pantalla salen de
//! la biblioteca real, no de una demostración.

use egui::{Align, Align2, Color32, FontId, Layout, Rect, RichText, Rounding, Sense, Stroke, Vec2};

use crate::library::{format_bytes, paint_cover_facsimile, tint_for};
use crate::theme::Theme;

/// Carpeta candidata que el anfitrión propone al usuario.
#[derive(Clone, Debug)]
pub struct OnboardingFolder {
    pub label: String,
    pub path: String,
    pub selected: bool,
}

/// Paso visible del recorrido.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum OnboardingStep {
    /// Elegir carpetas.
    #[default]
    Folders,
    /// Importación en curso.
    Indexing,
    /// Resumen de lo indexado.
    Ready,
}

/// Cifras reales del catálogo al terminar.
#[derive(Clone, Copy, Debug, Default)]
pub struct OnboardingStats {
    pub documents: usize,
    pub pages: u64,
    pub bytes: u64,
}

/// Estado efímero del recorrido; las raíces se persisten en `config.toml`.
#[derive(Clone, Debug, Default)]
pub struct OnboardingState {
    pub step: OnboardingStep,
    pub folders: Vec<OnboardingFolder>,
    pub scanning: bool,
    pub error: Option<String>,
    pub stats: OnboardingStats,
}

/// Acción que el recorrido delega al anfitrión.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OnboardingAction {
    /// Marca o desmarca la carpeta en esa posición.
    Toggle(usize),
    /// Abre el selector del sistema para añadir otra carpeta.
    AddFolder,
    /// Inicia la importación de las carpetas marcadas.
    Scan,
    /// Deja el recorrido y vuelve a la biblioteca; no cancela el trabajo.
    Skip,
    /// Entra en la biblioteca desde el resumen.
    Enter,
    /// Vuelve al primer paso con las carpetas ya elegidas.
    Restart,
}

/// Dibuja el recorrido y devuelve la acción elegida.
pub fn render_onboarding(
    ctx: &egui::Context,
    state: &mut OnboardingState,
) -> Option<OnboardingAction> {
    let mut action = None;

    // `vistas.md`: dos columnas hasta 860 px; por debajo, apilado con scroll.
    let screen = ctx.screen_rect();
    let card_width = (screen.width() - 48.0).clamp(320.0, 980.0);
    let max_height = (screen.height() - 96.0).max(320.0);
    let wide = card_width >= 860.0;
    let aside_width = if wide { 318.0 } else { card_width - 57.0 };
    let main_width = if wide { 545.0 } else { card_width - 61.0 };

    egui::CentralPanel::default()
        .frame(egui::Frame::none().fill(Theme::BG_CANVAS))
        .show(ctx, |_ui| {});

    egui::Area::new(egui::Id::new("onboarding_card"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            egui::Frame::none()
                .fill(Theme::BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, Theme::BORDER_CARD))
                .rounding(Rounding::same(12.0))
                .inner_margin(egui::Margin::same(0.0))
                .show(ui, |ui| {
                    ui.set_width(card_width);
                    ui.set_max_height(max_height);
                    ui.set_min_height(if wide { 580.0_f32.min(max_height) } else { 0.0 });
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, true])
                        .max_height(max_height)
                        .show(ui, |ui| {
                            if wide {
                                ui.horizontal(|ui| {
                                    aside(ui, aside_width, true);
                                    ui.separator();
                                    main(ui, state, &mut action, main_width, true);
                                });
                            } else {
                                ui.vertical(|ui| {
                                    aside(ui, aside_width, false);
                                    ui.add_space(1.0);
                                    ui.separator();
                                    main(ui, state, &mut action, main_width, false);
                                });
                            }
                        });
                });
        });

    // «Saltar introducción» vive fuera de la tarjeta, como en el prototipo.
    egui::Area::new(egui::Id::new("onboarding_skip"))
        .order(egui::Order::Foreground)
        .anchor(Align2::RIGHT_TOP, Vec2::new(-24.0, 20.0))
        .show(ctx, |ui| {
            if ui
                .add(
                    egui::Button::new(
                        RichText::new("Saltar introducción")
                            .size(11.0)
                            .color(Theme::TEXT_MUTED),
                    )
                    .frame(false),
                )
                .clicked()
            {
                action = Some(OnboardingAction::Skip);
            }
        });

    action
}

fn aside(ui: &mut egui::Ui, width: f32, wide: bool) {
    egui::Frame::none()
        .fill(Theme::BG_CARD)
        .inner_margin(egui::Margin::symmetric(28.0, 26.0))
        .show(ui, |ui| {
            // El marco hereda el flujo horizontal de la tarjeta; el contenido de
            // la columna debe ser vertical o los textos se parten letra a letra.
            ui.vertical(|ui| {
                ui.set_width(width);
                ui.set_min_height(if wide { 528.0 } else { 0.0 });
                ui.horizontal(|ui| {
                    if let Some(logo) = crate::logo::logo_texture(ui.ctx()) {
                        ui.add(egui::Image::new(&logo).fit_to_exact_size(Vec2::splat(42.0)));
                        ui.add_space(3.0);
                    }
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Woffices")
                                .size(20.0)
                                .strong()
                                .color(Theme::TEXT_PRIMARY),
                        );
                        ui.label(
                            RichText::new("Documentos")
                                .size(10.0)
                                .strong()
                                .color(Theme::TEXT_MUTED),
                        );
                    });
                });

                ui.add_space(24.0);
                ui.add(
                    egui::Label::new(
                        Theme::display("Tu biblioteca documental, en calma.", 26.0)
                            .strong()
                            .color(Theme::TEXT_PRIMARY),
                    )
                    .wrap(),
                );
                ui.add_space(10.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "Encuentra un PDF por su título o su autor. Sin cuenta, sin nube y \
                         sin suscripción.",
                        )
                        .size(12.0)
                        .color(Theme::TEXT_SECONDARY),
                    )
                    .wrap(),
                );

                ui.add_space(22.0);
                feature(
                    ui,
                    "Búsqueda local",
                    "El catálogo vive en tu disco; nada sale del equipo.",
                );
                feature(
                    ui,
                    "Lector continuo",
                    "Páginas reales, temas de hoja y zoom sin saltos.",
                );
                feature(
                    ui,
                    "Privado por diseño",
                    "Sin telemetría. Tus archivos no se mueven ni se copian.",
                );

                if width >= 270.0 {
                    ui.add_space(20.0);
                    covers(ui);
                }
            });
        });
}

fn feature(ui: &mut egui::Ui, title: &str, body: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
        ui.painter()
            .rect_filled(rect, Rounding::same(3.0), Theme::ACCENT_SUBTLE);
        ui.painter().rect_stroke(
            rect,
            Rounding::same(3.0),
            Stroke::new(1.0_f32, Theme::ACCENT),
        );
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(title)
                    .size(11.5)
                    .strong()
                    .color(Theme::TEXT_PRIMARY),
            );
            ui.add(
                egui::Label::new(RichText::new(body).size(10.5).color(Theme::TEXT_SECONDARY))
                    .wrap(),
            );
        });
    });
    ui.add_space(10.0);
}

fn covers(ui: &mut egui::Ui) {
    let width = 86.0;
    let height = width * 1.3;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width * 3.0, height), Sense::hover());
    for (index, id) in ["onboarding-1", "onboarding-2", "onboarding-3"]
        .into_iter()
        .enumerate()
    {
        let offset = Vec2::new(index as f32 * (width - 12.0), 0.0);
        let cover = Rect::from_min_size(rect.min + offset, Vec2::new(width, height));
        let tint = tint_for(id);
        let painter = ui.painter();
        painter.rect_filled(cover, Rounding::same(3.0), tint.paper);
        painter.rect_filled(
            Rect::from_min_size(cover.min, Vec2::new(5.0, cover.height())),
            Rounding::ZERO,
            tint.spine,
        );
        paint_cover_facsimile(painter, cover, tint.spine);
    }
}

fn main(
    ui: &mut egui::Ui,
    state: &mut OnboardingState,
    action: &mut Option<OnboardingAction>,
    width: f32,
    wide: bool,
) {
    egui::Frame::none()
        .inner_margin(egui::Margin::symmetric(30.0, 24.0))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width(width);
                ui.set_min_height(if wide { 532.0 } else { 0.0 });
                step_dots(ui, state.step);
                ui.add_space(22.0);

                match state.step {
                    OnboardingStep::Folders => folders_step(ui, state, action),
                    OnboardingStep::Indexing => indexing_step(ui, state, action),
                    OnboardingStep::Ready => ready_step(ui, state, action),
                }
            });
        });
}

fn step_dots(ui: &mut egui::Ui, step: OnboardingStep) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        for (index, label) in ["Carpetas", "Indexación", "Listo"].into_iter().enumerate() {
            if index > 0 {
                ui.add_space(3.0);
                ui.label(RichText::new("—").size(10.0).color(Theme::BORDER_STRONG));
                ui.add_space(3.0);
            }
            let current = step as usize;
            let done = index < current;
            let active = index == current;
            let (color, text) = if active {
                (Theme::ACCENT, Theme::TEXT_PRIMARY)
            } else if done {
                (Theme::SUCCESS, Theme::TEXT_SECONDARY)
            } else {
                (Theme::BORDER_STRONG, Theme::TEXT_MUTED)
            };
            let (dot, _) = ui.allocate_exact_size(Vec2::splat(9.0), Sense::hover());
            let center = dot.center();
            if done {
                ui.painter().circle_filled(center, 3.5, color);
                ui.painter().circle_filled(center, 1.5, Theme::BG_SURFACE);
            } else if active {
                ui.painter().circle_filled(center, 3.5, color);
            } else {
                ui.painter()
                    .circle_stroke(center, 3.0, Stroke::new(1.0_f32, color));
            }
            ui.label(
                RichText::new(format!("{} {}", index + 1, label))
                    .size(11.0)
                    .strong()
                    .color(text),
            );
        }
    });
}

fn folders_step(
    ui: &mut egui::Ui,
    state: &mut OnboardingState,
    action: &mut Option<OnboardingAction>,
) {
    ui.label(
        Theme::display("¿Dónde están tus documentos?", 24.0)
            .strong()
            .color(Theme::TEXT_PRIMARY),
    );
    ui.add_space(8.0);
    ui.add(
        egui::Label::new(
            RichText::new(
                "Woffices indexa los PDF que ya tienes, sin moverlos ni copiarlos. Elige las \
                 carpetas que quieres vigilar; puedes cambiarlas cuando quieras.",
            )
            .size(12.0)
            .color(Theme::TEXT_SECONDARY),
        )
        .wrap(),
    );

    if let Some(error) = state.error.as_deref() {
        ui.add_space(8.0);
        ui.colored_label(Theme::DANGER, error);
    }

    ui.add_space(16.0);
    egui::ScrollArea::vertical()
        .max_height(282.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if state.folders.is_empty() {
                ui.add_space(18.0);
                ui.label(
                    RichText::new("Todavía no hay carpetas. Añade una para empezar.")
                        .size(11.5)
                        .color(Theme::TEXT_MUTED),
                );
                ui.add_space(18.0);
            }
            for (index, folder) in state.folders.iter().enumerate() {
                if folder_row(ui, folder).clicked() {
                    *action = Some(OnboardingAction::Toggle(index));
                }
                ui.add_space(6.0);
            }
            let add = egui::Button::new(
                RichText::new("+  Añadir otra carpeta…")
                    .size(11.5)
                    .color(Theme::TEXT_SECONDARY),
            )
            .fill(Theme::BG_CARD)
            .stroke(Stroke::new(1.0_f32, Theme::BORDER_SUBTLE))
            .rounding(Rounding::same(7.0));
            if ui.add_sized([ui.available_width(), 36.0], add).clicked() {
                *action = Some(OnboardingAction::AddFolder);
            }
        });

    ui.add_space(12.0);
    let selected = state
        .folders
        .iter()
        .filter(|folder| folder.selected)
        .count();
    ui.label(
        RichText::new(format!(
            "{selected} {} seleccionada{} · los recuentos aparecerán al indexar",
            if selected == 1 { "carpeta" } else { "carpetas" },
            if selected == 1 { "" } else { "s" }
        ))
        .size(10.5)
        .color(Theme::TEXT_MUTED),
    );
    ui.add_space(4.0);
    ui.add(
        egui::Label::new(
            RichText::new(
                "Todo el análisis ocurre en tu equipo. No hay cuenta, no hay nube y no se \
                 envía ningún dato.",
            )
            .size(10.5)
            .color(Theme::TEXT_MUTED),
        )
        .wrap(),
    );

    ui.add_space(16.0);
    ui.horizontal(|ui| {
        if ui
            .add(
                egui::Button::new(
                    RichText::new("Configurar más tarde")
                        .size(11.5)
                        .color(Theme::TEXT_PRIMARY),
                )
                .fill(Theme::BG_CARD)
                .stroke(Stroke::new(1.0_f32, Theme::BORDER_SUBTLE))
                .rounding(Rounding::same(6.0)),
            )
            .clicked()
        {
            *action = Some(OnboardingAction::Skip);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let enabled = selected > 0;
            let scan = egui::Button::new(
                RichText::new(if enabled {
                    "Escanear carpetas"
                } else {
                    "Elige una carpeta"
                })
                .size(12.0)
                .strong()
                .color(Color32::WHITE),
            )
            .fill(if enabled {
                Theme::ACCENT_FILL
            } else {
                Theme::BG_SUBTLE
            })
            .rounding(Rounding::same(6.0));
            if ui.add_enabled(enabled, scan).clicked() {
                *action = Some(OnboardingAction::Scan);
            }
        });
    });
}

fn folder_row(ui: &mut egui::Ui, folder: &OnboardingFolder) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 52.0), Sense::click());
    if !ui.is_rect_visible(rect) {
        return response;
    }

    let painter = ui.painter();
    painter.rect_filled(
        rect,
        Rounding::same(7.0),
        if folder.selected {
            Theme::ACCENT_SUBTLE
        } else if response.hovered() {
            Theme::BG_HOVER
        } else {
            Theme::BG_CARD
        },
    );
    painter.rect_stroke(
        rect,
        Rounding::same(7.0),
        Stroke::new(
            1.0_f32,
            if folder.selected {
                Theme::ACCENT
            } else {
                Theme::BORDER_SUBTLE
            },
        ),
    );

    let check = Rect::from_min_size(rect.min + Vec2::new(12.0, 17.0), Vec2::splat(18.0));
    painter.rect_filled(
        check,
        Rounding::same(4.0),
        if folder.selected {
            Theme::ACCENT_FILL
        } else {
            Theme::BG_SURFACE
        },
    );
    painter.rect_stroke(
        check,
        Rounding::same(4.0),
        Stroke::new(
            1.0_f32,
            if folder.selected {
                Theme::ACCENT
            } else {
                Theme::BORDER_STRONG
            },
        ),
    );
    if folder.selected {
        painter.text(
            check.center(),
            Align2::CENTER_CENTER,
            "✓",
            FontId::proportional(11.0),
            Color32::WHITE,
        );
    }

    painter.text(
        egui::pos2(rect.left() + 42.0, rect.top() + 19.0),
        Align2::LEFT_CENTER,
        &folder.label,
        FontId::proportional(12.0),
        Theme::TEXT_PRIMARY,
    );
    painter.text(
        egui::pos2(rect.left() + 42.0, rect.top() + 36.0),
        Align2::LEFT_CENTER,
        &folder.path,
        FontId::monospace(9.5),
        Theme::TEXT_MUTED,
    );

    response
}

fn indexing_step(
    ui: &mut egui::Ui,
    state: &OnboardingState,
    action: &mut Option<OnboardingAction>,
) {
    ui.label(
        Theme::display("Preparando la biblioteca", 24.0)
            .strong()
            .color(Theme::TEXT_PRIMARY),
    );
    ui.add_space(8.0);
    ui.add(
        egui::Label::new(
            RichText::new(
                "Estamos leyendo los metadatos de cada PDF y anotando su ruta. Puedes seguir \
                 usando el equipo: la indexación continúa en segundo plano.",
            )
            .size(12.0)
            .color(Theme::TEXT_SECONDARY),
        )
        .wrap(),
    );

    ui.add_space(36.0);
    ui.vertical_centered(|ui| {
        ui.add(egui::Spinner::new().size(30.0));
        ui.add_space(12.0);
        ui.label(
            RichText::new("Indexando en segundo plano…")
                .size(13.0)
                .strong()
                .color(Theme::TEXT_PRIMARY),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(
                "El progreso exacto aparecerá en la barra de estado cuando termine la pasada.",
            )
            .size(10.5)
            .color(Theme::TEXT_MUTED),
        );
    });

    if let Some(error) = state.error.as_deref() {
        ui.add_space(20.0);
        ui.colored_label(Theme::DANGER, error);
    }

    ui.add_space(40.0);
    ui.horizontal(|ui| {
        if ui
            .add(
                egui::Button::new(
                    RichText::new("Seguir en segundo plano")
                        .size(11.5)
                        .color(Theme::TEXT_PRIMARY),
                )
                .fill(Theme::BG_CARD)
                .stroke(Stroke::new(1.0_f32, Theme::BORDER_SUBTLE))
                .rounding(Rounding::same(6.0)),
            )
            .clicked()
        {
            *action = Some(OnboardingAction::Skip);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new("No cierres la aplicación durante la primera pasada.")
                    .size(10.0)
                    .color(Theme::TEXT_MUTED),
            );
        });
    });
}

fn ready_step(ui: &mut egui::Ui, state: &OnboardingState, action: &mut Option<OnboardingAction>) {
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(52.0), Sense::hover());
        ui.painter()
            .circle_filled(rect.center(), 26.0, Theme::BG_CARD);
        ui.painter()
            .circle_stroke(rect.center(), 26.0, Stroke::new(1.0_f32, Theme::SUCCESS));
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            "✓",
            FontId::proportional(24.0),
            Theme::SUCCESS,
        );
    });
    ui.add_space(14.0);
    ui.vertical_centered(|ui| {
        ui.label(
            Theme::display("Tu biblioteca está lista", 24.0)
                .strong()
                .color(Theme::TEXT_PRIMARY),
        );
        ui.add_space(6.0);
        ui.add(
            egui::Label::new(
                RichText::new(format!(
                    "El catálogo ya contiene {} documentos y {} páginas. Puedes abrir un PDF y \
                     seguir donde lo dejaste.",
                    state.stats.documents, state.stats.pages
                ))
                .size(12.0)
                .color(Theme::TEXT_SECONDARY),
            )
            .wrap(),
        );
    });

    ui.add_space(22.0);
    ui.horizontal(|ui| {
        let column = (ui.available_width() - 16.0) / 3.0;
        stat(ui, column, &state.stats.documents.to_string(), "documentos");
        ui.add_space(8.0);
        stat(ui, column, &state.stats.pages.to_string(), "páginas");
        ui.add_space(8.0);
        stat(
            ui,
            column,
            &format_bytes(state.stats.bytes),
            "referenciados, no copiados",
        );
    });

    ui.add_space(18.0);
    ui.add(
        egui::Label::new(
            RichText::new(
                "Los documentos se referencian en su ruta original. Si mueves un archivo, la \
                 reconciliación lo vuelve a enlazar cuando lo encuentra.",
            )
            .size(10.5)
            .color(Theme::TEXT_MUTED),
        )
        .wrap(),
    );

    ui.add_space(26.0);
    ui.horizontal(|ui| {
        if ui
            .add(
                egui::Button::new(
                    RichText::new("Repetir recorrido")
                        .size(11.5)
                        .color(Theme::TEXT_PRIMARY),
                )
                .fill(Theme::BG_CARD)
                .stroke(Stroke::new(1.0_f32, Theme::BORDER_SUBTLE))
                .rounding(Rounding::same(6.0)),
            )
            .clicked()
        {
            *action = Some(OnboardingAction::Restart);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let enter = egui::Button::new(
                RichText::new("Abrir la biblioteca")
                    .size(12.0)
                    .strong()
                    .color(Color32::WHITE),
            )
            .fill(Theme::ACCENT_FILL)
            .rounding(Rounding::same(6.0));
            if ui.add(enter).clicked() {
                *action = Some(OnboardingAction::Enter);
            }
        });
    });
}

fn stat(ui: &mut egui::Ui, width: f32, value: &str, label: &str) {
    egui::Frame::none()
        .fill(Theme::BG_CARD)
        .stroke(Stroke::new(1.0_f32, Theme::BORDER_SUBTLE))
        .rounding(Rounding::same(7.0))
        .inner_margin(egui::Margin::symmetric(12.0, 10.0))
        .show(ui, |ui| {
            ui.set_width(width.min(170.0));
            ui.vertical(|ui| {
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(value)
                            .size(18.0)
                            .strong()
                            .color(Theme::TEXT_PRIMARY),
                    );
                    ui.add(
                        egui::Label::new(RichText::new(label).size(10.0).color(Theme::TEXT_MUTED))
                            .wrap(),
                    );
                });
            });
        });
}
