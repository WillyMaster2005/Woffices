//! Pantalla de ajustes.
//!
//! Solo se muestran controles que hacen algo. La configuración se guarda en
//! `config.toml` en cuanto cambia; por eso la vista no tiene botón «Guardar» ni
//! inventa estados de índice que el motor todavía no produce.

use egui::{Align, Color32, Layout, RichText, Rounding, Sense, Stroke, Vec2};
use woffices_core::ReaderTheme;

use crate::icons;
use crate::library::{LibraryCounts, format_bytes};
use crate::overlays::{SHORTCUT_GROUPS, keycap, reader_theme_name, shortcut_row};
use crate::theme::Theme;

/// Sección visible de los ajustes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SettingsSection {
    /// Tema de hoja y zoom.
    #[default]
    Appearance,
    /// Raíces, reconciliación y frecuencia.
    Library,
    /// Preferencias del lector.
    Reader,
    /// Estado del catálogo local.
    Index,
    /// Atajos de teclado.
    Shortcuts,
    /// Asociación opt-in de archivos `.pdf`.
    Files,
    /// Versión y modelo del producto.
    About,
}

impl SettingsSection {
    const ALL: [Self; 7] = [
        Self::Appearance,
        Self::Library,
        Self::Reader,
        Self::Index,
        Self::Shortcuts,
        Self::Files,
        Self::About,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Apariencia",
            Self::Library => "Biblioteca",
            Self::Reader => "Lector",
            Self::Index => "Índice",
            Self::Shortcuts => "Atajos",
            Self::Files => "Archivos",
            Self::About => "Acerca de",
        }
    }
}

/// Icono de cada sección en la navegación lateral.
const fn section_icon(section: SettingsSection) -> &'static str {
    match section {
        SettingsSection::Appearance => icons::SUN,
        SettingsSection::Library => icons::HOUSE,
        SettingsSection::Reader => icons::BOOK_OPEN,
        SettingsSection::Index => icons::LIST,
        SettingsSection::Shortcuts => icons::KEYBOARD,
        SettingsSection::Files => icons::FILE_PDF,
        SettingsSection::About => icons::INFO,
    }
}

/// Estado de la asociación opt-in de `.pdf` que muestra la vista.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileAssociationStatus {
    /// Woffices está en «Abrir con» y apunta a este ejecutable.
    pub registered: bool,
    /// Hay una entrada de Woffices que apunta a otra instalación.
    pub other_installation: bool,
    /// Woffices es la aplicación predeterminada para `.pdf`.
    pub is_default: bool,
}

/// Cómo se abre un documento por primera vez.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ZoomPreference {
    /// Ajustar al ancho disponible.
    #[default]
    FitWidth,
    /// Ajustar a la página completa.
    FitPage,
    /// Tamaño real, 100 %.
    ActualSize,
}

impl ZoomPreference {
    const fn label(self) -> &'static str {
        match self {
            Self::FitWidth => "Al ancho",
            Self::FitPage => "A la página",
            Self::ActualSize => "Tamaño real",
        }
    }
}

/// Valores de configuración que la pantalla puede editar.
///
/// Es una proyección de `config.toml`, no el archivo: el anfitrión traduce los
/// enums de aquí a los suyos y guarda. Así la UI no conoce el formato TOML.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SettingsModel {
    pub page_theme: ReaderTheme,
    pub zoom: ZoomPreference,
    pub scan_on_startup: bool,
    pub rescan_minutes: u32,
    pub roots: Vec<String>,
    pub reduce_motion: bool,
}

impl Default for SettingsModel {
    fn default() -> Self {
        Self {
            page_theme: ReaderTheme::DarkSoft,
            zoom: ZoomPreference::FitWidth,
            scan_on_startup: true,
            rescan_minutes: 360,
            roots: Vec::new(),
            reduce_motion: false,
        }
    }
}

