//! Editor multilínea en el sitio e interacción con overlays de edición.

use super::super::*;

impl WofficesApp {
    /// Dibuja el `TextEdit` multilínea directamente dentro del cuadro azul activo.
    pub(in crate::app) fn render_active_text_box_editor(&mut self, ctx: &egui::Context) {
        if !self.edit_mode || self.overlay_drag.is_some() {
            self.active_box_approx_font = None;
            return;
        }
        let Some(active_id) = self.active_text_box.as_ref().map(|a| a.id) else {
            self.active_box_approx_font = None;
            return;
        };
        let Some((_, EditOperation::TextBox(mut tb))) =
            self.edit_draft.find(active_id).map(|(i, o)| (i, o.clone()))
        else {
            self.active_text_box = None;
            self.active_box_approx_font = None;
            return;
        };
        let Some((_, page_rect)) = self.edit_page_rects.iter().find(|(p, _)| *p == tb.page) else {
            return;
        };

        let modal_open = self.edit_text.is_some()
            || self.sticky_note_draft.is_some()
            || self.open_note_popup.is_some()
            || self.pending_overwrite_confirm
            || self.pending_page_op_dialog.is_some()
            || self.extract_pages_dialog.is_some()
            || self.pending_close_tab.is_some()
            || self.pending_close_app
            || self.pending_redaction_fallback.is_some()
            || self.pending_image_overlap_confirm.is_some();

        if !modal_open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.cancel_active_text_box();
            return;
        }

