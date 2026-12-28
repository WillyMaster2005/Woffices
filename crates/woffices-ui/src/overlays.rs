//! Capas de la interfaz: paleta de comandos y diálogo de atajos.
//!
//! Las capas no ejecutan nada: devuelven una [`PaletteAction`] y el anfitrión
//! decide. Solo se anuncian los atajos que el binario atiende de verdad; una
//! lista que promete teclas sin efecto es peor que una lista corta.

use egui::{
    Align, Align2, Color32, FontId, Id, Key, Layout, Order, RichText, Rounding, Sense, Stroke, Vec2,
};
use woffices_core::ReaderTheme;

use crate::i18n::tr;
use crate::icons;
use crate::library::LibraryDocument;
use crate::settings::UiThemePreference;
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
    /// Cambia la superficie general de la interfaz.
    SetUiTheme(UiThemePreference),
    /// Cambia la apariencia del papel en el lector.
    SetPageTheme(ReaderTheme),
    /// Alterna el modo lectura inmersivo en pantalla completa.
    ToggleFullscreen,
    /// Cierra la pestaña activa del lector.
    CloseTab,
    /// Exporta la página actual del lector como imagen PNG (`RF-LEC-07`).
    ExportPage,
    /// Abre el diálogo de impresión (`Ctrl + P`, ADR-0020).
    Print,
    /// Abre el diálogo para extraer un rango de páginas a un PDF nuevo.
    ExtractPages,
    /// Abre los selectores para unir varios PDFs en un único archivo.
    MergePdfs,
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

    fn label(self) -> &'static str {
        match self {
            Self::Import => tr("Importar carpeta…", "Import folder…"),
            Self::Search => tr("Buscar en la biblioteca", "Search library"),
            Self::Library => tr("Ir a la biblioteca", "Go to library"),
            Self::Recent => tr("Documentos recientes", "Recent documents"),
            Self::Favorites => tr("Favoritos", "Favorites"),
            Self::Settings => tr("Ajustes", "Settings"),
            Self::Onboarding => tr("Primeros pasos", "Getting started"),
            Self::Reconcile => tr("Reconciliar biblioteca", "Reconcile library"),
            Self::Shortcuts => tr("Ver atajos de teclado", "View keyboard shortcuts"),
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

    fn subtitle(self) -> &'static str {
        match self {
            Self::Import => tr("Añadir PDF a la biblioteca", "Add PDFs to the library"),
            Self::Search => tr(
                "Título, autor o contenido indexado",
                "Title, author, or indexed content",
            ),
            Self::Library => tr("Todos los documentos", "All documents"),
            Self::Recent => tr("Últimos abiertos", "Recently opened"),
            Self::Favorites => tr("Marcados con estrella", "Starred items"),
            Self::Settings => tr(
                "Apariencia, biblioteca y lector",
                "Appearance, library, and reader",
            ),
            Self::Onboarding => tr("Recorrido de configuración", "Setup walkthrough"),
            Self::Reconcile => tr("Comprobar archivos movidos", "Check for moved files"),
            Self::Shortcuts => tr("Todas las combinaciones", "All shortcuts"),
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
            group: tr("LECTOR", "READER"),
            action: PaletteAction::GotoPage(page_idx),
            icon: icons::BOOK_OPEN,
            label: if crate::i18n::is_english() {
                format!("Go to page {}", page_idx + 1)
            } else {
                format!("Ir a la página {}", page_idx + 1)
            },
            subtitle: if crate::i18n::is_english() {
                format!("Jump directly from 1 to {}", context.total_pages)
            } else {
                format!("Salto directo de 1 a {}", context.total_pages)
            },
            keys: "Enter",
        });
    }

    push_if_matches(
        &mut items,
        &needle,
        Item {
            group: tr("DOCUMENTO", "DOCUMENT"),
            action: PaletteAction::MergePdfs,
            icon: icons::FILE_PLUS,
            label: tr("Unir varios PDFs…", "Merge multiple PDFs…").to_owned(),
            subtitle: tr(
                "Combina dos o más archivos PDF en una copia nueva",
                "Combines two or more PDF files into a new copy",
            )
            .to_owned(),
            keys: "",
        },
    );

    if context.in_reader {
        push_if_matches(
            &mut items,
            &needle,
            Item {
                group: tr("LECTOR", "READER"),
                action: PaletteAction::ToggleFullscreen,
                icon: icons::CORNERS_OUT,
                label: if context.fullscreen {
                    tr(
                        "Salir de modo lectura inmersivo",
                        "Exit immersive reading mode",
                    )
                } else {
                    tr("Modo lectura inmersivo", "Immersive reading mode")
                }
                .to_owned(),
                subtitle: tr(
                    "Pantalla completa sin distracciones",
                    "Distraction-free fullscreen",
                )
                .to_owned(),
                keys: "F11",
            },
        );
        push_if_matches(
            &mut items,
            &needle,
            Item {
                group: tr("LECTOR", "READER"),
                action: PaletteAction::CloseTab,
                icon: icons::X,
                label: tr("Cerrar pestaña actual", "Close current tab").to_owned(),
                subtitle: tr(
                    "Cierra el documento abierto en esta pestaña",
                    "Closes the document open in this tab",
                )
                .to_owned(),
                keys: "Ctrl W",
            },
        );
        if context.total_pages > 0 {
            push_if_matches(
                &mut items,
                &needle,
                Item {
                    group: tr("LECTOR", "READER"),
                    action: PaletteAction::Print,
                    icon: icons::PRINTER,
                    label: tr("Imprimir documento…", "Print document…").to_owned(),
                    subtitle: tr(
                        "Envía el PDF directo a una impresora local o Microsoft Print to PDF",
                        "Sends the PDF straight to a local printer or Microsoft Print to PDF",
                    )
                    .to_owned(),
                    keys: "Ctrl P",
                },
            );
            push_if_matches(
                &mut items,
                &needle,
                Item {
                    group: tr("LECTOR", "READER"),
                    action: PaletteAction::ExportPage,
                    icon: icons::IMAGE,
                    label: tr(
                        "Exportar página actual como PNG",
                        "Export current page as PNG",
                    )
                    .to_owned(),
                    subtitle: tr(
                        "Guarda la página visible con sus colores originales",
                        "Saves the visible page with original colors",
                    )
                    .to_owned(),
                    keys: "",
                },
            );
            if context.total_pages > 1 {
                push_if_matches(
                    &mut items,
                    &needle,
                    Item {
                        group: tr("LECTOR", "READER"),
                        action: PaletteAction::ExtractPages,
                        icon: icons::FILE_TEXT,
                        label: tr("Extraer páginas a un PDF…", "Extract pages to a PDF…")
                            .to_owned(),
                        subtitle: tr(
                            "Crea un PDF nuevo con un rango (p. ej. 1-3, 5)",
                            "Creates a new PDF from a range (e.g. 1-3, 5)",
                        )
                        .to_owned(),
                        keys: "",
                    },
                );
            }
            let (read_icon, read_label) = if context.doc_read {
                (
                    icons::BOOK_OPEN,
                    tr("Marcar documento como no leído", "Mark document as unread"),
                )
            } else {
                (
                    icons::CHECK,
                    tr("Marcar documento como leído", "Mark document as read"),
                )
            };
            push_if_matches(
                &mut items,
                &needle,
                Item {
                    group: tr("LECTOR", "READER"),
                    action: PaletteAction::ToggleRead,
                    icon: read_icon,
                    label: read_label.to_owned(),
                    subtitle: tr(
                        "Actualiza la vista Sin leer de la biblioteca",
                        "Updates the library Unread view",
                    )
                    .to_owned(),
                    keys: "",
                },
            );
        }
        for (theme, title) in [
            (ReaderTheme::Light, tr("Papel claro", "Light paper")),
            (
                ReaderTheme::Sepia,
                tr("Papel sepia cálido", "Warm sepia paper"),
            ),
            (
                ReaderTheme::DarkSoft,
                tr("Papel oscuro suave", "Soft dark paper"),
            ),
            (
                ReaderTheme::DarkInverted,
                tr("Papel alto contraste", "High-contrast paper"),
            ),
        ] {
            push_if_matches(
                &mut items,
                &needle,
                Item {
                    group: tr("APARIENCIA", "APPEARANCE"),
                    action: PaletteAction::SetPageTheme(theme),
                    icon: icons::SWATCHES,
                    label: title.to_owned(),
                    subtitle: tr(
                        "Cambia el tono de las hojas del lector",
                        "Changes reader page tone",
                    )
                    .to_owned(),
                    keys: "",
                },
            );
        }
    }

    for (pref, icon, label, subtitle) in [
        (
            UiThemePreference::System,
            icons::CIRCLE_HALF,
            tr("Tema: Sistema", "Theme: System"),
            tr(
                "Sigue la preferencia de Windows (claro u oscuro)",
                "Follows Windows preference (light or dark)",
            ),
        ),
        (
            UiThemePreference::Dark,
            icons::MOON,
            tr("Tema: Obsidiana", "Theme: Obsidian"),
            tr(
                "Oscuro neutro calibrado para uso general",
                "Calibrated neutral dark for everyday use",
            ),
        ),
        (
            UiThemePreference::WarmDark,
            icons::MOON,
            tr("Tema: Noche cálida", "Theme: Warm night"),
            tr(
                "Oscuro espresso para lectura nocturna",
                "Warm espresso dark for night reading",
            ),
        ),
        (
            UiThemePreference::Light,
            icons::SUN,
            tr("Tema: Papel claro", "Theme: Warm paper"),
            tr(
                "Claro cálido tipo marfil para lectura diurna",
                "Warm ivory light for daytime reading",
            ),
        ),
    ] {
        push_if_matches(
            &mut items,
            &needle,
            Item {
                group: tr("APARIENCIA", "APPEARANCE"),
                action: PaletteAction::SetUiTheme(pref),
                icon,
                label: label.to_owned(),
                subtitle: subtitle.to_owned(),
                keys: "",
            },
        );
    }

    for command in Command::ALL {
        push_if_matches(
            &mut items,
            &needle,
            Item {
                group: tr("NAVEGACIÓN", "NAVIGATION"),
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
            tr(
                "Reanudar ingesta en segundo plano",
                "Resume background ingestion",
            ),
            tr(
                "Reactiva vigilancia, reconciliaciones y extracción de texto",
                "Re-enables watching, reconciliation, and text extraction",
            ),
        )
    } else {
        (
            icons::PAUSE,
            tr(
                "Pausar ingesta en segundo plano",
                "Pause background ingestion",
            ),
            tr(
                "Detiene tareas automáticas hasta reanudarlas",
                "Stops automatic background tasks until resumed",
            ),
        )
    };
    push_if_matches(
        &mut items,
        &needle,
        Item {
            group: tr("BIBLIOTECA", "LIBRARY"),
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
            label: if crate::i18n::is_english() {
                format!("Open “{}”", doc.title)
            } else {
                format!("Abrir «{}»", doc.title)
            },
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
                let frame = egui::Frame::none()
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
                                .hint_text(tr(
                                    "Escribe un comando o busca un documento…",
                                    "Type a command or search for a document…",
                                ))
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
                crate::theme::paint_top_highlight(
                    ui.painter(),
                    frame.response.rect,
                    crate::theme::RADIUS_CARD,
                );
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
            ("Imprimir documento", "Ctrl P"),
            ("Zoom", "Ctrl + / − / 0"),
            ("Volver a la biblioteca", "Esc"),
        ],
    },
];

