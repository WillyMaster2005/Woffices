//! Shell y retícula de la biblioteca.
//!
//! La UI no lee archivos ni conoce el catálogo: recibe documentos ya cargados y
//! devuelve acciones. El estado efímero (filtro, búsqueda, modo) vive aquí.

use egui::{Align, Color32, Layout, Rect, RichText, Rounding, Stroke, Vec2};
use woffices_core::DocumentStatus;

use crate::theme::Theme;

const SIDEBAR_WIDTH: f32 = 248.0;
const CARD_PAD: f32 = 10.0;
const GRID_GAP: f32 = 16.0;
const MIN_CELL: f32 = 176.0;
/// Relación alto/ancho de la portada (papel algo más alto que ancho).
const COVER_RATIO: f32 = 1.3;
/// Alto reservado bajo la portada para título, metadatos y estado.
const CARD_TEXT_HEIGHT: f32 = 52.0;

/// Documento tal como lo presenta la biblioteca.
#[derive(Clone, Debug)]
pub struct LibraryDocument {
    pub id: String,
    pub title: String,
    pub author: Option<String>,
    pub path: String,
    pub page_count: u32,
    pub size_bytes: u64,
    pub status: DocumentStatus,
    pub favorite: bool,
    pub last_opened_at: Option<String>,
}

/// Filtro activo de la barra lateral.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LibraryFilter {
    All,
    Recent,
    Favorites,
    Unread,
}

impl LibraryFilter {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "Todas",
            Self::Recent => "Recientes",
            Self::Favorites => "Favoritos",
            Self::Unread => "Sin leer",
        }
    }
}

/// Cómo se presenta la retícula.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LibraryMode {
    Grid,
    List,
}

/// Estado efímero de la vista; no se persiste.
#[derive(Clone, Debug)]
pub struct LibraryView {
    pub filter: LibraryFilter,
    pub mode: LibraryMode,
    pub search: String,
}

impl Default for LibraryView {
    fn default() -> Self {
        Self {
            filter: LibraryFilter::All,
            mode: LibraryMode::Grid,
            search: String::new(),
        }
    }
}

/// Acción que la biblioteca delega al anfitrión.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LibraryAction {
    Open(String),
    Import,
}

/// Dibuja el shell completo de la biblioteca y devuelve la acción elegida.
pub fn render_library(
    ctx: &egui::Context,
    view: &mut LibraryView,
    documents: &[LibraryDocument],
    importing: bool,
) -> Option<LibraryAction> {
    let mut action = None;

    let counts = Counts::new(documents);
    render_sidebar(ctx, view, &counts);

    egui::TopBottomPanel::top("library_topbar")
        .frame(
            egui::Frame::none()
                .fill(Theme::BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, Theme::BORDER_SUBTLE))
                .inner_margin(egui::Margin::symmetric(16.0, 10.0)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 220.0).max(200.0);
                ui.add(
                    egui::TextEdit::singleline(&mut view.search)
                        .hint_text("Buscar por título o autor…")
                        .desired_width(width),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = if importing {
                        "Importando…"
                    } else {
                        "Importar carpeta"
                    };
                    let import = egui::Button::new(
                        RichText::new(label)
                            .size(13.0)
                            .strong()
                            .color(Color32::WHITE),
                    )
                    .fill(Theme::ACCENT_FILL)
                    .rounding(Rounding::same(6.0));
                    if ui.add_enabled(!importing, import).clicked() {
                        action = Some(LibraryAction::Import);
                    }
                });
            });
        });

    render_status_bar(ctx, documents, &counts);

    egui::CentralPanel::default()
        .frame(
            egui::Frame::none()
                .fill(Theme::BG_CANVAS)
                .inner_margin(egui::Margin::same(24.0)),
        )
        .show(ctx, |ui| {
            let filtered = filter_documents(documents, view);
            render_header(ui, view, &filtered);

            ui.add_space(16.0);

            if filtered.is_empty() {
                render_empty_library(ui, documents.is_empty(), importing, &mut action);
            } else if view.mode == LibraryMode::Grid {
                render_grid(ui, &filtered, &mut action);
            } else {
                render_list(ui, &filtered, &mut action);
            }
        });

    action
}

struct Counts {
    all: usize,
    recent: usize,
    favorites: usize,
    unread: usize,
    pages: u64,
    size: u64,
}

