//! Capas de la interfaz: paleta de comandos y diálogo de atajos.
//!
//! Las capas no ejecutan nada: devuelven una [`PaletteAction`] y el anfitrión
//! decide. Solo se anuncian los atajos que el binario atiende de verdad; una
//! lista que promete teclas sin efecto es peor que una lista corta.

use egui::{
    Align, Align2, Color32, FontId, Id, Key, Layout, Order, RichText, Rounding, Sense, Stroke, Vec2,
};
use woffices_core::ReaderTheme;

use crate::icons;
use crate::library::LibraryDocument;
use crate::theme::{RADIUS_PILL, RADIUS_SM, Theme};

/// Identificador del campo de la paleta, para que el anfitrión le dé el foco.
pub const PALETTE_INPUT_ID: &str = "palette_input";

const PALETTE_WIDTH: f32 = 620.0;
const PALETTE_ROW_HEIGHT: f32 = 52.0;
const MAX_DOCUMENT_SUGGESTIONS: usize = 5;

/// Estado efímero de la paleta.
#[derive(Clone, Debug, Default)]
pub struct PaletteState {
    /// Si la capa está abierta.
    pub open: bool,
    /// Texto escrito por el usuario.
    pub query: String,
    /// Elemento bajo el cursor de teclado.
    pub active: usize,
}

/// Contexto actual de la aplicación para ofrecer comandos relevantes en la paleta.
#[derive(Clone, Copy, Debug, Default)]
pub struct PaletteContext {
    pub in_reader: bool,
    pub total_pages: usize,
    pub fullscreen: bool,
    pub doc_read: bool,
    pub ingest_paused: bool,
}

/// Acción elegida en la paleta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaletteAction {
    /// Abre el selector de carpeta para importar.
    Import,
    /// Lleva a la vista de búsqueda con el foco en el campo.
    Search,
    /// Vuelve a la biblioteca completa.
    Library,
    /// Biblioteca filtrada por documentos recientes.
    Recent,
    /// Biblioteca filtrada por favoritos.
    Favorites,
    /// Abre los ajustes.
    Settings,
    /// Repite el recorrido de primeros pasos.
    Onboarding,
    /// Lanza una reconciliación en segundo plano.
    Reconcile,
    /// Pausa o reanuda la ingesta automática en segundo plano (`RF-BIB-09`).
    ToggleIngestPaused,
    /// Muestra el diálogo de atajos.
    Shortcuts,
    /// Alterna entre modo claro y oscuro de la interfaz.
    ToggleUiTheme,
    /// Cambia la apariencia del papel en el lector.
    SetPageTheme(ReaderTheme),
    /// Alterna el modo lectura inmersivo en pantalla completa.
    ToggleFullscreen,
    /// Cierra la pestaña activa del lector.
    CloseTab,
    /// Exporta la página actual del lector como imagen PNG (`RF-LEC-07`).
    ExportPage,
    /// Alterna el estado leído / no leído del documento activo (`RF-ORG-05`).
    ToggleRead,
    /// Salta a una página concreta (base 0) dentro del documento abierto.
    GotoPage(usize),
    /// Abre un documento por su identificador.
    Open(String),
}

/// Comandos fijos de la paleta, en el orden en que se muestran.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Command {
    Import,
    Search,
    Library,
    Recent,
    Favorites,
    Settings,
    Onboarding,
    Reconcile,
    Shortcuts,
}

