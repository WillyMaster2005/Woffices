//! Vista en cuadrícula, tarjetas de documento y pintado de portadas/facsímiles.

use egui::{Align, Color32, Layout, Rect, RichText, Rounding, Stroke, Vec2};
use rustc_hash::{FxHashMap, FxHashSet};
use woffices_core::{DocumentStatus, OcrJobStatus, TextSource};

use super::list::{document_context_menu, handle_document_response};
use super::{
    CARD_PAD, CARD_TEXT_HEIGHT, COVER_RATIO, GRID_GAP, LibraryAction, LibraryDocument, LibraryView,
    MIN_CELL, status_style, tint_for,
};
use crate::i18n::tr;
use crate::icons;
use crate::theme::Theme;

/// Devuelve los `id` de documentos que comparten título limpio (sin distinguir mayúsculas).
///
/// Se calcula una sola vez al refrescar `visible` para que `render_grid` consulte
/// en `O(1)` sin asignaciones por frame.
#[must_use]
pub fn compute_duplicate_title_ids(documents: &[LibraryDocument]) -> FxHashSet<String> {
    compute_duplicate_title_ids_slice(super::DocSlice::all(documents))
}

/// Variante indexada que evita duplicar `LibraryDocument` al refrescar `visible_indices`.
#[must_use]
pub fn compute_duplicate_title_ids_indexed(
    all_documents: &[LibraryDocument],
    visible_indices: &[usize],
) -> FxHashSet<String> {
    compute_duplicate_title_ids_slice(super::DocSlice::indexed(all_documents, visible_indices))
}

fn compute_duplicate_title_ids_slice(documents: super::DocSlice<'_>) -> FxHashSet<String> {
    // Primero resuelve duplicados exactos por `&str` prestado (0 asignaciones y
    // sin `to_ascii_lowercase()`); solo las grafías nuevas pasan al mapa en minúsculas.
    let mut exact_seen: FxHashMap<&str, Option<usize>> =
        FxHashMap::with_capacity_and_hasher(documents.len(), Default::default());
    let mut lower_seen: FxHashMap<String, Option<usize>> = FxHashMap::default();
    let mut duplicates = FxHashSet::default();
    for (idx, doc) in documents.iter().enumerate() {
        let clean = crate::display::clean_display_title(&doc.title);
        if let Some(slot) = exact_seen.get_mut(clean) {
            if let Some(first_idx) = slot.take()
                && let Some(first) = documents.get(first_idx)
            {
                duplicates.insert(first.id.clone());
            }
            duplicates.insert(doc.id.clone());
            continue;
        }
        exact_seen.insert(clean, Some(idx));
        let key = clean.to_ascii_lowercase();
        if let Some(slot) = lower_seen.get_mut(&key) {
            if let Some(first_idx) = slot.take()
                && let Some(first) = documents.get(first_idx)
            {
                duplicates.insert(first.id.clone());
            }
            duplicates.insert(doc.id.clone());
        } else {
            lower_seen.insert(key, Some(idx));
        }
    }
    duplicates
}

/// Métricas de la retícula según la densidad elegida (sin cambiar tipografía).
pub(super) const fn grid_metrics(compact: bool) -> (f32, f32, f32, f32) {
    if compact {
        (6.0, 12.0, 152.0, 64.0)
    } else {
        (CARD_PAD, GRID_GAP, MIN_CELL, CARD_TEXT_HEIGHT)
    }
}

