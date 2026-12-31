//! Selectores de formato y menú contextual compacto del cuadro de texto.

use super::super::*;
use super::ribbon::ribbon_divider;
use super::{
    PendingTextStyleActions, active_text_style_for, pdf_color_to_color32,
    render_inline_style_buttons, render_text_color_picker,
};

impl WofficesApp {
    pub(super) fn render_highlight_color_picker(&mut self, ui: &mut egui::Ui) {
        let popup_id = ui.make_persistent_id("edit_highlight_color_popup");
        let is_open = ui.memory(|m| m.is_popup_open(popup_id));
        let (rect, response) = ui.allocate_exact_size(egui::vec2(28.0, 22.0), egui::Sense::click());
        let response = response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(woffices_ui::tr("Color del resaltado", "Highlight color"));
        if ui.is_rect_visible(rect) {
            let p = ui.painter();
            if is_open || response.hovered() {
                p.rect_filled(
                    rect,
                    egui::Rounding::same(woffices_ui::theme::RADIUS_SM),
                    Theme::bg_hover(),
                );
            }
            if response.has_focus() {
                woffices_ui::theme::paint_focus_ring(
                    p,
                    rect,
                    egui::Rounding::same(woffices_ui::theme::RADIUS_SM),
                );
            }
            let cur = pdf_color_to_color32(self.highlight_color);
            p.circle(
                egui::pos2(rect.left() + 9.0, rect.center().y),
                5.0,
                cur,
                egui::Stroke::new(1.0_f32, Theme::border_subtle()),
            );
            p.text(
                egui::pos2(rect.right() - 7.0, rect.center().y),
                egui::Align2::CENTER_CENTER,
                woffices_ui::icons::CARET_DOWN,
                egui::FontId::proportional(9.5),
                Theme::text_muted(),
            );
        }
        if response.clicked() {
            ui.memory_mut(|m| m.toggle_popup(popup_id));
        }

        woffices_ui::styled_popup_below_widget(
            ui,
            popup_id,
            &response,
            egui::PopupCloseBehavior::CloseOnClickOutside,
            |ui| {
                ui.set_min_width(120.0);
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    Theme::semibold(woffices_ui::tr("RESALTADO", "HIGHLIGHT"), 9.5)
                        .color(Theme::text_muted()),
                );
                for (color, es_name, en_name) in HIGHLIGHT_PRESETS {
                    let active = (self.highlight_color.r - color.r).abs() < 0.02
                        && (self.highlight_color.g - color.g).abs() < 0.02
                        && (self.highlight_color.b - color.b).abs() < 0.02;
                    let (row_rect, row_resp) =
                        ui.allocate_exact_size(egui::vec2(116.0, 24.0), egui::Sense::click());
                    let row_resp = row_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if ui.is_rect_visible(row_rect) {
                        let p = ui.painter();
                        if active || row_resp.hovered() {
                            p.rect_filled(
                                row_rect,
                                egui::Rounding::same(woffices_ui::theme::RADIUS_SM),
                                if active {
                                    Theme::accent_subtle()
                                } else {
                                    Theme::bg_hover()
                                },
                            );
                        }
                        p.circle(
                            egui::pos2(row_rect.left() + 12.0, row_rect.center().y),
                            5.5,
                            pdf_color_to_color32(color),
                            egui::Stroke::new(1.0_f32, egui::Color32::from_white_alpha(20)),
                        );
                        p.text(
                            egui::pos2(row_rect.left() + 24.0, row_rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            woffices_ui::tr(es_name, en_name),
                            egui::FontId::proportional(11.5),
                            Theme::text_primary(),
                        );
                        if active {
                            p.text(
                                egui::pos2(row_rect.right() - 10.0, row_rect.center().y),
                                egui::Align2::CENTER_CENTER,
                                woffices_ui::icons::CHECK,
                                egui::FontId::proportional(11.0),
                                Theme::accent(),
                            );
                        }
                    }
                    if row_resp.clicked() {
                        self.highlight_color = color;
                        ui.memory_mut(|m| m.close_popup());
                    }
                }
            },
        );
    }

