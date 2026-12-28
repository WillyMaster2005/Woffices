//! Primera ejecución: elegir carpetas, indexar y entrar.
//!
//! El recorrido no simula progreso: mientras el hilo de importación trabaja se
//! muestra un indicador indeterminado y el anfitrión cambia a «Listo» cuando el
//! catálogo ya tiene las referencias. Las cifras de la última pantalla salen de
//! la biblioteca real, no de una demostración.

use egui::{Align, Align2, Color32, FontId, Layout, Rect, RichText, Rounding, Sense, Stroke, Vec2};

use crate::i18n::tr;
use crate::icons;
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
        .frame(egui::Frame::none().fill(Theme::bg_canvas()))
        .show(ctx, |_ui| {});

    egui::Area::new(egui::Id::new("onboarding_card"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            let shadow_color = Theme::shadow_color(34, 135);
            let frame = egui::Frame::none()
                .fill(Theme::bg_surface())
                .stroke(Stroke::new(1.0_f32, Theme::border_card()))
                .rounding(Rounding::same(crate::theme::RADIUS_PANEL))
                .shadow(egui::Shadow {
                    offset: egui::vec2(0.0, 10.0),
                    blur: 28.0,
                    spread: 0.0,
                    color: shadow_color,
                })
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
                                    let (sep, _) = ui.allocate_exact_size(
                                        Vec2::new(1.0, 580.0_f32.min(max_height)),
                                        Sense::hover(),
                                    );
                                    ui.painter().vline(
                                        sep.center().x,
                                        sep.y_range(),
                                        Stroke::new(1.0_f32, Theme::border_subtle()),
                                    );
                                    main(ui, state, &mut action, main_width, true);
                                });
                            } else {
                                ui.vertical(|ui| {
                                    aside(ui, aside_width, false);
                                    crate::theme::hairline_divider_spaced(ui, 0.0);
                                    main(ui, state, &mut action, main_width, false);
                                });
                            }
                        });
                });
            crate::theme::paint_top_highlight(
                ui.painter(),
                frame.response.rect,
                crate::theme::RADIUS_PANEL,
            );
        });

    // «Saltar introducción» vive fuera de la tarjeta, como en el prototipo.
    egui::Area::new(egui::Id::new("onboarding_skip"))
        .order(egui::Order::Foreground)
        .anchor(Align2::RIGHT_TOP, Vec2::new(-24.0, 20.0))
        .show(ctx, |ui| {
            if ui
                .add(
                    egui::Button::new(
                        RichText::new(format!(
                            "{}  {}",
                            icons::X,
                            tr("Saltar introducción", "Skip introduction")
                        ))
                        .size(11.0)
                        .color(Theme::text_muted()),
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
        .fill(Theme::bg_card())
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
                            Theme::display("Woffices", 20.0)
                                .strong()
                                .color(Theme::text_primary()),
                        );
                        ui.label(
                            RichText::new(tr("Documentos", "Documents"))
                                .size(10.0)
                                .strong()
                                .color(Theme::text_muted()),
                        );
                    });
                });

                ui.add_space(24.0);
                ui.add(
                    egui::Label::new(
                        Theme::display(
                            tr(
                                "Tu biblioteca documental, en calma.",
                                "Your document library, calmly organized.",
                            ),
                            26.0,
                        )
                            .strong()
                            .color(Theme::text_primary()),
                    )
                    .wrap(),
                );
                ui.add_space(10.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(tr(
                            "Encuentra un PDF por su título o su autor. Sin cuenta, sin nube y sin suscripción.",
                            "Find any PDF by title, author, or content. No account, no cloud, no subscription.",
                        ))
                        .size(12.0)
                        .color(Theme::text_secondary()),
                    )
                    .wrap(),
                );

                ui.add_space(22.0);
                feature(
                    ui,
                    tr("Búsqueda local", "Local search"),
                    tr(
                        "El catálogo vive en tu disco; nada sale del equipo.",
                        "Your catalog stays on disk; nothing leaves your device.",
                    ),
                );
                feature(
                    ui,
                    tr("Lector continuo", "Continuous reader"),
                    tr(
                        "Páginas reales, temas de hoja y zoom sin saltos.",
                        "Crisp pages, paper themes, and smooth zooming.",
                    ),
                );
                feature(
                    ui,
                    tr("Privado por diseño", "Private by design"),
                    tr(
                        "Sin telemetría. Tus archivos no se mueven ni se copian.",
                        "No telemetry. Your files are never moved or copied.",
                    ),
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
        ui.painter().rect_filled(
            rect,
            Rounding::same(crate::theme::RADIUS_SM),
            Theme::accent_subtle(),
        );
        ui.painter().rect_stroke(
            rect,
            Rounding::same(crate::theme::RADIUS_SM),
            Stroke::new(1.0_f32, Theme::accent()),
        );
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(title)
                    .size(11.5)
                    .strong()
                    .color(Theme::text_primary()),
            );
            ui.add(
                egui::Label::new(
                    RichText::new(body)
                        .size(10.5)
                        .color(Theme::text_secondary()),
                )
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
        painter.rect_filled(cover, Rounding::same(crate::theme::RADIUS_SM), tint.paper);
        painter.rect_filled(
            Rect::from_min_size(cover.min, Vec2::new(5.0, cover.height())),
            Rounding {
                nw: crate::theme::RADIUS_SM,
                sw: crate::theme::RADIUS_SM,
                ne: 0.0,
                se: 0.0,
            },
            tint.spine,
        );
        paint_cover_facsimile(painter, cover, tint.spine, id);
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
                ui.label(RichText::new("—").size(10.0).color(Theme::border_strong()));
                ui.add_space(3.0);
            }
            let current = step as usize;
            let done = index < current;
            let active = index == current;
            let (color, text) = if active {
                (Theme::accent(), Theme::text_primary())
            } else if done {
                (Theme::success(), Theme::text_secondary())
            } else {
                (Theme::border_strong(), Theme::text_muted())
            };
            let (dot, _) = ui.allocate_exact_size(Vec2::splat(9.0), Sense::hover());
            let center = dot.center();
            if done {
                ui.painter().circle_filled(center, 3.5, color);
                ui.painter().circle_filled(center, 1.5, Theme::bg_surface());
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
        Theme::display(
            tr("¿Dónde están tus documentos?", "Where are your documents?"),
            24.0,
        )
        .strong()
        .color(Theme::text_primary()),
    );
    ui.add_space(8.0);
    ui.add(
        egui::Label::new(
            RichText::new(tr(
                "Woffices indexa los PDF que ya tienes, sin moverlos ni copiarlos. Elige las carpetas que quieres vigilar; puedes cambiarlas cuando quieras.",
                "Woffices indexes the PDFs you already have without moving or copying them. Pick the folders to watch; you can change them anytime.",
            ))
            .size(12.0)
            .color(Theme::text_secondary()),
        )
        .wrap(),
    );

    if let Some(error) = state.error.as_deref() {
        ui.add_space(8.0);
        ui.colored_label(Theme::danger(), error);
    }

    ui.add_space(16.0);
    egui::ScrollArea::vertical()
        .max_height(282.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if state.folders.is_empty() {
                ui.add_space(18.0);
                ui.label(
                    RichText::new(tr(
                        "Todavía no hay carpetas. Añade una para empezar.",
                        "No folders yet. Add one to get started.",
                    ))
                    .size(11.5)
                    .color(Theme::text_muted()),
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
                RichText::new(format!(
                    "{}  {}",
                    icons::FOLDER_PLUS,
                    tr("Añadir otra carpeta…", "Add another folder…")
                ))
                .size(11.5)
                .color(Theme::text_secondary()),
            )
            .fill(Theme::bg_card())
            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
            .rounding(Rounding::same(crate::theme::RADIUS_CARD));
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
        RichText::new(if crate::i18n::is_english() {
            format!(
                "{selected} folder{} selected · counts will appear after indexing",
                if selected == 1 { "" } else { "s" }
            )
        } else {
            format!(
                "{selected} {} seleccionada{} · los recuentos aparecerán al indexar",
                if selected == 1 { "carpeta" } else { "carpetas" },
                if selected == 1 { "" } else { "s" }
            )
        })
        .size(10.5)
        .color(Theme::text_muted()),
    );
    ui.add_space(4.0);
    ui.add(
        egui::Label::new(
            RichText::new(
                "Todo el análisis ocurre en tu equipo. No hay cuenta, no hay nube y no se \
                 envía ningún dato.",
            )
            .size(10.5)
            .color(Theme::text_muted()),
        )
        .wrap(),
    );

    ui.add_space(16.0);
    ui.horizontal(|ui| {
        if ui
            .add(
                egui::Button::new(
                    RichText::new(format!("{}  Configurar más tarde", icons::CLOCK))
                        .size(11.5)
                        .color(Theme::text_primary()),
                )
                .fill(Theme::bg_card())
                .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                .rounding(Rounding::same(crate::theme::RADIUS_CONTROL)),
            )
            .clicked()
        {
            *action = Some(OnboardingAction::Skip);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let enabled = selected > 0;
            let scan = egui::Button::new(
                RichText::new(format!(
                    "{}  {}",
                    icons::MAGNIFYING_GLASS,
                    if enabled {
                        "Escanear carpetas"
                    } else {
                        "Elige una carpeta"
                    }
                ))
                .size(12.0)
                .strong()
                .color(if enabled {
                    Color32::WHITE
                } else {
                    Theme::text_muted()
                }),
            )
            .fill(if enabled {
                Theme::accent_fill()
            } else {
                Theme::bg_subtle()
            })
            .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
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
        Rounding::same(crate::theme::RADIUS_CARD),
        if folder.selected {
            Theme::accent_subtle()
        } else if response.hovered() {
            Theme::bg_hover()
        } else {
            Theme::bg_card()
        },
    );
    painter.rect_stroke(
        rect,
        Rounding::same(crate::theme::RADIUS_CARD),
        Stroke::new(
            1.0_f32,
            if folder.selected {
                Theme::accent()
            } else {
                Theme::border_subtle()
            },
        ),
    );

    let check = Rect::from_min_size(rect.min + Vec2::new(12.0, 17.0), Vec2::splat(18.0));
    painter.rect_filled(
        check,
        Rounding::same(crate::theme::RADIUS_SM),
        if folder.selected {
            Theme::accent_fill()
        } else {
            Theme::bg_surface()
        },
    );
    painter.rect_stroke(
        check,
        Rounding::same(crate::theme::RADIUS_SM),
        Stroke::new(
            1.0_f32,
            if folder.selected {
                Theme::accent()
            } else {
                Theme::border_strong()
            },
        ),
    );
    if folder.selected {
        painter.text(
            check.center(),
            Align2::CENTER_CENTER,
            icons::CHECK,
            FontId::proportional(11.0),
            Color32::WHITE,
        );
    }

    painter.text(
        egui::pos2(rect.left() + 42.0, rect.top() + 19.0),
        Align2::LEFT_CENTER,
        &folder.label,
        FontId::proportional(12.0),
        Theme::text_primary(),
    );
    painter.text(
        egui::pos2(rect.left() + 42.0, rect.top() + 36.0),
        Align2::LEFT_CENTER,
        &folder.path,
        FontId::monospace(9.5),
        Theme::text_muted(),
    );

    response
}

fn indexing_step(
    ui: &mut egui::Ui,
    state: &OnboardingState,
    action: &mut Option<OnboardingAction>,
) {
    ui.label(
        Theme::display(
            tr("Preparando la biblioteca", "Preparing your library"),
            24.0,
        )
        .strong()
        .color(Theme::text_primary()),
    );
    ui.add_space(8.0);
    ui.add(
        egui::Label::new(
            RichText::new(tr(
                "Estamos leyendo los metadatos de cada PDF y anotando su ruta. Puedes seguir usando el equipo: la indexación continúa en segundo plano.",
                "Reading each PDF's metadata and recording its path. You can keep using your computer while indexing continues in the background.",
            ))
            .size(12.0)
            .color(Theme::text_secondary()),
        )
        .wrap(),
    );

    ui.add_space(36.0);
    ui.vertical_centered(|ui| {
        ui.add(egui::Spinner::new().size(30.0));
        ui.add_space(12.0);
        ui.label(
            RichText::new(tr(
                "Indexando en segundo plano…",
                "Indexing in the background…",
            ))
            .size(13.0)
            .strong()
            .color(Theme::text_primary()),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(tr(
                "El progreso exacto aparecerá en la barra de estado cuando termine la pasada.",
                "Exact progress will appear in the status bar when the pass finishes.",
            ))
            .size(10.5)
            .color(Theme::text_muted()),
        );
    });

    if let Some(error) = state.error.as_deref() {
        ui.add_space(20.0);
        ui.colored_label(Theme::danger(), error);
    }

    ui.add_space(40.0);
    ui.horizontal(|ui| {
        if ui
            .add(
                egui::Button::new(
                    RichText::new(format!(
                        "{}  {}",
                        icons::CLOCK,
                        tr("Seguir en segundo plano", "Continue in background")
                    ))
                    .size(11.5)
                    .color(Theme::text_primary()),
                )
                .fill(Theme::bg_card())
                .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                .rounding(Rounding::same(crate::theme::RADIUS_CONTROL)),
            )
            .clicked()
        {
            *action = Some(OnboardingAction::Skip);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(tr(
                    "No cierres la aplicación durante la primera pasada.",
                    "Keep the app open during the first pass.",
                ))
                .size(10.0)
                .color(Theme::text_muted()),
            );
        });
    });
}