/// Estado efímero de la pantalla.
#[derive(Clone, Debug, Default)]
pub struct SettingsState {
    pub section: SettingsSection,
    /// Aviso del anfitrión (por ejemplo, un fallo al guardar).
    pub notice: Option<String>,
    /// Pide confirmación antes de reiniciar las estadísticas locales.
    pub confirm_reset_stats: bool,
    /// Estado actual de la asociación de `.pdf` en Windows.
    pub association: FileAssociationStatus,
}

/// Acción que la pantalla delega al anfitrión.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsAction {
    /// Vuelve a la biblioteca.
    Back,
    /// Abre el selector del sistema para añadir una raíz.
    AddRoot,
    /// Lanza una reconciliación en segundo plano.
    Reconcile,
    /// Abre la carpeta de datos en el Explorador.
    OpenDataFolder,
    /// Muestra el diálogo de atajos.
    ShowShortcuts,
    /// Reinicia todas las estadísticas locales de lectura.
    ResetStats,
    /// Añade Woffices a «Abrir con» para `.pdf` sin cambiar el predeterminado.
    AssociatePdf,
    /// Quita la entrada propia de Woffices de «Abrir con» para `.pdf`.
    UnassociatePdf,
    /// Abre la configuración de aplicaciones predeterminadas de Windows.
    OpenDefaultApps,
}

/// Dibuja los ajustes y devuelve la acción elegida.
pub fn render_settings(
    ctx: &egui::Context,
    state: &mut SettingsState,
    model: &mut SettingsModel,
    counts: &LibraryCounts,
) -> Option<SettingsAction> {
    let mut action = None;

    egui::TopBottomPanel::top("settings_top")
        .frame(
            egui::Frame::none()
                .fill(Theme::bg_surface())
                .inner_margin(egui::Margin::symmetric(24.0, 14.0)),
        )
        .show(ctx, |ui| {
            crate::theme::bottom_rule(ui, Vec2::new(24.0, 14.0));
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("CONFIGURACIÓN")
                            .size(9.5)
                            .strong()
                            .color(Theme::text_muted()),
                    );
                    ui.label(
                        Theme::display("Ajustes", 24.0)
                            .strong()
                            .color(Theme::text_primary()),
                    );
                    ui.label(
                        RichText::new(
                            "Todo se guarda en tu equipo. Los cambios se aplican al instante.",
                        )
                        .size(11.0)
                        .color(Theme::text_secondary()),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!("{}  Biblioteca", icons::ARROW_LEFT))
                                    .size(11.5)
                                    .color(Theme::text_primary()),
                            )
                            .fill(Theme::bg_card())
                            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                            .rounding(Rounding::same(crate::theme::RADIUS_CONTROL)),
                        )
                        .clicked()
                    {
                        action = Some(SettingsAction::Back);
                    }
                });
            });
        });

    render_nav(ctx, state);

    egui::CentralPanel::default()
        .frame(
            egui::Frame::none()
                .fill(Theme::bg_canvas())
                .inner_margin(egui::Margin::symmetric(28.0, 22.0)),
        )
        .show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_max_width(780.0);
                    if let Some(notice) = state.notice.as_deref() {
                        ui.label(RichText::new(notice).size(11.0).color(Theme::danger()));
                        ui.add_space(8.0);
                    }
                    match state.section {
                        SettingsSection::Appearance => appearance(ui, model),
                        SettingsSection::Library => library(ui, model, &mut action),
                        SettingsSection::Reader => reader(ui, model),
                        SettingsSection::Index => index(ui, state, counts, &mut action),
                        SettingsSection::Shortcuts => shortcuts(ui),
                        SettingsSection::Files => file_association(ui, state, &mut action),
                        SettingsSection::About => about(ui, &mut action),
                    }
                });
        });

    action
}