    pub(super) fn render_font_family_picker(
        &self,
        ui: &mut egui::Ui,
        current: PdfFontFamily,
        id_salt: &str,
        next_family: &mut Option<PdfFontFamily>,
    ) {
        let popup_id = ui.make_persistent_id(id_salt);
        let is_open = ui.memory(|m| m.is_popup_open(popup_id));
        let label = format!("{} {}", current.label(), woffices_ui::icons::CARET_DOWN);
        let resp = woffices_ui::ghost_button(ui, label, is_open).on_hover_text(woffices_ui::tr(
            "Elegir familia tipográfica (Base-14 o OFL integrada)",
            "Choose font family (Base-14 or embedded OFL)",
        ));
        if resp.clicked() {
            ui.memory_mut(|m| m.toggle_popup(popup_id));
        }

        woffices_ui::styled_popup_below_widget(
            ui,
            popup_id,
            &resp,
            egui::PopupCloseBehavior::CloseOnClickOutside,
            |ui| {
                ui.set_min_width(196.0);
                woffices_ui::smooth_scroll_show(
                    ui,
                    (id_salt, "font_family_scroll"),
                    egui::ScrollArea::vertical().max_height(340.0),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for (heading, families) in [
                            (
                                woffices_ui::tr("ESTÁNDAR PDF (BASE-14)", "PDF STANDARD (BASE-14)"),
                                PdfFontFamily::STANDARD.as_slice(),
                            ),
                            (
                                woffices_ui::tr("INTEGRADAS (OFL)", "EMBEDDED (OFL)"),
                                PdfFontFamily::EMBEDDED.as_slice(),
                            ),
                        ] {
                            ui.label(Theme::semibold(heading, 9.5).color(Theme::text_muted()));
                            for &fam in families {
                                let active = fam == current;
                                let (row_rect, row_resp) = ui.allocate_exact_size(
                                    egui::vec2(188.0, 26.0),
                                    egui::Sense::click(),
                                );
                                let row_resp =
                                    row_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                if ui.is_rect_visible(row_rect) {
                                    let p = ui.painter();
                                    if active || row_resp.hovered() {
                                        p.rect_filled(
                                            row_rect,
                                            egui::Rounding::same(woffices_ui::theme::RADIUS_SM),
                                            if active {
                                                Theme::accent_subtle()
                                            } else {
                                                Theme::bg_hover()
                                            },
                                        );
                                    }
                                    if row_resp.has_focus() {
                                        woffices_ui::theme::paint_focus_ring(
                                            p,
                                            row_rect,
                                            egui::Rounding::same(woffices_ui::theme::RADIUS_SM),
                                        );
                                    }
                                    let preview_font =
                                        Theme::pdf_editor_font(fam, false, false, 12.5);
                                    p.text(
                                        egui::pos2(row_rect.left() + 10.0, row_rect.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        fam.label(),
                                        preview_font,
                                        Theme::text_primary(),
                                    );
                                    if active {
                                        p.text(
                                            egui::pos2(
                                                row_rect.right() - 10.0,
                                                row_rect.center().y,
                                            ),
                                            egui::Align2::CENTER_CENTER,
                                            woffices_ui::icons::CHECK,
                                            egui::FontId::proportional(11.0),
                                            Theme::accent(),
                                        );
                                    }
                                }
                                if row_resp.clicked() {
                                    *next_family = Some(fam);
                                    ui.memory_mut(|m| m.close_popup());
                                }
                            }
                            ui.add_space(3.0);
                        }
                    },
                );
            },
        );
    }

