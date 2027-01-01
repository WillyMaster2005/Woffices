//! Capas de la interfaz: paleta de comandos y diálogo de atajos.
//!
//! Las capas no ejecutan nada: devuelven una [`PaletteAction`] y el anfitrión
//! decide. Solo se anuncian los atajos que el binario atiende de verdad; una
//! lista que promete teclas sin efecto es peor que una lista corta.

use std::borrow::Cow;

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
const PALETTE_ROW_HEIGHT: f32 = 46.0;
const MAX_DOCUMENT_SUGGESTIONS: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
struct PaletteCacheKey {
    query: String,
    locale: crate::i18n::Locale,
    context: PaletteContext,
    epoch: (u64, u64, usize, u64),
}

/// Estado efímero de la paleta.
#[derive(Clone, Debug, Default)]
pub struct PaletteState {
    /// Si la capa está abierta.
    pub open: bool,
    /// Texto escrito por el usuario.
    pub query: String,
    /// Elemento bajo el cursor de teclado.
    pub active: usize,
    cache_key: Option<PaletteCacheKey>,
    cached_items: Vec<Item>,
    #[cfg(test)]
    cache_builds: u64,
}

/// Contexto actual de la aplicación para ofrecer comandos relevantes en la paleta.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PaletteContext {
    pub in_reader: bool,
    pub total_pages: usize,
    pub fullscreen: bool,
    pub presentation_mode: bool,
    pub book_mode: bool,
    pub split_open: bool,
    pub split_sync: bool,
    pub edit_mode: bool,
    pub view_rotation_deg: u16,
    pub doc_read: bool,
    pub ingest_paused: bool,
}

/// Pestaña abierta expuesta a la paleta de comandos (`Ctrl + K`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaletteTabItem<'a> {
    pub index: usize,
    pub title: &'a str,
    pub path: &'a str,
    pub active: bool,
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
    /// Alterna el modo presentación sin HUD (`F5`).
    TogglePresentation,
    /// Alterna el Modo libro / Hojear (`B`).
    ToggleBookMode,
    /// Alterna la vista dividida del lector (`Ctrl + \`).
    ToggleSplit,
    /// Activa o desactiva el scroll sincronizado en vista dividida.
    ToggleSplitSync,
    /// Intercambia los paneles izquierdo y derecho en vista dividida.
    SwapSplitPanes,
    /// Abre un archivo PDF externo en el panel derecho de vista dividida.
    OpenSplitFile,
    /// Rota la vista del lector +90° temporalmente sin modificar el archivo.
    RotateViewCw,
    /// Restablece la rotación temporal de vista a `0°`.
    ResetViewRotation,
    /// Cierra la pestaña activa del lector.
    CloseTab,
    /// Cambia a una pestaña abierta por su índice.
    SwitchTab(usize),
    /// Cierra una pestaña abierta por su índice.
    CloseTabAt(usize),
    /// Cierra todas las pestañas abiertas (conservando las fijadas).
    CloseAllTabs,
    /// Fija o desfija la pestaña activa en formato compacto.
    TogglePinActiveTab,
    /// Abre el diálogo de sesiones listo para guardar las pestañas actuales.
    SaveStudySession,
    /// Abre el gestor de sesiones de estudio guardadas.
    OpenStudySessions,
    /// Restaura una sesión de estudio por su ID (conservando las fijadas actuales).
    RestoreStudySession(String),
    /// Exporta la página actual del lector como imagen PNG (`RF-LEC-07`).
    ExportPage,
    /// Copia un enlace profundo `woffices-docs://` a la página actual.
    CopyPageLink,
    /// Exporta notas, marcados y marcadores personales a Markdown.
    ExportAnnotationsMarkdown,
    /// Exporta notas, marcados y marcadores personales a JSON.
    ExportAnnotationsJson,
    /// Exporta el texto completo del documento a Markdown.
    ExportTextMarkdown,
    /// Exporta el texto completo del documento a JSON.
    ExportTextJson,
    /// Ejecuta OCR local sobre el documento activo (`ADR-0022`).
    RunOcr,
    /// Guarda una copia PDF buscable con capa de texto OCR invisible (`3 Tr`).
    ExportSearchableOcrPdf,
    /// Abre el diálogo de impresión (`Ctrl + P`, ADR-0020).
    Print,
    /// Abre el diálogo para extraer un rango de páginas a un PDF nuevo.
    ExtractPages,
    /// Abre los selectores para unir varios PDFs en un único archivo.
    MergePdfs,
    /// Crea un PDF nuevo a partir de imágenes PNG/JPEG locales.
    PdfFromImages,
    /// Abre el diálogo para añadir una marca de agua de texto.
    WatermarkPdf,
    /// Abre el diálogo para numerar las páginas del PDF.
    PageNumbersPdf,
    /// Abre el diálogo para comprimir imágenes RGB al exportar copia.
    CompressPdfImages,
    /// Abre el diálogo guiado para resolver documentos duplicados (BLAKE3).
    ResolveDuplicates,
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

#[derive(Clone, Debug)]
struct Item {
    group: &'static str,
    action: PaletteAction,
    icon: &'static str,
    label: Cow<'static, str>,
    subtitle: Cow<'static, str>,
    keys: &'static str,
}

pub(crate) fn contains_ci(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if haystack.is_ascii() && needle_lower.is_ascii() {
        let h = haystack.as_bytes();
        let n = needle_lower.as_bytes();
        return h.len() >= n.len() && h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n));
    }
    haystack.to_lowercase().contains(needle_lower)
}