fn render_nav(ctx: &egui::Context, state: &mut SettingsState) {
    egui::SidePanel::left("settings_nav")
        .resizable(false)
        .exact_width(216.0)
        .frame(
            egui::Frame::none()
                .fill(Theme::bg_surface())
                .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                .inner_margin(egui::Margin::symmetric(12.0, 16.0)),
        )
        .show(ctx, |ui| {
            ui.label(
                RichText::new("SECCIONES")
                    .size(9.5)
                    .strong()
                    .color(Theme::text_muted()),
            );
            ui.add_space(6.0);
            for section in SettingsSection::ALL {
                let selected = state.section == section;
                let width = ui.available_width();
                let text = format!("{}  {}", section_icon(section), section.label());
                let button = egui::Button::new(RichText::new(text).size(12.0).color(if selected {
                    Theme::text_primary()
                } else {
                    Theme::text_secondary()
                }))
                .fill(if selected {
                    Theme::accent_subtle()
                } else {
                    Color32::TRANSPARENT
                })
                .stroke(if selected {
                    Stroke::new(1.0_f32, Theme::accent())
                } else {
                    Stroke::NONE
                })
                .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
                if ui.add_sized([width, 30.0], button).clicked() {
                    state.section = section;
                }
                ui.add_space(2.0);
            }
        });
}

fn section_head(ui: &mut egui::Ui, title: &str, description: &str) {
    ui.label(
        RichText::new(title)
            .size(19.0)
            .strong()
            .color(Theme::text_primary()),
    );
    ui.add(
        egui::Label::new(
            RichText::new(description)
                .size(11.0)
                .color(Theme::text_secondary()),
        )
        .wrap(),
    );
    ui.add_space(12.0);
}

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::none()
        .fill(Theme::bg_card())
        .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
        .rounding(Rounding::same(crate::theme::RADIUS_CARD))
        .inner_margin(egui::Margin::symmetric(16.0, 12.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
    ui.add_space(10.0);
}

fn setting_row(
    ui: &mut egui::Ui,
    title: &str,
    description: &str,
    control: impl FnOnce(&mut egui::Ui),
) {
    ui.horizontal(|ui| {
        let total = ui.available_width();
        // 50 % y no 56 %: con cuatro opciones (Original, Suave, Invertido,
        // Sepia) el selector se salía por el borde derecho de la ventana.
        let label_width = (total * 0.50).max(180.0);
        ui.allocate_ui_with_layout(
            Vec2::new(label_width, 0.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.label(
                    RichText::new(title)
                        .size(11.5)
                        .strong()
                        .color(Theme::text_primary()),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(description)
                            .size(10.5)
                            .color(Theme::text_secondary()),
                    )
                    .wrap(),
                );
            },
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            control(ui);
        });
    });
    ui.add_space(4.0);
}

fn segmented<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    current: T,
    options: &[(T, &str)],
) -> Option<T> {
    let mut chosen = None;
    for (value, label) in options.iter().rev() {
        if ui
            .selectable_label(current == *value, RichText::new(*label).size(10.5))
            .clicked()
        {
            chosen = Some(*value);
        }
    }
    chosen
}

fn toggle(ui: &mut egui::Ui, value: &mut bool) {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(38.0, 22.0), Sense::click());
    let on = *value;
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        Rounding::same(crate::theme::RADIUS_CARD),
        if on {
            Theme::accent_fill()
        } else {
            Theme::bg_subtle()
        },
    );
    painter.rect_stroke(
        rect,
        Rounding::same(crate::theme::RADIUS_CARD),
        Stroke::new(
            1.0_f32,
            if on {
                Theme::accent()
            } else {
                Theme::border_strong()
            },
        ),
    );
    let knob = if on {
        egui::pos2(rect.right() - 11.0, rect.center().y)
    } else {
        egui::pos2(rect.left() + 11.0, rect.center().y)
    };
    painter.circle_filled(knob, 8.0, Color32::WHITE);
    if response.clicked() {
        *value = !on;
    }
    response.on_hover_text(if on { "Activado" } else { "Desactivado" });
}