    pub(super) fn render_font_size_picker(
        &self,
        ui: &mut egui::Ui,
        current: f32,
        id_salt: &str,
        next_size: &mut Option<f32>,
    ) {
        const SIZES: [f32; 17] = [
            8.0, 8.5, 9.0, 10.0, 10.5, 11.0, 12.0, 14.0, 16.0, 18.0, 20.0, 24.0, 28.0, 36.0, 48.0,
            64.0, 72.0,
        ];
        let popup_id = ui.make_persistent_id(id_salt);
        let is_open = ui.memory(|m| m.is_popup_open(popup_id));
        let formatted = if (current - current.round()).abs() < 0.05 {
            format!("{:.0}", current.round())
        } else {
            format!("{current:.1}")
        };
        let label = format!("{formatted} {}", woffices_ui::icons::CARET_DOWN);
        let resp = woffices_ui::ghost_button(ui, label, is_open).on_hover_text(woffices_ui::tr(
            "Elegir tamaño de fuente",
            "Choose font size",
        ));
        if resp.clicked() {
            ui.memory_mut(|m| m.toggle_popup(popup_id));
        }
        woffices_ui::styled_popup_below_widget(
            ui,
            popup_id,
            &resp,
            egui::PopupCloseBehavior::CloseOnClickOutside,
            |ui| {
                ui.set_min_width(72.0);
                woffices_ui::smooth_scroll_show(
                    ui,
                    (id_salt, "scroll"),
                    egui::ScrollArea::vertical().max_height(260.0),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        for sz in SIZES {
                            let active = (sz - current).abs() < 0.05;
                            let text = if (sz - sz.round()).abs() < 0.05 {
                                format!("{:.0}", sz)
                            } else {
                                format!("{sz:.1}")
                            };
                            let (row_rect, row_resp) = ui
                                .allocate_exact_size(egui::vec2(64.0, 22.0), egui::Sense::click());
                            let row_resp = row_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            if ui.is_rect_visible(row_rect) {
                                let p = ui.painter();
                                if active || row_resp.hovered() {
                                    p.rect_filled(
                                        row_rect,
                                        egui::Rounding::same(woffices_ui::theme::RADIUS_SM),
                                        if active {
                                            Theme::accent_subtle()
                                        } else {
                                            Theme::bg_hover()
                                        },
                                    );
                                }
                                p.text(
                                    egui::pos2(row_rect.left() + 8.0, row_rect.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    text,
                                    egui::FontId::monospace(11.5),
                                    Theme::text_primary(),
                                );
                            }
                            if row_resp.clicked() {
                                *next_size = Some(sz);
                                ui.memory_mut(|m| m.close_popup());
                            }
                        }
                    },
                );
            },
        );
    }