pub(super) fn render_grid(
    ui: &mut egui::Ui,
    view: &mut LibraryView,
    documents: super::DocSlice<'_>,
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
    let scroll_id = ui.make_persistent_id("library_grid_scroll");
    if std::mem::take(&mut view.reset_scroll) {
        crate::scroll::reset_smooth_scroll(ui.ctx(), scroll_id);
    }
    crate::scroll::smooth_scroll_show_rows(
        ui,
        "library_grid_scroll",
        egui::ScrollArea::vertical().auto_shrink([false, false]),
        card_height,
        rows,
        |ui, range| {
            let doc_start = (range.start * columns).min(documents.len());
            let doc_end = (range.end * columns).min(documents.len());
            view.visible_doc_range = doc_start..doc_end;
            let selected_flags: Vec<bool> = if view.selection.len() > 8 {
                let set: std::collections::HashSet<&str> =
                    view.selection.iter().map(String::as_str).collect();
                documents
                    .slice_iter(doc_start..doc_end)
                    .map(|doc| set.contains(doc.id.as_str()))
                    .collect()
            } else {
                documents
                    .slice_iter(doc_start..doc_end)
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

                    for (offset, doc) in documents.slice_iter(start..end).enumerate() {
                        let order_pos = reading_list_id.map(|_| start + offset);
                        let selected = selected_flags
                            .get((start + offset).saturating_sub(doc_start))
                            .copied()
                            .unwrap_or(false);
                        let thumb = thumbnails.get(&doc.id).copied();
                        let mat_colors = thumb.and_then(|id| view.thumbnail_mats.get(&id).copied());
                        let disambiguate = view
                            .duplicate_title_ids
                            .contains(&doc.id)
                            .then(|| filename_stem(&doc.path));
                        let response = document_card(
                            ui,
                            doc,
                            CardMetrics {
                                width: cell_width,
                                cover_height,
                                height: card_height,
                                card_pad,
                                ocr_job: view.ocr_jobs.get(&doc.id),
                                mat_colors,
                                disambiguate,
                            },
                            selected,
                            order_pos,
                            thumb,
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
        },
    );
}

#[derive(Clone, Copy)]
struct CardMetrics<'a> {
    width: f32,
    cover_height: f32,
    height: f32,
    card_pad: f32,
    ocr_job: Option<&'a OcrJobStatus>,
    mat_colors: Option<[Color32; 2]>,
    disambiguate: Option<&'a str>,
}

/// Extrae el nombre de archivo sin `.pdf` usando solo operaciones de cadena
/// (sin `std::fs`) para desambiguar tarjetas con títulos idénticos.
fn filename_stem(path: &str) -> &str {
    let base = path.rsplit(['/', '\\']).next().unwrap_or(path);
    crate::display::clean_display_title(base)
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
        mat_colors,
        disambiguate,
    } = metrics;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hovered = response.hovered();
    let rounding = Rounding::same(crate::theme::RADIUS_CARD);
    let hover_t = crate::theme::animate_bool_smooth(
        ui.ctx(),
        response.id.with("hover"),
        hovered,
        crate::theme::Theme::anim_time(0.14),
    );
    let select_t = crate::theme::animate_bool_smooth(
        ui.ctx(),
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

            let is_landscape = paint_cover_or_thumbnail_with_mat(
                painter,
                cover,
                Rounding::same(crate::theme::RADIUS_SM),
                &doc.id,
                6.0,
                thumbnail,
                mat_colors,
            );

            if is_landscape && order_pos.is_none() && cover.width() >= 96.0 {
                let top_mat = mat_colors.map_or_else(Theme::bg_subtle, |[top, _]| top);
                let bright = is_light_color(top_mat);
                let (pill_fill, pill_stroke, pill_ink) = if bright {
                    (
                        Color32::from_black_alpha(14),
                        Color32::from_black_alpha(28),
                        Color32::from_black_alpha(155),
                    )
                } else {
                    (
                        Color32::from_white_alpha(18),
                        Color32::from_white_alpha(32),
                        Color32::from_white_alpha(195),
                    )
                };
                let badge_rect = Rect::from_min_size(
                    egui::pos2(cover.left() + 8.0, cover.top() + 8.0),
                    Vec2::new(22.0, 18.0),
                );
                painter.rect_filled(
                    badge_rect,
                    Rounding::same(crate::theme::RADIUS_PILL),
                    pill_fill,
                );
                painter.rect_stroke(
                    badge_rect,
                    Rounding::same(crate::theme::RADIUS_PILL),
                    Stroke::new(1.0_f32, pill_stroke),
                );
                painter.text(
                    badge_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    icons::PRESENTATION,
                    egui::FontId::proportional(10.5),
                    pill_ink,
                );
            }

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
        text_ui.set_clip_rect(text_ui.clip_rect().intersect(text_rect));
        text_ui.spacing_mut().item_spacing.y = 2.0;

        // Título acotado estrictamente a 2 líneas reales (por ancho en px) para
        // que nombres largos sin espacios no empujen «Leído» fuera del borde.
        let title_job = two_line_title_job(
            crate::display::clean_display_title(&doc.title),
            text_rect.width(),
            Theme::text_primary(),
        );
        text_ui.add(egui::Label::new(title_job).selectable(false));

        let author = crate::display::clean_display_author(doc.author.as_deref())
            .unwrap_or_else(|| tr("Sin autor", "Unknown author"));
        let meta_line = if let Some(stem) = disambiguate {
            if crate::i18n::is_english() {
                format!("{stem} · {} pp.", doc.page_count)
            } else {
                format!("{stem} · {} pág.", doc.page_count)
            }
        } else if crate::i18n::is_english() {
            format!("{author} · {} pp.", doc.page_count)
        } else {
            format!("{author} · {} pág.", doc.page_count)
        };
        text_ui.add(
            egui::Label::new(
                RichText::new(meta_line)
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

fn two_line_title_job(title: &str, max_width: f32, color: Color32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        title,
        0.0,
        egui::TextFormat {
            font_id: Theme::semibold_font(12.5),
            color,
            ..Default::default()
        },
    );
    job.wrap = egui::text::TextWrapping {
        max_width: max_width.max(8.0),
        max_rows: 2,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    job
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

/// Devuelve el tamaño en píxeles de una textura registrada en `egui`.
pub(crate) fn texture_size(ctx: &egui::Context, tex_id: egui::TextureId) -> Option<[usize; 2]> {
    ctx.tex_manager().read().meta(tex_id).map(|meta| meta.size)
}

/// Ajusta `slot` a la proporción real de `tex_size` (`contain`, sin deformar ni recortar).
pub(crate) fn fit_cover_rect(slot: Rect, tex_size: [usize; 2], align_bottom: bool) -> Rect {
    let [tw, th] = tex_size;
    if tw == 0 || th == 0 || slot.width() <= 0.0 || slot.height() <= 0.0 {
        return slot;
    }
    let tw = tw as f32;
    let th = th as f32;
    let scale = (slot.width() / tw).min(slot.height() / th);
    let size = Vec2::new(
        (tw * scale).min(slot.width()),
        (th * scale).min(slot.height()),
    );
    let x = slot.center().x - size.x * 0.5;
    let y = if align_bottom {
        slot.max.y - size.y
    } else {
        slot.center().y - size.y * 0.5
    };
    Rect::from_min_size(egui::pos2(x, y), size)
}

fn is_light_color(color: Color32) -> bool {
    let luma =
        0.299 * f32::from(color.r()) + 0.587 * f32::from(color.g()) + 0.114 * f32::from(color.b());
    luma > 140.0
}

pub(crate) fn paint_cover_or_thumbnail(
    painter: &egui::Painter,
    cover: Rect,
    rounding: Rounding,
    doc_id: &str,
    spine_width: f32,
    thumbnail: Option<egui::TextureId>,
) {
    let _ = paint_cover_or_thumbnail_with_mat(
        painter,
        cover,
        rounding,
        doc_id,
        spine_width,
        thumbnail,
        None,
    );
}

fn is_landscape_thumbnail(tex_size: Option<[usize; 2]>) -> bool {
    tex_size.is_some_and(|[tw, th]| th > 0 && (tw as f32) > (th as f32) * 1.05)
}

fn paint_cover_or_thumbnail_with_mat(
    painter: &egui::Painter,
    cover: Rect,
    rounding: Rounding,
    doc_id: &str,
    spine_width: f32,
    thumbnail: Option<egui::TextureId>,
    mat_colors: Option<[Color32; 2]>,
) -> bool {
    let mut is_landscape = false;
    if let Some(tex_id) = thumbnail {
        let tex_size = texture_size(painter.ctx(), tex_id);
        is_landscape = is_landscape_thumbnail(tex_size);
        let draw_rect = tex_size.map_or(cover, |size| fit_cover_rect(cover, size, false));
        if is_landscape {
            // Las portadas apaisadas (p. ej. presentaciones 16:9) viven centradas
            // en un paspartú teñido con los colores de borde de la propia diapositiva
            // para evitar franjas grises y mantener la silueta uniforme de la fila.
            let [top_fill, bottom_fill] =
                mat_colors.unwrap_or_else(|| [Theme::bg_subtle(), Theme::bg_subtle()]);
            if top_fill == bottom_fill {
                painter.rect_filled(cover, rounding, top_fill);
            } else {
                let mid_y = draw_rect.center().y;
                painter.rect_filled(
                    Rect::from_min_max(cover.min, egui::pos2(cover.right(), mid_y)),
                    Rounding {
                        nw: rounding.nw,
                        ne: rounding.ne,
                        sw: 0.0,
                        se: 0.0,
                    },
                    top_fill,
                );
                painter.rect_filled(
                    Rect::from_min_max(egui::pos2(cover.left(), mid_y), cover.max),
                    Rounding {
                        nw: 0.0,
                        ne: 0.0,
                        sw: rounding.sw,
                        se: rounding.se,
                    },
                    bottom_fill,
                );
            }

            let top_rule = if is_light_color(top_fill) {
                Color32::from_black_alpha(22)
            } else {
                Color32::from_white_alpha(22)
            };
            let bottom_rule = if is_light_color(bottom_fill) {
                Color32::from_black_alpha(26)
            } else {
                Color32::from_white_alpha(22)
            };

            if draw_rect.width() + 0.5 >= cover.width() {
                // Dos pliegues escalonados muy sutiles sobre la diapositiva sugieren un mazo de slides.
                for (step, inset, alpha) in [(4.0_f32, 8.0_f32, 26_u8), (8.0_f32, 16.0_f32, 14_u8)]
                {
                    let y = draw_rect.top() - step;
                    if y > cover.top() + 26.0 && draw_rect.width() > inset * 2.0 + 12.0 {
                        let line_color = if is_light_color(top_fill) {
                            Color32::from_black_alpha(alpha)
                        } else {
                            Color32::from_white_alpha(alpha)
                        };
                        painter.hline(
                            (draw_rect.left() + inset)..=(draw_rect.right() - inset),
                            y,
                            Stroke::new(1.0_f32, line_color),
                        );
                    }
                }
                painter.image(
                    tex_id,
                    draw_rect,
                    Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
                painter.hline(
                    draw_rect.x_range(),
                    draw_rect.top(),
                    Stroke::new(1.0_f32, top_rule),
                );
                painter.hline(
                    draw_rect.x_range(),
                    draw_rect.bottom(),
                    Stroke::new(1.0_f32, bottom_rule),
                );
            } else {
                painter.image(
                    tex_id,
                    draw_rect,
                    Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
                painter.vline(
                    draw_rect.left(),
                    draw_rect.y_range(),
                    Stroke::new(1.0_f32, top_rule),
                );
                painter.vline(
                    draw_rect.right(),
                    draw_rect.y_range(),
                    Stroke::new(1.0_f32, bottom_rule),
                );
            }
        } else {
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
            // Pliegue discreto de encuadernación en portadas verticales/cuadradas.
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
        }
        let cover_edge = if Theme::is_light_mode() {
            Color32::from_black_alpha(24)
        } else {
            Color32::from_white_alpha(20)
        };
        painter.rect_stroke(cover, rounding, Stroke::new(1.0_f32, cover_edge));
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
    is_landscape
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

#[cfg(test)]
mod tests {
    use super::{filename_stem, is_landscape_thumbnail};

    #[test]
    fn only_landscape_thumbnails_trigger_presentation_badge() {
        assert!(!is_landscape_thumbnail(None));
        assert!(!is_landscape_thumbnail(Some([612, 792]))); // US Letter
        assert!(!is_landscape_thumbnail(Some([595, 842]))); // A4
        assert!(!is_landscape_thumbnail(Some([500, 750]))); // Manga vertical
        assert!(!is_landscape_thumbnail(Some([500, 500]))); // Cuadrado
        assert!(!is_landscape_thumbnail(Some([100, 0])));
        assert!(is_landscape_thumbnail(Some([1280, 720]))); // 16:9
        assert!(is_landscape_thumbnail(Some([1024, 768]))); // 4:3
    }

    #[test]
    fn filename_stem_cleans_windows_and_unix_paths() {
        assert_eq!(
            filename_stem(r"C:\Users\User\Downloads\Programación en Rust.pdf"),
            "Programación en Rust"
        );
        assert_eq!(
            filename_stem("/docs/presentation (1).PDF"),
            "presentation (1)"
        );
        assert_eq!(filename_stem("simple.pdf"), "simple");
    }

    #[test]
    fn two_line_title_caps_hyphenated_names_and_fits_inside_card() {
        let ctx = egui::Context::default();
        crate::theme::Theme::apply(&ctx);
        let title = "Dialnet-AuditoriaEnLasEmpresas-9041737";
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            ctx.fonts(|fonts| {
                for (compact, card_width) in [(false, 186.0_f32), (true, 152.0_f32)] {
                    let (pad, _, _, text_height) = super::grid_metrics(compact);
                    let max_width = card_width - pad * 2.0;
                    let job = super::two_line_title_job(
                        title,
                        max_width,
                        crate::theme::Theme::text_primary(),
                    );
                    let galley = fonts.layout_job(job);
                    assert!(
                        galley.rows.len() <= 2,
                        "compact={compact} rows={}",
                        galley.rows.len()
                    );
                    assert!(
                        galley.rect.width() <= max_width + 1.0,
                        "compact={compact} width={} max={max_width}",
                        galley.rect.width()
                    );
                    let available_text_h = text_height + pad - 5.0;
                    // Dos líneas de título + separación (2 px) + meta (~14 px) +
                    // separación (2 px) + estado «Leído» (~14 px).
                    let needed_h = galley.rect.height() + 2.0 + 14.0 + 2.0 + 14.0;
                    assert!(
                        needed_h <= available_text_h + 0.5,
                        "compact={compact} needed={needed_h} available={available_text_h}"
                    );
                }
            });
        });
    }

    fn synth_doc(idx: usize, title: &str) -> super::LibraryDocument {
        super::LibraryDocument {
            id: format!("doc-{idx}"),
            title: title.to_owned(),
            author: Some("Autor".to_owned()),
            path: format!(r"C:\docs\file_{idx}.pdf"),
            page_count: 10,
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
        }
    }

    #[test]
    fn compute_duplicate_title_ids_handles_case_and_pdf_suffix() {
        assert!(super::compute_duplicate_title_ids(&[]).is_empty());
        let docs = [
            synth_doc(0, "Manual.pdf"),
            synth_doc(1, "manual"),
            synth_doc(2, "Único.pdf"),
            synth_doc(3, "  MANUAL.PDF "),
        ];
        let dups = super::compute_duplicate_title_ids(&docs);
        assert_eq!(dups.len(), 3);
        assert!(dups.contains("doc-0"));
        assert!(dups.contains("doc-1"));
        assert!(dups.contains("doc-3"));
        assert!(!dups.contains("doc-2"));
    }

    #[test]
    fn duplicate_title_lookup_outperforms_per_frame_rebuild_on_5k_docs() {
        let docs: Vec<super::LibraryDocument> = (0..5_000)
            .map(|i| {
                let title = if i % 250 == 0 {
                    "Documento Repetido.pdf".to_owned()
                } else {
                    format!("Documento único número {i}.pdf")
                };
                synth_doc(i, &title)
            })
            .collect();

        // Ruta antigua: reconstruir mapa + lowercasing por cada documento y tarjeta en cada frame.
        let t_legacy = std::time::Instant::now();
        let mut legacy_hits = 0_usize;
        for _ in 0..30 {
            let mut counts: super::FxHashMap<String, usize> = super::FxHashMap::default();
            for doc in &docs {
                let key = crate::display::clean_display_title(&doc.title).to_ascii_lowercase();
                *counts.entry(key).or_default() += 1;
            }
            for doc in docs.iter().take(24) {
                let key = crate::display::clean_display_title(&doc.title).to_ascii_lowercase();
                if counts.get(&key).copied().unwrap_or(0) > 1 {
                    legacy_hits += 1;
                }
            }
        }
        let legacy_us = t_legacy.elapsed().as_micros();

        // Ruta nueva: 1 pasada al refrescar + consultas O(1) sin asignaciones por frame.
        let t_cached = std::time::Instant::now();
        let dup_ids = super::compute_duplicate_title_ids(&docs);
        let mut cached_hits = 0_usize;
        for _ in 0..30 {
            for doc in docs.iter().take(24) {
                if dup_ids.contains(&doc.id) {
                    cached_hits += 1;
                }
            }
        }
        let cached_us = t_cached.elapsed().as_micros();

        assert_eq!(cached_hits, legacy_hits);
        assert_eq!(dup_ids.len(), 20);
        println!(
            "[perf] duplicate_titles (5k docs × 30 frames): legacy={} µs, cached={} µs (speedup {:.1}x)",
            legacy_us,
            cached_us,
            legacy_us as f64 / cached_us.max(1) as f64
        );
        assert!(
            cached_us * 5 < legacy_us,
            "se esperaba >=5x mejora: legacy={legacy_us} µs, cached={cached_us} µs"
        );
    }

    #[test]
    fn duplicate_title_ids_scratch_matches_to_ascii_lowercase_on_5k_docs() {
        let docs: Vec<super::LibraryDocument> = (0..5_000_usize)
            .map(|i| {
                let title = if i % 2 == 0 {
                    format!("manual técnico {}.pdf", i % 500)
                } else {
                    format!("Manual Técnico {}.pdf", i % 500)
                };
                synth_doc(i, &title)
            })
            .collect();

        let legacy = |items: &[super::LibraryDocument]| {
            let mut seen: super::FxHashMap<String, Option<usize>> =
                super::FxHashMap::with_capacity_and_hasher(items.len(), Default::default());
            let mut duplicates = super::FxHashSet::default();
            for (idx, doc) in items.iter().enumerate() {
                let key = crate::display::clean_display_title(&doc.title).to_ascii_lowercase();
                match seen.get_mut(&key) {
                    None => {
                        seen.insert(key, Some(idx));
                    }
                    Some(slot) => {
                        if let Some(first_idx) = slot.take() {
                            duplicates.insert(items[first_idx].id.clone());
                        }
                        duplicates.insert(doc.id.clone());
                    }
                }
            }
            duplicates
        };

        let expected = legacy(&docs);
        let actual = super::compute_duplicate_title_ids(&docs);
        assert_eq!(actual, expected);

        let t_legacy = std::time::Instant::now();
        let mut legacy_sum = 0_usize;
        for _ in 0..10 {
            legacy_sum += std::hint::black_box(legacy(&docs)).len();
        }
        let legacy_us = t_legacy.elapsed().as_micros();

        let t_fast = std::time::Instant::now();
        let mut fast_sum = 0_usize;
        for _ in 0..10 {
            fast_sum += std::hint::black_box(super::compute_duplicate_title_ids(&docs)).len();
        }
        let fast_us = t_fast.elapsed().as_micros();

        assert_eq!(fast_sum, legacy_sum);
        println!(
            "[perf] duplicate_title_ids_exact_dedup (5k docs × 10 passes): legacy={} µs, exact_dedup={} µs (speedup {:.2}x)",
            legacy_us,
            fast_us,
            legacy_us as f64 / fast_us.max(1) as f64
        );
        assert!(
            fast_us < legacy_us,
            "se esperaba mejora sobre legacy: legacy={legacy_us} µs, exact_dedup={fast_us} µs"
        );
    }
}