fn appearance(ui: &mut egui::Ui, model: &mut SettingsModel) {
    section_head(
        ui,
        "Apariencia",
        "Una sola paleta, un solo acento. El color de la hoja es independiente del color de la interfaz.",
    );

    card(ui, |ui| {
        setting_row(
            ui,
            "Tema de la hoja",
            "Color del papel del documento en el lector.",
            |ui| {
                if let Some(theme) = segmented(
                    ui,
                    model.page_theme,
                    &[
                        (ReaderTheme::Light, "Original"),
                        (ReaderTheme::DarkSoft, "Suave"),
                        (ReaderTheme::DarkInverted, "Invertido"),
                        (ReaderTheme::Sepia, "Sepia"),
                    ],
                ) {
                    model.page_theme = theme;
                }
            },
        );
        ui.label(
            RichText::new(format!(
                "Se aplicará al lector: {}.",
                reader_theme_name(model.page_theme)
            ))
            .size(10.0)
            .color(Theme::text_muted()),
        );
    });

    card(ui, |ui| {
        setting_row(
            ui,
            "Tema de la interfaz",
            "Los dos temas comparten contraste y tipografía. El botón del sol y la luna, en la barra superior, cambia de tema y lo recuerda al cerrar.",
            |ui| {
                let current = if Theme::is_light_mode() {
                    "Claro"
                } else {
                    "Oscuro"
                };
                let label = egui::Button::new(
                    RichText::new(current)
                        .size(10.5)
                        .color(Theme::text_secondary()),
                )
                .fill(Theme::bg_subtle())
                .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                .rounding(Rounding::same(crate::theme::RADIUS_SM));
                ui.add_enabled(false, label);
            },
        );
    });

    card(ui, |ui| {
        setting_row(
            ui,
            "Reducir animaciones",
            "Desactiva las transiciones suaves de la interfaz.",
            |ui| {
                toggle(ui, &mut model.reduce_motion);
            },
        );
    });
}

fn library(ui: &mut egui::Ui, model: &mut SettingsModel, action: &mut Option<SettingsAction>) {
    section_head(
        ui,
        "Biblioteca",
        "Woffices guarda referencias a tus PDF, no copias. Si un archivo cambia de sitio, se marca como faltante hasta que la reconciliación lo encuentre.",
    );

    card(ui, |ui| {
        ui.label(
            RichText::new("CARPETAS VIGILADAS")
                .size(9.5)
                .strong()
                .color(Theme::text_muted()),
        );
        ui.add_space(6.0);
        if model.roots.is_empty() {
            ui.label(
                RichText::new("Todavía no hay carpetas. Añade una para importar sus PDF.")
                    .size(10.5)
                    .color(Theme::text_secondary()),
            );
            ui.add_space(6.0);
        }
        let mut remove = None;
        for (index, root) in model.roots.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(root)
                            .size(10.0)
                            .monospace()
                            .color(Theme::text_primary()),
                    )
                    .truncate(),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Quitar").size(10.0).color(Theme::danger()),
                            )
                            .frame(false),
                        )
                        .on_hover_text("Dejar de vigilar esta carpeta; los PDF siguen en el disco")
                        .clicked()
                    {
                        remove = Some(index);
                    }
                });
            });
            ui.add_space(3.0);
        }
        if let Some(index) = remove {
            model.roots.remove(index);
        }

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let add = egui::Button::new(
                RichText::new("+  Añadir carpeta")
                    .size(11.0)
                    .color(Theme::text_primary()),
            )
            .fill(Theme::bg_subtle())
            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
            .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
            if ui.add(add).clicked() {
                *action = Some(SettingsAction::AddRoot);
            }
            let reconcile = egui::Button::new(
                RichText::new("Reconciliar ahora")
                    .size(11.0)
                    .color(Theme::text_primary()),
            )
            .fill(Theme::bg_subtle())
            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
            .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
            if ui.add(reconcile).clicked() {
                *action = Some(SettingsAction::Reconcile);
            }
        });
    });

    card(ui, |ui| {
        setting_row(
            ui,
            "Reconciliar al arrancar",
            "Cruza las carpetas con el catálogo al abrir la aplicación.",
            |ui| toggle(ui, &mut model.scan_on_startup),
        );
        ui.separator();
        setting_row(
            ui,
            "Cada cuántos minutos",
            "0 desactiva el barrido periódico. Se aplica sin reiniciar.",
            |ui| {
                ui.add(
                    egui::Slider::new(&mut model.rescan_minutes, 0..=1440)
                        .suffix(" min")
                        .show_value(true),
                );
            },
        );
    });
}