        if !page_rect.is_finite()
            || !self.zoom.is_finite()
            || self.zoom <= 0.0
            || !tb.rect.x.is_finite()
            || !tb.rect.y.is_finite()
            || !tb.rect.width.is_finite()
            || !tb.rect.height.is_finite()
        {
            return;
        }
        let box_rect = egui::Rect::from_min_size(
            page_rect.min + egui::vec2(tb.rect.x * self.zoom, tb.rect.y * self.zoom),
            egui::vec2(tb.rect.width * self.zoom, tb.rect.height * self.zoom),
        );
        if !box_rect.is_finite()
            || !self.canvas_rect.is_finite()
            || !box_rect.intersects(self.canvas_rect.expand(40.0))
        {
            return;
        }
        let box_w = box_rect.width().clamp(24.0, 4096.0);
        let raw_px = tb.font_size * self.zoom;
        let px_size = if raw_px.is_finite() {
            raw_px.clamp(7.0, 160.0)
        } else {
            11.0
        };
        let safe_lh = if tb.line_height.is_finite() {
            tb.line_height.clamp(1.05, 2.5)
        } else {
            1.3
        };
        let safe_indent = if tb.first_line_indent.is_finite() {
            tb.first_line_indent.clamp(0.0, 48.0) * self.zoom
        } else {
            0.0
        };
        let (live_font_key, approx_reason) = self.resolve_live_pdf_font(&tb);
        let active_hint = if tb.preserve_original_font && tb.spans.is_empty() {
            tb.font_hint
        } else {
            None
        };
        let (font_id, synthetic_italic) = if let Some(key) = live_font_key {
            (
                egui::FontId::new(px_size, egui::FontFamily::Name(key.to_owned().into())),
                false,
            )
        } else {
            (
                Theme::pdf_editor_font_hinted(tb.family, tb.bold, tb.italic, active_hint, px_size),
                tb.italic
                    && !Theme::has_pdf_editor_font_hinted(tb.family, tb.bold, true, active_hint),
            )
        };
        self.active_box_approx_font = approx_reason;
        let align = tb.align;
        let leading_space = if align == PdfTextAlign::Left {
            safe_indent
        } else {
            0.0
        };
        let to_u8 = |v: f32| {
            let safe = if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            };
            (safe * 255.0).round() as u8
        };
        let raw_fg = [to_u8(tb.color.r), to_u8(tb.color.g), to_u8(tb.color.b)];
        let mapped_fg = woffices_core::map_rgb_for_reader_theme(raw_fg, self.page_theme);
        let fg = egui::Color32::from_rgb(mapped_fg[0], mapped_fg[1], mapped_fg[2]);
        let active_page_theme = self.page_theme;
        let need_focus = !modal_open
            && self
                .active_text_box
                .as_ref()
                .is_some_and(|a| a.focus_requested);
        if !modal_open && let Some(active) = &mut self.active_text_box {
            active.focus_requested = false;
        }

        let old_text = tb.text.clone();
        let active_spans = tb.spans.clone();
        let default_span_style =
            woffices_core::TextSpanStyle::new(tb.family, tb.bold, tb.italic, tb.color)
                .with_decoration(tb.underline, tb.strikethrough)
                .with_script(tb.script);
        let dec_stroke_w = (px_size * 0.065).max(0.8);
        let tb_underline = tb.underline;
        let tb_strikethrough = tb.strikethrough;
        let tb_script = tb.script;
        let tracking_pdf = if tb.letter_spacing.is_finite() {
            tb.letter_spacing.clamp(-1.0, 10.0)
        } else {
            0.0
        };
        let tracking_px = tracking_pdf * self.zoom;
        let mut text_changed = false;
        let mut open_context_menu_at: Option<egui::Pos2> = None;
        let mut shortcut_toggle: Option<(bool, bool, bool)> = None;
        let mut updated_selection: Option<Option<(usize, usize)>> = None;
        let mut galley_h_px = 0.0_f32;
        let mut galley_rows_count = 0_usize;
        let mut layouter = |ui: &egui::Ui, string: &str, _wrap_width: f32| {
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = box_w;
            job.halign = egui::Align::LEFT;
            job.justify = align == PdfTextAlign::Justify;
            let spans_match = !active_spans.is_empty()
                && active_spans.iter().map(|s| s.text.len()).sum::<usize>() == string.len();
            if spans_match {
                for (idx, span) in active_spans.iter().enumerate() {
                    let span_px = px_size * span.style.script.size_scale();
                    let span_font = Theme::pdf_editor_font(
                        span.style.family,
                        span.style.bold,
                        span.style.italic,
                        span_px,
                    );
                    let span_syn_italic = span.style.italic
                        && !Theme::has_pdf_editor_font(span.style.family, span.style.bold, true);
                    let raw_span_fg = [
                        to_u8(span.style.color.r),
                        to_u8(span.style.color.g),
                        to_u8(span.style.color.b),
                    ];
                    let mapped_span_fg =
                        woffices_core::map_rgb_for_reader_theme(raw_span_fg, active_page_theme);
                    let span_fg = egui::Color32::from_rgb(
                        mapped_span_fg[0],
                        mapped_span_fg[1],
                        mapped_span_fg[2],
                    );
                    let span_dec_w = (span_px * 0.065).max(0.7);
                    let valign = match span.style.script {
                        woffices_core::PdfTextScript::Superscript => egui::Align::TOP,
                        _ => egui::Align::BOTTOM,
                    };
                    job.append(
                        &span.text,
                        if idx == 0 { leading_space } else { 0.0 },
                        egui::TextFormat {
                            font_id: span_font,
                            extra_letter_spacing: tracking_px,
                            color: span_fg,
                            italics: span_syn_italic,
                            underline: if span.style.underline {
                                egui::Stroke::new(span_dec_w, span_fg)
                            } else {
                                egui::Stroke::NONE
                            },
                            strikethrough: if span.style.strikethrough {
                                egui::Stroke::new(span_dec_w, span_fg)
                            } else {
                                egui::Stroke::NONE
                            },
                            line_height: Some(px_size * safe_lh),
                            valign,
                            ..Default::default()
                        },
                    );
                }
            } else {
                let scaled_px = px_size * tb_script.size_scale();
                let scaled_font = egui::FontId::new(scaled_px, font_id.family.clone());
                let valign = match tb_script {
                    woffices_core::PdfTextScript::Superscript => egui::Align::TOP,
                    _ => egui::Align::BOTTOM,
                };
                job.append(
                    string,
                    leading_space,
                    egui::TextFormat {
                        font_id: scaled_font,
                        extra_letter_spacing: tracking_px,
                        color: fg,
                        italics: synthetic_italic,
                        underline: if tb_underline {
                            egui::Stroke::new(dec_stroke_w, fg)
                        } else {
                            egui::Stroke::NONE
                        },
                        strikethrough: if tb_strikethrough {
                            egui::Stroke::new(dec_stroke_w, fg)
                        } else {
                            egui::Stroke::NONE
                        },
                        line_height: Some(px_size * safe_lh),
                        valign,
                        ..Default::default()
                    },
                );
            }
            let mut galley = ui.fonts(|f| f.layout_job(job));
            align_galley_rows(&mut galley, box_w, align);
            // Usamos la última pasada de layout para que al borrar un `\n`
            // no quede retenida la altura anterior.
            galley_h_px = galley.size().y;
            galley_rows_count = galley.rows.len();
            galley
        };
        // `.constrain(false)` evita que egui empuje el cuadro hacia arriba cuando
        // el bloque es alto (con zoom fuerte) y sobresale por abajo del viewport.
        egui::Area::new(egui::Id::new(("active_text_box_editor", active_id)))
            .order(egui::Order::Middle)
            .interactable(!modal_open)
            .constrain(false)
            .fixed_pos(box_rect.min)
            .show(ctx, |ui| {
                ui.set_clip_rect(self.canvas_rect.intersect(ui.clip_rect()));
                ui.set_min_width(box_w);
                ui.set_max_width(box_w);
                let visuals = ui.visuals_mut();
                visuals.text_cursor.stroke = egui::Stroke::new(1.5_f32, fg);
                let sel_bg = match active_page_theme {
                    ReaderTheme::DarkSoft | ReaderTheme::DarkInverted => {
                        egui::Color32::from_rgba_unmultiplied(110, 170, 252, 92)
                    }
                    ReaderTheme::Light | ReaderTheme::Sepia => {
                        egui::Color32::from_rgba_unmultiplied(37, 99, 235, 64)
                    }
                };
                visuals.selection.bg_fill = sel_bg;
                visuals.selection.stroke = egui::Stroke::new(1.0_f32, fg);
                let edit = egui::TextEdit::multiline(&mut tb.text)
                    .id(egui::Id::new(("active_tb_input", active_id)))
                    .frame(false)
                    .margin(egui::Margin::ZERO)
                    .desired_width(box_w)
                    .layouter(&mut layouter);
                let output = edit.show(ui);
                let resp = output.response;
                if need_focus {
                    resp.request_focus();
                }
                if resp.changed() {
                    text_changed = true;
                }
                if resp.secondary_clicked()
                    && let Some(pos) = ctx.pointer_interact_pos()
                {
                    open_context_menu_at = Some(pos);
                }
                // Solo actualizamos el rango guardado mientras el TextEdit conserva el foco;
                // así abrir el selector de fuentes o pulsar B/I no borra la palabra sombreada.
                if resp.has_focus() {
                    let sel = output.cursor_range.and_then(|cr| {
                        let [a, b] = cr.sorted_cursors();
                        (a.ccursor.index < b.ccursor.index)
                            .then_some((a.ccursor.index, b.ccursor.index))
                    });
                    updated_selection = Some(sel);
                    let (b_key, i_key, u_key) = ui.input_mut(|i| {
                        (
                            i.consume_key(egui::Modifiers::COMMAND, egui::Key::B),
                            i.consume_key(egui::Modifiers::COMMAND, egui::Key::I),
                            i.consume_key(egui::Modifiers::COMMAND, egui::Key::U),
                        )
                    });
                    if b_key || i_key || u_key {
                        shortcut_toggle = Some((b_key, i_key, u_key));
                    }
                }
            });

        if let Some(pos) = open_context_menu_at {
            self.text_box_context_menu = Some((active_id, pos));
            self.context_menu = None;
        }

        if let Some(sel) = updated_selection
            && let Some(active) = &mut self.active_text_box
        {
            active.selected_chars = sel;
        }

        if text_changed && !tb.spans.is_empty() {
            woffices_core::sync_text_spans(&mut tb.spans, &old_text, &tb.text, default_span_style);
        }

        let needed_h = (galley_h_px / self.zoom).max(tb.font_size * safe_lh);
        let pending_h = self
            .active_text_box
            .as_ref()
            .is_some_and(|a| a.pending_height_sync);
        let sync_height = text_changed || pending_h;
        let height_grew = needed_h.is_finite() && needed_h > tb.rect.height + 0.5;
        let height_differs = needed_h.is_finite() && (needed_h - tb.rect.height).abs() > 0.5;

        // Si en el editor no hubo ajuste automático de línea, ampliamos el ancho
        // mínimo según métricas AFM para que `wrap_text_lines` al salir/guardar
        // no mueva la última palabra a una segunda línea.
        let explicit_lines = tb.text.split('\n').count();
        let mut width_grew = false;
        if sync_height && galley_rows_count == explicit_lines {
            let max_est_w = if !tb.spans.is_empty()
                && tb.spans.iter().map(|s| s.text.len()).sum::<usize>() == tb.text.len()
            {
                let mut cur_w = if tb.align == PdfTextAlign::Left {
                    tb.first_line_indent.max(0.0)
                } else {
                    0.0
                };
                let mut best_w = 0.0_f32;
                for span in &tb.spans {
                    for (idx, seg) in span.text.split('\n').enumerate() {
                        if idx > 0 {
                            best_w = best_w.max(cur_w);
                            cur_w = 0.0;
                        }
                        cur_w += woffices_core::estimate_text_width_with_tracking(
                            seg,
                            tb.font_size * span.style.script.size_scale(),
                            span.style.family,
                            span.style.bold,
                            tracking_pdf,
                        );
                    }
                }
                best_w.max(cur_w)
            } else {
                tb.text
                    .split('\n')
                    .enumerate()
                    .map(|(idx, line)| {
                        let indent = if idx == 0 && tb.align == PdfTextAlign::Left {
                            tb.first_line_indent.max(0.0)
                        } else {
                            0.0
                        };
                        woffices_core::estimate_text_width_with_tracking(
                            line,
                            tb.font_size * tb.script.size_scale(),
                            tb.family,
                            tb.bold,
                            tracking_pdf,
                        ) + indent
                    })
                    .fold(0.0_f32, f32::max)
            };
            if max_est_w.is_finite() {
                let raw_target_w = max_est_w + 3.0;
                let target_w = match self.page_sizes.get(tb.page) {
                    Some(size) if size.x.is_finite() => {
                        raw_target_w.min((size.x - tb.rect.x - 4.0).max(tb.rect.width))
                    }
                    _ => raw_target_w,
                };
                if target_w > tb.rect.width + 0.5 {
                    tb.rect.width = target_w;
                    width_grew = true;
                }
            }
        }

        if text_changed || height_grew || width_grew || (sync_height && height_differs) {
            if needed_h.is_finite() && (sync_height || needed_h > tb.rect.height) {
                tb.rect.height = needed_h;
            }
            self.edit_draft
                .update_in_place(active_id, EditOperation::TextBox(tb));
        }

        if let Some(active) = &mut self.active_text_box {
            if text_changed {
                // Esperamos una pasada más de layout para reflejar el texto nuevo
                // (p. ej. al borrar el último `\n` o ensanchar la última palabra).
                active.pending_height_sync = true;
            } else if active.pending_height_sync && !height_differs && !width_grew {
                active.pending_height_sync = false;
            }
        }
        if let Some((b_key, i_key, u_key)) = shortcut_toggle {
            let inline = self
                .active_text_box
                .as_ref()
                .filter(|a| a.id == active_id)
                .and_then(|a| a.selected_chars)
                .filter(|(s, e)| s < e);
            let cur_style = self
                .edit_draft
                .find(active_id)
                .and_then(|(_, op)| match op {
                    EditOperation::TextBox(t) => {
                        let def =
                            woffices_core::TextSpanStyle::new(t.family, t.bold, t.italic, t.color)
                                .with_decoration(t.underline, t.strikethrough)
                                .with_script(t.script);
                        Some(if let Some((s, e)) = inline {
                            woffices_core::style_at_char_range(&t.spans, &t.text, def, s, e)
                        } else {
                            def
                        })
                    }
                    _ => None,
                });
            if let Some(cur) = cur_style {
                self.selected_edit_id = Some(active_id);
                if b_key {
                    let v = !cur.bold;
                    if inline.is_some() {
                        self.apply_inline_or_block_style(|st| st.bold = v);
                    } else {
                        self.apply_style_to_active_textbox(|t| {
                            t.bold = v;
                            t.spans.clear();
                            t.font_hint = None;
                            t.preserve_original_font = false;
                        });
                    }
                }
                if i_key {
                    let v = !cur.italic;
                    if inline.is_some() {
                        self.apply_inline_or_block_style(|st| st.italic = v);
                    } else {
                        self.apply_style_to_active_textbox(|t| {
                            t.italic = v;
                            t.spans.clear();
                            t.font_hint = None;
                            t.preserve_original_font = false;
                        });
                    }
                }
                if u_key {
                    let v = !cur.underline;
                    if inline.is_some() {
                        self.apply_inline_or_block_style(|st| st.underline = v);
                    } else {
                        self.apply_style_to_active_textbox(|t| {
                            t.underline = v;
                            t.spans.clear();
                        });
                    }
                }
                if let Some(active) = &mut self.active_text_box {
                    active.focus_requested = true;
                }
            }
        }
    }

    /// Gestiona selección, arrastre, redimensionado, doble clic y borrado de overlays.
    pub(in crate::app) fn handle_edit_overlay_interactions(&mut self, ctx: &egui::Context) {
        if self.edit_mode
            && matches!(
                self.edit_tool,
                EditorTool::Highlight | EditorTool::Underline | EditorTool::StrikeOut
            )
            && self.edit_text.is_none()
            && self.context_menu.is_none()
        {
            self.hovered_block = None;
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.edit_tool = EditorTool::Select;
                self.selection = None;
                return;
            }
            if ctx
                .pointer_hover_pos()
                .is_some_and(|pos| self.canvas_rect.contains(pos))
            {
                ctx.set_cursor_icon(egui::CursorIcon::Text);
            }
            return;
        }
        if !self.edit_mode
            || self.edit_tool != EditorTool::Select
            || self.edit_text.is_some()
            || self.context_menu.is_some()
            || self.text_box_context_menu.is_some()
            || self.image_context_menu.is_some()
            || self.pending_image_overlap_confirm.is_some()
        {
            self.hovered_block = None;
            return;
        }

        // No permitir que clics sobre desplegables/popups de la cinta (p. ej. el selector
        // de fuentes) atraviesen hacia el lienzo y cierren o pisen el cuadro detrás.
        let over_foreground = ctx.pointer_hover_pos().is_some_and(|pos| {
            ctx.layer_id_at(pos)
                .is_some_and(|layer| layer.order >= egui::Order::Foreground)
        });
        if self.overlay_drag.is_none()
            && (self.editor_popup_blocking_canvas
                || ctx.memory(egui::Memory::any_popup_open)
                || over_foreground)
        {
            self.hovered_block = None;
            return;
        }

        // Actualiza el bloque punteado (o la imagen existente del PDF) bajo el cursor.
        let hover_pos = ctx.pointer_hover_pos();
        let mut hover_cursor: Option<egui::CursorIcon> = None;
        if let Some(drag) = &self.overlay_drag {
            hover_cursor = Some(match drag.box_handle {
                Some(woffices_ui::reader::BoxHandle::Rotate) => egui::CursorIcon::Grabbing,
                Some(handle) => {
                    let deg = crate::editor::edit_op_rotation_deg(&drag.before).unwrap_or(0.0);
                    woffices_ui::reader::box_handle_cursor(handle, deg)
                }
                None if drag.resize => {
                    let deg = crate::editor::edit_op_rotation_deg(&drag.before).unwrap_or(0.0);
                    woffices_ui::reader::box_handle_cursor(
                        woffices_ui::reader::BoxHandle::BottomRight,
                        deg,
                    )
                }
                None => egui::CursorIcon::Move,
            });
        } else if let Some(pos) = hover_pos.filter(|p| self.canvas_rect.contains(*p)) {
            if let Some(sel_id) = self.selected_edit_id
                && let Some((_, op)) = self.edit_draft.find(sel_id)
                && let Some(op_page) = edit_op_page(op)
                && let Some((_, page_rect)) =
                    self.edit_page_rects.iter().find(|(p, _)| *p == op_page)
                && let Some(screen_rect) = edit_operation_screen_rect(page_rect.min, op, self.zoom)
            {
                if let EditOperation::TextBox(tb) = op {
                    let is_typing = self
                        .active_text_box
                        .as_ref()
                        .is_some_and(|a| a.id == sel_id);
                    let eff_deg = if is_typing { 0.0 } else { tb.rotation_deg };
                    let handle = woffices_ui::reader::box_handle_at_rotated(
                        screen_rect.expand(2.0),
                        eff_deg,
                        pos,
                    );
                    if handle != woffices_ui::reader::BoxHandle::None {
                        hover_cursor =
                            Some(woffices_ui::reader::box_handle_cursor(handle, eff_deg));
                    } else if is_typing
                        && woffices_ui::reader::textbox_contains_rotated(
                            screen_rect,
                            eff_deg,
                            pos,
                            0.0,
                        )
                    {
                        hover_cursor = Some(egui::CursorIcon::Text);
                    }
                } else {
                    let rot_deg = crate::editor::edit_op_rotation_deg(op);
                    let eff_deg = rot_deg.unwrap_or(0.0);
                    let sel_rect = screen_rect.expand(2.0);
                    if let Some(deg) = rot_deg {
                        let (_, rot_center) =
                            woffices_ui::reader::edit_textbox_rotate_handle(sel_rect, deg);
                        if pos.distance(rot_center)
                            <= woffices_ui::reader::ROTATE_HANDLE_RADIUS + 4.5
                        {
                            hover_cursor = Some(egui::CursorIcon::Grab);
                        }
                    }
                    if hover_cursor.is_none()
                        && woffices_ui::reader::edit_resize_handle_rect_rotated(sel_rect, eff_deg)
                            .expand(4.0)
                            .contains(pos)
                    {
                        hover_cursor = Some(woffices_ui::reader::box_handle_cursor(
                            woffices_ui::reader::BoxHandle::BottomRight,
                            eff_deg,
                        ));
                    }
                }
            }
            if hover_cursor.is_none() && self.hit_test_edit_overlay(pos).is_some() {
                hover_cursor = Some(egui::CursorIcon::Move);
            }
        }
        self.hovered_block = if hover_cursor.is_some() || self.overlay_drag.is_some() {
            None
        } else {
            hover_pos
                .filter(|pos| self.canvas_rect.contains(*pos))
                .and_then(|pos| self.hit_test_detected_block(pos))
                .map(|b| (b.page, b.rect))
        };
        if let Some(cursor) = hover_cursor {
            ctx.set_cursor_icon(cursor);
        } else if self.hovered_block.is_some() && self.overlay_drag.is_none() {
            ctx.set_cursor_icon(egui::CursorIcon::Text);
        } else if self.overlay_drag.is_none()
            && let Some(pos) = hover_pos.filter(|p| self.canvas_rect.contains(*p))
            && self.hit_test_edit_overlay(pos).is_none()
            && let Some((img_page, _, img_bounds)) = self.hit_test_detected_image(pos)
            && let Some((_, page_rect)) = self.edit_page_rects.iter().find(|(p, _)| *p == img_page)
        {
            let r = egui::Rect::from_min_size(
                page_rect.min + egui::vec2(img_bounds.x * self.zoom, img_bounds.y * self.zoom),
                egui::vec2(img_bounds.width * self.zoom, img_bounds.height * self.zoom),
            );
            let painter = ctx
                .layer_painter(egui::LayerId::new(
                    egui::Order::Middle,
                    egui::Id::new("edit_image_hover_outline"),
                ))
                .with_clip_rect(self.canvas_rect);
            woffices_ui::reader::draw_dashed_rect(
                &painter,
                r,
                egui::Stroke::new(1.3_f32, Theme::accent()),
                5.0,
                3.0,
            );
            ctx.set_cursor_icon(egui::CursorIcon::Move);
        }

        // Tecla Supr/Backspace borra y Ctrl+D duplica el overlay o la multiselección.
        let editing_text = self.active_text_box.is_some() || ctx.memory(|m| m.focused()).is_some();
        if !editing_text && (self.selected_edit_id.is_some() || !self.selected_edit_ids.is_empty())
        {
            let (do_delete, do_duplicate) = ctx.input(|i| {
                (
                    i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace),
                    i.modifiers.command && i.key_pressed(egui::Key::D),
                )
            });
            if do_delete {
                let ids_to_remove = if !self.selected_edit_ids.is_empty() {
                    std::mem::take(&mut self.selected_edit_ids)
                } else if let Some(sel_id) = self.selected_edit_id {
                    vec![sel_id]
                } else {
                    Vec::new()
                };
                if ids_to_remove.len() > 1 {
                    let removed = self.edit_draft.remove_many(&ids_to_remove);
                    self.selected_edit_id = None;
                    self.overlay_drag = None;
                    self.snap_guides.clear();
                    if removed > 0 {
                        self.show_toast(if woffices_ui::is_english() {
                            format!("{removed} changes removed.")
                        } else {
                            format!("{removed} cambios eliminados.")
                        });
                    }
                } else if let Some(sel_id) = ids_to_remove.first().copied()
                    && self.edit_draft.remove(sel_id)
                {
                    self.selected_edit_id = None;
                    self.overlay_drag = None;
                    self.snap_guides.clear();
                    self.show_toast(woffices_ui::tr("Cambio eliminado.", "Change removed."));
                }
                return;
            }
            if do_duplicate && let Some(sel_id) = self.selected_edit_id {
                let copy = self
                    .edit_draft
                    .find(sel_id)
                    .and_then(|(_, op)| duplicate_edit_operation(op));
                if let Some(next_op) = copy {
                    let new_id = self.edit_draft.push_with_id(next_op);
                    self.selected_edit_id = Some(new_id);
                    self.selected_edit_ids = vec![new_id];
                    self.overlay_drag = None;
                    self.snap_guides.clear();
                    self.show_toast(woffices_ui::tr("Cambio duplicado.", "Change duplicated."));
                } else {
                    self.show_toast(woffices_ui::tr(
                        "Este tipo de cambio no se puede duplicar.",
                        "This change type cannot be duplicated.",
                    ));
                }
                return;
            }
        }

        let (pressed, down, released, double_clicked, pos) = ctx.input(|input| {
            (
                input.pointer.primary_pressed(),
                input.pointer.primary_down(),
                input.pointer.primary_released(),
                input
                    .pointer
                    .button_double_clicked(egui::PointerButton::Primary),
                input.pointer.interact_pos(),
            )
        });
        let Some(pointer_pos) = pos else {
            if released {
                self.snap_guides.clear();
                self.edit_marquee = None;
                if let Some(drag) = self.overlay_drag.take() {
                    if !drag.multi_before.is_empty() {
                        let updates: Vec<(u64, EditOperation, EditOperation)> = drag
                            .multi_before
                            .into_iter()
                            .filter_map(|(id, before)| {
                                let (_, after) = self.edit_draft.find(id)?;
                                Some((id, before, after.clone()))
                            })
                            .collect();
                        self.edit_draft.commit_replace_many(&updates);
                    } else if let Some((_, after)) =
                        self.edit_draft.find(drag.id).map(|(i, o)| (i, o.clone()))
                    {
                        self.edit_draft.commit_replace(drag.id, drag.before, after);
                    }
                }
            }
            return;
        };

        // Arrastre activo de marquesina de multiselección.
        if let Some((marquee_page, start_pos, _)) = self.edit_marquee {
            if down {
                self.edit_marquee = Some((marquee_page, start_pos, pointer_pos));
                return;
            }
            if released {
                self.edit_marquee = None;
                if (pointer_pos - start_pos).length() > 4.0
                    && let Some((_, page_rect)) = self
                        .edit_page_rects
                        .iter()
                        .find(|(p, _)| *p == marquee_page)
                {
                    let marquee_screen = egui::Rect::from_two_pos(start_pos, pointer_pos);
                    let mut picked = Vec::new();
                    for (id, op) in self
                        .edit_draft
                        .ids()
                        .iter()
                        .copied()
                        .zip(self.edit_draft.operations())
                    {
                        if edit_op_page(op) == Some(marquee_page)
                            && let Some(op_rect) =
                                edit_operation_screen_rect(page_rect.min, op, self.zoom)
                            && marquee_screen.intersects(op_rect)
                        {
                            picked.push(id);
                        }
                    }
                    if ctx.input(|i| i.modifiers.shift) {
                        for id in picked {
                            if !self.selected_edit_ids.contains(&id) {
                                self.selected_edit_ids.push(id);
                            }
                        }
                    } else {
                        self.selected_edit_ids = picked;
                    }
                    self.selected_edit_id = self.selected_edit_ids.last().copied();
                }
                return;
            }
        }

        if let Some(drag) = self.overlay_drag.clone() {
            if down {
                if drag.box_handle == Some(woffices_ui::reader::BoxHandle::Rotate)
                    && let Some(op_page) = edit_op_page(&drag.before)
                    && let Some((_, page_rect)) =
                        self.edit_page_rects.iter().find(|(p, _)| *p == op_page)
                    && let Some(screen_rect) =
                        edit_operation_screen_rect(page_rect.min, &drag.before, self.zoom)
                {
                    let snap_15 = ctx.input(|i| i.modifiers.shift);
                    let deg = crate::editor::rotate_textbox_deg(
                        screen_rect.center(),
                        pointer_pos,
                        snap_15,
                    );
                    let mut next = drag.before.clone();
                    if crate::editor::set_edit_op_rotation_deg(&mut next, deg) {
                        self.edit_draft.update_in_place(drag.id, next);
                    }
                    let angle_label = format!("{}°", deg.round() as i32);
                    let badge_painter = ctx.layer_painter(egui::LayerId::new(
                        egui::Order::Tooltip,
                        egui::Id::new("edit_rotate_angle_badge"),
                    ));
                    let badge_pos = pointer_pos + egui::vec2(14.0, 14.0);
                    let galley = badge_painter.layout_no_wrap(
                        angle_label,
                        egui::FontId::proportional(11.0),
                        Theme::text_primary(),
                    );
                    let pad = egui::vec2(6.0, 3.0);
                    let pill = egui::Rect::from_min_size(badge_pos, galley.size() + pad * 2.0);
                    badge_painter.rect(
                        pill,
                        egui::Rounding::same(woffices_ui::theme::RADIUS_SM),
                        Theme::bg_surface(),
                        egui::Stroke::new(1.0_f32, Theme::accent()),
                    );
                    badge_painter.galley(badge_pos + pad, galley, Theme::text_primary());
                    return;
                }
                let mut delta = (pointer_pos - drag.start_screen) / self.zoom.max(0.1);
                let is_move = !drag.resize
                    && matches!(
                        drag.box_handle,
                        None | Some(woffices_ui::reader::BoxHandle::Border)
                    );
                self.snap_guides.clear();
                let disable_snap = ctx.input(|i| i.modifiers.alt);
                if is_move
                    && !disable_snap
                    && let Some(op_page) = edit_op_page(&drag.before)
                    && let Some(&page_size) = self.page_sizes.get(op_page)
                    && let Some(orig_rect) = crate::editor::edit_op_rect(&drag.before)
                {
                    let moving = PdfRect::new(
                        (orig_rect.x + delta.x).max(0.0),
                        (orig_rect.y + delta.y).max(0.0),
                        orig_rect.width,
                        orig_rect.height,
                    );
                    let excluded: HashSet<u64> = if drag.multi_before.is_empty() {
                        std::iter::once(drag.id).collect()
                    } else {
                        drag.multi_before.iter().map(|(id, _)| *id).collect()
                    };
                    let others: Vec<PdfRect> = self
                        .edit_draft
                        .ids()
                        .iter()
                        .copied()
                        .zip(self.edit_draft.operations())
                        .filter(|(id, op)| {
                            !excluded.contains(id) && edit_op_page(op) == Some(op_page)
                        })
                        .filter_map(|(_, op)| crate::editor::edit_op_rect(op))
                        .collect();
                    let tol_pdf = 4.0 / self.zoom.max(0.1);
                    let (snap_adj, guides) = super::guides::compute_snap_guides(
                        op_page, moving, page_size, &others, tol_pdf,
                    );
                    delta += snap_adj;
                    self.snap_guides = guides;
                }
                if !drag.multi_before.is_empty() && is_move {
                    for (id, before_op) in &drag.multi_before {
                        let next = transform_edit_operation_with_handle(
                            before_op, delta, false, None, None,
                        );
                        self.edit_draft.update_in_place(*id, next);
                    }
                    return;
                }
                // Con `Shift` pulsado se redimensionan imágenes de forma libre sin bloquear proporción.
                let free_image_resize = matches!(
                    drag.before,
                    EditOperation::InsertImage { .. } | EditOperation::TransformImage { .. }
                ) && ctx.input(|i| i.modifiers.shift);
                let eff_aspect = if free_image_resize {
                    None
                } else {
                    drag.aspect_ratio
                };
                let next = transform_edit_operation_with_handle(
                    &drag.before,
                    delta,
                    drag.resize,
                    drag.box_handle,
                    eff_aspect,
                );
                self.edit_draft.update_in_place(drag.id, next);
                return;
            }
            if released {
                self.overlay_drag = None;
                self.snap_guides.clear();
                if !drag.multi_before.is_empty() {
                    let updates: Vec<(u64, EditOperation, EditOperation)> = drag
                        .multi_before
                        .into_iter()
                        .filter_map(|(id, before)| {
                            let (_, after) = self.edit_draft.find(id)?;
                            Some((id, before, after.clone()))
                        })
                        .collect();
                    self.edit_draft.commit_replace_many(&updates);
                } else if let Some((_, after)) =
                    self.edit_draft.find(drag.id).map(|(i, o)| (i, o.clone()))
                    && self
                        .active_text_box
                        .as_ref()
                        .is_none_or(|a| a.id != drag.id)
                {
                    self.edit_draft.commit_replace(drag.id, drag.before, after);
                }
                return;
            }
        }

        if !self.canvas_rect.contains(pointer_pos) {
            return;
        }

        if double_clicked
            && let Some((id, op)) = self.hit_test_edit_overlay(pointer_pos)
            && !matches!(op, EditOperation::TextBox(_))
        {
            self.open_edit_existing_overlay(id, &op);
            return;
        }

        if pressed {
            // Prioridad 1: los 8 tiradores, el asa de rotación o el borde del TextBox seleccionado.
            if let Some(sel_id) = self.selected_edit_id
                && let Some((_, op)) = self.edit_draft.find(sel_id)
                && let EditOperation::TextBox(tb) = op
                && let Some(op_page) = edit_op_page(op)
                && let Some((_, page_rect)) =
                    self.edit_page_rects.iter().find(|(p, _)| *p == op_page)
                && let Some(screen_rect) = edit_operation_screen_rect(page_rect.min, op, self.zoom)
            {
                let is_typing = self
                    .active_text_box
                    .as_ref()
                    .is_some_and(|a| a.id == sel_id);
                let eff_deg = if is_typing { 0.0 } else { tb.rotation_deg };
                let handle = woffices_ui::reader::box_handle_at_rotated(
                    screen_rect.expand(2.0),
                    eff_deg,
                    pointer_pos,
                );
                if handle != woffices_ui::reader::BoxHandle::None {
                    let before_op = if handle == woffices_ui::reader::BoxHandle::Rotate {
                        self.commit_active_text_box();
                        self.selected_edit_id = Some(sel_id);
                        let Some((_, latest)) = self.edit_draft.find(sel_id) else {
                            return;
                        };
                        latest.clone()
                    } else {
                        op.clone()
                    };
                    self.overlay_drag = Some(OverlayDrag {
                        id: sel_id,
                        resize: !matches!(
                            handle,
                            woffices_ui::reader::BoxHandle::Border
                                | woffices_ui::reader::BoxHandle::Rotate
                        ),
                        box_handle: Some(handle),
                        start_screen: pointer_pos,
                        before: before_op,
                        aspect_ratio: None,
                        multi_before: Vec::new(),
                    });
                    return;
                }
                // Clic dentro del TextBox ya activo: dejar que egui::TextEdit mueva el cursor.
                if is_typing
                    && woffices_ui::reader::textbox_contains_rotated(
                        screen_rect,
                        eff_deg,
                        pointer_pos,
                        0.0,
                    )
                {
                    return;
                }
            }

            // Prioridad 2: asa de rotación y asa inferior derecha para imágenes, capas y AddText.
            if let Some(sel_id) = self.selected_edit_id
                && let Some((_, op)) = self.edit_draft.find(sel_id)
                && !matches!(op, EditOperation::TextBox(_))
                && let Some(op_page) = edit_op_page(op)
                && let Some((_, page_rect)) =
                    self.edit_page_rects.iter().find(|(p, _)| *p == op_page)
                && let Some(screen_rect) = edit_operation_screen_rect(page_rect.min, op, self.zoom)
            {
                let rot_deg = crate::editor::edit_op_rotation_deg(op);
                let eff_deg = rot_deg.unwrap_or(0.0);
                let sel_rect = screen_rect.expand(2.0);
                if let Some(deg) = rot_deg {
                    let (_, rot_center) =
                        woffices_ui::reader::edit_textbox_rotate_handle(sel_rect, deg);
                    if pointer_pos.distance(rot_center)
                        <= woffices_ui::reader::ROTATE_HANDLE_RADIUS + 4.5
                    {
                        self.overlay_drag = Some(OverlayDrag {
                            id: sel_id,
                            resize: false,
                            box_handle: Some(woffices_ui::reader::BoxHandle::Rotate),
                            start_screen: pointer_pos,
                            before: op.clone(),
                            aspect_ratio: None,
                            multi_before: Vec::new(),
                        });
                        return;
                    }
                }
                if woffices_ui::reader::edit_resize_handle_rect_rotated(sel_rect, eff_deg)
                    .expand(4.0)
                    .contains(pointer_pos)
                {
                    let aspect_ratio = match op {
                        EditOperation::InsertImage { rect, .. }
                        | EditOperation::TransformImage { rect, .. }
                            if rect.height > 0.0 =>
                        {
                            Some(rect.width / rect.height)
                        }
                        _ => None,
                    };
                    self.overlay_drag = Some(OverlayDrag {
                        id: sel_id,
                        resize: true,
                        box_handle: None,
                        start_screen: pointer_pos,
                        before: op.clone(),
                        aspect_ratio,
                        multi_before: Vec::new(),
                    });
                    return;
                }
            }

            // Prioridad 3: clic en cualquier overlay ya existente (Shift alterna multiselección).
            if let Some((id, op)) = self.hit_test_edit_overlay(pointer_pos) {
                let shift = ctx.input(|i| i.modifiers.shift);
                self.commit_active_text_box();
                if shift {
                    if let Some(pos) = self.selected_edit_ids.iter().position(|&cand| cand == id) {
                        self.selected_edit_ids.remove(pos);
                    } else {
                        if let Some(prev) = self.selected_edit_id
                            && !self.selected_edit_ids.contains(&prev)
                        {
                            self.selected_edit_ids.push(prev);
                        }
                        self.selected_edit_ids.push(id);
                    }
                    self.selected_edit_id = self.selected_edit_ids.last().copied();
                    return;
                }
                let drag_multi =
                    self.selected_edit_ids.len() > 1 && self.selected_edit_ids.contains(&id);
                if !drag_multi {
                    self.selected_edit_ids = vec![id];
                }
                self.selected_edit_id = Some(id);
                if !drag_multi && let EditOperation::TextBox(tb) = &op {
                    // Descarta la vista previa sincronizada de esta página para evitar
                    // texto duplicado debajo del TextEdit si la fuente real era más ancha.
                    self.preview_page_ready.remove(&tb.page);
                    self.active_text_box = Some(ActiveTextBox {
                        id,
                        initial: op,
                        created_on_open: false,
                        focus_requested: true,
                        pending_height_sync: false,
                        selected_chars: None,
                    });
                } else {
                    let multi_before = if drag_multi {
                        self.selected_edit_ids
                            .iter()
                            .copied()
                            .filter_map(|sel| {
                                self.edit_draft.find(sel).map(|(_, o)| (sel, o.clone()))
                            })
                            .collect()
                    } else {
                        Vec::new()
                    };
                    self.overlay_drag = Some(OverlayDrag {
                        id,
                        resize: false,
                        box_handle: None,
                        start_screen: pointer_pos,
                        before: op,
                        aspect_ratio: None,
                        multi_before,
                    });
                }
                return;
            }

            // Prioridad 4: clic en un párrafo punteado detectado → edición directa en tiempo real.
            if let Some(block) = self.hit_test_detected_block(pointer_pos) {
                self.commit_active_text_box();
                let max_page_w = self.page_sizes.get(block.page).map(|s| s.x);
                let bg_color = self.sample_page_bg_color(block.page, block.rect);
                let op = textbox_from_detected_block(&block, max_page_w, bg_color);
                let id = self.edit_draft.push_with_id(op.clone());
                self.selected_edit_id = Some(id);
                self.selected_edit_ids = vec![id];
                self.active_text_box = Some(ActiveTextBox {
                    id,
                    initial: op,
                    created_on_open: true,
                    focus_requested: true,
                    pending_height_sync: false,
                    selected_chars: None,
                });
                return;
            }

            // Prioridad 5: clic en una imagen existente del PDF → extraer y volver editable.
            if let Some((img_page, obj_index, img_bounds)) =
                self.hit_test_detected_image(pointer_pos)
            {
                self.commit_active_text_box();
                self.begin_edit_existing_image(img_page, obj_index, img_bounds);
                return;
            }

            // Clic/arrastre en vacío: limpiar selección (salvo Shift) e iniciar marquesina.
            self.commit_active_text_box();
            if !ctx.input(|i| i.modifiers.shift) {
                self.selected_edit_id = None;
                self.selected_edit_ids.clear();
            }
            if let Some((page, _, _)) = self.point_in_page(pointer_pos) {
                self.edit_marquee = Some((page, pointer_pos, pointer_pos));
            }
        }
    }

    pub(in crate::app) fn hit_test_edit_overlay(
        &self,
        screen: egui::Pos2,
    ) -> Option<(u64, EditOperation)> {
        let ids = self.edit_draft.ids();
        let ops = self.edit_draft.operations();
        for idx in (0..ops.len()).rev() {
            let op = &ops[idx];
            let Some(op_page) = edit_op_page(op) else {
                continue;
            };
            let Some((_, page_rect)) = self.edit_page_rects.iter().find(|(p, _)| *p == op_page)
            else {
                continue;
            };
            if let Some(screen_rect) = edit_operation_screen_rect(page_rect.min, op, self.zoom) {
                let hit = if let Some(deg) = crate::editor::edit_op_rotation_deg(op) {
                    woffices_ui::reader::textbox_contains_rotated(screen_rect, deg, screen, 3.0)
                } else {
                    screen_rect.expand(3.0).contains(screen)
                };
                if hit {
                    let id = ids.get(idx).copied()?;
                    return Some((id, op.clone()));
                }
            }
        }
        None
    }

    pub(in crate::app) fn open_edit_existing_overlay(&mut self, id: u64, op: &EditOperation) {
        match op {
            EditOperation::AddText {
                page,
                x,
                y,
                text,
                font_size,
                color,
                family,
                bold,
                italic,
                ..
            } => {
                self.edit_text = Some(EditTextDraft {
                    editing_id: Some(id),
                    page: *page,
                    x: *x,
                    y: *y,
                    original_text: String::new(),
                    text: text.clone(),
                    font_size: *font_size,
                    font_family: *family,
                    bold: *bold,
                    italic: *italic,
                    color: *color,
                    replace_rects: Vec::new(),
                    replace_mode: ReplaceMode::Cover,
                    bg_color: PdfColor::white(),
                });
            }
            EditOperation::ReplaceText {
                page,
                rect,
                original,
                replacement,
            } => {
                self.edit_text = Some(EditTextDraft {
                    editing_id: Some(id),
                    page: *page,
                    x: rect.x,
                    y: rect.y + rect.height,
                    original_text: original.clone(),
                    text: replacement.clone(),
                    font_size: (rect.height * 0.86).clamp(6.0, 72.0),
                    font_family: PdfFontFamily::Helvetica,
                    bold: false,
                    italic: false,
                    color: PdfColor::black(),
                    replace_rects: vec![(*page, *rect)],
                    replace_mode: ReplaceMode::Native,
                    bg_color: PdfColor::white(),
                });
            }
            EditOperation::StickyNote {
                page,
                rect,
                contents,
                color,
            } => {
                self.sticky_note_draft = Some(StickyNoteDraft {
                    editing_id: Some(id),
                    page: *page,
                    rect: *rect,
                    contents: contents.clone(),
                    color: *color,
                });
            }
            _ => {}
        }
    }

    pub(in crate::app) fn render_edit_pending_pill(&mut self, ctx: &egui::Context) {
        if self.edit_mode {
            return;
        }
        let count = self.edit_draft.operations().len();
        if count == 0 && !self.saving_edit_copy {
            return;
        }
        let canvas = self.canvas_rect;
        if canvas.width() < 260.0 || canvas.height() < 120.0 {
            return;
        }
        let mut do_undo = false;
        let mut do_redo = false;
        let mut do_save = false;
        let mut do_discard = false;

        egui::Area::new(egui::Id::new("reader_edit_pending_pill"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2(canvas.left() + 16.0, canvas.bottom() - 50.0))
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(Theme::bg_surface())
                    .stroke(egui::Stroke::new(1.0_f32, Theme::border_card()))
                    .rounding(egui::Rounding::same(woffices_ui::theme::RADIUS_PILL))
                    .inner_margin(egui::Margin::symmetric(12.0, 5.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let status = if self.saving_edit_copy {
                                woffices_ui::tr("Guardando copia…", "Saving copy…").to_owned()
                            } else if woffices_ui::is_english() {
                                if count == 1 {
                                    "1 unsaved change".to_owned()
                                } else {
                                    format!("{count} unsaved changes")
                                }
                            } else if count == 1 {
                                "1 cambio sin guardar".to_owned()
                            } else {
                                format!("{count} cambios sin guardar")
                            };
                            ui.label(
                                egui::RichText::new(status)
                                    .size(11.5)
                                    .color(Theme::warning()),
                            );
                            if !self.saving_edit_copy {
                                if self.edit_draft.can_undo()
                                    && woffices_ui::ghost_button(
                                        ui,
                                        woffices_ui::icons::ARROW_COUNTER_CLOCKWISE,
                                        false,
                                    )
                                    .on_hover_text(woffices_ui::tr(
                                        "Deshacer cambio (Ctrl Z)",
                                        "Undo change (Ctrl Z)",
                                    ))
                                    .clicked()
                                {
                                    do_undo = true;
                                }
                                if self.edit_draft.can_redo()
                                    && woffices_ui::ghost_button(
                                        ui,
                                        woffices_ui::icons::ARROW_CLOCKWISE,
                                        false,
                                    )
                                    .on_hover_text(woffices_ui::tr(
                                        "Rehacer cambio (Ctrl Y)",
                                        "Redo change (Ctrl Y)",
                                    ))
                                    .clicked()
                                {
                                    do_redo = true;
                                }
                                if woffices_ui::ghost_button(ui, woffices_ui::icons::X, false)
                                    .on_hover_text(woffices_ui::tr(
                                        "Descartar cambios sin guardar",
                                        "Discard unsaved changes",
                                    ))
                                    .clicked()
                                {
                                    do_discard = true;
                                }
                                if ui
                                    .add(
                                        egui::Button::new(
                                            Theme::semibold(
                                                woffices_ui::tr("Guardar copia…", "Save copy…"),
                                                11.5,
                                            )
                                            .color(egui::Color32::WHITE),
                                        )
                                        .fill(Theme::accent_fill())
                                        .rounding(
                                            egui::Rounding::same(woffices_ui::theme::RADIUS_PILL),
                                        ),
                                    )
                                    .clicked()
                                {
                                    do_save = true;
                                }
                            }
                        });
                    });
            });

        if do_undo {
            self.undo_edit();
        }
        if do_redo {
            self.redo_edit();
        }
        if do_discard {
            self.edit_draft.clear();
            self.selected_edit_id = None;
            self.selected_edit_ids.clear();
            self.snap_guides.clear();
            self.edit_marquee = None;
            self.overlay_drag = None;
            self.active_text_box = None;
            self.edit_image_textures.clear();
            self.reset_edit_preview_state();
            if let Some(path) = self.current_path.as_ref() {
                self.edit_drafts.remove(path);
            }
            self.show_toast(woffices_ui::tr(
                "Cambios descartados.",
                "Changes discarded.",
            ));
        }
        if do_save {
            self.save_edit_copy();
        }
    }
}