impl Counts {
    fn new(documents: &[LibraryDocument]) -> Self {
        Self {
            all: documents.len(),
            recent: documents
                .iter()
                .filter(|doc| doc.last_opened_at.is_some())
                .count(),
            favorites: documents.iter().filter(|doc| doc.favorite).count(),
            unread: documents
                .iter()
                .filter(|doc| doc.last_opened_at.is_none())
                .count(),
            pages: documents.iter().map(|doc| u64::from(doc.page_count)).sum(),
            size: documents.iter().map(|doc| doc.size_bytes).sum(),
        }
    }

    fn for_filter(&self, filter: LibraryFilter) -> usize {
        match filter {
            LibraryFilter::All => self.all,
            LibraryFilter::Recent => self.recent,
            LibraryFilter::Favorites => self.favorites,
            LibraryFilter::Unread => self.unread,
        }
    }
}

fn render_sidebar(ctx: &egui::Context, view: &mut LibraryView, counts: &Counts) {
    egui::SidePanel::left("library_sidebar")
        .resizable(false)
        .exact_width(SIDEBAR_WIDTH)
        .frame(
            egui::Frame::none()
                .fill(Theme::BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, Theme::BORDER_SUBTLE))
                .inner_margin(egui::Margin::symmetric(14.0, 16.0)),
        )
        .show(ctx, |ui| {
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

            ui.add_space(18.0);
            ui.label(
                RichText::new("BIBLIOTECA")
                    .size(9.5)
                    .strong()
                    .color(Theme::TEXT_MUTED),
            );
            ui.add_space(4.0);

            for filter in [
                LibraryFilter::All,
                LibraryFilter::Recent,
                LibraryFilter::Favorites,
                LibraryFilter::Unread,
            ] {
                let selected = view.filter == filter;
                let text = format!("{}    {}", filter.label(), counts.for_filter(filter));
                if ui
                    .selectable_label(selected, RichText::new(text).size(12.5))
                    .clicked()
                {
                    view.filter = filter;
                }
            }

            ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                ui.label(
                    RichText::new("0.1.0 · win-x64")
                        .size(10.0)
                        .color(Theme::TEXT_MUTED),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Local-first · sin telemetría")
                        .size(10.0)
                        .color(Theme::TEXT_MUTED),
                );
            });
        });
}

fn render_status_bar(ctx: &egui::Context, documents: &[LibraryDocument], counts: &Counts) {
    egui::TopBottomPanel::bottom("library_status")
        .frame(
            egui::Frame::none()
                .fill(Theme::BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, Theme::BORDER_SUBTLE))
                .inner_margin(egui::Margin::symmetric(16.0, 6.0)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{} documentos · {} páginas · {}",
                        counts.all,
                        counts.pages,
                        format_bytes(counts.size)
                    ))
                    .size(11.0)
                    .color(Theme::TEXT_SECONDARY),
                );

                let broken = documents
                    .iter()
                    .filter(|doc| {
                        matches!(doc.status, DocumentStatus::Failed | DocumentStatus::Missing)
                    })
                    .count();
                if broken > 0 {
                    ui.label(
                        RichText::new(format!("{broken} necesitan atención"))
                            .size(11.0)
                            .color(Theme::DANGER),
                    );
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new("Windows · x64")
                            .size(10.5)
                            .color(Theme::TEXT_MUTED),
                    );
                });
            });
        });
}

fn render_header(ui: &mut egui::Ui, view: &mut LibraryView, filtered: &[&LibraryDocument]) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                RichText::new("TUS DOCUMENTOS")
                    .size(9.5)
                    .strong()
                    .color(Theme::TEXT_MUTED),
            );
            let title = if view.search.trim().is_empty() {
                match view.filter {
                    LibraryFilter::All => "Biblioteca",
                    other => other.label(),
                }
            } else {
                "Resultados"
            };
            ui.label(
                RichText::new(title)
                    .size(24.0)
                    .strong()
                    .color(Theme::TEXT_PRIMARY),
            );
            let pages: u64 = filtered.iter().map(|doc| u64::from(doc.page_count)).sum();
            ui.label(
                RichText::new(format!(
                    "{} documentos · {} páginas · Orden: Más recientes",
                    filtered.len(),
                    pages
                ))
                .size(11.5)
                .color(Theme::TEXT_SECONDARY),
            );
        });

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let list = view.mode == LibraryMode::List;
            if ui
                .selectable_label(list, RichText::new("Lista").size(12.0))
                .clicked()
            {
                view.mode = LibraryMode::List;
            }
            if ui
                .selectable_label(!list, RichText::new("Cuadrícula").size(12.0))
                .clicked()
            {
                view.mode = LibraryMode::Grid;
            }
        });
    });
}