impl Command {
    const ALL: [Self; 9] = [
        Self::Import,
        Self::Search,
        Self::Library,
        Self::Recent,
        Self::Favorites,
        Self::Settings,
        Self::Onboarding,
        Self::Reconcile,
        Self::Shortcuts,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::Import => "Importar carpeta…",
            Self::Search => "Buscar en la biblioteca",
            Self::Library => "Ir a la biblioteca",
            Self::Recent => "Documentos recientes",
            Self::Favorites => "Favoritos",
            Self::Settings => "Ajustes",
            Self::Onboarding => "Primeros pasos",
            Self::Reconcile => "Reconciliar biblioteca",
            Self::Shortcuts => "Ver atajos de teclado",
        }
    }

    /// Icono Phosphor del comando, para que la paleta use el juego común.
    const fn icon(self) -> &'static str {
        match self {
            Self::Import => icons::FOLDER_PLUS,
            Self::Search => icons::MAGNIFYING_GLASS,
            Self::Library => icons::HOUSE,
            Self::Recent => icons::CLOCK,
            Self::Favorites => icons::STAR,
            Self::Settings => icons::GEAR,
            Self::Onboarding => icons::COMPASS,
            Self::Reconcile => icons::ARROWS_CLOCKWISE,
            Self::Shortcuts => icons::KEYBOARD,
        }
    }

    const fn subtitle(self) -> &'static str {
        match self {
            Self::Import => "Añadir PDF a la biblioteca",
            Self::Search => "Título, autor o contenido indexado",
            Self::Library => "Todos los documentos",
            Self::Recent => "Últimos abiertos",
            Self::Favorites => "Marcados con estrella",
            Self::Settings => "Apariencia, biblioteca y lector",
            Self::Onboarding => "Recorrido de configuración",
            Self::Reconcile => "Comprobar archivos movidos",
            Self::Shortcuts => "Todas las combinaciones",
        }
    }

    const fn keys(self) -> &'static str {
        match self {
            Self::Import => "Ctrl O",
            Self::Search => "Ctrl F",
            Self::Settings => "Ctrl ,",
            Self::Reconcile => "F5",
            Self::Shortcuts => "F1",
            Self::Library | Self::Recent | Self::Favorites | Self::Onboarding => "",
        }
    }

    const fn action(self) -> PaletteAction {
        match self {
            Self::Import => PaletteAction::Import,
            Self::Search => PaletteAction::Search,
            Self::Library => PaletteAction::Library,
            Self::Recent => PaletteAction::Recent,
            Self::Favorites => PaletteAction::Favorites,
            Self::Settings => PaletteAction::Settings,
            Self::Onboarding => PaletteAction::Onboarding,
            Self::Reconcile => PaletteAction::Reconcile,
            Self::Shortcuts => PaletteAction::Shortcuts,
        }
    }
}

struct Item {
    group: &'static str,
    action: PaletteAction,
    icon: &'static str,
    label: String,
    subtitle: String,
    keys: &'static str,
}

fn push_if_matches(items: &mut Vec<Item>, needle: &str, item: Item) {
    let haystack = format!("{} {}", item.label, item.subtitle).to_lowercase();
    if needle.is_empty() || haystack.contains(needle) {
        items.push(item);
    }
}

fn parse_page_jump(query: &str, total_pages: usize) -> Option<usize> {
    if total_pages == 0 {
        return None;
    }
    let trimmed = query.trim();
    let digits = trimmed
        .strip_prefix('#')
        .or_else(|| trimmed.strip_prefix('p'))
        .or_else(|| trimmed.strip_prefix('P'))?;
    let page: usize = digits.trim().parse().ok()?;
    (1..=total_pages).contains(&page).then_some(page - 1)
}