fn push_if_matches(items: &mut Vec<Item>, needle: &str, item: Item) {
    if needle.is_empty() || contains_ci(&item.label, needle) || contains_ci(&item.subtitle, needle)
    {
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

#[cfg(test)]
fn items(query: &str, documents: &[LibraryDocument], context: PaletteContext) -> Vec<Item> {
    items_with_tabs(query, documents, context, &[])
}

#[cfg(test)]
fn items_with_tabs(
    query: &str,
    documents: &[LibraryDocument],
    context: PaletteContext,
    open_tabs: &[PaletteTabItem<'_>],
) -> Vec<Item> {
    items_with_tabs_and_sessions(query, documents, context, open_tabs, &[])
}

fn items_with_tabs_and_sessions(
    query: &str,
    documents: &[LibraryDocument],
    context: PaletteContext,
    open_tabs: &[PaletteTabItem<'_>],
    sessions: &[crate::StudySessionItem<'_>],
) -> Vec<Item> {
    let needle = query.trim().to_lowercase();
    let mut items = Vec::new();

    if context.in_reader
        && let Some(page_idx) = parse_page_jump(query, context.total_pages)
    {
        items.push(Item {
            group: tr("LECTOR", "READER"),
            action: PaletteAction::GotoPage(page_idx),
            icon: icons::BOOK_OPEN,
            label: Cow::Owned(if crate::i18n::is_english() {
                format!("Go to page {}", page_idx + 1)
            } else {
                format!("Ir a la página {}", page_idx + 1)
            }),
            subtitle: Cow::Owned(if crate::i18n::is_english() {
                format!("Jump directly from 1 to {}", context.total_pages)
            } else {
                format!("Salto directo de 1 a {}", context.total_pages)
            }),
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
            label: Cow::Borrowed(tr("Unir varios PDFs…", "Merge multiple PDFs…")),
            subtitle: Cow::Borrowed(tr(
                "Combina dos o más archivos PDF en una copia nueva",
                "Combines two or more PDF files into a new copy",
            )),
            keys: "",
        },
    );
    push_if_matches(
        &mut items,
        &needle,
        Item {
            group: tr("DOCUMENTO", "DOCUMENT"),
            action: PaletteAction::PdfFromImages,
            icon: icons::IMAGE,
            label: Cow::Borrowed(tr("Crear PDF desde imágenes…", "Create PDF from images…")),
            subtitle: Cow::Borrowed(tr(
                "Combina archivos PNG o JPEG en un PDF nuevo",
                "Combines PNG or JPEG files into a new PDF",
            )),
            keys: "",
        },
    );
    push_if_matches(
        &mut items,
        &needle,
        Item {
            group: tr("BIBLIOTECA", "LIBRARY"),
            action: PaletteAction::ResolveDuplicates,
            icon: icons::COPY,
            label: Cow::Borrowed(tr("Resolver duplicados…", "Resolve duplicates…")),
            subtitle: Cow::Borrowed(tr(
                "Compara copias idénticas por hash BLAKE3 y limpia el catálogo",
                "Compares identical copies by BLAKE3 hash and cleans the catalog",
            )),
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
                label: Cow::Borrowed(if context.fullscreen {
                    tr(
                        "Salir de modo lectura inmersivo",
                        "Exit immersive reading mode",
                    )
                } else {
                    tr("Modo lectura inmersivo", "Immersive reading mode")
                }),
                subtitle: Cow::Borrowed(tr(
                    "Pantalla completa sin distracciones",
                    "Distraction-free fullscreen",
                )),
                keys: "F11",
            },
        );
        if context.total_pages > 0 {
            if !context.edit_mode {
                push_if_matches(
                    &mut items,
                    &needle,
                    Item {
                        group: tr("LECTOR", "READER"),
                        action: PaletteAction::RotateViewCw,
                        icon: icons::ARROW_CLOCKWISE,
                        label: Cow::Borrowed(tr(
                            "Rotar vista 90° (temporal)",
                            "Rotate view 90° (temporary)",
                        )),
                        subtitle: Cow::Borrowed(tr(
                            "Gira la visualización sin modificar el PDF",
                            "Rotates only the view without modifying the PDF",
                        )),
                        keys: "Ctrl Shift R",
                    },
                );
                if context.view_rotation_deg != 0 {
                    push_if_matches(
                        &mut items,
                        &needle,
                        Item {
                            group: tr("LECTOR", "READER"),
                            action: PaletteAction::ResetViewRotation,
                            icon: icons::ARROW_COUNTER_CLOCKWISE,
                            label: Cow::Borrowed(tr(
                                "Restablecer rotación de vista (0°)",
                                "Reset view rotation (0°)",
                            )),
                            subtitle: Cow::Borrowed(tr(
                                "Vuelve a la orientación original del PDF",
                                "Returns to the original PDF orientation",
                            )),
                            keys: "",
                        },
                    );
                }
            }
            push_if_matches(
                &mut items,
                &needle,
                Item {
                    group: tr("LECTOR", "READER"),
                    action: PaletteAction::CopyPageLink,
                    icon: icons::LINK_SIMPLE,
                    label: Cow::Borrowed(tr(
                        "Copiar enlace a esta página",
                        "Copy link to this page",
                    )),
                    subtitle: Cow::Borrowed(tr(
                        "Enlace woffices-docs:// para Obsidian, Notion o apuntes",
                        "woffices-docs:// link for Obsidian, Notion, or notes",
                    )),
                    keys: "",
                },
            );
            push_if_matches(
                &mut items,
                &needle,
                Item {
                    group: tr("LECTOR", "READER"),
                    action: PaletteAction::TogglePresentation,
                    icon: icons::PRESENTATION,
                    label: Cow::Borrowed(if context.presentation_mode {
                        tr("Salir del modo presentación", "Exit presentation mode")
                    } else {
                        tr("Modo presentación", "Presentation mode")
                    }),
                    subtitle: Cow::Borrowed(tr(
                        "Página ajustada a pantalla completa sin HUD",
                        "Page fit to fullscreen with no HUD",
                    )),
                    keys: "F5",
                },
            );
            push_if_matches(
                &mut items,
                &needle,
                Item {
                    group: tr("LECTOR", "READER"),
                    action: PaletteAction::ToggleBookMode,
                    icon: icons::BOOK,
                    label: Cow::Borrowed(if context.book_mode {
                        tr("Salir del modo libro", "Exit book mode")
                    } else {
                        tr("Modo libro (hojear)", "Book mode (flip)")
                    }),
                    subtitle: Cow::Borrowed(tr(
                        "Pliegos centrados con portada suelta opcional",
                        "Centered spreads with optional standalone cover",
                    )),
                    keys: "B",
                },
            );
            if !context.edit_mode {
                push_if_matches(
                    &mut items,
                    &needle,
                    Item {
                        group: tr("LECTOR", "READER"),
                        action: PaletteAction::ToggleSplit,
                        icon: icons::COLUMNS,
                        label: Cow::Borrowed(if context.split_open {
                            tr("Cerrar vista dividida", "Close split view")
                        } else {
                            tr("Vista dividida (lado a lado)", "Split view (side by side)")
                        }),
                        subtitle: Cow::Borrowed(tr(
                            "Compara dos páginas o dos PDFs en paralelo",
                            "Compare two pages or two PDFs side by side",
                        )),
                        keys: "Ctrl \\",
                    },
                );
                push_if_matches(
                    &mut items,
                    &needle,
                    Item {
                        group: tr("LECTOR", "READER"),
                        action: PaletteAction::OpenSplitFile,
                        icon: icons::FOLDER_OPEN,
                        label: Cow::Borrowed(tr(
                            "Abrir otro PDF en panel derecho…",
                            "Open another PDF in right pane…",
                        )),
                        subtitle: Cow::Borrowed(tr(
                            "Muestra un segundo archivo junto al documento actual",
                            "Shows a second file beside the current document",
                        )),
                        keys: "",
                    },
                );
            }
            if context.split_open && !context.edit_mode {
                push_if_matches(
                    &mut items,
                    &needle,
                    Item {
                        group: tr("LECTOR", "READER"),
                        action: PaletteAction::ToggleSplitSync,
                        icon: icons::LINK_SIMPLE,
                        label: Cow::Borrowed(if context.split_sync {
                            tr(
                                "Desactivar scroll sincronizado",
                                "Disable synchronized scroll",
                            )
                        } else {
                            tr("Sincronizar scroll", "Synchronize scroll")
                        }),
                        subtitle: Cow::Borrowed(tr(
                            "Conserva el desfase actual entre ambos paneles",
                            "Preserves the current offset between both panes",
                        )),
                        keys: "",
                    },
                );
                push_if_matches(
                    &mut items,
                    &needle,
                    Item {
                        group: tr("LECTOR", "READER"),
                        action: PaletteAction::SwapSplitPanes,
                        icon: icons::ARROWS_LEFT_RIGHT,
                        label: Cow::Borrowed(tr(
                            "Intercambiar paneles (izquierda ↔ derecha)",
                            "Swap panes (left ↔ right)",
                        )),
                        subtitle: Cow::Borrowed(tr(
                            "Invierte la posición y desplazamiento de ambos documentos",
                            "Swaps the position and scroll of both documents",
                        )),
                        keys: "",
                    },
                );
            }
        }
        push_if_matches(
            &mut items,
            &needle,
            Item {
                group: tr("LECTOR", "READER"),
                action: PaletteAction::CloseTab,
                icon: icons::X,
                label: Cow::Borrowed(tr("Cerrar pestaña actual", "Close current tab")),
                subtitle: Cow::Borrowed(tr(
                    "Cierra el documento abierto en esta pestaña",
                    "Closes the document open in this tab",
                )),
                keys: "Ctrl W",
            },
        );
        if context.total_pages > 0 {
            if !context.edit_mode {
                push_if_matches(
                    &mut items,
                    &needle,
                    Item {
                        group: tr("LECTOR", "READER"),
                        action: PaletteAction::RotateViewCw,
                        icon: icons::ARROW_CLOCKWISE,
                        label: Cow::Borrowed(tr(
                            "Rotar vista 90° (temporal)",
                            "Rotate view 90° (temporary)",
                        )),
                        subtitle: Cow::Borrowed(tr(
                            "Gira la visualización sin modificar el PDF",
                            "Rotates only the view without modifying the PDF",
                        )),
                        keys: "Ctrl Shift R",
                    },
                );
                if context.view_rotation_deg != 0 {
                    push_if_matches(
                        &mut items,
                        &needle,
                        Item {
                            group: tr("LECTOR", "READER"),
                            action: PaletteAction::ResetViewRotation,
                            icon: icons::ARROW_COUNTER_CLOCKWISE,
                            label: Cow::Borrowed(tr(
                                "Restablecer rotación de vista (0°)",
                                "Reset view rotation (0°)",
                            )),
                            subtitle: Cow::Borrowed(tr(
                                "Vuelve a la orientación original del PDF",
                                "Returns to the original PDF orientation",
                            )),
                            keys: "",
                        },
                    );
                }
            }
            push_if_matches(
                &mut items,
                &needle,
                Item {
                    group: tr("LECTOR", "READER"),
                    action: PaletteAction::Print,
                    icon: icons::PRINTER,
                    label: Cow::Borrowed(tr("Imprimir documento…", "Print document…")),
                    subtitle: Cow::Borrowed(tr(
                        "Envía el PDF directo a una impresora local o Microsoft Print to PDF",
                        "Sends the PDF straight to a local printer or Microsoft Print to PDF",
                    )),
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
                    label: Cow::Borrowed(tr(
                        "Exportar página actual como PNG",
                        "Export current page as PNG",
                    )),
                    subtitle: Cow::Borrowed(tr(
                        "Guarda la página visible con sus colores originales",
                        "Saves the visible page with original colors",
                    )),
                    keys: "",
                },
            );
            push_if_matches(
                &mut items,
                &needle,
                Item {
                    group: tr("LECTOR", "READER"),
                    action: PaletteAction::ExportTextMarkdown,
                    icon: icons::FILE_TEXT,
                    label: Cow::Borrowed(tr(
                        "Exportar texto completo a Markdown",
                        "Export full text to Markdown",
                    )),
                    subtitle: Cow::Borrowed(tr(
                        "Extrae el texto del PDF organizado por página en .md",
                        "Exports the PDF text organized by page as .md",
                    )),
                    keys: "",
                },
            );
            push_if_matches(
                &mut items,
                &needle,
                Item {
                    group: tr("LECTOR", "READER"),
                    action: PaletteAction::ExportTextJson,
                    icon: icons::ARROW_SQUARE_OUT,
                    label: Cow::Borrowed(tr(
                        "Exportar texto completo a JSON",
                        "Export full text to JSON",
                    )),
                    subtitle: Cow::Borrowed(tr(
                        "Extrae metadatos y texto por página en .json",
                        "Exports metadata and text per page as .json",
                    )),
                    keys: "",
                },
            );
            push_if_matches(
                &mut items,
                &needle,
                Item {
                    group: tr("LECTOR", "READER"),
                    action: PaletteAction::RunOcr,
                    icon: icons::FILE_TEXT,
                    label: Cow::Borrowed(tr("Reconocer texto (OCR)", "Recognize text (OCR)")),
                    subtitle: Cow::Borrowed(tr(
                        "Extrae texto de páginas escaneadas sin modificar el PDF",
                        "Extracts text from scanned pages without modifying the PDF",
                    )),
                    keys: "",
                },
            );
            push_if_matches(
                &mut items,
                &needle,
                Item {
                    group: tr("LECTOR", "READER"),
                    action: PaletteAction::ExportSearchableOcrPdf,
                    icon: icons::FLOPPY_DISK,
                    label: Cow::Borrowed(tr("Guardar copia con OCR…", "Save searchable OCR copy…")),
                    subtitle: Cow::Borrowed(tr(
                        "Incrusta texto invisible (3 Tr) en un PDF nuevo",
                        "Embeds invisible text (3 Tr) in a new PDF copy",
                    )),
                    keys: "",
                },
            );
            push_if_matches(
                &mut items,
                &needle,
                Item {
                    group: tr("LECTOR", "READER"),
                    action: PaletteAction::ExportAnnotationsMarkdown,
                    icon: icons::FILE_TEXT,
                    label: Cow::Borrowed(tr(
                        "Exportar notas y marcadores a Markdown",
                        "Export notes and bookmarks to Markdown",
                    )),
                    subtitle: Cow::Borrowed(tr(
                        "Genera apuntes agrupados por página en formato .md",
                        "Generates page-grouped study notes as a .md file",
                    )),
                    keys: "",
                },
            );
            push_if_matches(
                &mut items,
                &needle,
                Item {
                    group: tr("LECTOR", "READER"),
                    action: PaletteAction::ExportAnnotationsJson,
                    icon: icons::ARROW_SQUARE_OUT,
                    label: Cow::Borrowed(tr(
                        "Exportar notas y marcadores a JSON",
                        "Export notes and bookmarks to JSON",
                    )),
                    subtitle: Cow::Borrowed(tr(
                        "Exporta metadatos, anotaciones y marcadores estructurados",
                        "Exports structured metadata, annotations and bookmarks",
                    )),
                    keys: "",
                },
            );
            push_if_matches(
                &mut items,
                &needle,
                Item {
                    group: tr("DOCUMENTO", "DOCUMENT"),
                    action: PaletteAction::WatermarkPdf,
                    icon: icons::FILE_TEXT,
                    label: Cow::Borrowed(tr("Añadir marca de agua…", "Add watermark…")),
                    subtitle: Cow::Borrowed(tr(
                        "Estampa texto diagonal semitransparente en una copia nueva",
                        "Stamps translucent diagonal text into a new copy",
                    )),
                    keys: "",
                },
            );
            push_if_matches(
                &mut items,
                &needle,
                Item {
                    group: tr("DOCUMENTO", "DOCUMENT"),
                    action: PaletteAction::PageNumbersPdf,
                    icon: icons::LIST_NUMBERS,
                    label: Cow::Borrowed(tr("Numerar páginas…", "Number pages…")),
                    subtitle: Cow::Borrowed(tr(
                        "Añade numeración (1 / N) en una copia nueva",
                        "Adds page numbering (1 / N) into a new copy",
                    )),
                    keys: "",
                },
            );
            push_if_matches(
                &mut items,
                &needle,
                Item {
                    group: tr("DOCUMENTO", "DOCUMENT"),
                    action: PaletteAction::CompressPdfImages,
                    icon: icons::SCISSORS,
                    label: Cow::Borrowed(tr("Comprimir imágenes del PDF…", "Compress PDF images…")),
                    subtitle: Cow::Borrowed(tr(
                        "Re-codifica imágenes RGB grandes a JPEG en una copia nueva",
                        "Re-encodes large RGB images as JPEG in a new copy",
                    )),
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
                        label: Cow::Borrowed(tr(
                            "Extraer páginas a un PDF…",
                            "Extract pages to a PDF…",
                        )),
                        subtitle: Cow::Borrowed(tr(
                            "Crea un PDF nuevo con un rango (p. ej. 1-3, 5)",
                            "Creates a new PDF from a range (e.g. 1-3, 5)",
                        )),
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
                    label: Cow::Borrowed(read_label),
                    subtitle: Cow::Borrowed(tr(
                        "Actualiza la vista Sin leer de la biblioteca",
                        "Updates the library Unread view",
                    )),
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
                    label: Cow::Borrowed(title),
                    subtitle: Cow::Borrowed(tr(
                        "Cambia el tono de las hojas del lector",
                        "Changes reader page tone",
                    )),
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
                label: Cow::Borrowed(label),
                subtitle: Cow::Borrowed(subtitle),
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
                label: Cow::Borrowed(command.label()),
                subtitle: Cow::Borrowed(command.subtitle()),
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
            label: Cow::Borrowed(ingest_label),
            subtitle: Cow::Borrowed(ingest_sub),
            keys: "",
        },
    );

    if !open_tabs.is_empty() {
        push_if_matches(
            &mut items,
            &needle,
            Item {
                group: tr("PESTAÑAS ABIERTAS", "OPEN TABS"),
                action: PaletteAction::TogglePinActiveTab,
                icon: icons::PUSH_PIN,
                label: Cow::Borrowed(tr(
                    "Fijar o desfijar pestaña actual",
                    "Pin or unpin active tab",
                )),
                subtitle: Cow::Borrowed(tr(
                    "Mantiene el documento compacto al inicio de la barra",
                    "Keeps the document compact at the start of the tab bar",
                )),
                keys: "",
            },
        );
        push_if_matches(
            &mut items,
            &needle,
            Item {
                group: tr("SESIONES DE ESTUDIO", "STUDY SESSIONS"),
                action: PaletteAction::SaveStudySession,
                icon: icons::STACK_PLUS,
                label: Cow::Borrowed(tr("Guardar sesión de estudio…", "Save study session…")),
                subtitle: Cow::Borrowed(tr(
                    "Guarda las pestañas abiertas con su página exacta",
                    "Saves open tabs with their exact reading page",
                )),
                keys: "",
            },
        );
    }

    push_if_matches(
        &mut items,
        &needle,
        Item {
            group: tr("SESIONES DE ESTUDIO", "STUDY SESSIONS"),
            action: PaletteAction::OpenStudySessions,
            icon: icons::STACK,
            label: Cow::Borrowed(tr(
                "Gestionar sesiones de estudio…",
                "Manage study sessions…",
            )),
            subtitle: Cow::Owned(if crate::i18n::is_english() {
                format!("{} saved sessions", sessions.len())
            } else {
                format!("{} sesiones guardadas", sessions.len())
            }),
            keys: "",
        },
    );
    for session in sessions {
        let label = if crate::i18n::is_english() {
            format!("Restore session: {}", session.name)
        } else {
            format!("Restaurar sesión: {}", session.name)
        };
        let subtitle = if crate::i18n::is_english() {
            format!("{} tabs", session.tab_count)
        } else {
            format!("{} pestañas", session.tab_count)
        };
        if needle.is_empty()
            || contains_ci(&label, &needle)
            || contains_ci(session.name, &needle)
            || contains_ci("sesión", &needle)
            || contains_ci("sesion", &needle)
            || contains_ci("session", &needle)
        {
            items.push(Item {
                group: tr("SESIONES DE ESTUDIO", "STUDY SESSIONS"),
                action: PaletteAction::RestoreStudySession(session.id.to_owned()),
                icon: icons::STACK,
                label: Cow::Owned(label),
                subtitle: Cow::Owned(subtitle),
                keys: "",
            });
        }
    }

    if !open_tabs.is_empty() {
        let close_all_subtitle = if crate::i18n::is_english() {
            format!("Closes unpinned tabs ({} open)", open_tabs.len())
        } else {
            format!("Cierra pestañas no fijadas ({} abiertas)", open_tabs.len())
        };
        push_if_matches(
            &mut items,
            &needle,
            Item {
                group: tr("PESTAÑAS ABIERTAS", "OPEN TABS"),
                action: PaletteAction::CloseAllTabs,
                icon: icons::X_CIRCLE,
                label: Cow::Borrowed(tr("Cerrar todas las pestañas", "Close all tabs")),
                subtitle: Cow::Owned(close_all_subtitle),
                keys: "",
            },
        );
        let tab_keyword = needle.is_empty()
            || contains_ci("pestañas", &needle)
            || contains_ci("pestaña", &needle)
            || contains_ci("tabs", &needle)
            || contains_ci("tab", &needle)
            || contains_ci("abiertas", &needle)
            || contains_ci("open", &needle);
        let close_keyword = contains_ci("cerrar", &needle) || contains_ci("close", &needle);
        for tab in open_tabs {
            let clean_title = crate::display::clean_display_title(tab.title);
            let matches_tab =
                tab_keyword || contains_ci(clean_title, &needle) || contains_ci(tab.path, &needle);
            if matches_tab || close_keyword {
                if matches_tab {
                    let subtitle = if tab.active {
                        if crate::i18n::is_english() {
                            format!("Active · {}", tab.path)
                        } else {
                            format!("Activa · {}", tab.path)
                        }
                    } else {
                        tab.path.to_owned()
                    };
                    items.push(Item {
                        group: tr("PESTAÑAS ABIERTAS", "OPEN TABS"),
                        action: PaletteAction::SwitchTab(tab.index),
                        icon: if tab.active {
                            icons::BOOK_OPEN
                        } else {
                            icons::FILE_PDF
                        },
                        label: Cow::Owned(if crate::i18n::is_english() {
                            format!("Switch to tab: {clean_title}")
                        } else {
                            format!("Ir a pestaña: {clean_title}")
                        }),
                        subtitle: Cow::Owned(subtitle),
                        keys: "",
                    });
                }
                if !needle.is_empty()
                    && (close_keyword
                        || contains_ci(clean_title, &needle)
                        || contains_ci(tab.path, &needle))
                {
                    items.push(Item {
                        group: tr("PESTAÑAS ABIERTAS", "OPEN TABS"),
                        action: PaletteAction::CloseTabAt(tab.index),
                        icon: icons::X,
                        label: Cow::Owned(if crate::i18n::is_english() {
                            format!("Close tab: {clean_title}")
                        } else {
                            format!("Cerrar pestaña: {clean_title}")
                        }),
                        subtitle: Cow::Owned(tab.path.to_owned()),
                        keys: "",
                    });
                }
            }
        }
    }

    let mut shown = 0;
    for doc in documents {
        if shown >= MAX_DOCUMENT_SUGGESTIONS {
            break;
        }
        let author = doc
            .author
            .as_deref()
            .unwrap_or_else(|| tr("Sin autor", "Unknown author"));
        if !needle.is_empty()
            && !contains_ci(&doc.title, &needle)
            && !contains_ci(author, &needle)
            && !contains_ci(&doc.path, &needle)
        {
            continue;
        }
        shown += 1;
        items.push(Item {
            group: tr("DOCUMENTOS", "DOCUMENTS"),
            action: PaletteAction::Open(doc.id.clone()),
            icon: icons::FILE_PDF,
            label: Cow::Owned(if crate::i18n::is_english() {
                format!("Open “{}”", doc.title)
            } else {
                format!("Abrir «{}»", doc.title)
            }),
            subtitle: Cow::Owned(if crate::i18n::is_english() {
                format!("{author} · {} pages", doc.page_count)
            } else {
                format!("{author} · {} páginas", doc.page_count)
            }),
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
    open_tabs: &[PaletteTabItem<'_>],
) -> Option<PaletteAction> {
    render_palette_with_sessions(ctx, state, documents, context, open_tabs, &[])
}

/// Dibuja la paleta incluyendo sesiones de estudio guardadas.
pub fn render_palette_with_sessions(
    ctx: &egui::Context,
    state: &mut PaletteState,
    documents: &[LibraryDocument],
    context: PaletteContext,
    open_tabs: &[PaletteTabItem<'_>],
    sessions: &[crate::StudySessionItem<'_>],
) -> Option<PaletteAction> {
    render_palette_inner(ctx, state, documents, context, open_tabs, sessions, None)
}

/// Dibuja la paleta reutilizando el resultado filtrado mientras no cambien
/// `query`, idioma, contexto ni `cache_epoch` (`catalog`, `tabs`, `active`, `sessions`).
pub fn render_palette_cached(
    ctx: &egui::Context,
    state: &mut PaletteState,
    documents: &[LibraryDocument],
    context: PaletteContext,
    open_tabs: &[PaletteTabItem<'_>],
    sessions: &[crate::StudySessionItem<'_>],
    cache_epoch: (u64, u64, usize, u64),
) -> Option<PaletteAction> {
    render_palette_inner(
        ctx,
        state,
        documents,
        context,
        open_tabs,
        sessions,
        Some(cache_epoch),
    )
}

fn render_palette_inner(
    ctx: &egui::Context,
    state: &mut PaletteState,
    documents: &[LibraryDocument],
    context: PaletteContext,
    open_tabs: &[PaletteTabItem<'_>],
    sessions: &[crate::StudySessionItem<'_>],
    cache_epoch: Option<(u64, u64, usize, u64)>,
) -> Option<PaletteAction> {
    if !state.open {
        return None;
    }

    let uncached_entries;
    let entries: &[Item] = if let Some(epoch) = cache_epoch {
        let locale = crate::i18n::current_locale();
        let is_hit = state.cache_key.as_ref().is_some_and(|key| {
            key.query == state.query
                && key.locale == locale
                && key.context == context
                && key.epoch == epoch
        });
        if !is_hit {
            state.cached_items =
                items_with_tabs_and_sessions(&state.query, documents, context, open_tabs, sessions);
            state.cache_key = Some(PaletteCacheKey {
                query: state.query.clone(),
                locale,
                context,
                epoch,
            });
            #[cfg(test)]
            {
                state.cache_builds += 1;
            }
        }
        &state.cached_items
    } else {
        uncached_entries =
            items_with_tabs_and_sessions(&state.query, documents, context, open_tabs, sessions);
        &uncached_entries
    };
    let active = &mut state.active;
    let query = &mut state.query;
    if entries.is_empty() {
        *active = 0;
    } else if *active >= entries.len() {
        *active = entries.len() - 1;
    }

    let mut chosen = None;
    let mut close = false;
    let mut arrow_moved = false;
    let mut reset_scroll = false;
    let mut pointer_moved = false;

    ctx.input(|input| {
        pointer_moved = input.pointer.delta().length_sq() > 0.25;
        if input.key_pressed(Key::Escape) {
            close = true;
        }
        if !entries.is_empty() {
            if input.key_pressed(Key::ArrowDown) {
                *active = (*active + 1) % entries.len();
                arrow_moved = true;
            }
            if input.key_pressed(Key::ArrowUp) {
                *active = active
                    .checked_sub(1)
                    .unwrap_or(entries.len().saturating_sub(1));
                arrow_moved = true;
            }
            if input.key_pressed(Key::Enter) {
                chosen = Some(entries[*active].action.clone());
                close = true;
            }
        }
    });

    close |= draw_backdrop(ctx, "palette_backdrop");

    let screen_h = ctx.screen_rect().height();
    let max_list_height = (screen_h - 176.0).clamp(160.0, 300.0);
    let est_height = max_list_height + 86.0;
    let top_offset = ((screen_h - est_height) * 0.38)
        .clamp(32.0, (screen_h - est_height - 24.0).max(32.0))
        .min(160.0);
    let mut scroll_state_to_reset = None;

    if !close {
        egui::Area::new(Id::new("palette"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_TOP, Vec2::new(0.0, top_offset))
            .show(ctx, |ui| {
                let frame = egui::Frame::none()
                    .fill(Theme::bg_surface())
                    .stroke(Stroke::new(1.0_f32, Theme::border_card()))
                    .rounding(Rounding::same(crate::theme::RADIUS_CARD))
                    .show(ui, |ui| {
                        ui.set_width(PALETTE_WIDTH);
                        ui.spacing_mut().item_spacing = Vec2::ZERO;

                        ui.add_space(9.0);
                        let mut query_changed = false;
                        ui.horizontal(|ui| {
                            ui.add_space(16.0);
                            ui.label(
                                RichText::new(icons::MAGNIFYING_GLASS)
                                    .size(14.0)
                                    .color(Theme::accent_text()),
                            );
                            let input = egui::TextEdit::singleline(query)
                                .id(Id::new(PALETTE_INPUT_ID))
                                .hint_text(tr(
                                    "Escribe un comando o busca un documento…",
                                    "Type a command or search for a document…",
                                ))
                                .frame(false)
                                .desired_width(PALETTE_WIDTH - 110.0);
                            query_changed = ui.add(input).changed();
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.add_space(14.0);
                                keycap(ui, "Esc");
                            });
                        });
                        if query_changed {
                            *active = 0;
                            reset_scroll = true;
                        }
                        ui.add_space(9.0);
                        crate::theme::hairline_divider_spaced(ui, 0.0);

                        let scroll_out = ui
                            .scope(|ui| {
                                let scroll = &mut ui.spacing_mut().scroll;
                                scroll.floating = false;
                                scroll.bar_width = 6.0;
                                scroll.bar_inner_margin = 3.0;
                                scroll.bar_outer_margin = 4.0;
                                scroll.dormant_handle_opacity = 0.42;
                                scroll.active_handle_opacity = 0.62;
                                scroll.interact_handle_opacity = 0.85;

                                crate::scroll::smooth_scroll_show(
                                    ui,
                                    "palette_scroll",
                                    egui::ScrollArea::vertical()
                                        .max_height(max_list_height)
                                        .auto_shrink([false, true])
                                        .scroll_bar_visibility(
                                            egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                                        ),
                                    |ui| {
                                        let mut last_group = "";
                                        for (index, item) in entries.iter().enumerate() {
                                            if item.group != last_group {
                                                last_group = item.group;
                                                ui.add_space(6.0);
                                                ui.horizontal(|ui| {
                                                    ui.add_space(16.0);
                                                    ui.label(
                                                        Theme::semibold(item.group, 9.5)
                                                            .color(Theme::text_muted()),
                                                    );
                                                });
                                                ui.add_space(2.0);
                                            }
                                            let is_active = index == *active;
                                            let response = palette_row(ui, item, is_active);
                                            if arrow_moved && is_active {
                                                let target_rect = if index == 0 {
                                                    egui::Rect::from_min_max(
                                                        egui::pos2(
                                                            response.rect.left(),
                                                            response.rect.top() - 28.0,
                                                        ),
                                                        response.rect.max,
                                                    )
                                                } else {
                                                    response.rect.expand2(Vec2::new(0.0, 4.0))
                                                };
                                                ui.scroll_to_rect_animation(
                                                    target_rect,
                                                    if index == 0 {
                                                        Some(Align::TOP)
                                                    } else {
                                                        None
                                                    },
                                                    egui::style::ScrollAnimation::none(),
                                                );
                                            }
                                            if pointer_moved && !arrow_moved && response.hovered() {
                                                *active = index;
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
                                                    RichText::new(if crate::i18n::is_english() {
                                                        format!(
                                                            "No commands for “{}”",
                                                            query.trim()
                                                        )
                                                    } else {
                                                        format!(
                                                            "Sin comandos para «{}»",
                                                            query.trim()
                                                        )
                                                    })
                                                    .size(11.5)
                                                    .color(Theme::text_secondary()),
                                                );
                                            });
                                            ui.add_space(18.0);
                                        }
                                    },
                                )
                            })
                            .inner;

                        if reset_scroll || close {
                            crate::scroll::reset_smooth_scroll(ctx, scroll_out.id);
                            scroll_state_to_reset = Some((scroll_out.id, scroll_out.state));
                        }

                        crate::theme::hairline_divider_spaced(ui, 0.0);
                        ui.add_space(7.0);
                        ui.horizontal(|ui| {
                            ui.add_space(16.0);
                            keycap(ui, "↑");
                            keycap(ui, "↓");
                            ui.label(
                                RichText::new(tr("mover", "move"))
                                    .size(10.0)
                                    .color(Theme::text_muted()),
                            );
                            ui.add_space(8.0);
                            keycap(ui, "Enter");
                            ui.label(
                                RichText::new(tr("ejecutar", "run"))
                                    .size(10.0)
                                    .color(Theme::text_muted()),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.add_space(16.0);
                                ui.label(
                                    RichText::new(tr("Paleta de comandos", "Command palette"))
                                        .size(10.0)
                                        .color(Theme::text_muted()),
                                );
                            });
                        });
                        ui.add_space(7.0);
                    });
                crate::theme::paint_top_highlight(
                    ui.painter(),
                    frame.response.rect,
                    crate::theme::RADIUS_CARD,
                );
            });
    }

    if let Some((scroll_id, mut scroll_state)) = scroll_state_to_reset {
        scroll_state.offset.y = 0.0;
        scroll_state.store(ctx, scroll_id);
    }

    if close {
        state.open = false;
        state.query.clear();
        state.active = 0;
        state.cache_key = None;
        state.cached_items.clear();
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
                egui::pos2(row_rect.left() + 2.0, row_rect.top() + 8.0),
                Vec2::new(3.0, (row_rect.height() - 16.0).max(6.0)),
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
        egui::pos2(text_left, rect.top() + 16.0),
        Align2::LEFT_CENTER,
        &item.label,
        FontId::proportional(12.5),
        Theme::text_primary(),
    );
    painter.text(
        egui::pos2(text_left, rect.top() + 31.5),
        Align2::LEFT_CENTER,
        &item.subtitle,
        FontId::proportional(10.5),
        Theme::text_secondary(),
    );
    if !item.keys.is_empty() {
        painter.text(
            egui::pos2(rect.right() - 14.0, rect.center().y),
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
            ("Reabrir pestaña cerrada", "Ctrl Shift T"),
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
            ("Vista rápida (Quick Look)", "Espacio"),
            ("Cuadrícula / lista", "Ctrl 1 / Ctrl 2"),
            ("Selección múltiple", "Ctrl clic"),
        ],
    },
    ShortcutGroup {
        title: "Lector",
        rows: &[
            ("Página siguiente / anterior", "→ / ←"),
            ("Historial de saltos", "Alt ← / Alt →"),
            ("Añadir / quitar marcador", "Ctrl B"),
            ("Desplazar", "Espacio / Mayús Espacio"),
            ("Índice del documento", "I"),
            ("Vista dividida", "Ctrl \\"),
            ("Rotar vista 90° (temporal)", "Ctrl Shift R"),
            ("Modo presentación", "F5"),
            ("Ajustar página / ancho (presentación)", "F"),
            ("Modo libro (hojear)", "B"),
            ("Ajustar pliego / ancho (modo libro)", "F"),
            ("Portada suelta (modo libro)", "C"),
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
        "Reabrir pestaña cerrada" => tr("Reabrir pestaña cerrada", "Reopen closed tab"),
        "Reconciliar biblioteca" => tr("Reconciliar biblioteca", "Reconcile library"),
        "Modo lectura inmersivo" => tr("Modo lectura inmersivo", "Immersive reading mode"),
        "Vista a doble página" => tr("Vista a doble página", "Two-page view"),
        "Atajos de teclado" => tr("Atajos de teclado", "Keyboard shortcuts"),
        "Cerrar capa o volver" => tr("Cerrar capa o volver", "Close overlay or go back"),
        "Abrir documento" => tr("Abrir documento", "Open document"),
        "Vista rápida (Quick Look)" => tr("Vista rápida (Quick Look)", "Quick Look preview"),
        "Ver detalles" => tr("Ver detalles", "View details"),
        "Cuadrícula / lista" => tr("Cuadrícula / lista", "Grid / list"),
        "Selección múltiple" => tr("Selección múltiple", "Multiple selection"),
        "Página siguiente / anterior" => tr("Página siguiente / anterior", "Next / previous page"),
        "Historial de saltos" => tr("Historial de saltos", "Jump history"),
        "Añadir / quitar marcador" => tr("Añadir / quitar marcador", "Toggle bookmark"),
        "Desplazar" => tr("Desplazar", "Scroll"),
        "Índice del documento" => tr("Índice del documento", "Document outline"),
        "Vista dividida" => tr("Vista dividida", "Split view"),
        "Rotar vista 90° (temporal)" => {
            tr("Rotar vista 90° (temporal)", "Rotate view 90° (temporary)")
        }
        "Modo presentación" => tr("Modo presentación", "Presentation mode"),
        "Ajustar página / ancho (presentación)" => tr(
            "Ajustar página / ancho (presentación)",
            "Fit page / width (presentation)",
        ),
        "Modo libro (hojear)" => tr("Modo libro (hojear)", "Book mode (flip)"),
        "Ajustar pliego / ancho (modo libro)" => tr(
            "Ajustar pliego / ancho (modo libro)",
            "Fit spread / width (book mode)",
        ),
        "Portada suelta (modo libro)" => tr(
            "Portada suelta (modo libro)",
            "Standalone cover (book mode)",
        ),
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
                                Theme::bold(tr("Atajos de teclado", "Keyboard shortcuts"), 19.0)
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
                            if crate::theme::close_icon_button(
                                ui,
                                tr("Cerrar (Esc)", "Close (Esc)"),
                            ) {
                                *open = false;
                            }
                        });
                    });

                    ui.add_space(12.0);
                    let max_scroll_h = (ctx.screen_rect().height() - 160.0).clamp(240.0, 520.0);
                    crate::scroll::smooth_scroll_show(
                        ui,
                        "shortcuts_scroll",
                        egui::ScrollArea::vertical()
                            .max_height(max_scroll_h)
                            .auto_shrink([false, true]),
                        |ui| {
                            // Reserva espacio a la derecha para que la barra de scroll
                            // nunca se monte encima de las teclas (`Ctrl K`, `F11`, etc.).
                            crate::theme::scroll_gutter(ui, |ui| {
                                for group in SHORTCUT_GROUPS {
                                    ui.add_space(6.0);
                                    ui.label(
                                        Theme::semibold(shortcut_group_title(group.title), 11.0)
                                            .color(Theme::text_muted()),
                                    );
                                    ui.add_space(4.0);
                                    for (label, keys) in group.rows {
                                        shortcut_row(ui, shortcut_row_label(label), keys);
                                    }
                                }
                            });
                        },
                    );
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
                                Theme::bold(
                                    tr(
                                        "Licencias y avisos de terceros",
                                        "Licenses and third-party notices",
                                    ),
                                    19.0,
                                )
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
                            if crate::theme::close_icon_button(
                                ui,
                                tr("Cerrar (Esc)", "Close (Esc)"),
                            ) {
                                *open = false;
                            }
                        });
                    });

                    ui.add_space(12.0);
                    let max_scroll_h = (ctx.screen_rect().height() - 160.0).clamp(240.0, 520.0);
                    crate::scroll::smooth_scroll_show(
                        ui,
                        "licenses_scroll",
                        egui::ScrollArea::vertical()
                            .max_height(max_scroll_h)
                            .auto_shrink([false, true]),
                        |ui| {
                            crate::theme::scroll_gutter(ui, |ui| {
                                ui.label(
                                    Theme::semibold(tr("Woffices Docs (MIT)", "Woffices Docs (MIT)"), 11.0)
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
                                    Theme::semibold(
                                        tr("Componentes de terceros", "Third-party components"),
                                        11.0,
                                    )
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
                        },
                    );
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
            presentation_mode: false,
            book_mode: false,
            split_open: false,
            split_sync: false,
            edit_mode: false,
            view_rotation_deg: 0,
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
            presentation_mode: false,
            book_mode: false,
            split_open: false,
            split_sync: false,
            edit_mode: false,
            view_rotation_deg: 0,
            doc_read: false,
            ingest_paused: false,
        };
        let editing_ctx = PaletteContext {
            edit_mode: true,
            ..reader_ctx
        };
        assert!(
            !items("dividida", &[], editing_ctx)
                .iter()
                .any(|item| item.action == PaletteAction::ToggleSplit
                    || item.action == PaletteAction::OpenSplitFile),
            "la paleta no debe ofrecer Vista dividida mientras edit_mode está activo"
        );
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

    #[test]
    fn contains_ci_handles_ascii_and_unicode() {
        assert!(contains_ci("Woffices Docs", ""));
        assert!(contains_ci("Woffices Docs", "woff"));
        assert!(contains_ci("Manual.PDF", ".pdf"));
        assert!(!contains_ci("Manual.PDF", "guia"));
        assert!(contains_ci("Páginas de índice", "páginas"));
        assert!(contains_ci("ÁRBOL", "árbol"));
        assert!(!contains_ci("Hi", "longer"));
    }

    #[test]
    fn palette_scrolls_on_wheel_and_arrow_keys() {
        crate::i18n::set_locale(crate::i18n::Locale::Es);
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(1280.0, 680.0));
        let mut state = PaletteState {
            open: true,
            query: String::new(),
            active: 0,
            ..PaletteState::default()
        };
        let pctx = PaletteContext::default();
        let mut time = 0.0_f64;
        let mut make_input = |events: Vec<egui::Event>| {
            time += 0.05;
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(time),
                predicted_dt: 1.0 / 60.0,
                events,
                ..egui::RawInput::default()
            }
        };
        let find_text_y = |output: &egui::FullOutput, needle: &str| -> Option<f32> {
            output.shapes.iter().find_map(|c| {
                if let egui::epaint::Shape::Text(text) = &c.shape
                    && text.galley.text().contains(needle)
                {
                    return Some(text.pos.y);
                }
                None
            })
        };
        let find_footer_y = |output: &egui::FullOutput| -> Option<f32> {
            find_text_y(output, "Paleta de comandos")
        };

        let draw = |ctx: &egui::Context, state: &mut PaletteState| {
            // Simula la lista scrollable de la biblioteca debajo de la paleta.
            egui::CentralPanel::default().show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("bg_library_scroll")
                    .show(ui, |ui| {
                        ui.allocate_space(Vec2::new(ui.available_width(), 2000.0));
                    });
            });
            render_palette(ctx, state, &[], pctx, &[]);
        };

        let _ = ctx.run(make_input(vec![]), |ctx| {
            ctx.memory_mut(|m| m.request_focus(Id::new(PALETTE_INPUT_ID)));
            draw(ctx, &mut state);
        });
        let out0 = ctx.run(make_input(vec![]), |ctx| {
            draw(ctx, &mut state);
        });
        let footer_y = find_footer_y(&out0).expect("footer visible");
        let initial_top_y = find_text_y(&out0, "Unir varios PDFs").expect("primer comando visible");
        assert!(
            initial_top_y > 140.0 && footer_y < 520.0,
            "la paleta debe quedar centrada sin tapar la barra superior ni crecer de más (top={initial_top_y}, footer_y={footer_y})"
        );

        // Rueda del ratón sobre la zona de resultados con el campo enfocado.
        let pos = egui::pos2(640.0, 280.0);
        let _ = ctx.run(make_input(vec![egui::Event::PointerMoved(pos)]), |ctx| {
            draw(ctx, &mut state);
        });
        let mut wheel_out = out0;
        for _ in 0..8 {
            wheel_out = ctx.run(
                make_input(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: Vec2::new(0.0, -3.0),
                        modifiers: egui::Modifiers::NONE,
                    },
                ]),
                |ctx| {
                    draw(ctx, &mut state);
                },
            );
        }
        let after_wheel_y = find_text_y(&wheel_out, "Unir varios PDFs");
        assert!(
            after_wheel_y.is_none_or(|y| y < initial_top_y - 20.0),
            "la rueda del ratón no desplazó la paleta (antes={initial_top_y}, después={after_wheel_y:?})"
        );

        // Cerrar y reabrir para volver al inicio, luego comprobar flechas con cursor quieto.
        state.open = false;
        let _ = ctx.run(make_input(vec![]), |ctx| {
            draw(ctx, &mut state);
        });
        state.open = true;
        let _ = ctx.run(make_input(vec![]), |ctx| {
            ctx.memory_mut(|m| m.request_focus(Id::new(PALETTE_INPUT_ID)));
            draw(ctx, &mut state);
        });
        let _ = ctx.run(make_input(vec![egui::Event::PointerMoved(pos)]), |ctx| {
            draw(ctx, &mut state);
        });
        let entries = items("", &[], pctx);
        let target_label = entries[10].label.clone();
        let mut arrow_out = wheel_out;
        for _ in 0..10 {
            arrow_out = ctx.run(
                make_input(vec![egui::Event::Key {
                    key: Key::ArrowDown,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }]),
                |ctx| {
                    draw(ctx, &mut state);
                },
            );
        }
        assert_eq!(
            state.active, 10,
            "el cursor quieto no debe frenar las flechas"
        );
        let active_y = find_text_y(&arrow_out, &target_label);
        assert!(
            active_y.is_some_and(|y| y > 80.0 && y < footer_y - 16.0),
            "ArrowDown debe mantener visible «{target_label}» dentro de la paleta (y={active_y:?}, footer_y={footer_y})"
        );
    }

    #[test]
    fn palette_renders_english_labels_and_footer_when_locale_is_en() {
        crate::i18n::set_locale(crate::i18n::Locale::En);
        let docs = [LibraryDocument {
            id: "d1".to_owned(),
            title: "Guide".to_owned(),
            author: None,
            path: r"C:\docs\guide.pdf".to_owned(),
            page_count: 12,
            size_bytes: 1024,
            status: woffices_core::DocumentStatus::Ready,
            favorite: false,
            last_opened_at: None,
            added_at: "2026-12-29T00:00:00Z".to_owned(),
            tags: Vec::new(),
            reading_page: None,
            scanned: false,
            failure: None,
            read: false,
            content_hash: "abc".to_owned(),
            text_source: woffices_core::TextSource::Native,
            ocr_engine: None,
            ocr_lang: None,
            text_chars: 0,
        }];
        let list = items("Guide", &docs, PaletteContext::default());
        assert!(list.iter().any(|item| {
            item.group == "DOCUMENTS" && item.subtitle == "Unknown author · 12 pages"
        }));

        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let mut state = PaletteState {
            open: true,
            query: "zzzz-no-match".to_owned(),
            active: 0,
            ..PaletteState::default()
        };
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                Vec2::new(1280.0, 720.0),
            )),
            ..egui::RawInput::default()
        };
        let _ = ctx.run(input(), |ctx| {
            render_palette(ctx, &mut state, &docs, PaletteContext::default(), &[]);
        });
        let out = ctx.run(input(), |ctx| {
            render_palette(ctx, &mut state, &docs, PaletteContext::default(), &[]);
        });
        let texts: Vec<&str> = out
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::epaint::Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            })
            .collect();
        for expected in ["Command palette", "move", "run", "No commands for"] {
            assert!(
                texts.iter().any(|t| t.contains(expected)),
                "missing English string «{expected}» in palette: {texts:?}"
            );
        }
        crate::i18n::set_locale(crate::i18n::Locale::Es);
    }

    #[test]
    fn palette_lists_open_tabs_switch_and_close_actions_in_es_and_en() {
        let tabs = [
            PaletteTabItem {
                index: 0,
                title: "Manual de auditoria.pdf",
                path: r"C:\docs\manual.pdf",
                active: true,
            },
            PaletteTabItem {
                index: 1,
                title: "Don Quijote",
                path: r"C:\docs\quijote.pdf",
                active: false,
            },
        ];

        crate::i18n::set_locale(crate::i18n::Locale::Es);
        let all_es = items_with_tabs("", &[], PaletteContext::default(), &tabs);
        assert!(
            all_es
                .iter()
                .any(|item| item.action == PaletteAction::CloseAllTabs
                    && item.label == "Cerrar todas las pestañas")
        );
        assert!(
            all_es
                .iter()
                .any(|item| item.action == PaletteAction::SwitchTab(0)
                    && item.label == "Ir a pestaña: Manual de auditoria"
                    && item.subtitle.starts_with("Activa · "))
        );
        assert!(
            !all_es
                .iter()
                .any(|item| matches!(item.action, PaletteAction::CloseTabAt(_))),
            "con query vacía no debe duplicar cada pestaña con Cerrar"
        );

        let close_es = items_with_tabs("cerrar quijote", &[], PaletteContext::default(), &tabs);
        let close_only = items_with_tabs("quijote", &[], PaletteContext::default(), &tabs);
        assert!(
            close_only
                .iter()
                .any(|item| item.action == PaletteAction::SwitchTab(1))
        );
        assert!(
            close_only
                .iter()
                .any(|item| item.action == PaletteAction::CloseTabAt(1))
        );
        let _ = close_es;

        crate::i18n::set_locale(crate::i18n::Locale::En);
        let en = items_with_tabs("close", &[], PaletteContext::default(), &tabs);
        assert!(en.iter().any(
            |item| item.action == PaletteAction::CloseAllTabs && item.label == "Close all tabs"
        ));
        assert!(
            en.iter()
                .any(|item| item.action == PaletteAction::CloseTabAt(1)
                    && item.label == "Close tab: Don Quijote")
        );
        crate::i18n::set_locale(crate::i18n::Locale::Es);
    }

    #[test]
    fn palette_offers_book_mode_in_es_and_en() {
        let base = PaletteContext {
            in_reader: true,
            total_pages: 10,
            ..PaletteContext::default()
        };
        crate::i18n::set_locale(crate::i18n::Locale::Es);
        let es_enter = items("libro", &[], base);
        assert!(es_enter.iter().any(|item| {
            item.action == PaletteAction::ToggleBookMode && item.label == "Modo libro (hojear)"
        }));
        let es_exit = items(
            "salir",
            &[],
            PaletteContext {
                book_mode: true,
                ..base
            },
        );
        assert!(es_exit.iter().any(|item| {
            item.action == PaletteAction::ToggleBookMode && item.label == "Salir del modo libro"
        }));

        crate::i18n::set_locale(crate::i18n::Locale::En);
        let en_enter = items("book", &[], base);
        assert!(en_enter.iter().any(|item| {
            item.action == PaletteAction::ToggleBookMode && item.label == "Book mode (flip)"
        }));
        let en_link = items("link", &[], base);
        assert!(en_link.iter().any(|item| {
            item.action == PaletteAction::CopyPageLink && item.label == "Copy link to this page"
        }));
        crate::i18n::set_locale(crate::i18n::Locale::Es);
        let es_link = items("enlace", &[], base);
        assert!(es_link.iter().any(|item| {
            item.action == PaletteAction::CopyPageLink
                && item.label == "Copiar enlace a esta página"
        }));
        let es_sessions = items_with_tabs_and_sessions(
            "sesión",
            &[],
            base,
            &[],
            &[crate::StudySessionItem {
                id: "s1",
                name: "Auditoría",
                updated_at: "2026-12-31T00:00:00Z",
                tab_count: 3,
                pinned_count: 1,
            }],
        );
        assert!(
            es_sessions
                .iter()
                .any(|item| item.action == PaletteAction::RestoreStudySession("s1".to_owned()))
        );
    }

    fn synth_palette_docs(n: usize) -> Vec<LibraryDocument> {
        (0..n)
            .map(|i| LibraryDocument {
                id: format!("p-{i}"),
                title: format!("Documento de estudio {i}.pdf"),
                author: Some("Autor".to_owned()),
                path: format!(r"C:\docs\p_{i}.pdf"),
                page_count: 20,
                size_bytes: 1024,
                status: woffices_core::DocumentStatus::Ready,
                favorite: false,
                last_opened_at: None,
                added_at: "2026-12-31T00:00:00Z".to_owned(),
                tags: Vec::new(),
                reading_page: None,
                scanned: false,
                failure: None,
                read: false,
                content_hash: String::new(),
                text_source: woffices_core::TextSource::Native,
                ocr_engine: None,
                ocr_lang: None,
                text_chars: 0,
            })
            .collect()
    }

    #[test]
    fn palette_cache_hits_on_unchanged_key_and_invalidates_on_change() {
        crate::i18n::set_locale(crate::i18n::Locale::Es);
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let docs = synth_palette_docs(100);
        let base_ctx = PaletteContext::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1024.0, 720.0));
        let mut state = PaletteState {
            open: true,
            query: "estudio".to_owned(),
            ..PaletteState::default()
        };

        let run = |st: &mut PaletteState, pctx: PaletteContext, epoch: (u64, u64, usize, u64)| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    let _ = render_palette_cached(ctx, st, &docs, pctx, &[], &[], epoch);
                },
            );
        };

        run(&mut state, base_ctx, (1, 1, 0, 0));
        assert_eq!(state.cache_builds, 1);
        run(&mut state, base_ctx, (1, 1, 0, 0));
        assert_eq!(state.cache_builds, 1);

        state.query.push('1');
        run(&mut state, base_ctx, (1, 1, 0, 0));
        assert_eq!(state.cache_builds, 2);

        crate::i18n::set_locale(crate::i18n::Locale::En);
        run(&mut state, base_ctx, (1, 1, 0, 0));
        assert_eq!(state.cache_builds, 3);

        let mut reader_ctx = base_ctx;
        reader_ctx.in_reader = true;
        run(&mut state, reader_ctx, (1, 1, 0, 0));
        assert_eq!(state.cache_builds, 4);

        run(&mut state, reader_ctx, (2, 1, 0, 0));
        assert_eq!(state.cache_builds, 5);
        crate::i18n::set_locale(crate::i18n::Locale::Es);
    }

    #[test]
    fn palette_cache_outperforms_per_frame_rebuild_on_5k_docs() {
        crate::i18n::set_locale(crate::i18n::Locale::Es);
        let docs = synth_palette_docs(5_000);
        let pctx = PaletteContext::default();
        let query = "4999";

        let t_legacy = std::time::Instant::now();
        let mut legacy_total = 0_usize;
        for _ in 0..60 {
            let items = items_with_tabs_and_sessions(query, &docs, pctx, &[], &[]);
            legacy_total += items.len();
        }
        let legacy_us = t_legacy.elapsed().as_micros();

        let t_cached = std::time::Instant::now();
        let mut state = PaletteState {
            open: true,
            query: query.to_owned(),
            ..PaletteState::default()
        };
        let locale = crate::i18n::current_locale();
        let epoch = (1_u64, 1_u64, 0_usize, 0_u64);
        let mut cached_total = 0_usize;
        for _ in 0..60 {
            let is_hit = state.cache_key.as_ref().is_some_and(|key| {
                key.query == state.query
                    && key.locale == locale
                    && key.context == pctx
                    && key.epoch == epoch
            });
            if !is_hit {
                state.cached_items =
                    items_with_tabs_and_sessions(&state.query, &docs, pctx, &[], &[]);
                state.cache_key = Some(PaletteCacheKey {
                    query: state.query.clone(),
                    locale,
                    context: pctx,
                    epoch,
                });
            }
            cached_total += std::hint::black_box(&state.cached_items).len();
        }
        let cached_us = t_cached.elapsed().as_micros();

        assert_eq!(cached_total, legacy_total);
        println!(
            "[perf] palette_cache (5k docs × 60 frames): legacy={} µs, cached={} µs (speedup {:.1}x)",
            legacy_us,
            cached_us,
            legacy_us as f64 / cached_us.max(1) as f64
        );
        assert!(
            cached_us * 5 < legacy_us,
            "se esperaba >=5x mejora: legacy={legacy_us} µs, cached={cached_us} µs"
        );
    }
}