/// Traduce el título de un grupo de [`SHORTCUT_GROUPS`].
#[must_use]
pub fn shortcut_group_title(title: &'static str) -> &'static str {
    match title {
        "Biblioteca" => tr("Biblioteca", "Library"),
        "Lector" => tr("Lector", "Reader"),
        other => other,
    }
}

/// Traduce la descripción de un atajo dentro de [`SHORTCUT_GROUPS`].
#[must_use]
pub fn shortcut_row_label(label: &'static str) -> &'static str {
    match label {
        "Paleta de comandos" => tr("Paleta de comandos", "Command palette"),
        "Importar carpeta" => tr("Importar carpeta", "Import folder"),
        "Ajustes" => tr("Ajustes", "Settings"),
        "Buscar en la biblioteca" => tr("Buscar en la biblioteca", "Search library"),
        "Reconciliar biblioteca" => tr("Reconciliar biblioteca", "Reconcile library"),
        "Modo lectura inmersivo" => tr("Modo lectura inmersivo", "Immersive reading mode"),
        "Vista a doble página" => tr("Vista a doble página", "Two-page view"),
        "Atajos de teclado" => tr("Atajos de teclado", "Keyboard shortcuts"),
        "Cerrar capa o volver" => tr("Cerrar capa o volver", "Close overlay or go back"),
        "Abrir documento" => tr("Abrir documento", "Open document"),
        "Ver detalles" => tr("Ver detalles", "View details"),
        "Cuadrícula / lista" => tr("Cuadrícula / lista", "Grid / list"),
        "Selección múltiple" => tr("Selección múltiple", "Multiple selection"),
        "Página siguiente / anterior" => tr("Página siguiente / anterior", "Next / previous page"),
        "Desplazar" => tr("Desplazar", "Scroll"),
        "Índice del documento" => tr("Índice del documento", "Document outline"),
        "Imprimir documento" => tr("Imprimir documento", "Print document"),
        "Volver a la biblioteca" => tr("Volver a la biblioteca", "Back to library"),
        other => other,
    }
}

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
            let frame = egui::Frame::none()
                .fill(Theme::bg_surface())
                .stroke(Stroke::new(1.0_f32, Theme::border_card()))
                .rounding(Rounding::same(crate::theme::RADIUS_CARD))
                .inner_margin(egui::Margin::same(20.0))
                .show(ui, |ui| {
                    ui.set_width(640.0);
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(tr("Atajos de teclado", "Keyboard shortcuts"))
                                    .size(19.0)
                                    .strong()
                                    .color(Theme::text_primary()),
                            );
                            ui.label(
                                RichText::new(tr(
                                    "Toda acción se puede alcanzar sin ratón.",
                                    "Every action is reachable without a mouse.",
                                ))
                                .size(11.0)
                                .color(Theme::text_secondary()),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(format!(
                                            "{}  {}",
                                            icons::X,
                                            tr("Cerrar", "Close")
                                        ))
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
                                    RichText::new(shortcut_group_title(group.title).to_uppercase())
                                        .size(9.5)
                                        .strong()
                                        .color(Theme::text_muted()),
                                );
                                ui.add_space(4.0);
                                for (label, keys) in group.rows {
                                    shortcut_row(ui, shortcut_row_label(label), keys);
                                }
                            }
                        });

                    crate::theme::hairline_divider_spaced(ui, 4.0);
                    ui.add_space(6.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(tr("Entendido", "Got it"))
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
            crate::theme::paint_top_highlight(
                ui.painter(),
                frame.response.rect,
                crate::theme::RADIUS_CARD,
            );
        });
}