fn items(query: &str, documents: &[LibraryDocument], context: PaletteContext) -> Vec<Item> {
    let needle = query.trim().to_lowercase();
    let mut items = Vec::new();

    if context.in_reader
        && let Some(page_idx) = parse_page_jump(query, context.total_pages)
    {
        items.push(Item {
            group: "LECTOR",
            action: PaletteAction::GotoPage(page_idx),
            icon: icons::BOOK_OPEN,
            label: format!("Ir a la página {}", page_idx + 1),
            subtitle: format!("Salto directo de 1 a {}", context.total_pages),
            keys: "Enter",
        });
    }

    if context.in_reader {
        push_if_matches(
            &mut items,
            &needle,
            Item {
                group: "LECTOR",
                action: PaletteAction::ToggleFullscreen,
                icon: icons::CORNERS_OUT,
                label: if context.fullscreen {
                    "Salir de modo lectura inmersivo"
                } else {
                    "Modo lectura inmersivo"
                }
                .to_owned(),
                subtitle: "Pantalla completa sin distracciones".to_owned(),
                keys: "F11",
            },
        );
        push_if_matches(
            &mut items,
            &needle,
            Item {
                group: "LECTOR",
                action: PaletteAction::CloseTab,
                icon: icons::X,
                label: "Cerrar pestaña actual".to_owned(),
                subtitle: "Cierra el documento abierto en esta pestaña".to_owned(),
                keys: "Ctrl W",
            },
        );
        if context.total_pages > 0 {
            push_if_matches(
                &mut items,
                &needle,
                Item {
                    group: "LECTOR",
                    action: PaletteAction::ExportPage,
                    icon: icons::IMAGE,
                    label: "Exportar página actual como PNG".to_owned(),
                    subtitle: "Guarda la página visible con sus colores originales".to_owned(),
                    keys: "",
                },
            );
            let (read_icon, read_label) = if context.doc_read {
                (icons::BOOK_OPEN, "Marcar documento como no leído")
            } else {
                (icons::CHECK, "Marcar documento como leído")
            };
            push_if_matches(
                &mut items,
                &needle,
                Item {
                    group: "LECTOR",
                    action: PaletteAction::ToggleRead,
                    icon: read_icon,
                    label: read_label.to_owned(),
                    subtitle: "Actualiza la vista Sin leer de la biblioteca".to_owned(),
                    keys: "",
                },
            );
        }
        for (theme, title) in [
            (ReaderTheme::Light, "Papel claro"),
            (ReaderTheme::Sepia, "Papel sepia cálido"),
            (ReaderTheme::DarkSoft, "Papel oscuro suave"),
            (ReaderTheme::DarkInverted, "Papel alto contraste"),
        ] {
            push_if_matches(
                &mut items,
                &needle,
                Item {
                    group: "APARIENCIA",
                    action: PaletteAction::SetPageTheme(theme),
                    icon: icons::SWATCHES,
                    label: title.to_owned(),
                    subtitle: "Cambia el tono de las hojas del lector".to_owned(),
                    keys: "",
                },
            );
        }
    }

    let theme_label = if Theme::is_light_mode() {
        "Cambiar a tema oscuro"
    } else {
        "Cambiar a tema claro"
    };
    push_if_matches(
        &mut items,
        &needle,
        Item {
            group: "APARIENCIA",
            action: PaletteAction::ToggleUiTheme,
            icon: if Theme::is_light_mode() {
                icons::MOON
            } else {
                icons::SUN
            },
            label: theme_label.to_owned(),
            subtitle: "Alterna la apariencia general de la interfaz".to_owned(),
            keys: "",
        },
    );

    for command in Command::ALL {
        push_if_matches(
            &mut items,
            &needle,
            Item {
                group: "NAVEGACIÓN",
                action: command.action(),
                icon: command.icon(),
                label: command.label().to_owned(),
                subtitle: command.subtitle().to_owned(),
                keys: command.keys(),
            },
        );
    }

    let (ingest_icon, ingest_label, ingest_sub) = if context.ingest_paused {
        (
            icons::PLAY,
            "Reanudar ingesta en segundo plano",
            "Reactiva vigilancia, reconciliaciones y extracción de texto",
        )
    } else {
        (
            icons::PAUSE,
            "Pausar ingesta en segundo plano",
            "Detiene tareas automáticas hasta reanudarlas",
        )
    };
    push_if_matches(
        &mut items,
        &needle,
        Item {
            group: "BIBLIOTECA",
            action: PaletteAction::ToggleIngestPaused,
            icon: ingest_icon,
            label: ingest_label.to_owned(),
            subtitle: ingest_sub.to_owned(),
            keys: "",
        },
    );

    let mut shown = 0;
    for doc in documents {
        if shown >= MAX_DOCUMENT_SUGGESTIONS {
            break;
        }
        let author = doc.author.as_deref().unwrap_or("Sin autor");
        let haystack = format!("{} {author} {}", doc.title, doc.path).to_lowercase();
        if !needle.is_empty() && !haystack.contains(&needle) {
            continue;
        }
        shown += 1;
        items.push(Item {
            group: "DOCUMENTOS",
            action: PaletteAction::Open(doc.id.clone()),
            icon: icons::FILE_PDF,
            label: format!("Abrir «{}»", doc.title),
            subtitle: format!("{author} · {} páginas", doc.page_count),
            keys: "",
        });
    }

    items
}

