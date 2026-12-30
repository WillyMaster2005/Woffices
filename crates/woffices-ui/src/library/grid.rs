//! Vista en cuadrícula, tarjetas de documento y pintado de portadas/facsímiles.

use egui::{Align, Color32, Layout, Rect, RichText, Rounding, Stroke, Vec2};
use woffices_core::{DocumentStatus, OcrJobStatus, TextSource};

use super::list::{document_context_menu, handle_document_response};
use super::{
    CARD_PAD, CARD_TEXT_HEIGHT, COVER_RATIO, GRID_GAP, LibraryAction, LibraryDocument, LibraryView,
    MIN_CELL, status_style, tint_for,
};
use crate::i18n::tr;
use crate::icons;
use crate::theme::Theme;

/// Métricas de la retícula según la densidad elegida (sin cambiar tipografía).
pub(super) const fn grid_metrics(compact: bool) -> (f32, f32, f32, f32) {
    if compact {
        (6.0, 12.0, 152.0, 56.0)
    } else {
        (CARD_PAD, GRID_GAP, MIN_CELL, CARD_TEXT_HEIGHT)
    }
}

pub(super) fn render_grid(
    ui: &mut egui::Ui,
    view: &mut LibraryView,
    documents: &[LibraryDocument],
    thumbnails: &rustc_hash::FxHashMap<String, egui::TextureId>,
    reading_list_id: Option<&str>,
    action: &mut Option<LibraryAction>,
) {
    let (card_pad, grid_gap, min_cell, text_height) = grid_metrics(Theme::is_compact_density());
    let available = ui.available_width();
    let columns = (((available + grid_gap) / (min_cell + grid_gap)).floor() as usize).max(1);
    let cell_width =
        ((available - grid_gap * (columns as f32 - 1.0)) / columns as f32).max(min_cell);
    let cover_height = (cell_width - card_pad * 2.0) * COVER_RATIO;
    let card_height = card_pad + cover_height + 8.0 + text_height + card_pad;

    ui.spacing_mut().item_spacing = Vec2::new(grid_gap, grid_gap);
    let rows = documents.len().div_ceil(columns);

    view.visible_doc_range = 0..0;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show_rows(ui, card_height, rows, |ui, range| {
            let doc_start = (range.start * columns).min(documents.len());
            let doc_end = (range.end * columns).min(documents.len());
            view.visible_doc_range = doc_start..doc_end;
            let selected_flags: Vec<bool> = if view.selection.len() > 8 {
                let set: std::collections::HashSet<&str> =
                    view.selection.iter().map(String::as_str).collect();
                documents[doc_start..doc_end]
                    .iter()
                    .map(|doc| set.contains(doc.id.as_str()))
                    .collect()
            } else {
                documents[doc_start..doc_end]
                    .iter()
                    .map(|doc| view.selection.iter().any(|id| id == &doc.id))
                    .collect()
            };
            for row in range {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = grid_gap;
                    let start = row * columns;
                    let end = (start + columns).min(documents.len());
                    // Las filas incompletas se centran: con pocos documentos,
                    // una tarjeta suelta pegada a la izquierda deja un vacío
                    // que parece un fallo de carga.
                    let count = (end - start) as f32;
                    let row_width = cell_width * count + grid_gap * (count - 1.0).max(0.0);
                    ui.add_space(((ui.available_width() - row_width) / 2.0).max(0.0));

                    for (offset, doc) in documents[start..end].iter().enumerate() {
                        let order_pos = reading_list_id.map(|_| start + offset);
                        let selected = selected_flags
                            .get((start + offset).saturating_sub(doc_start))
                            .copied()
                            .unwrap_or(false);
                        let response = document_card(
                            ui,
                            doc,
                            CardMetrics {
                                width: cell_width,
                                cover_height,
                                height: card_height,
                                card_pad,
                                ocr_job: view.ocr_jobs.get(&doc.id),
                            },
                            selected,
                            order_pos,
                            thumbnails.get(&doc.id).copied(),
                        );
                        // Un clic abre los detalles; doble clic abre el PDF,
                        // como en el prototipo. Ctrl+clic suma a la selección.
                        handle_document_response(&response, ui, view, doc, action);
                        response.context_menu(|ui| {
                            document_context_menu(
                                ui,
                                view,
                                doc,
                                reading_list_id,
                                order_pos,
                                documents.len(),
                                action,
                            );
                        });
                        crate::theme::non_interactive_hover_text(response, doc.path.as_str());
                    }
                });
            }
        });
}