fn filter_documents<'a>(
    documents: &'a [LibraryDocument],
    view: &LibraryView,
) -> Vec<&'a LibraryDocument> {
    let query = view.search.trim().to_lowercase();
    documents
        .iter()
        .filter(|doc| match view.filter {
            LibraryFilter::All => true,
            LibraryFilter::Recent => doc.last_opened_at.is_some(),
            LibraryFilter::Favorites => doc.favorite,
            LibraryFilter::Unread => doc.last_opened_at.is_none(),
        })
        .filter(|doc| {
            if query.is_empty() {
                return true;
            }
            doc.title.to_lowercase().contains(&query)
                || doc
                    .author
                    .as_deref()
                    .is_some_and(|author| author.to_lowercase().contains(&query))
        })
        .collect()
}

fn render_grid(
    ui: &mut egui::Ui,
    documents: &[&LibraryDocument],
    action: &mut Option<LibraryAction>,
) {
    let available = ui.available_width();
    let columns = (((available + GRID_GAP) / (MIN_CELL + GRID_GAP)).floor() as usize).max(1);
    let cell_width =
        ((available - GRID_GAP * (columns as f32 - 1.0)) / columns as f32).max(MIN_CELL);
    let cover_height = (cell_width - CARD_PAD * 2.0) * COVER_RATIO;
    let card_height = CARD_PAD + cover_height + 8.0 + CARD_TEXT_HEIGHT + CARD_PAD;

    ui.spacing_mut().item_spacing = Vec2::new(GRID_GAP, GRID_GAP);
    let rows = documents.len().div_ceil(columns);

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show_rows(ui, card_height, rows, |ui, range| {
            for row in range {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GRID_GAP;
                    let start = row * columns;
                    let end = (start + columns).min(documents.len());
                    for &doc in &documents[start..end] {
                        let response =
                            document_card(ui, doc, cell_width, cover_height, card_height);
                        if response.clicked() {
                            *action = Some(LibraryAction::Open(doc.id.clone()));
                        }
                        response.on_hover_text(doc.path.as_str());
                    }
                });
            }
        });
}

fn document_card(
    ui: &mut egui::Ui,
    doc: &LibraryDocument,
    width: f32,
    cover_height: f32,
    height: f32,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::click());
    let hovered = response.hovered();
    let rounding = Rounding::same(7.0);

    if ui.is_rect_visible(rect) {
        let cover = Rect::from_min_size(
            rect.min + Vec2::new(CARD_PAD, CARD_PAD),
            Vec2::new(width - CARD_PAD * 2.0, cover_height),
        );
        let tint = tint_for(&doc.id);
        {
            let painter = ui.painter();
            let fill = if hovered {
                Theme::BG_HOVER
            } else {
                Theme::BG_CARD
            };
            painter.rect_filled(rect, rounding, fill);
            let stroke = if hovered {
                Theme::BORDER_CARD
            } else {
                Theme::BORDER_SUBTLE
            };
            painter.rect_stroke(rect, rounding, Stroke::new(1.0_f32, stroke));

            painter.rect_filled(cover, Rounding::same(3.0), tint.paper);
            painter.rect_filled(
                Rect::from_min_size(cover.min, Vec2::new(7.0, cover_height)),
                Rounding::ZERO,
                tint.spine,
            );
            paint_cover_facsimile(painter, cover, tint.spine);
        }

        let text_rect = Rect::from_min_max(
            egui::pos2(rect.left() + CARD_PAD, cover.bottom() + 8.0),
            egui::pos2(rect.right() - CARD_PAD, rect.bottom() - CARD_PAD),
        );
        let mut text_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(text_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        text_ui.spacing_mut().item_spacing.y = 2.0;
        text_ui.add(
            egui::Label::new(
                RichText::new(&doc.title)
                    .size(12.5)
                    .strong()
                    .color(Theme::TEXT_PRIMARY),
            )
            .truncate(),
        );

        let author = doc.author.as_deref().unwrap_or("Sin autor");
        text_ui.add(
            egui::Label::new(
                RichText::new(format!("{author} · {} pág.", doc.page_count))
                    .size(10.5)
                    .color(Theme::TEXT_SECONDARY),
            )
            .truncate(),
        );

        let (color, label) = status_style(doc.status);
        text_ui.horizontal(|ui| {
            let (dot, _) = ui.allocate_exact_size(Vec2::splat(8.0), egui::Sense::hover());
            ui.painter().circle_filled(dot.center(), 3.0, color);
            ui.add(egui::Label::new(RichText::new(label).size(10.5).color(color)).truncate());
        });
    }

    response
}