/// Dibuja la paleta y devuelve el comando elegido, si lo hay.
///
/// La capa se cierra sola al ejecutar un comando, al pulsar `Esc` o al hacer
/// clic fuera; el anfitrión no tiene que sincronizar ese detalle.
pub fn render_palette(
    ctx: &egui::Context,
    state: &mut PaletteState,
    documents: &[LibraryDocument],
    context: PaletteContext,
) -> Option<PaletteAction> {
    if !state.open {
        return None;
    }

    let entries = items(&state.query, documents, context);
    if entries.is_empty() {
        state.active = 0;
    } else if state.active >= entries.len() {
        state.active = entries.len() - 1;
    }

    let mut chosen = None;
    let mut close = false;

    ctx.input(|input| {
        if input.key_pressed(Key::Escape) {
            close = true;
        }
        if !entries.is_empty() {
            if input.key_pressed(Key::ArrowDown) {
                state.active = (state.active + 1) % entries.len();
            }
            if input.key_pressed(Key::ArrowUp) {
                state.active = state
                    .active
                    .checked_sub(1)
                    .unwrap_or(entries.len().saturating_sub(1));
            }
            if input.key_pressed(Key::Enter) {
                chosen = Some(entries[state.active].action.clone());
                close = true;
            }
        }
    });

    close |= draw_backdrop(ctx, "palette_backdrop");

    if !close {
        egui::Area::new(Id::new("palette"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 68.0))
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(Theme::bg_surface())
                    .stroke(Stroke::new(1.0_f32, Theme::border_card()))
                    .rounding(Rounding::same(crate::theme::RADIUS_CARD))
                    .show(ui, |ui| {
                        ui.set_width(PALETTE_WIDTH);
                        ui.spacing_mut().item_spacing = Vec2::ZERO;

                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.add_space(16.0);
                            ui.label(
                                RichText::new(icons::MAGNIFYING_GLASS)
                                    .size(14.0)
                                    .color(Theme::accent_text()),
                            );
                            let input = egui::TextEdit::singleline(&mut state.query)
                                .id(Id::new(PALETTE_INPUT_ID))
                                .hint_text("Escribe un comando o busca un documento…")
                                .frame(false)
                                .desired_width(PALETTE_WIDTH - 110.0);
                            ui.add(input);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.add_space(14.0);
                                keycap(ui, "Esc");
                            });
                        });
                        ui.add_space(10.0);
                        crate::theme::hairline_divider_spaced(ui, 0.0);

                        egui::ScrollArea::vertical()
                            .max_height(360.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                let mut last_group = "";
                                for (index, item) in entries.iter().enumerate() {
                                    if item.group != last_group {
                                        last_group = item.group;
                                        ui.add_space(6.0);
                                        ui.horizontal(|ui| {
                                            ui.add_space(16.0);
                                            ui.label(
                                                RichText::new(item.group)
                                                    .size(9.5)
                                                    .strong()
                                                    .color(Theme::text_muted()),
                                            );
                                        });
                                        ui.add_space(2.0);
                                    }
                                    let response = palette_row(ui, item, index == state.active);
                                    if response.hovered() {
                                        state.active = index;
                                    }
                                    if response.clicked() {
                                        chosen = Some(item.action.clone());
                                        close = true;
                                    }
                                }
                                if entries.is_empty() {
                                    ui.add_space(18.0);
                                    ui.vertical_centered(|ui| {
                                        ui.label(
                                            RichText::new(format!(
                                                "Sin comandos para «{}»",
                                                state.query.trim()
                                            ))
                                            .size(11.5)
                                            .color(Theme::text_secondary()),
                                        );
                                    });
                                    ui.add_space(18.0);
                                }
                            });

                        crate::theme::hairline_divider_spaced(ui, 0.0);
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.add_space(16.0);
                            keycap(ui, "↑");
                            keycap(ui, "↓");
                            ui.label(RichText::new("mover").size(10.0).color(Theme::text_muted()));
                            ui.add_space(8.0);
                            keycap(ui, "Enter");
                            ui.label(
                                RichText::new("ejecutar")
                                    .size(10.0)
                                    .color(Theme::text_muted()),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.add_space(16.0);
                                ui.label(
                                    RichText::new("Paleta de comandos")
                                        .size(10.0)
                                        .color(Theme::text_muted()),
                                );
                            });
                        });
                        ui.add_space(8.0);
                    });
            });
    }

    if close {
        state.open = false;
        state.query.clear();
        state.active = 0;
    }

    chosen
}

