//! Vista rápida flotante (*Quick Look*) sobre la biblioteca (`Espacio`).
//!
//! Muestra la página actual del documento seleccionado sin abrir una pestaña
//! nueva ni alterar el historial de lectura ni el progreso guardado.

use egui::{Align, Color32, Layout, Margin, Rect, RichText, Rounding, Sense, Shadow, Stroke, Vec2};
use woffices_core::ReaderTheme;

use super::{LibraryDocument, format_bytes};
use crate::display::{clean_display_author, clean_display_title};
use crate::i18n::{is_english, tr};
use crate::icons;
use crate::theme::{
    RADIUS_CARD, RADIUS_PILL, Theme, close_icon_button, ghost_button, modal_primary_button,
    non_interactive_hover_text, paper_swatch,
};

/// Datos de solo lectura necesarios para dibujar el modal de *Quick Look*.
pub struct QuickLookView<'a> {
    /// Documento actualmente previsualizado.
    pub doc: &'a LibraryDocument,
    /// Índice dentro de la lista visible actual (base 0).
    pub doc_index: usize,
    /// Total de documentos visibles para navegar con `↑ / ↓`.
    pub doc_count: usize,
    /// Página actual (base 0).
    pub page: usize,
    /// Total de páginas del documento (0 mientras abre o si falló).
    pub total_pages: usize,
    /// Indica si el worker secundario está abriendo el archivo o renderizando.
    pub loading: bool,
    /// Error legible si el archivo no pudo abrirse o renderizarse.
    pub error: Option<&'a str>,
    /// Textura de la página actual, si ya llegó del worker.
    pub page_texture: Option<egui::TextureId>,
    /// Tamaño base en puntos PDF de la página actual.
    pub page_size: Vec2,
    /// Tema de hoja actual del lector para el color de espera.
    pub page_theme: ReaderTheme,
}

/// Acción emitida por el usuario dentro del modal de *Quick Look*.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickLookAction {
    /// Cierra la vista rápida (`Esc`, `Espacio`, `×` o clic fuera).
    Close,
    /// Salta a la página anterior de la lista (`←` / `RePág`).
    PrevPage,
    /// Avanza una página dentro del documento (`→` / `AvPág`).
    NextPage,
    /// Salta directamente a una página concreta (base 0), p. ej. progreso guardado.
    JumpToPage(usize),
    /// Salta al documento anterior de la lista visible (`↑`).
    PrevDoc,
    /// Salta al documento siguiente de la lista visible (`↓`).
    NextDoc,
    /// Abre el documento en una pestaña real en la página mostrada (`Enter`).
    OpenInTab,
    /// Copia un enlace profundo `woffices-docs://open?path=...&page=N`.
    CopyLink,
    /// Cierra la vista rápida y abre el panel lateral de detalles.
    ShowDetails,
}

/// Calcula el rectángulo de la hoja ajustada (*contain*) dentro de `stage`.
#[must_use]
pub fn quick_look_page_rect(stage: Rect, page_size: Vec2) -> Rect {
    let inner = stage.shrink2(Vec2::new(20.0, 16.0));
    if inner.width() <= 0.0
        || inner.height() <= 0.0
        || !page_size.x.is_finite()
        || !page_size.y.is_finite()
        || page_size.x <= 0.0
        || page_size.y <= 0.0
    {
        return Rect::from_center_size(inner.center(), Vec2::ZERO);
    }
    let scale = (inner.width() / page_size.x).min(inner.height() / page_size.y);
    let draw_size = page_size * scale;
    Rect::from_center_size(inner.center(), draw_size)
}

/// Calcula el tamaño máximo recomendado del escenario de página para pedir nitidez exacta.
#[must_use]
pub fn quick_look_modal_size(screen: Vec2) -> Vec2 {
    Vec2::new(
        (screen.x * 0.86).clamp(520.0, 1080.0).min(screen.x - 32.0),
        (screen.y * 0.90).clamp(420.0, 860.0).min(screen.y - 32.0),
    )
}