#[derive(Clone, Copy)]
struct CardMetrics<'a> {
    width: f32,
    cover_height: f32,
    height: f32,
    card_pad: f32,
    ocr_job: Option<&'a OcrJobStatus>,
}

fn document_card(
    ui: &mut egui::Ui,
    doc: &LibraryDocument,
    metrics: CardMetrics<'_>,
    selected: bool,
    order_pos: Option<usize>,
    thumbnail: Option<egui::TextureId>,
) -> egui::Response {
    let CardMetrics {
        width,
        cover_height,
        height,
        card_pad,
        ocr_job,
    } = metrics;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hovered = response.hovered();
    let rounding = Rounding::same(crate::theme::RADIUS_CARD);
    let hover_t = ui.ctx().animate_bool_with_time(
        response.id.with("hover"),
        hovered,
        crate::theme::Theme::anim_time(0.14),
    );
    let select_t = ui.ctx().animate_bool_with_time(
        response.id.with("selected"),
        selected,
        crate::theme::Theme::anim_time(0.16),
    );

    if ui.is_rect_visible(rect) {
        let lift = -2.0 * hover_t;
        let cover = Rect::from_min_size(
            rect.min + Vec2::new(card_pad, card_pad + lift),
            Vec2::new(width - card_pad * 2.0, cover_height),
        );
        {
            let painter = ui.painter();
            // Galería «Object-First»: sin caja gris en reposo; halo suave al pasar o seleccionar.
            if hover_t > 0.001 || select_t > 0.001 {
                let hover_fill = crate::theme::lerp_color(
                    Color32::TRANSPARENT,
                    Theme::bg_hover(),
                    hover_t * 0.65,
                );
                let fill = crate::theme::lerp_color(hover_fill, Theme::accent_subtle(), select_t);
                painter.rect_filled(rect, rounding, fill);
            }
            if select_t > 0.001 {
                let stroke =
                    crate::theme::lerp_color(Color32::TRANSPARENT, Theme::accent(), select_t);
                painter.rect_stroke(rect, rounding, Stroke::new(1.5_f32, stroke));
            } else if hover_t > 0.01 {
                let stroke = crate::theme::lerp_color(
                    Color32::TRANSPARENT,
                    Theme::border_subtle(),
                    hover_t * 0.8,
                );
                painter.rect_stroke(rect, rounding, Stroke::new(1.0_f32, stroke));
            }
            if response.has_focus() {
                crate::theme::paint_focus_ring(painter, rect, rounding);
            }

            // Doble sombra ambiental calibrada bajo el objeto portada (difusión + contacto).
            let (contact_shadow, ambient_shadow) = if Theme::is_light_mode() {
                (
                    Color32::from_rgba_unmultiplied(46, 38, 26, (22.0 + 12.0 * hover_t) as u8),
                    Color32::from_rgba_unmultiplied(46, 38, 26, (16.0 + 14.0 * hover_t) as u8),
                )
            } else if Theme::is_warm_dark() {
                (
                    Color32::from_rgba_unmultiplied(10, 6, 2, (92.0 + 28.0 * hover_t) as u8),
                    Color32::from_rgba_unmultiplied(8, 5, 2, (58.0 + 30.0 * hover_t) as u8),
                )
            } else {
                (
                    Color32::from_black_alpha((82.0 + 28.0 * hover_t) as u8),
                    Color32::from_black_alpha((54.0 + 26.0 * hover_t) as u8),
                )
            };
            let cover_rounding = Rounding::same(crate::theme::RADIUS_SM);
            painter.rect_filled(
                cover
                    .translate(Vec2::new(0.0, 5.0 + 3.0 * hover_t))
                    .expand2(Vec2::new(1.5, 0.5)),
                cover_rounding,
                ambient_shadow,
            );
            painter.rect_filled(
                cover.translate(Vec2::new(0.0, 2.0 + 1.0 * hover_t)),
                cover_rounding,
                contact_shadow,
            );

            paint_cover_or_thumbnail(
                painter,
                cover,
                Rounding::same(crate::theme::RADIUS_SM),
                &doc.id,
                6.0,
                thumbnail,
            );

            if let Some(pos) = order_pos {
                let text = format!("#{}", pos + 1);
                let galley = painter.layout_no_wrap(
                    text,
                    egui::FontId::monospace(10.0),
                    Theme::text_primary(),
                );
                let badge_size = Vec2::new((galley.size().x + 10.0).max(22.0), 18.0);
                let badge_rect = Rect::from_min_size(
                    egui::pos2(cover.left() + 8.0, cover.top() + 8.0),
                    badge_size,
                );
                painter.rect_filled(
                    badge_rect,
                    Rounding::same(crate::theme::RADIUS_PILL),
                    Theme::bg_surface().gamma_multiply(0.90),
                );
                painter.rect_stroke(
                    badge_rect,
                    Rounding::same(crate::theme::RADIUS_PILL),
                    Stroke::new(1.0_f32, Theme::border_subtle()),
                );
                painter.galley(
                    badge_rect.center() - galley.size() * 0.5,
                    galley,
                    Theme::text_primary(),
                );
            }

            // Insignia discreta de favorito en la esquina superior derecha de la portada.
            if doc.favorite {
                let badge = Rect::from_center_size(
                    egui::pos2(cover.right() - 12.0, cover.top() + 12.0),
                    Vec2::splat(18.0),
                );
                painter.circle_filled(
                    badge.center(),
                    9.0,
                    Theme::bg_surface().gamma_multiply(0.88),
                );
                painter.text(
                    badge.center(),
                    egui::Align2::CENTER_CENTER,
                    icons::STAR,
                    egui::FontId::proportional(10.5),
                    Theme::warning(),
                );
            }

            // Barra de progreso de lectura (2.5 px) integrada al pie de la portada,
            // retraída lo justo para no invadir el radio de las esquinas inferiores.
            if !doc.read
                && let Some(reading_page) = doc.reading_page
                && doc.page_count > 0
            {
                let progress = (reading_page as f32 / doc.page_count as f32).clamp(0.04, 1.0);
                let inset_x = crate::theme::RADIUS_SM;
                let track = Rect::from_min_max(
                    egui::pos2(cover.left() + inset_x, cover.bottom() - 6.0),
                    egui::pos2(cover.right() - inset_x, cover.bottom() - 3.5),
                );
                let track_rounding = Rounding::same(crate::theme::RADIUS_PILL);
                painter.rect_filled(track, track_rounding, Color32::from_black_alpha(45));
                let fill_rect = Rect::from_min_max(
                    track.min,
                    egui::pos2(track.left() + track.width() * progress, track.max.y),
                );
                let bar_color = crate::theme::lerp_color(
                    crate::theme::lerp_color(Theme::text_secondary(), Theme::accent(), 0.35),
                    Theme::accent(),
                    hover_t.max(select_t),
                );
                painter.rect_filled(fill_rect, track_rounding, bar_color);
            }
        }

        let text_rect = Rect::from_min_max(
            egui::pos2(
                rect.left() + card_pad,
                rect.min.y + card_pad + cover_height + 9.0,
            ),
            egui::pos2(rect.right() - card_pad, rect.bottom() - 4.0),
        );
        let mut text_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(text_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        text_ui.spacing_mut().item_spacing.y = 2.0;

        // Título de hasta 2 líneas limpias antes de truncar.
        let title_text = ellipsize_two_lines(&doc.title, 44);
        text_ui.add(
            egui::Label::new(Theme::semibold(title_text, 12.5).color(Theme::text_primary())).wrap(),
        );

        let author = doc
            .author
            .as_deref()
            .unwrap_or_else(|| tr("Sin autor", "Unknown author"));
        text_ui.add(
            egui::Label::new(
                RichText::new(if crate::i18n::is_english() {
                    format!("{author} · {} pp.", doc.page_count)
                } else {
                    format!("{author} · {} pág.", doc.page_count)
                })
                .size(10.5)
                .color(Theme::text_secondary()),
            )
            .truncate(),
        );

        // Estado silencioso cuando está sano (`Ready`); solo habla si aporta progreso o alerta.
        if doc.status != DocumentStatus::Ready {
            let (color, icon, label) = status_badge(doc.status);
            text_ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(RichText::new(icon).size(10.5).color(color));
                ui.add(egui::Label::new(RichText::new(label).size(10.5).color(color)).truncate());
            });
        } else if let Some(job) = ocr_job {
            let (icon, label, color) = ocr_job_compact_label(job);
            text_ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(RichText::new(icon).size(10.5).color(color));
                ui.add(egui::Label::new(RichText::new(label).size(10.5).color(color)).truncate());
            });
        } else if doc.scanned {
            text_ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(
                    RichText::new(icons::FILE_TEXT)
                        .size(10.5)
                        .color(Theme::warning()),
                );
                ui.label(
                    RichText::new(tr("Sin texto", "No text"))
                        .size(10.5)
                        .color(Theme::warning()),
                );
            });
        } else if doc.text_source == TextSource::Ocr {
            text_ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(
                    RichText::new(icons::FILE_TEXT)
                        .size(10.5)
                        .color(Theme::accent_text()),
                );
                ui.label(RichText::new("OCR").size(10.5).color(Theme::accent_text()));
            });
        } else if doc.read {
            text_ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(
                    RichText::new(icons::CHECK)
                        .size(10.5)
                        .color(Theme::success()),
                );
                ui.label(
                    RichText::new(tr("Leído", "Read"))
                        .size(10.5)
                        .color(Theme::success()),
                );
            });
        } else if let Some(page) = doc.reading_page {
            let shown = page.min(doc.page_count.max(1));
            let page_color = crate::theme::lerp_color(
                Theme::text_muted(),
                Theme::accent_text(),
                hover_t.max(select_t),
            );
            text_ui.label(
                RichText::new(if crate::i18n::is_english() {
                    format!("Page {shown}")
                } else {
                    format!("Pág. {shown}")
                })
                .size(10.0)
                .monospace()
                .color(page_color),
            );
        }
    }

    response
}