    pub(super) fn render_line_height_picker(
        &self,
        ui: &mut egui::Ui,
        current: f32,
        id_salt: &str,
        next_line_height: &mut Option<f32>,
    ) {
        const PRESETS: [f32; 7] = [1.05, 1.15, 1.25, 1.3, 1.5, 1.75, 2.0];
        let popup_id = ui.make_persistent_id(id_salt);
        let is_open = ui.memory(|m| m.is_popup_open(popup_id));
        let label = format!(
            "{} {current:.2} {}",
            woffices_ui::icons::ARROWS_OUT_LINE_VERTICAL,
            woffices_ui::icons::CARET_DOWN
        );
        let resp = woffices_ui::ghost_button(ui, label, is_open)
            .on_hover_text(woffices_ui::tr("Interlineado", "Line spacing"));
        if resp.clicked() {
            ui.memory_mut(|m| m.toggle_popup(popup_id));
        }
        woffices_ui::styled_popup_below_widget(
            ui,
            popup_id,
            &resp,
            egui::PopupCloseBehavior::CloseOnClickOutside,
            |ui| {
                ui.set_min_width(92.0);
                ui.spacing_mut().item_spacing.y = 1.0;
                for lh in PRESETS {
                    let active = (lh - current).abs() < 0.03;
                    let (row_rect, row_resp) =
                        ui.allocate_exact_size(egui::vec2(84.0, 22.0), egui::Sense::click());
                    let row_resp = row_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if ui.is_rect_visible(row_rect) {
                        let p = ui.painter();
                        if active || row_resp.hovered() {
                            p.rect_filled(
                                row_rect,
                                egui::Rounding::same(woffices_ui::theme::RADIUS_SM),
                                if active {
                                    Theme::accent_subtle()
                                } else {
                                    Theme::bg_hover()
                                },
                            );
                        }
                        p.text(
                            egui::pos2(row_rect.left() + 8.0, row_rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            format!("{lh:.2}×"),
                            egui::FontId::monospace(11.5),
                            Theme::text_primary(),
                        );
                    }
                    if row_resp.clicked() {
                        *next_line_height = Some(lh);
                        ui.memory_mut(|m| m.close_popup());
                    }
                }
            },
        );
    }

    pub(super) fn render_letter_spacing_picker(
        &self,
        ui: &mut egui::Ui,
        current: f32,
        id_salt: &str,
        next_letter_spacing: &mut Option<f32>,
    ) {
        const PRESETS: [f32; 9] = [-0.5, 0.0, 0.5, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0];
        let popup_id = ui.make_persistent_id(id_salt);
        let is_open = ui.memory(|m| m.is_popup_open(popup_id));
        let label = format!(
            "{} {current:.1} {}",
            woffices_ui::icons::ARROWS_HORIZONTAL,
            woffices_ui::icons::CARET_DOWN
        );
        let resp = woffices_ui::ghost_button(ui, label, is_open).on_hover_text(woffices_ui::tr(
            "Espaciado entre caracteres (tracking)",
            "Character spacing (tracking)",
        ));
        if resp.clicked() {
            ui.memory_mut(|m| m.toggle_popup(popup_id));
        }
        woffices_ui::styled_popup_below_widget(
            ui,
            popup_id,
            &resp,
            egui::PopupCloseBehavior::CloseOnClickOutside,
            |ui| {
                ui.set_min_width(92.0);
                ui.spacing_mut().item_spacing.y = 1.0;
                for ls in PRESETS {
                    let active = (ls - current).abs() < 0.05;
                    let (row_rect, row_resp) =
                        ui.allocate_exact_size(egui::vec2(84.0, 22.0), egui::Sense::click());
                    let row_resp = row_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if ui.is_rect_visible(row_rect) {
                        let p = ui.painter();
                        if active || row_resp.hovered() {
                            p.rect_filled(
                                row_rect,
                                egui::Rounding::same(woffices_ui::theme::RADIUS_SM),
                                if active {
                                    Theme::accent_subtle()
                                } else {
                                    Theme::bg_hover()
                                },
                            );
                        }
                        p.text(
                            egui::pos2(row_rect.left() + 8.0, row_rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            if ls.abs() < 0.01 {
                                woffices_ui::tr("0.0 pt (normal)", "0.0 pt (normal)").to_owned()
                            } else {
                                format!("{ls:+.1} pt")
                            },
                            egui::FontId::monospace(11.0),
                            Theme::text_primary(),
                        );
                    }
                    if row_resp.clicked() {
                        *next_letter_spacing = Some(ls);
                        ui.memory_mut(|m| m.close_popup());
                    }
                }
            },
        );
    }

    pub(super) fn render_align_picker(
        &self,
        ui: &mut egui::Ui,
        current: PdfTextAlign,
        id_salt: &str,
        next_align: &mut Option<PdfTextAlign>,
    ) {
        let popup_id = ui.make_persistent_id(id_salt);
        let is_open = ui.memory(|m| m.is_popup_open(popup_id));
        let cur_icon = match current {
            PdfTextAlign::Left => woffices_ui::icons::TEXT_ALIGN_LEFT,
            PdfTextAlign::Center => woffices_ui::icons::TEXT_ALIGN_CENTER,
            PdfTextAlign::Right => woffices_ui::icons::TEXT_ALIGN_RIGHT,
            PdfTextAlign::Justify => woffices_ui::icons::TEXT_ALIGN_JUSTIFY,
        };
        let label = format!("{cur_icon} {}", woffices_ui::icons::CARET_DOWN);
        let resp = woffices_ui::ghost_button(ui, label, is_open).on_hover_text(woffices_ui::tr(
            "Alineación del párrafo",
            "Paragraph alignment",
        ));
        if resp.clicked() {
            ui.memory_mut(|m| m.toggle_popup(popup_id));
        }
        woffices_ui::styled_popup_below_widget(
            ui,
            popup_id,
            &resp,
            egui::PopupCloseBehavior::CloseOnClickOutside,
            |ui| {
                ui.set_min_width(136.0);
                ui.spacing_mut().item_spacing.y = 1.0;
                for (align, icon, es_lbl, en_lbl) in [
                    (
                        PdfTextAlign::Left,
                        woffices_ui::icons::TEXT_ALIGN_LEFT,
                        "Izquierda",
                        "Left",
                    ),
                    (
                        PdfTextAlign::Center,
                        woffices_ui::icons::TEXT_ALIGN_CENTER,
                        "Centrar",
                        "Center",
                    ),
                    (
                        PdfTextAlign::Right,
                        woffices_ui::icons::TEXT_ALIGN_RIGHT,
                        "Derecha",
                        "Right",
                    ),
                    (
                        PdfTextAlign::Justify,
                        woffices_ui::icons::TEXT_ALIGN_JUSTIFY,
                        "Justificar",
                        "Justify",
                    ),
                ] {
                    let active = align == current;
                    let (row_rect, row_resp) =
                        ui.allocate_exact_size(egui::vec2(128.0, 24.0), egui::Sense::click());
                    let row_resp = row_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if ui.is_rect_visible(row_rect) {
                        let p = ui.painter();
                        if active || row_resp.hovered() {
                            p.rect_filled(
                                row_rect,
                                egui::Rounding::same(woffices_ui::theme::RADIUS_SM),
                                if active {
                                    Theme::accent_subtle()
                                } else {
                                    Theme::bg_hover()
                                },
                            );
                        }
                        p.text(
                            egui::pos2(row_rect.left() + 10.0, row_rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            format!("{icon}  {}", woffices_ui::tr(es_lbl, en_lbl)),
                            egui::FontId::proportional(11.5),
                            Theme::text_primary(),
                        );
                    }
                    if row_resp.clicked() {
                        *next_align = Some(align);
                        ui.memory_mut(|m| m.close_popup());
                    }
                }
            },
        );
    }

    /// Menú contextual compacto (estilo cap 3) al hacer clic derecho sobre un cuadro editable.
    pub(in crate::app) fn render_text_box_context_menu(&mut self, ctx: &egui::Context) {
        let Some((tb_id, pos)) = self.text_box_context_menu else {
            return;
        };
        let Some((_, EditOperation::TextBox(tb_snap))) =
            self.edit_draft.find(tb_id).map(|(i, o)| (i, o.clone()))
        else {
            self.text_box_context_menu = None;
            return;
        };
        let inline_range = self
            .active_text_box
            .as_ref()
            .filter(|a| a.id == tb_id)
            .and_then(|a| a.selected_chars)
            .filter(|(s, e)| s < e);
        let active_style = active_text_style_for(&tb_snap, inline_range);

        let mut close = false;
        let mut do_copy = false;
        let mut do_cut = false;
        let mut do_paste = false;
        let mut style_actions = PendingTextStyleActions::default();
        let mut do_highlight = false;
        let mut do_duplicate = false;
        let mut do_delete = false;
        let any_popup_before = ctx.memory(egui::Memory::any_popup_open);

        let area = egui::Area::new(egui::Id::new("text_box_context_menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .constrain_to(ctx.screen_rect().shrink(8.0))
            .show(ctx, |ui| {
                woffices_ui::context_menu_frame().show(ui, |ui| {
                    ui.spacing_mut().button_padding = egui::vec2(5.5, 3.5);
                    ui.spacing_mut().interact_size.y = 22.0;
                    ui.spacing_mut().item_spacing = egui::vec2(2.5, 2.0);

                    let width_id = egui::Id::new("text_box_ctx_menu_w");
                    let last_w = ui
                        .data(|d| d.get_temp::<f32>(width_id))
                        .unwrap_or(320.0)
                        .max(240.0);

                    // Fila 1: Copiar, Pegar, Fuente, Tamaño, A+, A−, Alineación e Interlineado.
                    let row1_rect = ui
                        .horizontal(|ui| {
                            if woffices_ui::ghost_button(ui, woffices_ui::icons::COPY, false)
                                .on_hover_text(woffices_ui::tr("Copiar", "Copy"))
                                .clicked()
                            {
                                do_copy = true;
                                close = true;
                            }
                            if woffices_ui::ghost_button(
                                ui,
                                woffices_ui::icons::CLIPBOARD_TEXT,
                                false,
                            )
                            .on_hover_text(woffices_ui::tr("Pegar", "Paste"))
                            .clicked()
                            {
                                do_paste = true;
                                close = true;
                            }
                            ribbon_divider(ui);
                            self.render_font_family_picker(
                                ui,
                                active_style.family,
                                "ctx_font_family_popup",
                                &mut style_actions.next_family,
                            );
                            self.render_font_size_picker(
                                ui,
                                active_style.font_size,
                                "ctx_font_size_popup",
                                &mut style_actions.next_size,
                            );
                            if woffices_ui::ghost_button(ui, "A+", false)
                                .on_hover_text(woffices_ui::tr(
                                    "Aumentar tamaño",
                                    "Increase font size",
                                ))
                                .clicked()
                            {
                                style_actions.next_size =
                                    Some((active_style.font_size + 1.0).min(72.0));
                            }
                            if woffices_ui::ghost_button(ui, "A−", false)
                                .on_hover_text(woffices_ui::tr(
                                    "Reducir tamaño",
                                    "Decrease font size",
                                ))
                                .clicked()
                            {
                                style_actions.next_size =
                                    Some((active_style.font_size - 1.0).max(6.0));
                            }
                            ribbon_divider(ui);
                            self.render_align_picker(
                                ui,
                                active_style.align,
                                "ctx_align_popup",
                                &mut style_actions.next_align,
                            );
                            self.render_line_height_picker(
                                ui,
                                active_style.line_height,
                                "ctx_line_height_popup",
                                &mut style_actions.next_line_height,
                            );
                        })
                        .response
                        .rect;

                    ui.add_space(1.0);

                    // Fila 2: Cortar, Brocha, B/I/U/ab/X²/X₂, Resaltador, Color de texto y Tracking.
                    let row2_rect = ui
                        .horizontal(|ui| {
                            if woffices_ui::ghost_button(ui, woffices_ui::icons::SCISSORS, false)
                                .on_hover_text(woffices_ui::tr("Cortar", "Cut"))
                                .clicked()
                            {
                                do_cut = true;
                                close = true;
                            }
                            let painter_active = self.format_painter_style.is_some();
                            if woffices_ui::ghost_button(
                                ui,
                                woffices_ui::icons::BROOM,
                                painter_active,
                            )
                            .on_hover_text(if painter_active {
                                woffices_ui::tr("Aplicar formato copiado", "Apply copied format")
                            } else {
                                woffices_ui::tr("Copiar formato", "Copy format")
                            })
                            .clicked()
                            {
                                style_actions.do_format_painter = true;
                            }
                            ribbon_divider(ui);
                            render_inline_style_buttons(ui, active_style, &mut style_actions);
                            ribbon_divider(ui);
                            if woffices_ui::ghost_button(ui, woffices_ui::icons::HIGHLIGHTER, false)
                                .on_hover_text(woffices_ui::tr(
                                    "Resaltar selección o activar modo resaltador",
                                    "Highlight selection or toggle highlighter",
                                ))
                                .clicked()
                            {
                                do_highlight = true;
                                close = true;
                            }
                            render_text_color_picker(
                                ui,
                                active_style.color,
                                "ctx_text_color_popup",
                                &mut style_actions.next_color,
                            );
                            self.render_letter_spacing_picker(
                                ui,
                                active_style.letter_spacing,
                                "ctx_letter_spacing_popup",
                                &mut style_actions.next_letter_spacing,
                            );
                        })
                        .response
                        .rect;

                    let measured_w = row1_rect.width().max(row2_rect.width()).max(240.0);
                    if (measured_w - last_w).abs() > 1.0 {
                        ui.data_mut(|d| d.insert_temp(width_id, measured_w));
                        ui.ctx().request_repaint();
                    }
                    let row_w = measured_w;

                    let (sep_rect, _) =
                        ui.allocate_exact_size(egui::vec2(row_w, 9.0), egui::Sense::hover());
                    if ui.is_rect_visible(sep_rect) {
                        ui.painter().hline(
                            sep_rect.x_range().shrink(2.0),
                            sep_rect.center().y,
                            egui::Stroke::new(1.0_f32, Theme::border_subtle()),
                        );
                    }

                    if ctx_menu_row(
                        ui,
                        row_w,
                        woffices_ui::icons::LIST_BULLETS,
                        woffices_ui::tr("Lista con viñetas", "Bullet list"),
                        None,
                    ) {
                        style_actions.toggle_list = Some(woffices_core::PdfListKind::Bullets);
                        close = true;
                    }
                    if ctx_menu_row(
                        ui,
                        row_w,
                        woffices_ui::icons::LIST_NUMBERS,
                        woffices_ui::tr("Lista numerada", "Numbered list"),
                        None,
                    ) {
                        style_actions.toggle_list = Some(woffices_core::PdfListKind::Numbers);
                        close = true;
                    }
                    if ctx_menu_row(
                        ui,
                        row_w,
                        woffices_ui::icons::TEXT_T_SLASH,
                        woffices_ui::tr("Limpiar formato", "Clear formatting"),
                        None,
                    ) {
                        style_actions.do_clear_format = true;
                        close = true;
                    }
                    if duplicate_edit_operation(&EditOperation::TextBox(tb_snap.clone())).is_some()
                        && ctx_menu_row(
                            ui,
                            row_w,
                            woffices_ui::icons::COPY,
                            woffices_ui::tr("Duplicar cuadro", "Duplicate box"),
                            Some("Ctrl D"),
                        )
                    {
                        do_duplicate = true;
                        close = true;
                    }
                    if ctx_menu_row(
                        ui,
                        row_w,
                        woffices_ui::icons::TRASH,
                        woffices_ui::tr("Quitar cuadro", "Delete box"),
                        Some("Supr"),
                    ) {
                        do_delete = true;
                        close = true;
                    }
                });
            });

        self.selected_edit_id = Some(tb_id);
        self.apply_text_style_actions(active_style, style_actions, false, false);
        if do_copy || do_cut {
            let chars: Vec<char> = tb_snap.text.chars().collect();
            let snippet: String = if let Some((s, e)) = inline_range {
                chars[s.min(chars.len())..e.min(chars.len())]
                    .iter()
                    .collect()
            } else {
                tb_snap.text.clone()
            };
            ctx.copy_text(snippet);
            if do_cut {
                if let Some((s, e)) = inline_range {
                    let s = s.min(chars.len());
                    let e = e.min(chars.len());
                    let new_text: String = chars[..s].iter().chain(&chars[e..]).collect();
                    self.apply_style_to_active_textbox(|tb| {
                        if !tb.spans.is_empty() {
                            let def = woffices_core::TextSpanStyle::new(
                                tb.family, tb.bold, tb.italic, tb.color,
                            )
                            .with_decoration(tb.underline, tb.strikethrough)
                            .with_script(tb.script);
                            woffices_core::sync_text_spans(&mut tb.spans, &tb.text, &new_text, def);
                        }
                        tb.text = new_text;
                    });
                    if let Some(active) = &mut self.active_text_box {
                        active.selected_chars = None;
                        active.pending_height_sync = true;
                        active.focus_requested = true;
                    }
                } else {
                    self.apply_style_to_active_textbox(|tb| {
                        tb.text.clear();
                        tb.spans.clear();
                    });
                }
            }
        }
        if do_paste {
            if let Some(active) = &mut self.active_text_box {
                active.focus_requested = true;
            }
            ctx.memory_mut(|m| m.request_focus(egui::Id::new(("active_tb_input", tb_id))));
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
        }
        if do_highlight {
            if !self.selection_rects().is_empty() {
                self.highlight_selection();
            } else {
                self.commit_active_text_box();
                self.edit_tool = EditorTool::Highlight;
                self.show_toast(woffices_ui::tr(
                    "Modo resaltador: arrastra o haz doble clic sobre el texto.",
                    "Highlight mode: drag or double-click text to highlight.",
                ));
            }
        }
        if do_duplicate
            && let Some(copy) = duplicate_edit_operation(&EditOperation::TextBox(tb_snap))
        {
            self.commit_active_text_box();
            let new_id = self.edit_draft.push_with_id(copy);
            self.selected_edit_id = Some(new_id);
            self.show_toast(woffices_ui::tr("Cuadro duplicado.", "Box duplicated."));
        }
        if do_delete {
            if self.active_text_box.as_ref().is_some_and(|a| a.id == tb_id) {
                self.active_text_box = None;
            }
            if self.edit_draft.remove(tb_id) {
                self.selected_edit_id = None;
                self.show_toast(woffices_ui::tr("Cambio eliminado.", "Change removed."));
            }
        }

        let any_popup_after = ctx.memory(egui::Memory::any_popup_open);
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let clicked_outside = !any_popup_before
            && !any_popup_after
            && ctx.input(|i| i.pointer.any_pressed())
            && ctx
                .pointer_interact_pos()
                .is_some_and(|p| !area.response.rect.contains(p));
        if close || escape || clicked_outside {
            self.text_box_context_menu = None;
        }
    }
}

fn ctx_menu_row(
    ui: &mut egui::Ui,
    width: f32,
    icon: &str,
    label: &str,
    shortcut: Option<&str>,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 28.0), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let rounding = egui::Rounding::same(woffices_ui::theme::RADIUS_CONTROL);
        if response.hovered() {
            painter.rect_filled(rect, rounding, Theme::bg_hover());
        }
        if response.has_focus() {
            woffices_ui::paint_focus_ring(painter, rect, rounding);
        }
        painter.text(
            egui::pos2(rect.left() + 10.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            icon,
            egui::FontId::proportional(13.5),
            Theme::text_secondary(),
        );
        painter.text(
            egui::pos2(rect.left() + 32.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(12.5),
            Theme::text_primary(),
        );
        if let Some(keys) = shortcut {
            painter.text(
                egui::pos2(rect.right() - 10.0, rect.center().y),
                egui::Align2::RIGHT_CENTER,
                keys,
                egui::FontId::monospace(10.0),
                Theme::text_muted(),
            );
        }
    }
    response.clicked()
}