/// Renderiza el modal flotante de *Quick Look* centrado sobre la biblioteca.
pub fn render_quick_look(ctx: &egui::Context, view: QuickLookView<'_>) -> Option<QuickLookAction> {
    let screen = ctx.screen_rect();
    let mut action = None;

    // Fondo atenuado: clic fuera cierra la vista rápida.
    egui::Area::new(egui::Id::new("quick_look_backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, Rounding::ZERO, Color32::from_black_alpha(162));
            if resp.clicked() {
                action = Some(QuickLookAction::Close);
            }
        });

    let modal_size = quick_look_modal_size(screen.size());
    let modal_rect = Rect::from_center_size(screen.center(), modal_size);

    egui::Area::new(egui::Id::new("quick_look_card"))
        .order(egui::Order::Foreground)
        .fixed_pos(modal_rect.min)
        .show(ctx, |ui| {
            let card_shadow = Theme::shadow_color(44, 175);
            egui::Frame::none()
                .fill(Theme::bg_surface())
                .stroke(Stroke::new(1.0_f32, Theme::border_card()))
                .rounding(Rounding::same(RADIUS_CARD))
                .shadow(Shadow {
                    offset: Vec2::new(0.0, 12.0),
                    blur: 32.0,
                    spread: 0.0,
                    color: card_shadow,
                })
                .show(ui, |ui| {
                    ui.set_min_size(modal_size);
                    ui.set_max_size(modal_size);
                    ui.spacing_mut().item_spacing = Vec2::ZERO;

                    // Cabecera compacta.
                    egui::Frame::none()
                        .inner_margin(Margin::symmetric(16.0, 10.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    if close_icon_button(
                                        ui,
                                        tr(
                                            "Cerrar vista rápida (Esc / Espacio)",
                                            "Close Quick Look (Esc / Space)",
                                        ),
                                    ) {
                                        action = Some(QuickLookAction::Close);
                                    }

                                    let open_label = format!(
                                        "{}  {}",
                                        icons::ARROW_SQUARE_OUT,
                                        tr("Abrir", "Open")
                                    );
                                    if modal_primary_button(ui, &open_label) {
                                        action = Some(QuickLookAction::OpenInTab);
                                    }

                                    let details_tip = tr(
                                        "Cerrar y ver detalles del documento",
                                        "Close and show document details",
                                    );
                                    let details_resp = ghost_button(ui, icons::INFO, false);
                                    details_resp.widget_info(|| {
                                        egui::WidgetInfo::labeled(
                                            egui::WidgetType::Button,
                                            true,
                                            details_tip,
                                        )
                                    });
                                    if non_interactive_hover_text(details_resp, details_tip)
                                        .clicked()
                                    {
                                        action = Some(QuickLookAction::ShowDetails);
                                    }

                                    let link_tip = tr(
                                        "Copiar enlace a esta página",
                                        "Copy link to this page",
                                    );
                                    let link_resp = ghost_button(ui, icons::LINK_SIMPLE, false);
                                    link_resp.widget_info(|| {
                                        egui::WidgetInfo::labeled(
                                            egui::WidgetType::Button,
                                            true,
                                            link_tip,
                                        )
                                    });
                                    if non_interactive_hover_text(link_resp, link_tip).clicked() {
                                        action = Some(QuickLookAction::CopyLink);
                                    }

                                    if !view.doc.read
                                        && view.total_pages > 1
                                        && let Some(one_based) = view.doc.reading_page
                                        && one_based > 1
                                    {
                                        let target = (one_based as usize)
                                            .saturating_sub(1)
                                            .min(view.total_pages - 1);
                                        if target != view.page {
                                            let jump_label = if is_english() {
                                                format!("{}  p. {one_based}", icons::BOOK_OPEN)
                                            } else {
                                                format!("{}  Pág. {one_based}", icons::BOOK_OPEN)
                                            };
                                            let jump_btn = egui::Button::new(
                                                RichText::new(jump_label)
                                                    .size(11.0)
                                                    .color(Theme::text_primary()),
                                            )
                                            .fill(Theme::bg_hover())
                                            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                                            .rounding(Rounding::same(RADIUS_PILL))
                                            .min_size(Vec2::new(0.0, 26.0));
                                            let jump_resp = ui
                                                .add(jump_btn)
                                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                                            let jump_tip = tr(
                                                "Saltar a la última página leída",
                                                "Jump to last read page",
                                            );
                                            if non_interactive_hover_text(jump_resp, jump_tip)
                                                .clicked()
                                            {
                                                action = Some(QuickLookAction::JumpToPage(target));
                                            }
                                        }
                                    }

                                    let text_w = (ui.available_width() - 8.0).max(80.0);
                                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                        ui.set_max_width(text_w);
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 1.0;
                                            let title = clean_display_title(&view.doc.title);
                                            ui.add(
                                                egui::Label::new(
                                                    Theme::semibold(title, 13.5)
                                                        .color(Theme::text_primary()),
                                                )
                                                .truncate(),
                                            );
                                            let meta = format_meta_line(
                                                view.doc,
                                                view.doc_index,
                                                view.doc_count,
                                            );
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(meta)
                                                        .size(11.0)
                                                        .color(Theme::text_muted()),
                                                )
                                                .truncate(),
                                            );
                                        });
                                    });
                                });
                            });
                        });

                    crate::theme::hairline_divider(ui);

                    // Escenario central de página.
                    let footer_h = 44.0_f32;
                    let stage_h = (ui.available_height() - footer_h).max(160.0);
                    let (stage_rect, stage_resp) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), stage_h),
                        Sense::click(),
                    );
                    let painter = ui.painter().with_clip_rect(stage_rect);
                    painter.rect_filled(stage_rect, Rounding::ZERO, Theme::bg_reader());

                    if let Some(error) = view.error {
                        painter.text(
                            stage_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            format!("{}  {error}", icons::WARNING),
                            egui::FontId::proportional(13.0),
                            Theme::danger(),
                        );
                    } else if view.total_pages > 0 {
                        let page_rect = quick_look_page_rect(stage_rect, view.page_size);
                        if page_rect.width() > 0.0 && page_rect.height() > 0.0 {
                            let (placeholder, _) = paper_swatch(view.page_theme);
                            painter.add(
                                Shadow {
                                    offset: Vec2::new(0.0, 4.0),
                                    blur: 18.0,
                                    spread: 0.0,
                                    color: Theme::shadow_color(34, 140),
                                }
                                .as_shape(page_rect, Rounding::ZERO),
                            );
                            painter.rect_filled(page_rect, Rounding::ZERO, placeholder);
                            if let Some(tex_id) = view.page_texture {
                                painter.image(
                                    tex_id,
                                    page_rect,
                                    Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                                    Color32::WHITE,
                                );
                            } else {
                                let ink = match view.page_theme {
                                    ReaderTheme::Light | ReaderTheme::Sepia => {
                                        Color32::from_rgb(0x3f, 0x3a, 0x34)
                                    }
                                    ReaderTheme::DarkSoft | ReaderTheme::DarkInverted => {
                                        Color32::from_rgb(0xd6, 0xd2, 0xc9)
                                    }
                                };
                                painter.text(
                                    page_rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    tr("Renderizando página…", "Rendering page…"),
                                    egui::FontId::proportional(12.0),
                                    ink.gamma_multiply(0.65),
                                );
                            }
                        }
                        if stage_resp.secondary_clicked() && view.page > 0 {
                            action = Some(QuickLookAction::PrevPage);
                        } else if stage_resp.clicked()
                            && let Some(pos) = stage_resp.interact_pointer_pos()
                        {
                            if pos.x <= stage_rect.min.x + stage_rect.width() * 0.22 {
                                if view.page > 0 {
                                    action = Some(QuickLookAction::PrevPage);
                                }
                            } else if view.page + 1 < view.total_pages {
                                action = Some(QuickLookAction::NextPage);
                            }
                        }
                    } else if view.loading {
                        painter.text(
                            stage_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            tr("Cargando vista rápida…", "Loading Quick Look…"),
                            egui::FontId::proportional(13.0),
                            Theme::text_secondary(),
                        );
                    }

                    crate::theme::hairline_divider(ui);

                    // Pie compacto con atajos y paginación.
                    egui::Frame::none()
                        .inner_margin(Margin::symmetric(16.0, 8.0))
                        .show(ui, |ui| {
                            ui.set_height(footer_h - 16.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 12.0;
                                ui.label(
                                    RichText::new(tr(
                                        "←/→ pág.  ·  ↑/↓ doc.  ·  Enter abrir  ·  Espacio/Esc cerrar",
                                        "←/→ page  ·  ↑/↓ doc  ·  Enter open  ·  Space/Esc close",
                                    ))
                                    .size(11.0)
                                    .color(Theme::text_muted()),
                                );

                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    if view.doc_count > 1 {
                                        let next_doc_ok = view.doc_index + 1 < view.doc_count;
                                        let prev_doc_ok = view.doc_index > 0;
                                        let next_d = nav_pill_button(
                                            ui,
                                            icons::CARET_DOWN,
                                            next_doc_ok,
                                            tr("Siguiente documento (↓)", "Next document (↓)"),
                                        );
                                        if next_d.clicked() {
                                            action = Some(QuickLookAction::NextDoc);
                                        }
                                        let prev_d = nav_pill_button(
                                            ui,
                                            icons::CARET_UP,
                                            prev_doc_ok,
                                            tr("Documento anterior (↑)", "Previous document (↑)"),
                                        );
                                        if prev_d.clicked() {
                                            action = Some(QuickLookAction::PrevDoc);
                                        }
                                        let (_, sep) = ui.allocate_space(Vec2::new(8.0, 14.0));
                                        ui.painter().vline(
                                            sep.center().x,
                                            sep.y_range(),
                                            Stroke::new(1.0_f32, Theme::border_subtle()),
                                        );
                                    }

                                    let next_ok =
                                        view.total_pages > 0 && view.page + 1 < view.total_pages;
                                    let prev_ok = view.page > 0;
                                    if nav_pill_button(
                                        ui,
                                        icons::CARET_RIGHT,
                                        next_ok,
                                        tr("Página siguiente (→)", "Next page (→)"),
                                    )
                                    .clicked()
                                    {
                                        action = Some(QuickLookAction::NextPage);
                                    }
                                    let page_text = if view.total_pages > 0 {
                                        format!("{} / {}", view.page + 1, view.total_pages)
                                    } else {
                                        "— / —".to_owned()
                                    };
                                    ui.label(
                                        RichText::new(page_text)
                                            .size(11.5)
                                            .monospace()
                                            .color(Theme::text_primary()),
                                    );
                                    if nav_pill_button(
                                        ui,
                                        icons::CARET_LEFT,
                                        prev_ok,
                                        tr("Página anterior (←)", "Previous page (←)"),
                                    )
                                    .clicked()
                                    {
                                        action = Some(QuickLookAction::PrevPage);
                                    }
                                });
                            });
                        });
                });
        });

    action
}