fn ready_step(ui: &mut egui::Ui, state: &OnboardingState, action: &mut Option<OnboardingAction>) {
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(52.0), Sense::hover());
        ui.painter()
            .circle_filled(rect.center(), 26.0, Theme::bg_card());
        ui.painter()
            .circle_stroke(rect.center(), 26.0, Stroke::new(1.0_f32, Theme::success()));
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            icons::CHECK,
            FontId::proportional(24.0),
            Theme::success(),
        );
    });
    ui.add_space(14.0);
    ui.vertical_centered(|ui| {
        ui.label(
            Theme::display(tr("Tu biblioteca está lista", "Your library is ready"), 24.0)
                .strong()
                .color(Theme::text_primary()),
        );
        ui.add_space(6.0);
        ui.add(
            egui::Label::new(
                RichText::new(if crate::i18n::is_english() {
                    format!(
                        "The catalog now has {} documents and {} pages. Open any PDF to pick up where you left off.",
                        state.stats.documents, state.stats.pages
                    )
                } else {
                    format!(
                        "El catálogo ya contiene {} documentos y {} páginas. Puedes abrir un PDF y seguir donde lo dejaste.",
                        state.stats.documents, state.stats.pages
                    )
                })
                .size(12.0)
                .color(Theme::text_secondary()),
            )
            .wrap(),
        );
    });

    ui.add_space(22.0);
    ui.horizontal(|ui| {
        let column = (ui.available_width() - 16.0) / 3.0;
        stat(
            ui,
            column,
            &state.stats.documents.to_string(),
            tr("documentos", "documents"),
        );
        ui.add_space(8.0);
        stat(
            ui,
            column,
            &state.stats.pages.to_string(),
            tr("páginas", "pages"),
        );
        ui.add_space(8.0);
        stat(
            ui,
            column,
            &format_bytes(state.stats.bytes),
            tr("referenciados, no copiados", "referenced, not copied"),
        );
    });

    ui.add_space(18.0);
    ui.add(
        egui::Label::new(
            RichText::new(tr(
                "Los documentos se referencian en su ruta original. Si mueves un archivo, la reconciliación lo vuelve a enlazar cuando lo encuentra.",
                "Documents stay referenced at their original path. If you move a file, reconciliation relinks it automatically.",
            ))
            .size(10.5)
            .color(Theme::text_muted()),
        )
        .wrap(),
    );

    ui.add_space(26.0);
    ui.horizontal(|ui| {
        if ui
            .add(
                egui::Button::new(
                    RichText::new(format!(
                        "{}  {}",
                        icons::ARROWS_CLOCKWISE,
                        tr("Repetir recorrido", "Restart walkthrough")
                    ))
                    .size(11.5)
                    .color(Theme::text_primary()),
                )
                .fill(Theme::bg_card())
                .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                .rounding(Rounding::same(crate::theme::RADIUS_CONTROL)),
            )
            .clicked()
        {
            *action = Some(OnboardingAction::Restart);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let enter = egui::Button::new(
                RichText::new(format!(
                    "{}  {}",
                    icons::HOUSE,
                    tr("Abrir la biblioteca", "Open library")
                ))
                .size(12.0)
                .strong()
                .color(Color32::WHITE),
            )
            .fill(Theme::accent_fill())
            .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
            if ui.add(enter).clicked() {
                *action = Some(OnboardingAction::Enter);
            }
        });
    });
}

fn stat(ui: &mut egui::Ui, width: f32, value: &str, label: &str) {
    egui::Frame::none()
        .fill(Theme::bg_card())
        .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
        .rounding(Rounding::same(crate::theme::RADIUS_CARD))
        .inner_margin(egui::Margin::symmetric(12.0, 10.0))
        .show(ui, |ui| {
            ui.set_width(width.min(170.0));
            ui.vertical(|ui| {
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(value)
                            .size(18.0)
                            .strong()
                            .color(Theme::text_primary()),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new(label).size(10.0).color(Theme::text_muted()),
                        )
                        .wrap(),
                    );
                });
            });
        });
}