fn reader(ui: &mut egui::Ui, model: &mut SettingsModel) {
    section_head(
        ui,
        "Lector",
        "El lector muestra las páginas reales del PDF con render progresivo. El desplazamiento continuo y el zoom se controlan desde la barra del documento.",
    );

    card(ui, |ui| {
        setting_row(
            ui,
            "Zoom inicial",
            "Cómo se abre un documento por primera vez.",
            |ui| {
                if let Some(zoom) = segmented(
                    ui,
                    model.zoom,
                    &[
                        (ZoomPreference::FitWidth, "Al ancho"),
                        (ZoomPreference::FitPage, "A la página"),
                        (ZoomPreference::ActualSize, "Tamaño real"),
                    ],
                ) {
                    model.zoom = zoom;
                }
            },
        );
        ui.label(
            RichText::new(format!("Se abrirá: {}.", model.zoom.label()))
                .size(10.0)
                .color(Theme::text_muted()),
        );
    });

    card(ui, |ui| {
        ui.label(
            RichText::new(
                "Atajos del lector: Ctrl + / − / 0 para el zoom, Espacio para desplazar, \
                 I para el índice y Esc para volver.",
            )
            .size(10.5)
            .color(Theme::text_secondary()),
        );
    });
}

fn index(
    ui: &mut egui::Ui,
    state: &mut SettingsState,
    counts: &LibraryCounts,
    action: &mut Option<SettingsAction>,
) {
    section_head(
        ui,
        "Índice",
        "El catálogo local guarda las rutas, los metadatos y el estado de cada documento. Vive en tu disco y no sale del equipo.",
    );

    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(format!("{} documentos", counts.all))
                        .size(15.0)
                        .strong()
                        .color(Theme::text_primary()),
                );
                ui.label(
                    RichText::new(format!(
                        "{} páginas · {} referenciados",
                        counts.pages,
                        format_bytes(counts.size)
                    ))
                    .size(10.5)
                    .color(Theme::text_secondary()),
                );
                if counts.broken() > 0 {
                    ui.label(
                        RichText::new(format!("{} necesitan atención", counts.broken()))
                            .size(10.5)
                            .color(Theme::danger()),
                    );
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let reconcile = egui::Button::new(
                    RichText::new("Reconciliar")
                        .size(11.0)
                        .color(Theme::text_primary()),
                )
                .fill(Theme::bg_subtle())
                .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
                if ui.add(reconcile).clicked() {
                    *action = Some(SettingsAction::Reconcile);
                }
            });
        });

        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let open = egui::Button::new(
                RichText::new("Abrir carpeta de datos")
                    .size(11.0)
                    .color(Theme::text_primary()),
            )
            .fill(Theme::bg_subtle())
            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
            .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
            if ui.add(open).clicked() {
                *action = Some(SettingsAction::OpenDataFolder);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new("El texto no sale del equipo")
                        .size(10.0)
                        .color(Theme::text_muted()),
                );
            });
        });
    });

    card(ui, |ui| {
        ui.label(
            RichText::new("BÚSQUEDA POR CONTENIDO")
                .size(9.5)
                .strong()
                .color(Theme::text_muted()),
        );
        ui.add(
            egui::Label::new(
                RichText::new(format!(
                    "Índice Tantivy por página activo en disco junto con el almacén comprimido de \
                     texto. Documentos detectados sin capa de texto (escaneados): {}.",
                    counts.scanned
                ))
                .size(10.5)
                .color(Theme::text_secondary()),
            )
            .wrap(),
        );
    });

    ui.add_space(12.0);
    card(ui, |ui| {
        ui.label(
            RichText::new("ESTADÍSTICAS LOCALES DE LECTURA")
                .size(9.5)
                .strong()
                .color(Theme::text_muted()),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 24.0;
            stat_metric(
                ui,
                "Páginas leídas",
                &counts.reading_pages_total.to_string(),
            );
            stat_metric(
                ui,
                "Tiempo aproximado",
                &format_approx_duration(counts.reading_seconds_total),
            );
            stat_metric(ui, "Sin abrir", &counts.unread.to_string());
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if state.confirm_reset_stats {
                ui.label(
                    RichText::new("¿Reiniciar las estadísticas guardadas?")
                        .size(11.0)
                        .color(Theme::warning()),
                );
                if ui.button("Sí, reiniciar").clicked() {
                    state.confirm_reset_stats = false;
                    *action = Some(SettingsAction::ResetStats);
                }
                if ui.button("Cancelar").clicked() {
                    state.confirm_reset_stats = false;
                }
            } else if ui.button("Reiniciar estadísticas").clicked() {
                state.confirm_reset_stats = true;
            }
        });
    });
}