fn paint_cover_facsimile(painter: &egui::Painter, cover: Rect, ink: Color32) {
    let left = cover.left() + 20.0;
    let right = cover.right() - 16.0;
    let width = right - left;
    if width <= 0.0 {
        return;
    }
    let line = Stroke::new(1.0_f32, ink);
    let kicker_y = cover.top() + 20.0;
    painter.line_segment(
        [
            egui::pos2(left, kicker_y),
            egui::pos2(left + width * 0.42, kicker_y),
        ],
        Stroke::new(2.0_f32, ink),
    );
    let title_y = cover.top() + cover.height() * 0.34;
    painter.line_segment(
        [
            egui::pos2(left, title_y),
            egui::pos2(left + width * 0.78, title_y),
        ],
        line,
    );
    painter.line_segment(
        [
            egui::pos2(left, title_y + 9.0),
            egui::pos2(left + width * 0.62, title_y + 9.0),
        ],
        line,
    );
    let rule_y = cover.bottom() - 44.0;
    painter.line_segment(
        [egui::pos2(left, rule_y), egui::pos2(right, rule_y)],
        Stroke::new(1.0_f32, ink.gamma_multiply(0.35)),
    );
    for offset in [8.0_f32, 18.0] {
        painter.line_segment(
            [
                egui::pos2(left, rule_y + offset),
                egui::pos2(left + width * 0.5, rule_y + offset),
            ],
            Stroke::new(1.0_f32, ink.gamma_multiply(0.25)),
        );
    }
}

fn render_list(
    ui: &mut egui::Ui,
    documents: &[&LibraryDocument],
    action: &mut Option<LibraryAction>,
) {
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for &doc in documents {
                let response = list_row(ui, doc);
                if response.clicked() {
                    *action = Some(LibraryAction::Open(doc.id.clone()));
                }
                response.on_hover_text(doc.path.as_str());
                ui.add_space(6.0);
            }
        });
}

fn list_row(ui: &mut egui::Ui, doc: &LibraryDocument) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 67.0), egui::Sense::click());
    let hovered = response.hovered();
    if !ui.is_rect_visible(rect) {
        return response;
    }

    // Miniatura 40 × 52.
    let thumb = Rect::from_min_size(
        egui::pos2(rect.left() + 10.0, rect.top() + 8.0),
        Vec2::new(40.0, 52.0),
    );
    let tint = tint_for(&doc.id);
    {
        let painter = ui.painter();
        let fill = if hovered {
            Theme::BG_HOVER
        } else {
            Theme::BG_CARD
        };
        painter.rect_filled(rect, Rounding::same(7.0), fill);
        painter.rect_stroke(
            rect,
            Rounding::same(7.0),
            Stroke::new(1.0_f32, Theme::BORDER_SUBTLE),
        );
        painter.rect_filled(thumb, Rounding::same(2.0), tint.paper);
        painter.rect_filled(
            Rect::from_min_size(thumb.min, Vec2::new(4.0, 52.0)),
            Rounding::ZERO,
            tint.spine,
        );
    }

    let text_left = thumb.right() + 14.0;
    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_max(
                egui::pos2(text_left, rect.top() + 10.0),
                egui::pos2(rect.right() - 12.0, rect.bottom() - 8.0),
            ))
            .layout(Layout::top_down(Align::Min)),
    );
    text_ui.spacing_mut().item_spacing.y = 2.0;
    text_ui.add(
        egui::Label::new(
            RichText::new(&doc.title)
                .size(12.5)
                .strong()
                .color(Theme::TEXT_PRIMARY),
        )
        .truncate(),
    );
    text_ui.add(
        egui::Label::new(RichText::new(&doc.path).size(10.0).color(Theme::TEXT_MUTED)).truncate(),
    );
    let (color, label) = status_style(doc.status);
    text_ui.horizontal(|ui| {
        let (dot, _) = ui.allocate_exact_size(Vec2::splat(8.0), egui::Sense::hover());
        ui.painter().circle_filled(dot.center(), 3.0, color);
        ui.label(
            RichText::new(format!(
                "{} · {} pág. · {}",
                label,
                doc.page_count,
                format_bytes(doc.size_bytes)
            ))
            .size(10.5)
            .color(Theme::TEXT_SECONDARY),
        );
    });

    response
}