/// Diálogo modal con la licencia propia y los avisos de software de terceros.
pub fn render_licenses_dialog(
    ctx: &egui::Context,
    open: &mut bool,
    app_license: &str,
    third_party: &str,
) {
    if !*open {
        return;
    }
    if ctx.input(|input| input.key_pressed(Key::Escape)) {
        *open = false;
        return;
    }
    if draw_backdrop(ctx, "licenses_backdrop") {
        *open = false;
        return;
    }

    egui::Area::new(Id::new("licenses_dialog"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            let frame = egui::Frame::none()
                .fill(Theme::bg_surface())
                .stroke(Stroke::new(1.0_f32, Theme::border_card()))
                .rounding(Rounding::same(crate::theme::RADIUS_CARD))
                .inner_margin(egui::Margin::same(20.0))
                .show(ui, |ui| {
                    let width = (ctx.screen_rect().width() - 80.0).clamp(420.0, 760.0);
                    ui.set_width(width);
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(tr(
                                    "Licencias y avisos de terceros",
                                    "Licenses and third-party notices",
                                ))
                                .size(19.0)
                                .strong()
                                .color(Theme::text_primary()),
                            );
                            ui.label(
                                RichText::new(tr(
                                    "Woffices Docs (MIT), PDFium, fuentes SIL OFL 1.1 y crates de Rust.",
                                    "Woffices Docs (MIT), PDFium, SIL OFL 1.1 fonts, and Rust crates.",
                                ))
                                .size(11.0)
                                .color(Theme::text_secondary()),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(format!(
                                            "{}  {}",
                                            icons::X,
                                            tr("Cerrar", "Close")
                                        ))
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
                        .id_salt("licenses_scroll")
                        .max_height(420.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(tr("WOFFICES DOCS (MIT)", "WOFFICES DOCS (MIT)"))
                                    .size(9.5)
                                    .strong()
                                    .color(Theme::text_muted()),
                            );
                            ui.add_space(4.0);
                            egui::Frame::none()
                                .fill(Theme::bg_card())
                                .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                                .rounding(Rounding::same(crate::theme::RADIUS_CONTROL))
                                .inner_margin(egui::Margin::same(10.0))
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(app_license)
                                                .monospace()
                                                .size(10.0)
                                                .color(Theme::text_primary()),
                                        )
                                        .wrap()
                                        .selectable(true),
                                    );
                                });
                            ui.add_space(12.0);
                            ui.label(
                                RichText::new(tr(
                                    "COMPONENTES DE TERCEROS",
                                    "THIRD-PARTY COMPONENTS",
                                ))
                                .size(9.5)
                                .strong()
                                .color(Theme::text_muted()),
                            );
                            ui.add_space(4.0);
                            egui::Frame::none()
                                .fill(Theme::bg_card())
                                .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                                .rounding(Rounding::same(crate::theme::RADIUS_CONTROL))
                                .inner_margin(egui::Margin::same(10.0))
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(third_party)
                                                .monospace()
                                                .size(9.5)
                                                .color(Theme::text_secondary()),
                                        )
                                        .wrap()
                                        .selectable(true),
                                    );
                                });
                        });

                    crate::theme::hairline_divider_spaced(ui, 4.0);
                    ui.add_space(6.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(tr("Cerrar", "Close"))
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
            crate::theme::paint_top_highlight(
                ui.painter(),
                frame.response.rect,
                crate::theme::RADIUS_CARD,
            );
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
pub fn reader_theme_name(theme: ReaderTheme) -> &'static str {
    match theme {
        ReaderTheme::Light => tr("Original", "Light"),
        ReaderTheme::DarkSoft => tr("Oscuro suave", "Soft dark"),
        ReaderTheme::DarkInverted => tr("Oscuro invertido", "Inverted dark"),
        ReaderTheme::Sepia => "Sepia",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_offers_export_page_only_in_reader_with_pages() {
        crate::i18n::set_locale(crate::i18n::Locale::Es);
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
        assert!(
            items("extraer", &[], reader_ctx)
                .iter()
                .any(|item| item.action == PaletteAction::ExtractPages)
        );
        assert!(
            items("unir", &[], PaletteContext::default())
                .iter()
                .any(|item| item.action == PaletteAction::MergePdfs)
        );
    }

    #[test]
    fn palette_lists_all_four_ui_themes_and_finds_warm_night() {
        crate::i18n::set_locale(crate::i18n::Locale::Es);
        let ctx = PaletteContext::default();

        let noche = items("noche", &[], ctx);
        assert!(
            noche
                .iter()
                .any(|item| item.action == PaletteAction::SetUiTheme(UiThemePreference::WarmDark)),
            "faltó Noche cálida al buscar «noche»"
        );

        let oscuro = items("oscuro", &[], ctx);
        assert!(
            oscuro
                .iter()
                .any(|item| item.action == PaletteAction::SetUiTheme(UiThemePreference::Dark))
                && oscuro
                    .iter()
                    .any(|item| item.action
                        == PaletteAction::SetUiTheme(UiThemePreference::WarmDark)),
            "al buscar «oscuro» deben aparecer Obsidiana y Noche cálida"
        );

        let claro = items("claro", &[], ctx);
        assert!(
            claro
                .iter()
                .any(|item| item.action == PaletteAction::SetUiTheme(UiThemePreference::Light)),
            "faltó Papel claro al buscar «claro»"
        );
    }

    #[test]
    fn licenses_dialog_renders_texts_when_open_and_stays_silent_when_closed() {
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                Vec2::new(1200.0, 800.0),
            )),
            ..egui::RawInput::default()
        };

        let mut closed = false;
        let out_closed = ctx.run(input(), |ctx| {
            render_licenses_dialog(ctx, &mut closed, "APP_LICENSE_SENTINEL", "TP_SENTINEL");
        });
        assert!(out_closed.shapes.is_empty());

        let mut open = true;
        let mut draw = |ctx: &egui::Context| {
            render_licenses_dialog(ctx, &mut open, "APP_LICENSE_SENTINEL", "TP_SENTINEL");
        };
        let _ = ctx.run(input(), &mut draw);
        let output = ctx.run(input(), &mut draw);
        let mut texts = Vec::new();
        for clipped in output.shapes {
            if let egui::epaint::Shape::Text(text) = clipped.shape {
                texts.push(text.galley.text().to_owned());
            }
        }
        assert!(texts.iter().any(|t| t.contains("APP_LICENSE_SENTINEL")));
        assert!(texts.iter().any(|t| t.contains("TP_SENTINEL")));
        assert!(open);
    }
}