fn stat_metric(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.vertical(|ui| {
        ui.label(
            RichText::new(value)
                .size(16.0)
                .strong()
                .monospace()
                .color(Theme::text_primary()),
        );
        ui.label(RichText::new(label).size(10.5).color(Theme::text_muted()));
    });
}

fn format_approx_duration(seconds: u64) -> String {
    let mins = seconds / 60;
    let hours = mins / 60;
    let rem_mins = mins % 60;
    if hours > 0 {
        format!("≈ {hours} h {rem_mins} min")
    } else {
        format!("≈ {mins} min")
    }
}

fn shortcuts(ui: &mut egui::Ui) {
    section_head(
        ui,
        "Atajos",
        "Los atajos son los que la aplicación atiende hoy. La paleta de comandos permite descubrirlos sin memorizarlos.",
    );
    card(ui, |ui| {
        for group in SHORTCUT_GROUPS {
            ui.label(
                RichText::new(group.title.to_uppercase())
                    .size(9.5)
                    .strong()
                    .color(Theme::text_muted()),
            );
            ui.add_space(4.0);
            for (label, keys) in group.rows {
                shortcut_row(ui, label, keys);
            }
            ui.add_space(8.0);
        }
    });
}

fn file_association(ui: &mut egui::Ui, state: &SettingsState, action: &mut Option<SettingsAction>) {
    section_head(
        ui,
        "Archivos",
        "Añade Woffices a «Abrir con» para los archivos .pdf sin cambiar la aplicación predeterminada de Windows.",
    );

    let status = state.association;
    let (badge_icon, badge_text, badge_color) = if status.is_default && status.registered {
        (icons::CHECK, "Predeterminada", Theme::success())
    } else if status.registered {
        (icons::CHECK, "Disponible en «Abrir con»", Theme::success())
    } else if status.other_installation {
        (
            icons::WARNING,
            "Otra instalación registrada",
            Theme::warning(),
        )
    } else {
        (icons::X_CIRCLE, "No registrada", Theme::text_muted())
    };

    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(format!("{badge_icon}  {badge_text}"))
                        .size(12.0)
                        .strong()
                        .color(badge_color),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "Al registrarlo, clic derecho sobre un PDF > Abrir con > Documento PDF (Woffices Docs).",
                        )
                        .size(10.5)
                        .color(Theme::text_secondary()),
                    )
                    .wrap(),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let button = if status.registered {
                    egui::Button::new(
                        RichText::new("Quitar de «Abrir con»")
                            .size(11.0)
                            .color(Theme::text_primary()),
                    )
                    .fill(Theme::bg_subtle())
                    .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                    .rounding(Rounding::same(crate::theme::RADIUS_CONTROL))
                } else {
                    let label = if status.other_installation {
                        "Apuntar a esta copia"
                    } else {
                        "Añadir a «Abrir con»"
                    };
                    egui::Button::new(RichText::new(label).size(11.0).color(Color32::WHITE))
                        .fill(Theme::accent_fill())
                        .stroke(Stroke::NONE)
                        .rounding(Rounding::same(crate::theme::RADIUS_CONTROL))
                };
                if ui.add(button).clicked() {
                    *action = Some(if status.registered {
                        SettingsAction::UnassociatePdf
                    } else {
                        SettingsAction::AssociatePdf
                    });
                }
            });
        });

        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let open = egui::Button::new(
                RichText::new("Elegir como predeterminada en Windows")
                    .size(11.0)
                    .color(Theme::text_primary()),
            )
            .fill(Theme::bg_subtle())
            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
            .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
            if ui.add(open).clicked() {
                *action = Some(SettingsAction::OpenDefaultApps);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new("Decisión de Windows, nunca forzada por la app")
                        .size(10.0)
                        .color(Theme::text_muted()),
                );
            });
        });
    });

    card(ui, |ui| {
        ui.add(
            egui::Label::new(
                RichText::new(
                    "La asociación se guarda solo en tu perfil de Windows (HKCU), sin administrador \
                     y sin tocar la elección de otro lector. Al abrir un PDF desde el Explorador, \
                     Woffices abre ese archivo en su ruta original sin copiarlo.",
                )
                .size(10.5)
                .color(Theme::text_secondary()),
            )
            .wrap(),
        );
    });
}