fn render_empty_library(
    ui: &mut egui::Ui,
    library_is_empty: bool,
    importing: bool,
    action: &mut Option<LibraryAction>,
) {
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.22);
        ui.label(
            RichText::new(if library_is_empty {
                "Tu biblioteca está en calma"
            } else {
                "No hay documentos en este filtro"
            })
            .size(19.0)
            .strong()
            .color(Theme::TEXT_PRIMARY),
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new(if library_is_empty {
                "Añade una carpeta con PDFs. Woffices los referencia en su sitio, sin copiarlos."
            } else {
                "Prueba con otro filtro o limpia la búsqueda."
            })
            .size(12.0)
            .color(Theme::TEXT_SECONDARY),
        );
        ui.add_space(18.0);
        let label = if importing {
            "Importando…"
        } else {
            "Importar carpeta"
        };
        let import = egui::Button::new(
            RichText::new(label)
                .size(13.0)
                .strong()
                .color(Color32::WHITE),
        )
        .fill(Theme::ACCENT_FILL)
        .rounding(Rounding::same(6.0));
        if ui.add_enabled(!importing, import).clicked() {
            *action = Some(LibraryAction::Import);
        }
    });
}

fn status_style(status: DocumentStatus) -> (Color32, &'static str) {
    match status {
        DocumentStatus::Pending => (Theme::TEXT_MUTED, "Pendiente"),
        DocumentStatus::Extracting => (Theme::WARNING, "Indexando"),
        DocumentStatus::Ready => (Theme::SUCCESS, "Listo"),
        DocumentStatus::Failed => (Theme::DANGER, "No se pudo leer"),
        DocumentStatus::Missing => (Theme::DANGER, "Archivo faltante"),
        DocumentStatus::Stale => (Theme::WARNING, "Desactualizado"),
    }
}

#[derive(Clone, Copy)]
struct Tint {
    spine: Color32,
    paper: Color32,
}

/// Seis tintes de portada del estudio, asignados de forma estable por id.
const TINTS: [Tint; 6] = [
    Tint {
        spine: Color32::from_rgb(0xa9, 0x7b, 0x3f),
        paper: Color32::from_rgb(0xf4, 0xec, 0xd9),
    },
    Tint {
        spine: Color32::from_rgb(0x6f, 0x85, 0x61),
        paper: Color32::from_rgb(0xee, 0xf1, 0xe6),
    },
    Tint {
        spine: Color32::from_rgb(0x5a, 0x78, 0x92),
        paper: Color32::from_rgb(0xea, 0xef, 0xf3),
    },
    Tint {
        spine: Color32::from_rgb(0xb0, 0x6f, 0x57),
        paper: Color32::from_rgb(0xf5, 0xe9, 0xe2),
    },
    Tint {
        spine: Color32::from_rgb(0x8a, 0x61, 0x78),
        paper: Color32::from_rgb(0xf2, 0xea, 0xf0),
    },
    Tint {
        spine: Color32::from_rgb(0xa3, 0x91, 0x5f),
        paper: Color32::from_rgb(0xf3, 0xed, 0xdf),
    },
];

fn tint_for(id: &str) -> Tint {
    // FNV-1a de 64 bits: estable entre ejecuciones y sin dependencias.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in id.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    TINTS[(hash % TINTS.len() as u64) as usize]
}

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let value = bytes as f64;
    let text = if value < KB {
        format!("{bytes} B")
    } else if value < MB {
        format!("{:.0} KB", value / KB)
    } else if value < GB {
        format!("{:.1} MB", value / MB)
    } else {
        format!("{:.1} GB", value / GB)
    };
    text.replace('.', ",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tint_is_stable_and_within_palette() {
        let a = tint_for("doc-abc");
        let b = tint_for("doc-abc");
        assert_eq!(a.paper, b.paper);
        assert_eq!(a.spine, b.spine);
        assert!(TINTS.iter().any(|t| t.paper == a.paper));
    }

    #[test]
    fn formats_bytes_with_spanish_decimal() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1024 * 1024), "1,0 MB");
    }
}