fn nav_pill_button(ui: &mut egui::Ui, icon: &str, enabled: bool, tip: &str) -> egui::Response {
    let resp = ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(icon).size(12.5).color(if enabled {
            Theme::text_primary()
        } else {
            Theme::text_muted().gamma_multiply(0.55)
        }))
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(RADIUS_PILL))
        .min_size(Vec2::new(24.0, 24.0)),
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, tip));
    non_interactive_hover_text(resp, tip)
}

fn format_meta_line(doc: &LibraryDocument, doc_index: usize, doc_count: usize) -> String {
    let author = clean_display_author(doc.author.as_deref());
    let pp = if is_english() { "pp." } else { "pág." };
    let pages = format!("{} {pp}", doc.page_count);
    let size = format_bytes(doc.size_bytes);
    let index_part = format!("{}/{}", doc_index + 1, doc_count);
    let mut parts: Vec<&str> = Vec::with_capacity(4);
    if let Some(a) = author {
        parts.push(a);
    }
    if doc.page_count > 0 {
        parts.push(&pages);
    }
    if doc.size_bytes > 0 {
        parts.push(&size);
    }
    if doc_count > 1 {
        parts.push(&index_part);
    }
    parts.join("  ·  ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_doc() -> LibraryDocument {
        LibraryDocument {
            id: "doc-1".to_owned(),
            title: "Guía de sistemas.pdf".to_owned(),
            author: Some("M. Alvarez".to_owned()),
            path: r"C:\docs\guia.pdf".to_owned(),
            page_count: 120,
            size_bytes: 2_048_000,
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
        }
    }

    #[test]
    fn page_rect_fits_inside_stage_and_handles_zero_size() {
        let stage = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(900.0, 600.0));
        let rect = quick_look_page_rect(stage, Vec2::new(612.0, 792.0));
        assert!(rect.min.x >= stage.min.x && rect.max.x <= stage.max.x);
        assert!(rect.min.y >= stage.min.y && rect.max.y <= stage.max.y);
        assert!((rect.center().x - stage.center().x).abs() < 0.01);

        let empty = quick_look_page_rect(stage, Vec2::ZERO);
        assert_eq!(empty.size(), Vec2::ZERO);
    }

    #[test]
    fn quick_look_renders_title_metadata_and_actions_in_es_and_en() {
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let doc = sample_doc();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1280.0, 800.0));

        let render_texts = |locale: crate::i18n::Locale| -> Vec<String> {
            crate::i18n::set_locale(locale);
            let mut shapes = Vec::new();
            // `egui::Area` realiza un primer frame de medición antes de pintar.
            for _ in 0..2 {
                let out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ctx| {
                        let _ = render_quick_look(
                            ctx,
                            QuickLookView {
                                doc: &doc,
                                doc_index: 0,
                                doc_count: 3,
                                page: 4,
                                total_pages: 120,
                                loading: false,
                                error: None,
                                page_texture: None,
                                page_size: Vec2::new(612.0, 792.0),
                                page_theme: ReaderTheme::DarkSoft,
                            },
                        );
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
        assert!(
            es.iter().any(|t| t.contains("Guía de sistemas")),
            "es texts: {es:?}"
        );
        assert!(
            es.iter().any(|t| t.contains("120 pág.")),
            "es texts: {es:?}"
        );
        assert!(es.iter().any(|t| t.contains("5 / 120")), "es texts: {es:?}");
        assert!(es.iter().any(|t| t.contains("Abrir")), "es texts: {es:?}");

        let en = render_texts(crate::i18n::Locale::En);
        assert!(en.iter().any(|t| t.contains("120 pp.")), "en texts: {en:?}");
        assert!(en.iter().any(|t| t.contains("Open")), "en texts: {en:?}");
        crate::i18n::set_locale(crate::i18n::Locale::Es);
    }

    #[test]
    fn quick_look_shows_progress_jump_and_rendering_indicator() {
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let mut doc = sample_doc();
        doc.reading_page = Some(12);
        let screen = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1280.0, 800.0));

        let render_with_page = |locale: crate::i18n::Locale, page: usize| -> Vec<String> {
            crate::i18n::set_locale(locale);
            let mut shapes = Vec::new();
            for _ in 0..2 {
                let out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ctx| {
                        let _ = render_quick_look(
                            ctx,
                            QuickLookView {
                                doc: &doc,
                                doc_index: 0,
                                doc_count: 1,
                                page,
                                total_pages: 120,
                                loading: false,
                                error: None,
                                page_texture: None,
                                page_size: Vec2::new(612.0, 792.0),
                                page_theme: ReaderTheme::Light,
                            },
                        );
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

        let es = render_with_page(crate::i18n::Locale::Es, 0);
        assert!(es.iter().any(|t| t.contains("Pág. 12")), "es: {es:?}");
        assert!(
            es.iter().any(|t| t.contains("Renderizando página…")),
            "es: {es:?}"
        );

        let en = render_with_page(crate::i18n::Locale::En, 0);
        assert!(en.iter().any(|t| t.contains("p. 12")), "en: {en:?}");
        assert!(
            en.iter().any(|t| t.contains("Rendering page…")),
            "en: {en:?}"
        );

        let on_target = render_with_page(crate::i18n::Locale::Es, 11);
        assert!(
            !on_target.iter().any(|t| t.contains("Pág. 12")),
            "no debe mostrarse si ya estamos en esa página: {on_target:?}"
        );
        crate::i18n::set_locale(crate::i18n::Locale::Es);
    }
}