fn about(ui: &mut egui::Ui, action: &mut Option<SettingsAction>) {
    section_head(
        ui,
        "Acerca de Woffices Docs",
        "Biblioteca documental local-first para Windows 10 y 11 de 64 bits.",
    );

    card(ui, |ui| {
        ui.horizontal(|ui| {
            if let Some(logo) = crate::logo::logo_texture(ui.ctx()) {
                ui.add(egui::Image::new(&logo).fit_to_exact_size(Vec2::splat(44.0)));
                ui.add_space(4.0);
            }
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Woffices Docs")
                        .size(16.0)
                        .strong()
                        .color(Theme::text_primary()),
                );
                ui.label(
                    RichText::new(format!(
                        "Versión {} · aplicación nativa",
                        env!("CARGO_PKG_VERSION")
                    ))
                    .size(10.5)
                    .color(Theme::text_secondary()),
                );
            });
        });
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);
        setting_row(
            ui,
            "Modelo",
            "Gratuito, sin cuenta y sin suscripción. Sin nube ni telemetría.",
            |ui| {
                ui.label(
                    RichText::new("Local-first")
                        .size(10.0)
                        .strong()
                        .color(Theme::success()),
                );
            },
        );
        ui.separator();
        setting_row(
            ui,
            "Plataforma",
            "Windows 10 y 11, 64 bits. El MVP no distribuye otras arquitecturas.",
            |ui| {
                keycap(ui, "win-x64");
            },
        );
        ui.separator();
        setting_row(
            ui,
            "Tecnología",
            "Rust, egui y PDFium. Sin Electron ni servicios externos.",
            |ui| {
                keycap(ui, "Rust");
            },
        );
    });

    card(ui, |ui| {
        ui.horizontal(|ui| {
            let shortcuts = egui::Button::new(
                RichText::new("Ver atajos")
                    .size(11.0)
                    .color(Theme::text_primary()),
            )
            .fill(Theme::bg_subtle())
            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
            .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
            if ui.add(shortcuts).clicked() {
                *action = Some(SettingsAction::ShowShortcuts);
            }
        });
        ui.add_space(8.0);
        ui.add(
            egui::Label::new(
                RichText::new(
                    "Los PDF se referencian en su ruta original: no se copian ni se suben a \
                     ningún servidor.",
                )
                .size(10.5)
                .color(Theme::text_muted()),
            )
            .wrap(),
        );
    });
}