fn ellipsize_two_lines(title: &str, max_chars: usize) -> String {
    if title.chars().count() <= max_chars {
        return title.to_owned();
    }
    let mut out: String = title.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

pub(super) fn ocr_job_compact_label(job: &OcrJobStatus) -> (&'static str, String, Color32) {
    match job {
        OcrJobStatus::Queued => (
            icons::CLOCK,
            tr("OCR · en cola", "OCR · queued").to_owned(),
            Theme::text_secondary(),
        ),
        OcrJobStatus::Running { done, total } => (
            icons::FILE_TEXT,
            format!("OCR {done}/{total}"),
            Theme::accent_text(),
        ),
        OcrJobStatus::Paused { done, total } => (
            icons::PAUSE,
            if crate::i18n::is_english() {
                format!("OCR {done}/{total} · paused")
            } else {
                format!("OCR {done}/{total} · pausado")
            },
            Theme::warning(),
        ),
        OcrJobStatus::Failed { .. } => (
            icons::WARNING,
            tr("OCR · error", "OCR · failed").to_owned(),
            Theme::danger(),
        ),
    }
}

pub(super) fn status_badge(status: DocumentStatus) -> (Color32, &'static str, &'static str) {
    let (color, label) = status_style(status);
    let icon = match status {
        DocumentStatus::Ready => icons::CHECK,
        DocumentStatus::Extracting | DocumentStatus::Pending | DocumentStatus::Stale => {
            icons::CLOCK
        }
        DocumentStatus::Failed => icons::X_CIRCLE,
        DocumentStatus::Missing => icons::WARNING,
    };
    (color, icon, label)
}

pub(crate) fn paint_cover_or_thumbnail(
    painter: &egui::Painter,
    cover: Rect,
    rounding: Rounding,
    doc_id: &str,
    spine_width: f32,
    thumbnail: Option<egui::TextureId>,
) {
    if let Some(tex_id) = thumbnail {
        // `RectShape` con `fill_texture_id` recorta la textura al mismo radio
        // que el borde para que las esquinas cuadradas de la miniatura no sobresalgan.
        painter.add(egui::epaint::RectShape {
            rect: cover,
            rounding,
            fill: Color32::WHITE,
            stroke: Stroke::NONE,
            blur_width: 0.0,
            fill_texture_id: tex_id,
            uv: Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        });
        // Pliegue discreto de encuadernación + borde superior sutil en miniaturas reales.
        if cover.width() >= 36.0 {
            let spine_x = cover.left() + spine_width.min(5.0);
            painter.vline(
                spine_x,
                (cover.top() + rounding.nw)..=(cover.bottom() - rounding.sw),
                Stroke::new(1.0_f32, Color32::from_black_alpha(26)),
            );
            painter.vline(
                spine_x + 1.0,
                (cover.top() + rounding.nw)..=(cover.bottom() - rounding.sw),
                Stroke::new(1.0_f32, Color32::from_white_alpha(22)),
            );
        }
        painter.rect_stroke(
            cover,
            rounding,
            Stroke::new(1.0_f32, Theme::border_subtle()),
        );
        crate::theme::paint_top_highlight(painter, cover, rounding.nw);
    } else {
        let tint = tint_for(doc_id);
        painter.rect_filled(cover, rounding, tint.paper);
        painter.rect_filled(
            Rect::from_min_size(cover.min, Vec2::new(spine_width, cover.height())),
            Rounding {
                nw: rounding.nw,
                sw: rounding.sw,
                ne: 0.0,
                se: 0.0,
            },
            tint.spine,
        );
        // Pliegue sutil de encuadernación junto al lomo.
        painter.vline(
            cover.left() + spine_width + 0.5,
            cover.y_range(),
            Stroke::new(1.0_f32, Color32::from_black_alpha(18)),
        );
        painter.rect_stroke(
            cover,
            rounding,
            Stroke::new(1.0_f32, Color32::from_black_alpha(24)),
        );
        paint_cover_facsimile(painter, cover, tint.spine, doc_id);
    }
}

pub(crate) fn paint_cover_facsimile(
    painter: &egui::Painter,
    cover: Rect,
    ink: Color32,
    doc_id: &str,
) {
    let left = cover.left() + 18.0;
    let right = cover.right() - 14.0;
    let width = right - left;
    if width <= 8.0 {
        return;
    }

    let variant = doc_id
        .bytes()
        .fold(0_u8, |acc, b| acc.wrapping_mul(31).wrapping_add(b))
        % 3;

    // Paspartú interior fino estilo editorial.
    let mat = Rect::from_min_max(
        egui::pos2(cover.left() + 13.0, cover.top() + 12.0),
        egui::pos2(cover.right() - 10.0, cover.bottom() - 12.0),
    );
    if variant == 1 && mat.width() > 16.0 && mat.height() > 24.0 {
        painter.rect_stroke(
            mat,
            Rounding::same(crate::theme::RADIUS_XS),
            Stroke::new(1.0_f32, ink.gamma_multiply(0.22)),
        );
    }

    let kicker_y = cover.top() + 22.0;
    painter.line_segment(
        [
            egui::pos2(left, kicker_y),
            egui::pos2(left + width * 0.36, kicker_y),
        ],
        Stroke::new(2.0_f32, ink.gamma_multiply(0.85)),
    );

    let title_y = cover.top() + cover.height() * 0.33;
    let title_stroke = Stroke::new(1.5_f32, ink);
    let ratios: &[f32] = match variant {
        0 => &[0.82, 0.64],
        1 => &[0.74, 0.52, 0.60],
        _ => &[0.88, 0.45],
    };
    for (idx, ratio) in ratios.iter().enumerate() {
        let y = title_y + idx as f32 * 8.5;
        painter.line_segment(
            [egui::pos2(left, y), egui::pos2(left + width * ratio, y)],
            title_stroke,
        );
    }

    let rule_y = cover.bottom() - 38.0;
    painter.line_segment(
        [egui::pos2(left, rule_y), egui::pos2(right, rule_y)],
        Stroke::new(1.0_f32, ink.gamma_multiply(0.30)),
    );
    for (idx, factor) in [0.54_f32, 0.34].into_iter().enumerate() {
        let y = rule_y + 8.0 + idx as f32 * 8.0;
        painter.line_segment(
            [egui::pos2(left, y), egui::pos2(left + width * factor, y)],
            Stroke::new(1.0_f32, ink.gamma_multiply(0.24)),
        );
    }
}