fn palette_row(ui: &mut egui::Ui, item: &Item, active: bool) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, PALETTE_ROW_HEIGHT), Sense::click());
    if !ui.is_rect_visible(rect) {
        return response;
    }

    let painter = ui.painter();
    let row_rect = rect.shrink2(Vec2::new(6.0, 1.5));
    if active {
        painter.rect_filled(row_rect, Rounding::same(RADIUS_SM), Theme::accent_subtle());
        painter.rect_filled(
            egui::Rect::from_min_size(
                egui::pos2(row_rect.left() + 2.0, row_rect.top() + 9.0),
                Vec2::new(3.0, (row_rect.height() - 18.0).max(6.0)),
            ),
            Rounding::same(RADIUS_PILL),
            Theme::accent(),
        );
    } else if response.hovered() {
        painter.rect_filled(row_rect, Rounding::same(RADIUS_SM), Theme::bg_hover());
    }

    let text_left = rect.left() + 42.0;
    painter.text(
        egui::pos2(rect.left() + 16.0, rect.center().y),
        Align2::LEFT_CENTER,
        item.icon,
        FontId::proportional(15.0),
        if active {
            Theme::accent_text()
        } else {
            Theme::text_secondary()
        },
    );
    painter.text(
        egui::pos2(text_left, rect.top() + 19.0),
        Align2::LEFT_CENTER,
        &item.label,
        FontId::proportional(12.5),
        Theme::text_primary(),
    );
    painter.text(
        egui::pos2(text_left, rect.top() + 35.0),
        Align2::LEFT_CENTER,
        &item.subtitle,
        FontId::proportional(10.5),
        Theme::text_secondary(),
    );
    if !item.keys.is_empty() {
        painter.text(
            egui::pos2(rect.right() - 16.0, rect.center().y),
            Align2::RIGHT_CENTER,
            item.keys,
            FontId::monospace(10.0),
            Theme::text_muted(),
        );
    }

    response
}

/// Pinta el velo de una capa y devuelve `true` si el usuario hizo clic fuera.
fn draw_backdrop(ctx: &egui::Context, id: &str) -> bool {
    let screen = ctx.screen_rect();
    let mut clicked = false;
    egui::Area::new(Id::new(id))
        .order(Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, response) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, Rounding::ZERO, Color32::from_black_alpha(150));
            clicked = response.clicked();
        });
    clicked
}

/// Junta de teclas con el mismo aire que el resto de la interfaz.
pub(crate) fn keycap(ui: &mut egui::Ui, text: &str) {
    egui::Frame::none()
        .fill(Theme::bg_card())
        .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
        .rounding(Rounding::same(crate::theme::RADIUS_SM))
        .inner_margin(egui::Margin::symmetric(5.0, 2.0))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .size(9.5)
                    .monospace()
                    .color(Theme::text_secondary()),
            );
        });
}

/// Grupo de atajos para el diálogo y para los ajustes.
pub struct ShortcutGroup {
    pub title: &'static str,
    pub rows: &'static [(&'static str, &'static str)],
}

/// Atajos que el binario atiende hoy, sin promesas de futuro.
pub const SHORTCUT_GROUPS: &[ShortcutGroup] = &[
    ShortcutGroup {
        title: "General",
        rows: &[
            ("Paleta de comandos", "Ctrl K"),
            ("Importar carpeta", "Ctrl O"),
            ("Ajustes", "Ctrl ,"),
            ("Buscar en la biblioteca", "Ctrl F"),
            ("Reconciliar biblioteca", "F5"),
            ("Modo lectura inmersivo", "F11"),
            ("Vista a doble página", "D"),
            ("Atajos de teclado", "F1"),
            ("Cerrar capa o volver", "Esc"),
        ],
    },
    ShortcutGroup {
        title: "Biblioteca",
        rows: &[
            ("Abrir documento", "Enter"),
            ("Ver detalles", "Espacio"),
            ("Cuadrícula / lista", "Ctrl 1 / Ctrl 2"),
            ("Selección múltiple", "Ctrl clic"),
        ],
    },
    ShortcutGroup {
        title: "Lector",
        rows: &[
            ("Página siguiente / anterior", "→ / ←"),
            ("Desplazar", "Espacio / Mayús Espacio"),
            ("Índice del documento", "I"),
            ("Zoom", "Ctrl + / − / 0"),
            ("Volver a la biblioteca", "Esc"),
        ],
    },
];

/// Diálogo modal con todos los atajos.
pub fn render_shortcuts_dialog(ctx: &egui::Context, open: &mut bool) {
    if !*open {
        return;
    }
    if ctx.input(|input| input.key_pressed(Key::Escape)) {
        *open = false;
        return;
    }
    if draw_backdrop(ctx, "shortcuts_backdrop") {
        *open = false;
        return;
    }

    egui::Area::new(Id::new("shortcuts_dialog"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            egui::Frame::none()
                .fill(Theme::bg_surface())
                .stroke(Stroke::new(1.0_f32, Theme::border_card()))
                .rounding(Rounding::same(crate::theme::RADIUS_CARD))
                .inner_margin(egui::Margin::same(20.0))
                .show(ui, |ui| {
                    ui.set_width(640.0);
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new("Atajos de teclado")
                                    .size(19.0)
                                    .strong()
                                    .color(Theme::text_primary()),
                            );
                            ui.label(
                                RichText::new("Toda acción se puede alcanzar sin ratón.")
                                    .size(11.0)
                                    .color(Theme::text_secondary()),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(format!("{}  Cerrar", icons::X))
                                            .size(11.0)
                                            .color(Theme::text_primary()),
                                    )
                                    .fill(Theme::bg_card())
                                    .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                                    .rounding(Rounding::same(crate::theme::RADIUS_CONTROL)),
                                )
                                .clicked()
                            {
                                *open = false;
                            }
                        });
                    });

                    ui.add_space(12.0);
                    egui::ScrollArea::vertical()
                        .max_height(420.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for group in SHORTCUT_GROUPS {
                                ui.add_space(6.0);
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
                            }
                        });

                    crate::theme::hairline_divider_spaced(ui, 4.0);
                    ui.add_space(6.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Entendido")
                                        .size(12.0)
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .fill(Theme::accent_fill())
                                .rounding(Rounding::same(crate::theme::RADIUS_CONTROL)),
                            )
                            .clicked()
                        {
                            *open = false;
                        }
                    });
                });
        });
}

pub(crate) fn shortcut_row(ui: &mut egui::Ui, label: &str, keys: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(11.5).color(Theme::text_primary()));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            for key in keys.split_whitespace().rev() {
                if key == "/" {
                    ui.label(RichText::new("/").size(10.0).color(Theme::text_muted()));
                } else {
                    keycap(ui, key);
                }
            }
        });
    });
    ui.add_space(3.0);
}

/// Etiqueta del tema de hoja para los ajustes.
///
/// Se mantiene aquí para no depender del orden de `ReaderTheme` en la UI.
#[must_use]
pub const fn reader_theme_name(theme: ReaderTheme) -> &'static str {
    match theme {
        ReaderTheme::Light => "Original",
        ReaderTheme::DarkSoft => "Oscuro suave",
        ReaderTheme::DarkInverted => "Oscuro invertido",
        ReaderTheme::Sepia => "Sepia",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_offers_export_page_only_in_reader_with_pages() {
        let reader_ctx = PaletteContext {
            in_reader: true,
            total_pages: 5,
            fullscreen: false,
            doc_read: false,
            ingest_paused: false,
        };
        let list = items("exportar", &[], reader_ctx);
        assert!(
            list.iter()
                .any(|item| item.action == PaletteAction::ExportPage),
            "faltó ExportPage en la paleta del lector"
        );
        let read_items = items("leído", &[], reader_ctx);
        assert!(
            read_items.iter().any(|item| {
                item.action == PaletteAction::ToggleRead
                    && item.label == "Marcar documento como leído"
            }),
            "faltó ToggleRead en la paleta del lector"
        );
        let read_done_ctx = PaletteContext {
            doc_read: true,
            ..reader_ctx
        };
        assert!(items("no leído", &[], read_done_ctx).iter().any(|item| {
            item.action == PaletteAction::ToggleRead
                && item.label == "Marcar documento como no leído"
        }));

        let empty_ctx = PaletteContext {
            in_reader: true,
            total_pages: 0,
            fullscreen: false,
            doc_read: false,
            ingest_paused: false,
        };
        assert!(
            !items("exportar", &[], empty_ctx)
                .iter()
                .any(|item| item.action == PaletteAction::ExportPage)
        );
        assert!(
            !items("exportar", &[], PaletteContext::default())
                .iter()
                .any(|item| item.action == PaletteAction::ExportPage)
        );
    }
}
