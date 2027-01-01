//! Vistas principales (lector, biblioteca, búsqueda, ajustes y onboarding).

use super::library_helpers::{save_saved_searches, save_search_history};
use super::*;

impl WofficesApp {
    pub(super) fn update_reader(&mut self, ctx: &egui::Context) {
        if self.presentation_mode {
            self.update_presentation(ctx);
            return;
        }
        // Detectar movimiento/rueda/ratón para retractar la pasada nítida.
        let scroll_moved = (self.scroll_offset - self.prev_scroll_offset).length() > 0.5;
        let pointer_active = ctx.input(|input| {
            input.pointer.any_down()
                || input.smooth_scroll_delta != Vec2::ZERO
                || input.raw_scroll_delta != Vec2::ZERO
        });
        if scroll_moved || pointer_active {
            self.mark_interacted();
        }
        self.prev_scroll_offset = self.scroll_offset;

        let page_input_focused =
            ctx.memory(|memory| memory.focused() == Some(egui::Id::new(PAGE_INPUT_ID)));
        if !page_input_focused && self.total_pages > 0 {
            self.page_input = (self.current_page + 1).to_string();
        }

        if self.book_mode {
            self.handle_book_shortcuts(ctx);
        } else {
            self.handle_shortcuts(ctx);
        }
        self.sync_find(ctx);
        self.drain_preview_events();
        self.drain_live_font_events(ctx);
        self.pump_preview_sync(ctx);

        let has_document = self.total_pages > 0;
        self.tick_reading_stats(ctx, has_document);
        let doc_name = self
            .current_path
            .as_ref()
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .map(str::to_string);
        let active_catalog_doc = self.current_path.as_ref().and_then(|path| {
            let path_str = path.display().to_string();
            self.all_documents
                .iter()
                .find(|doc| doc.path.eq_ignore_ascii_case(&path_str))
        });
        let doc_meta = active_catalog_doc
            .map(|doc| ReaderDocMeta {
                title: doc.title.as_str(),
                author: doc.author.as_deref(),
                thumbnail: self.thumbnail_ids.get(&doc.id).copied(),
            })
            .or_else(|| {
                doc_name.as_deref().map(|title| ReaderDocMeta {
                    title,
                    author: None,
                    thumbnail: None,
                })
            });

        if !self.fullscreen {
            let toolbar_state = woffices_ui::ToolbarState {
                has_document,
                has_tabs: !self.tabs.is_empty(),
                doc_meta,
                current_page: self.current_page,
                total_pages: self.total_pages,
                current_theme: self.page_theme,
                preserve_images: self.preserve_images_for_theme(self.page_theme),
                sidebar_open: self.sidebar_open,
                find_open: self.find.open,
                fullscreen: self.fullscreen,
                presentation_mode: self.presentation_mode,
                split_open: self.split.active,
                edit_mode: self.edit_mode,
                can_go_back: self.jump_history.can_go_back(),
                can_go_forward: self.jump_history.can_go_forward(),
                page_bookmarked: self.current_page_is_bookmarked(),
                view_rotation_deg: u16::from(self.view_rotation_steps) * 90,
            };
            let action = egui::TopBottomPanel::top("top_toolbar")
                .frame(
                    egui::Frame::none()
                        .fill(Theme::bg_surface())
                        .inner_margin(egui::Margin::symmetric(14.0, 8.0)),
                )
                .show(ctx, |ui| {
                    woffices_ui::bottom_rule(ui, egui::vec2(14.0, 8.0));
                    render_toolbar(ui, toolbar_state)
                })
                .inner;

            if let Some(action) = action {
                self.handle_toolbar_action(ctx, action);
            }
        }

        if has_document && self.sidebar_open {
            // Panel lateral plano continuo (Opción B): borde izquierdo de 1 px
            // pegado al lector y margen derecho estrecho para que el scroll abrace
            // el borde de la ventana sin pisar los números de página.
            egui::SidePanel::right("reader_outline")
                .resizable(false)
                .show_separator_line(false)
                .exact_width(272.0)
                .frame(egui::Frame::none().fill(Theme::bg_canvas()))
                .show(ctx, |ui| {
                    let full = ui.max_rect();
                    egui::Frame::none()
                        .inner_margin(egui::Margin {
                            left: 12.0,
                            right: 4.0,
                            top: 10.0,
                            bottom: 10.0,
                        })
                        .show(ui, |ui| {
                            ui.set_min_size(ui.available_size());
                            self.outline_state.enable_page_actions = self.total_pages > 0;
                            self.outline_state.edited_pages.clear();
                            for op in self.edit_draft.operations() {
                                if let Some(page) = edit_op_page(op) {
                                    self.outline_state.edited_pages.insert(page);
                                }
                            }
                            self.outline_state.annotations_loading =
                                self.document_annotations_loading;
                            match render_outline_panel(
                                ui,
                                &mut self.outline_state,
                                &self.outline,
                                &self.document_annotations,
                                &self.bookmarks,
                                self.total_pages,
                                self.current_page,
                                &self.page_views,
                                &self.outline_thumbnails,
                            ) {
                                Some(OutlineAction::SelectPage(selected)) => {
                                    self.goto_page_recorded(selected);
                                }
                                Some(OutlineAction::Close) => self.sidebar_open = false,
                                Some(OutlineAction::OpenAnnotation { page, annot_index }) => {
                                    self.goto_page_recorded(page);
                                    if let Some(annot) = self
                                        .document_annotations
                                        .iter()
                                        .find(|a| a.page == page && a.annot_index == annot_index)
                                        .cloned()
                                        && annot.kind == AnnotationKind::Note
                                    {
                                        self.open_note_draft = annot.contents.clone();
                                        self.open_note_popup = Some((page, annot));
                                    }
                                }
                                Some(OutlineAction::JumpBookmark { page, scroll_y }) => {
                                    if page < self.total_pages {
                                        self.record_jump_origin();
                                        self.jump_to_point(crate::tabs::JumpPoint {
                                            page,
                                            scroll_y,
                                        });
                                    }
                                }
                                Some(OutlineAction::CopyPageLink { page }) => {
                                    self.copy_page_link(ctx, page);
                                }
                                Some(OutlineAction::AddBookmark) => {
                                    self.add_bookmark_on_current_page();
                                }
                                Some(OutlineAction::RenameBookmark { id, label }) => {
                                    self.rename_bookmark(&id, &label);
                                }
                                Some(OutlineAction::DeleteBookmark { id }) => {
                                    self.delete_bookmark_by_id(&id);
                                }
                                Some(OutlineAction::ExportAnnotationsMarkdown) => {
                                    self.export_annotations_dialog(false);
                                }
                                Some(OutlineAction::ExportAnnotationsJson) => {
                                    self.export_annotations_dialog(true);
                                }
                                Some(OutlineAction::DeleteAnnotation { page, annot_index }) => {
                                    let label = if woffices_ui::is_english() {
                                        format!("Delete annotation on page {}", page + 1)
                                    } else {
                                        format!("Eliminar anotación de la página {}", page + 1)
                                    };
                                    self.prompt_annotation_operation(
                                        woffices_pdf_edit::AnnotationOperation::Delete {
                                            page,
                                            annot_index,
                                        },
                                        label,
                                    );
                                }
                                Some(OutlineAction::RotatePage {
                                    page,
                                    delta_degrees,
                                }) => self.prompt_page_operation(
                                    woffices_pdf_edit::PageOperation::Rotate {
                                        page,
                                        delta_degrees,
                                    },
                                    if woffices_ui::is_english() {
                                        format!("Rotate page {} by {delta_degrees}°", page + 1)
                                    } else {
                                        format!("Rotar página {} {delta_degrees}°", page + 1)
                                    },
                                ),
                                Some(OutlineAction::MovePage { from, to }) => {
                                    if from != to
                                        && from < self.total_pages
                                        && to < self.total_pages
                                    {
                                        let mut order: Vec<usize> = (0..self.total_pages).collect();
                                        order.swap(from, to);
                                        self.prompt_page_operation(
                                            woffices_pdf_edit::PageOperation::Reorder { order },
                                            if woffices_ui::is_english() {
                                                format!(
                                                    "Move page {} to position {}",
                                                    from + 1,
                                                    to + 1
                                                )
                                            } else {
                                                format!(
                                                    "Mover página {} a la posición {}",
                                                    from + 1,
                                                    to + 1
                                                )
                                            },
                                        );
                                    }
                                }
                                Some(OutlineAction::InsertBlankAfter(page)) => {
                                    let size = self
                                        .page_sizes
                                        .get(page)
                                        .copied()
                                        .unwrap_or(egui::vec2(612.0, 792.0));
                                    self.prompt_page_operation(
                                        woffices_pdf_edit::PageOperation::InsertBlank {
                                            after_page: Some(page),
                                            width: size.x.max(72.0),
                                            height: size.y.max(72.0),
                                        },
                                        if woffices_ui::is_english() {
                                            format!("Insert blank page after page {}", page + 1)
                                        } else {
                                            format!(
                                                "Insertar página en blanco tras la página {}",
                                                page + 1
                                            )
                                        },
                                    );
                                }
                                Some(OutlineAction::DeletePage(page)) => self
                                    .prompt_page_operation(
                                        woffices_pdf_edit::PageOperation::Delete { page },
                                        if woffices_ui::is_english() {
                                            format!("Delete page {}", page + 1)
                                        } else {
                                            format!("Eliminar página {}", page + 1)
                                        },
                                    ),
                                None => {}
                            }
                        });
                    ui.painter().vline(
                        full.left() + 0.5,
                        full.y_range(),
                        egui::Stroke::new(1.0_f32, Theme::border_subtle()),
                    );
                });
        }
        self.request_outline_thumbnails(ctx);

        // HiDPI: si cambia la escala (otro monitor o ajuste de Windows), se
        // vuelve a renderizar a resolución nativa para evitar texto borroso.
        let ppp = ctx.pixels_per_point();
        if (ppp - self.pixels_per_point).abs() > 0.01 {
            self.pixels_per_point = ppp;
            if self.total_pages > 0 {
                self.invalidate_render_cache();
            }
        }

        if let Some(deadline) = self.zoom_settle_deadline {
            let now = Instant::now();
            if now >= deadline {
                self.zoom_settle_deadline = None;
                self.invalidate_render_cache();
            } else {
                ctx.request_repaint_after(deadline.saturating_duration_since(now));
            }
        }

        self.ensure_row_layout();
        let scroll_to = if self.book_mode {
            None
        } else {
            self.desired_scroll_offset.take()
        };
        if scroll_to.is_some() {
            self.scroll_spring.stop();
        }
        if self.total_pages > 0 && !self.book_mode {
            self.capture_canvas_wheel(ctx, scroll_to.is_some());
        }
        let animated = if self.book_mode {
            None
        } else {
            self.step_wheel_scroll(ctx)
        };
        let target_scroll = scroll_to.or(animated);
        if !self.book_mode {
            // El rango visible se pide con el destino del desplazamiento: así las
            // páginas del salto o del tramo de rueda ya están en marcha al llegar.
            self.request_visible_pages(target_scroll);
            self.pump_text_requests();
            self.render_edit_mode_bar(ctx);
            self.sync_detected_text_blocks();
            self.ensure_live_pdf_fonts_for_visible_pages(ctx);
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(Theme::bg_reader()))
            .show(ctx, |ui| {
                let full_rect = ui.max_rect();
                if self.book_mode && self.total_pages > 0 {
                    self.canvas_rect = full_rect;
                    self.viewport_width = full_rect.width();
                    self.viewport_height = full_rect.height();
                    let spread_count = woffices_ui::book_spread_count(
                        self.total_pages,
                        self.book_standalone_cover,
                    );
                    let spread_idx = woffices_ui::book_page_spread(
                        self.current_page,
                        self.total_pages,
                        self.book_standalone_cover,
                    );
                    let spread = woffices_ui::book_spread_pages(
                        spread_idx,
                        self.total_pages,
                        self.book_standalone_cover,
                    );
                    let left_size = spread.left.and_then(|p| self.page_sizes.get(p).copied());
                    let right_size = spread.right.and_then(|p| self.page_sizes.get(p).copied());
                    let (ll, rl) = woffices_ui::book_edge_counts(spread_idx, spread_count);
                    let fit_zoom = woffices_ui::book_fit_zoom_for_mode(
                        full_rect.size(),
                        left_size,
                        right_size,
                        woffices_ui::book_edge_padding(ll.max(rl)),
                        self.book_fit,
                        self.book_zoom_mult,
                    );
                    self.request_book_spread(fit_zoom);

                    let turn_state = self.book_turn.and_then(|anim| {
                        let elapsed = anim.started_at.elapsed().as_secs_f32() * 1000.0;
                        let dur = woffices_ui::BOOK_TURN_DURATION_MS as f32;
                        if elapsed >= dur || Theme::reduce_motion() {
                            self.book_turn = None;
                            None
                        } else {
                            ctx.request_repaint_after(Duration::from_millis(16));
                            Some(woffices_ui::BookTurnState {
                                direction: anim.direction,
                                progress: (elapsed / dur).clamp(0.0, 1.0),
                            })
                        }
                    });
                    let output = woffices_ui::render_book(
                        ui,
                        woffices_ui::BookViewState {
                            left_size,
                            right_size,
                            left_view: spread.left.and_then(|p| self.page_views.get(&p)),
                            right_view: spread.right.and_then(|p| self.page_views.get(&p)),
                            spread: spread_idx,
                            spread_count,
                            page_theme: self.page_theme,
                            fit: self.book_fit,
                            zoom_multiplier: self.book_zoom_mult,
                            scroll_y: self.book_scroll_y,
                            interactive: !self.reader_modal_open(),
                            turn: turn_state,
                        },
                    );
                    self.book_scroll_y = output.scroll_y;
                    self.book_max_scroll_y = output.max_scroll_y;
                    match output.action {
                        Some(woffices_ui::BookAction::PrevSpread) => {
                            self.step_book_spread(-1);
                            ctx.request_repaint();
                        }
                        Some(woffices_ui::BookAction::NextSpread) => {
                            self.step_book_spread(1);
                            ctx.request_repaint();
                        }
                        None => {}
                    }
                } else if self.split.active && self.total_pages > 0 {
                    let (left_rect, divider_rect, right_rect) =
                        Self::split_pane_rects(full_rect, self.split.split_ratio);
                    if ui.input(|i| i.pointer.any_pressed())
                        && let Some(pos) = ui.input(|i| i.pointer.interact_pos())
                        && left_rect.contains(pos)
                        && !ctx
                            .layer_id_at(pos)
                            .is_some_and(|layer| layer.order != egui::Order::Background)
                    {
                        self.split.focus = split::SplitFocus::Left;
                    }
                    let mut left_ui = ui.new_child(egui::UiBuilder::new().max_rect(left_rect));
                    let left_title = self
                        .current_path
                        .as_ref()
                        .and_then(|path| {
                            let path_str = path.display().to_string();
                            self.all_documents
                                .iter()
                                .find(|doc| doc.path.eq_ignore_ascii_case(&path_str))
                                .map(|doc| woffices_ui::clean_display_title(&doc.title).to_owned())
                        })
                        .or_else(|| {
                            doc_name
                                .as_deref()
                                .map(|name| woffices_ui::clean_display_title(name).to_owned())
                        })
                        .unwrap_or_else(|| "PDF".to_owned());
                    let left_action = woffices_ui::render_split_left_header(
                        &mut left_ui,
                        woffices_ui::SplitLeftHeaderState {
                            title: &left_title,
                            current_page: self.current_page,
                            total_pages: self.total_pages,
                            zoom: self.zoom,
                            focused: self.split.focus == split::SplitFocus::Left,
                        },
                    );
                    if let Some(la) = left_action {
                        self.handle_toolbar_action(
                            ctx,
                            match la {
                                woffices_ui::SplitLeftAction::PrevPage => {
                                    woffices_ui::ToolbarAction::PrevPage
                                }
                                woffices_ui::SplitLeftAction::NextPage => {
                                    woffices_ui::ToolbarAction::NextPage
                                }
                                woffices_ui::SplitLeftAction::ZoomIn => {
                                    woffices_ui::ToolbarAction::ZoomIn
                                }
                                woffices_ui::SplitLeftAction::ZoomOut => {
                                    woffices_ui::ToolbarAction::ZoomOut
                                }
                                woffices_ui::SplitLeftAction::ResetZoom => {
                                    woffices_ui::ToolbarAction::ResetZoom
                                }
                                woffices_ui::SplitLeftAction::FitWidth => {
                                    woffices_ui::ToolbarAction::FitWidth
                                }
                            },
                        );
                    }
                    let left_body = egui::Rect::from_min_max(
                        egui::pos2(
                            left_rect.left(),
                            left_rect.top() + woffices_ui::SPLIT_HEADER_HEIGHT,
                        ),
                        left_rect.max,
                    );
                    let mut left_canvas_ui =
                        left_ui.new_child(egui::UiBuilder::new().max_rect(left_body));
                    self.render_left_reader_canvas(ctx, &mut left_canvas_ui, target_scroll);
                    let mut div_ui = ui.new_child(egui::UiBuilder::new().max_rect(divider_rect));
                    self.draw_split_divider(&mut div_ui, divider_rect, full_rect);
                    let mut right_ui = ui.new_child(egui::UiBuilder::new().max_rect(right_rect));
                    self.render_split_right_pane(&mut right_ui);
                } else {
                    self.render_left_reader_canvas(ctx, ui, target_scroll);
                }
            });

        if self.split.active {
            self.apply_split_sync_scroll();
        }

        if self.find.open {
            match render_find_bar(ctx, self.canvas_rect, &mut self.find) {
                Some(FindAction::Close) => self.find.close(),
                Some(FindAction::Next) => self.step_find(1),
                Some(FindAction::Previous) => self.step_find(-1),
                None => {}
            }
        }

        if !self.split.active && !self.overlays.any_open() {
            let hud_opacity = self.reader_hud_opacity(ctx, has_document);
            if let Some(hud_action) = render_reader_hud(
                ctx,
                woffices_ui::ReaderHudState {
                    canvas_rect: self.canvas_rect,
                    has_document,
                    is_loading: self.is_loading,
                    error_message: self.init_error.as_deref().or(self.error_message.as_deref()),
                    current_page: self.current_page,
                    total_pages: self.total_pages,
                    zoom: self.zoom,
                    two_page: self.two_page,
                    book_mode: self.book_mode,
                    book_standalone_cover: self.book_standalone_cover,
                    book_fit_width: self.book_fit == woffices_ui::BookFit::Width,
                    fullscreen: self.fullscreen,
                    hud_opacity,
                },
                &mut self.page_input,
            ) {
                self.handle_toolbar_action(ctx, hud_action);
            }
        }

        if !self.book_mode {
            self.handle_edit_overlay_interactions(ctx);
            self.render_active_text_box_editor(ctx);
            self.render_edit_text_dialog(ctx);
            self.render_sticky_note_dialog(ctx);
            self.render_saved_note_popup(ctx);
            self.render_edit_pending_pill(ctx);
            self.render_overwrite_confirm_dialog(ctx);
            self.render_page_op_dialog(ctx);
            self.render_redaction_fallback_dialog(ctx);
            self.render_context_menu(ctx);
            self.render_text_box_context_menu(ctx);
            self.render_image_context_menu(ctx);
            self.render_image_overlap_confirm(ctx);
            self.render_minimap(ctx);
        }
        self.render_close_tab_confirm(ctx);
        self.poll_print_preparation();
        self.render_print_dialog(ctx);

        // En modo continuo el indicador sigue a la hoja que encabeza el viewport (`O(log N)`).
        if has_document && !self.book_mode && scroll_to.is_none() && self.row_layout.row_count() > 0
        {
            let row = self.row_layout.row_at_y(self.scroll_offset.y + 4.0);
            let visible_page = self.row_pages(row).0;
            if visible_page != self.current_page {
                self.current_page = visible_page;
            }
        }

        if self.default_zoom_pending && has_document {
            self.apply_default_zoom();
        }
    }

    fn render_left_reader_canvas(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        target_scroll: Option<egui::Vec2>,
    ) {
        // Se vuelve a mirar: una acción de esta misma frame (cambiar o
        // cerrar una pestaña) puede haber dejado el documento a cero.
        if self.total_pages > 0 {
            let object_selections = self
                .object_selection
                .as_ref()
                .map(|sel| {
                    let mut map = rustc_hash::FxHashMap::default();
                    map.insert(sel.page, sel.rects());
                    map
                })
                .unwrap_or_default();
            self.sync_edit_image_textures(ctx);
            self.refresh_edit_img_ids_cache();
            self.refresh_live_font_keys_cache();
            let preview_tex_ids: rustc_hash::FxHashMap<usize, egui::TextureId> = self
                .preview_page_ready
                .iter()
                .filter_map(|&page| {
                    self.preview_page_textures
                        .get(&page)
                        .map(|handle| (page, handle.id()))
                })
                .collect();
            let edit_marquee_pdf = self.edit_marquee.and_then(|(mp, p0, p1)| {
                let (_, page_rect) = self.edit_page_rects.iter().find(|(p, _)| *p == mp)?;
                if (p1 - p0).length() <= 4.0 || self.zoom <= 0.0 {
                    return None;
                }
                let sr = egui::Rect::from_two_pos(p0, p1);
                Some((
                    mp,
                    PdfRect::new(
                        (sr.min.x - page_rect.min.x) / self.zoom,
                        (sr.min.y - page_rect.min.y) / self.zoom,
                        sr.width() / self.zoom,
                        sr.height() / self.zoom,
                    ),
                ))
            });
            let empty_texts = rustc_hash::FxHashMap::default();
            let rotated = self.view_rotation_steps != 0;
            let canvas_texts = if rotated {
                &empty_texts
            } else {
                &self.page_texts
            };
            let canvas_find_hits: &[TextHit] = if rotated { &[] } else { &self.find_hits };
            let canvas_selection = if rotated { None } else { self.selection };
            let output: CanvasOutput = render_canvas(
                ui,
                woffices_ui::CanvasDocument {
                    layout: &self.row_layout,
                    page_sizes: &self.page_sizes,
                    zoom: self.zoom,
                    views: &self.page_views,
                    tiles: self.tile_cache.by_page(),
                    zooming: self.zoom_settle_deadline.is_some(),
                    texts: canvas_texts,
                    total_pages: self.total_pages,
                    page_theme: self.page_theme,
                },
                woffices_ui::CanvasInteraction {
                    selection: canvas_selection,
                    object_selections: &object_selections,
                    object_marquee: self.object_marquee,
                    find_hits: canvas_find_hits,
                    find_active: (self.find.open && !canvas_find_hits.is_empty())
                        .then_some(self.find.active),
                    scroll_to_offset: target_scroll,
                    scroll_top: target_scroll.unwrap_or(self.scroll_offset),
                    viewport: egui::vec2(self.viewport_width, self.viewport_height),
                    scroll_velocity: self.scroll_spring.velocity_y(),
                },
                woffices_ui::CanvasEditState {
                    overlays: self.edit_draft.operations(),
                    ids: self.edit_draft.ids(),
                    selected_id: self.selected_edit_id,
                    selected_ids: &self.selected_edit_ids,
                    active_text_box_id: self.active_text_box.as_ref().map(|a| a.id),
                    show_content_borders: self.edit_mode && self.show_content_borders,
                    detected_blocks: &self.cached_text_blocks,
                    hovered_block: self.hovered_block,
                    image_textures: &self.edit_img_ids_cache,
                    preview_textures: &preview_tex_ids,
                    live_font_keys: &self.live_font_keys_cache,
                    snap_guides: &self.snap_guides,
                    edit_marquee: edit_marquee_pdf,
                },
            );
            self.scroll_offset = output.scroll_offset;
            self.viewport_height = output.viewport_height;
            self.viewport_width = output.viewport_width;
            self.edit_page_rects = output.page_rects;
            self.canvas_rect = ui.max_rect();
            if let Some(drag) = output.object_drag {
                self.handle_object_drag(drag);
            } else if self.object_marquee.is_some() {
                // El arrastre terminó fuera del flujo normal.
                self.object_marquee = None;
            }
            if let Some(drag) = output.text_drag {
                self.handle_text_drag(drag);
            }
            if let Some(click) = output.text_click {
                self.handle_text_click(click);
            }
            // No procesar hover ni clic directo sobre el lienzo cuando
            // hay menús, diálogos o áreas flotantes encima.
            let overlays_open = self.context_menu.is_some()
                || self.edit_text.is_some()
                || self.sticky_note_draft.is_some()
                || self.pending_overwrite_confirm
                || self.pending_page_op_dialog.is_some()
                || self.extract_pages_dialog.is_some()
                || self.signature_dialog.open
                || self.pdf_utility_dialog.is_some()
                || self.pending_close_tab.is_some()
                || self.pending_close_app
                || self.pending_redaction_fallback.is_some()
                || self.overlays.any_open();
            let pointer_over_overlay = |pos: egui::Pos2| {
                ctx.layer_id_at(pos)
                    .is_some_and(|layer| layer.order != egui::Order::Background)
            };
            if self.edit_mode
                && matches!(
                    self.edit_tool,
                    EditorTool::Highlight | EditorTool::Underline | EditorTool::StrikeOut
                )
                && !overlays_open
                && self.selection.is_some()
                && (output.text_click.is_some() || ctx.input(|i| i.pointer.primary_released()))
            {
                let kind = match self.edit_tool {
                    EditorTool::Underline => woffices_core::MarkupKind::Underline,
                    EditorTool::StrikeOut => woffices_core::MarkupKind::StrikeOut,
                    _ => woffices_core::MarkupKind::Highlight,
                };
                self.apply_markup_to_selection(kind);
            }

            // Hover sobre notas adhesivas guardadas (`/Annot /Text`) para leer su texto.
            let mut hovered_note = false;
            if !overlays_open
                && let Some(pos) = ctx.pointer_hover_pos()
                && !pointer_over_overlay(pos)
                && let Some((note_page, annot, screen_rect)) = self.annotation_at_screen(pos)
            {
                hovered_note = true;
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                ui.painter().with_clip_rect(self.canvas_rect).rect_stroke(
                    screen_rect.expand(2.0),
                    egui::Rounding::same(woffices_ui::theme::RADIUS_XS),
                    egui::Stroke::new(1.5_f32, Theme::accent()),
                );
                woffices_ui::theme::show_non_interactive_tooltip_ui(
                    ctx,
                    egui::Id::new(("saved_pdf_note_tip", note_page)),
                    280.0,
                    |ui| {
                        ui.label(
                            Theme::semibold(
                                format!(
                                    "{} {}",
                                    woffices_ui::icons::NOTE,
                                    if woffices_ui::is_english() {
                                        format!("Note · p. {}", note_page + 1)
                                    } else {
                                        format!("Nota · p. {}", note_page + 1)
                                    }
                                ),
                                11.0,
                            )
                            .color(Theme::accent_text()),
                        );
                        ui.add_space(2.0);
                        ui.add(egui::Label::new(&annot.contents).wrap());
                        ui.add_space(2.0);
                        ui.label(
                            egui::RichText::new(woffices_ui::tr(
                                "Clic para abrir",
                                "Click to open",
                            ))
                            .size(10.0)
                            .color(Theme::text_muted()),
                        );
                    },
                );
            }

            // Hover visual sutil sobre imágenes, recortado al lienzo y
            // por debajo de la UI flotante (menú contextual, HUD, etc.).
            if !overlays_open
                && !hovered_note
                && let Some(pos) = ctx.pointer_hover_pos()
                && !pointer_over_overlay(pos)
                && let Some((_, _, screen_rect)) = self.image_at_screen(pos)
            {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                let accent = Theme::accent();
                ui.painter().with_clip_rect(self.canvas_rect).rect_stroke(
                    screen_rect,
                    egui::Rounding::same(woffices_ui::theme::RADIUS_XS),
                    egui::Stroke::new(
                        1.5_f32,
                        egui::Color32::from_rgba_unmultiplied(
                            accent.r(),
                            accent.g(),
                            accent.b(),
                            180,
                        ),
                    ),
                );
            }

            let primary_clicked = ctx.input(|i| i.pointer.primary_clicked());
            if primary_clicked
                && !overlays_open
                && output.object_drag.is_none()
                && output.text_drag.is_none()
                && output.text_click.is_none()
                && output.context_menu.is_none()
                && let Some(pos) = ctx.input(|i| i.pointer.interact_pos())
                && self.canvas_rect.contains(pos)
                && !pointer_over_overlay(pos)
            {
                if let Some((page, annot, _)) = self.annotation_at_screen(pos) {
                    self.open_note_draft = annot.contents.clone();
                    self.open_note_popup = Some((page, annot));
                } else if let Some((page, img_obj, _)) = self.image_at_screen(pos) {
                    self.selection = None;
                    self.object_selection = Some(ObjectSelectionState {
                        page,
                        objects: vec![img_obj],
                    });
                    self.show_toast(woffices_ui::tr(
                        "Imagen seleccionada · clic derecho para extraer o cubrir",
                        "Image selected · right-click to extract or cover",
                    ));
                } else if self.object_selection.is_some()
                    && self
                        .edit_page_rects
                        .iter()
                        .any(|(_, rect)| rect.contains(pos))
                {
                    self.object_selection = None;
                }
            }
            if let Some(pos) = output.context_menu {
                if self.edit_mode
                    && let Some((id, op)) = self.hit_test_edit_overlay(pos)
                {
                    match op {
                        EditOperation::TextBox(_) => {
                            self.selected_edit_id = Some(id);
                            self.text_box_context_menu = Some((id, pos));
                            self.image_context_menu = None;
                            self.context_menu = None;
                        }
                        EditOperation::InsertImage { .. }
                        | EditOperation::TransformImage { .. } => {
                            self.selected_edit_id = Some(id);
                            self.image_context_menu = Some((id, pos));
                            self.text_box_context_menu = None;
                            self.context_menu = None;
                        }
                        _ => {
                            self.text_box_context_menu = None;
                            self.image_context_menu = None;
                            self.context_menu = Some(pos);
                        }
                    }
                } else {
                    self.text_box_context_menu = None;
                    self.image_context_menu = None;
                    self.context_menu = Some(pos);
                }
            }
            // Con el puntero en el borde, el documento se desplaza solo
            // mientras se arrastra: así se selecciona más texto sin
            // soltar el botón.
            if let Some(speed) = output.auto_scroll {
                let dt = ctx.input(|input| input.stable_dt).clamp(0.001, 0.05);
                let total = self.total_content_height(self.zoom);
                let max_offset = (total - self.viewport_height).max(0.0);
                let next = (self.scroll_offset.y + speed * dt).clamp(0.0, max_offset);
                if (next - self.scroll_offset.y).abs() > 0.01 {
                    self.desired_scroll_offset = Some(egui::vec2(self.scroll_offset.x, next));
                    ctx.request_repaint();
                }
            }
        } else if self.is_loading {
            // Evita mostrar la pantalla vacía mientras PDFium abre el archivo.
            let filename = self
                .current_path
                .as_deref()
                .and_then(|path| path.file_name())
                .and_then(|name| name.to_str())
                .unwrap_or("");
            render_reader_loading(ui, filename);
        } else if let Some(error) = self.error_message.as_deref() {
            if render_reader_error(ui, error) {
                self.leave_screen();
            }
        } else {
            self.leave_screen();
        }
    }

    fn update_presentation(&mut self, ctx: &egui::Context) {
        let ppp = ctx.pixels_per_point();
        if (ppp - self.pixels_per_point).abs() > 0.01 {
            self.pixels_per_point = ppp;
            if self.total_pages > 0 {
                self.invalidate_render_cache();
            }
        }

        let has_document = self.total_pages > 0;
        self.tick_reading_stats(ctx, has_document);
        if !has_document {
            self.exit_presentation(ctx);
            return;
        }

        let screen_rect = ctx.screen_rect();
        let initial_size = self
            .page_sizes
            .get(self.current_page)
            .copied()
            .unwrap_or(Vec2::ZERO);
        let (_, _, max_scroll_y) = woffices_ui::presentation_page_rect(
            screen_rect,
            initial_size,
            self.presentation_fit,
            self.presentation_scroll_y,
        );
        self.handle_presentation_shortcuts(ctx, max_scroll_y);

        let page_size = self
            .page_sizes
            .get(self.current_page)
            .copied()
            .unwrap_or(Vec2::ZERO);
        let fit_zoom = woffices_ui::presentation_fit_zoom(
            screen_rect.size(),
            page_size,
            self.presentation_fit,
        );
        self.request_presentation_page(fit_zoom);

        let current_complete = self
            .page_views
            .get(&self.current_page)
            .is_some_and(|v| v.complete);
        let fallback_complete = self
            .presentation_last_page
            .and_then(|p| self.page_views.get(&p))
            .is_some_and(|v| v.complete);
        let (display_page, next_last) = super::reader_render::resolve_presentation_slide_index(
            self.current_page,
            current_complete,
            self.presentation_last_page,
            fallback_complete,
        );
        self.presentation_last_page = next_last;
        let display_size = self
            .page_sizes
            .get(display_page)
            .copied()
            .unwrap_or(page_size);
        let display_scroll_y = if display_page == self.current_page {
            self.presentation_scroll_y
        } else {
            0.0
        };

        let interactive = !self.overlays.any_open();
        let output = egui::CentralPanel::default()
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                woffices_ui::render_presentation(
                    ui,
                    woffices_ui::PresentationState {
                        page_size: display_size,
                        view: self.page_views.get(&display_page),
                        fit: self.presentation_fit,
                        scroll_y: display_scroll_y,
                        page_theme: self.page_theme,
                        interactive,
                    },
                )
            })
            .inner;
        self.canvas_rect = screen_rect;
        if display_page == self.current_page {
            self.presentation_scroll_y = output.scroll_y;
        }
        match output.action {
            Some(woffices_ui::PresentationAction::NextPage) => {
                self.step_presentation_page(1);
                ctx.request_repaint();
            }
            Some(woffices_ui::PresentationAction::PrevPage) => {
                self.step_presentation_page(-1);
                ctx.request_repaint();
            }
            None => {}
        }
    }

    pub(super) fn update_library(&mut self, ctx: &egui::Context) {
        self.handle_library_shortcuts(ctx);
        self.probe_unresolved();

        let prev_mode = self.library_view.mode;
        if self.document_filter() != self.active_filter
            || self.library_view.reading_list != self.active_reading_list
        {
            self.library_view.reset_scroll = true;
            self.refresh_visible();
        }

        self.request_missing_thumbnails(true);

        let continue_title = self.tabs.active().map(|tab| {
            let path_str = tab.path.display().to_string();
            self.all_documents
                .iter()
                .find(|doc| doc.path.eq_ignore_ascii_case(&path_str))
                .map(|doc| woffices_ui::clean_display_title(&doc.title).to_owned())
                .unwrap_or_else(|| woffices_ui::clean_display_title(&tab.title()).to_owned())
        });
        let has_tabs = !self.tabs.is_empty();
        // La pestaña fija `Woffices` ahora es siempre visible fuera de Onboarding,
        // así que la barra lateral no debe repetir el logo.
        self.library_view.show_brand = false;
        let continue_reading = if has_tabs {
            None
        } else {
            continue_title.as_deref()
        };

        let library_action = render_library_indexed(
            ctx,
            &mut self.library_view,
            woffices_ui::DocSlice::indexed(&self.all_documents, &self.visible_indices),
            &self.counts,
            self.worker == Worker::Importing,
            &self.thumbnail_ids,
            continue_reading,
        );
        if self.library_view.mode != prev_mode {
            self.library_view.reset_scroll = true;
        }
        match library_action {
            Some(LibraryAction::Open(id)) => self.open_document_by_id(&id),
            Some(LibraryAction::QuickLook(id)) => self.open_quick_look(&id),
            Some(LibraryAction::Import) => self.import_folder(),
            Some(LibraryAction::ToggleFavorite(id)) => self.toggle_favorite(&id),
            Some(LibraryAction::ToggleRead(id)) => self.toggle_read(&id, false),
            Some(LibraryAction::Reveal(id)) => self.reveal_document(&id),
            Some(LibraryAction::RevealFolder(path)) => self.reveal_folder(&path),
            Some(LibraryAction::OpenExternal(id)) => self.open_external_document(&id),
            Some(LibraryAction::Print(id)) => self.open_print_dialog_for_document(&id),
            Some(LibraryAction::Retry(id)) => self.retry_document(&id),
            Some(LibraryAction::RelocateMissing(id)) => self.relocate_missing_document(&id),
            Some(LibraryAction::RemoveMissing(id)) => self.remove_missing_documents(&[id]),
            Some(LibraryAction::ClearMissing) => {
                let ids: Vec<String> = self
                    .records
                    .iter()
                    .filter(|record| record.status == DocumentStatus::Missing)
                    .map(|record| record.id.clone())
                    .collect();
                if !ids.is_empty() {
                    self.pending_clear_missing = Some(ids);
                }
            }
            Some(LibraryAction::UpdateMetadata { id, title, author }) => {
                self.update_document_metadata(&id, &title, author);
            }
            Some(LibraryAction::SetTags(id, tags)) => self.set_tags(&id, tags),
            Some(LibraryAction::CreateTag(tag)) => self.create_tag(&tag),
            Some(LibraryAction::RenameTag { old, new }) => self.rename_tag(&old, &new),
            Some(LibraryAction::DeleteTag(tag)) => self.delete_tag(&tag),
            Some(LibraryAction::BulkSetFavorite { ids, favorite }) => {
                self.bulk_set_favorite(&ids, favorite);
            }
            Some(LibraryAction::BulkSetRead { ids, read }) => self.bulk_set_read(&ids, read),
            Some(LibraryAction::BulkAddTag { ids, tag }) => self.bulk_add_tag(&ids, &tag),
            Some(LibraryAction::BulkRemoveTag { ids, tag }) => self.bulk_remove_tag(&ids, &tag),
            Some(LibraryAction::CreateReadingList(name)) => self.create_reading_list(&name),
            Some(LibraryAction::RenameReadingList { id, name }) => {
                self.rename_reading_list(&id, &name);
            }
            Some(LibraryAction::DeleteReadingList(id)) => self.delete_reading_list(&id),
            Some(LibraryAction::AddToReadingList { list_id, ids }) => {
                self.update_reading_list_membership(&list_id, &ids, true);
            }
            Some(LibraryAction::RemoveFromReadingList { list_id, ids }) => {
                self.update_reading_list_membership(&list_id, &ids, false);
            }
            Some(LibraryAction::MoveInReadingList {
                list_id,
                doc_id,
                delta,
            }) => {
                self.move_in_reading_list(&list_id, &doc_id, delta);
            }
            Some(LibraryAction::ContinueReadingList(id)) => self.continue_reading_list(&id),
            Some(LibraryAction::OpenReadingListInTabs(id)) => self.open_reading_list_in_tabs(&id),
            Some(LibraryAction::MergeReadingListPdf(id)) => self.merge_reading_list_pdf(&id),
            Some(LibraryAction::OpenDuplicates) => self.open_duplicates_dialog(),
            Some(LibraryAction::ExportTextMarkdown(id)) => {
                self.export_document_text_dialog(Some(&id), "documento", false);
            }
            Some(LibraryAction::ExportTextJson(id)) => {
                self.export_document_text_dialog(Some(&id), "documento", true);
            }
            Some(LibraryAction::RunOcr(id)) => self.enqueue_ocr_doc(&id, false),
            Some(LibraryAction::RunOcrBatch(ids)) => self.enqueue_ocr_batch(&ids),
            Some(LibraryAction::PauseOcr(id)) => self.pause_ocr_doc(&id),
            Some(LibraryAction::ResumeOcr(id)) => self.resume_ocr_doc(&id),
            Some(LibraryAction::CancelOcr(id)) => self.cancel_ocr_doc(&id),
            Some(LibraryAction::OpenOcrSettings) => {
                self.open_settings_at(SettingsSection::Index);
            }
            Some(LibraryAction::ExportSearchableOcrPdf(id)) => {
                self.export_searchable_ocr_pdf(&id);
            }
            Some(LibraryAction::SetUiTheme(pref)) => {
                self.set_ui_theme(ctx, ui_theme_from_preference(pref));
            }
            Some(LibraryAction::DeepSearch(query)) => self.open_deep_search(&query),
            Some(LibraryAction::RemoveSavedSearch(query)) => self.remove_saved_search(&query),
            Some(LibraryAction::ToggleIngestPaused) => {
                self.set_ingest_paused(!self.config.ingest.paused);
            }
            Some(LibraryAction::OpenPalette) => {
                self.overlays.open_palette();
                ctx.memory_mut(|memory| memory.request_focus(egui::Id::new(PALETTE_INPUT_ID)));
            }
            Some(LibraryAction::ShowShortcuts) => self.overlays.show_shortcuts = true,
            Some(LibraryAction::OpenSettings) => self.open_settings(),
            Some(LibraryAction::ContinueReading) => self.continue_reading(),
            None => {}
        }
        self.render_clear_missing_confirm(ctx);
        self.render_print_dialog(ctx);
        self.tick_quick_look(ctx);

        self.render_library_notice(ctx);
    }

    pub(super) fn update_search(&mut self, ctx: &egui::Context) {
        if self.focus_search {
            ctx.memory_mut(|memory| memory.request_focus(egui::Id::new(SEARCH_INPUT_ID)));
            self.focus_search = false;
        }
        self.refresh_search();
        self.request_missing_thumbnails(false);

        let suggestions: Vec<&LibraryDocument> = self
            .search_suggestions
            .iter()
            .filter_map(|&idx| self.all_documents.get(idx))
            .collect();

        if let Some(action) = render_search(
            ctx,
            &mut self.search_view,
            &self.search_results,
            self.counts.all,
            &self.thumbnail_ids,
            &suggestions,
        ) {
            // Las capas abiertas tienen prioridad: «Enter» no abre un documento
            // detrás de la paleta.
            if self.overlays.any_open() {
                return;
            }
            match action {
                SearchAction::Open(id) => {
                    self.remember_search_query();
                    self.open_document_by_id(&id);
                }
                SearchAction::OpenAtPage(id, page) => {
                    self.remember_search_query();
                    self.open_document_by_id(&id);
                    self.goto_page(page as usize);
                }
                SearchAction::ToggleFavorite(id) => self.toggle_favorite(&id),
                SearchAction::Reveal(id) => self.reveal_document(&id),
                SearchAction::ClearHistory => {
                    self.search_view.history.clear();
                    save_search_history(&self.data_dir, &self.search_view.history);
                }
                SearchAction::SaveSearch(query) => self.save_search_query(&query),
                SearchAction::RemoveSavedSearch(query) => self.remove_saved_search(&query),
                SearchAction::Back => self.screen = Screen::Library,
            }
        }

        self.render_library_notice(ctx);
    }

    pub(super) fn remember_search_query(&mut self) {
        let query = self.search_view.query.trim().to_owned();
        if query.is_empty() {
            return;
        }
        record_search_history(&mut self.search_view.history, &query);
        save_search_history(&self.data_dir, &self.search_view.history);
    }

    fn save_search_query(&mut self, query: &str) {
        record_search_history(&mut self.search_view.saved, query);
        self.library_view
            .saved_searches
            .clone_from(&self.search_view.saved);
        save_saved_searches(&self.data_dir, &self.search_view.saved);
    }

    fn remove_saved_search(&mut self, query: &str) {
        let trimmed = query.trim();
        self.search_view
            .saved
            .retain(|item| !item.eq_ignore_ascii_case(trimmed));
        self.library_view
            .saved_searches
            .clone_from(&self.search_view.saved);
        save_saved_searches(&self.data_dir, &self.search_view.saved);
    }

    fn export_catalog_backup(&mut self) {
        let Some(catalog) = self.catalog.as_ref().map(Arc::clone) else {
            self.settings.backup_status =
                Some((false, "El catálogo no está disponible.".to_owned()));
            return;
        };
        let now = crate::clock::now_rfc3339();
        let default_name = backup_default_filename(&now);
        let Some(target) = rfd::FileDialog::new()
            .set_title("Exportar respaldo del catálogo")
            .set_file_name(&default_name)
            .add_filter("JSON", &["json"])
            .save_file()
        else {
            return;
        };
        let target = if target.extension().is_none() {
            target.with_extension("json")
        } else {
            target
        };

        let backup = match catalog.export_backup(self.search_view.saved.clone(), now) {
            Ok(backup) => backup,
            Err(error) => {
                self.settings.backup_status = Some((false, error.to_string()));
                return;
            }
        };
        let json = match encode_backup_json(&backup) {
            Ok(json) => json,
            Err(error) => {
                self.settings.backup_status = Some((false, error.to_string()));
                return;
            }
        };
        let tmp = target.with_extension("json.tmp");
        let write_result = std::fs::write(&tmp, json).and_then(|()| std::fs::rename(&tmp, &target));
        match write_result {
            Ok(()) => {
                self.settings.notice = None;
                let file_name = target
                    .file_name()
                    .and_then(std::ffi::OsStr::to_str)
                    .unwrap_or("respaldo.json");
                let msg = format!(
                    "Respaldo exportado ({} documentos): {file_name}",
                    backup.documents.len()
                );
                self.settings.backup_status = Some((true, msg.clone()));
                self.show_toast(msg);
            }
            Err(error) => {
                let _ = std::fs::remove_file(&tmp);
                self.settings.backup_status =
                    Some((false, format!("No se pudo guardar el respaldo: {error}")));
            }
        }
    }

    fn import_catalog_backup(&mut self) {
        let Some(catalog) = self.catalog.as_ref().map(Arc::clone) else {
            self.settings.backup_status =
                Some((false, "El catálogo no está disponible.".to_owned()));
            return;
        };
        let Some(source) = rfd::FileDialog::new()
            .set_title("Importar respaldo del catálogo")
            .add_filter("JSON", &["json"])
            .pick_file()
        else {
            return;
        };
        let raw = match std::fs::read_to_string(&source) {
            Ok(raw) => raw,
            Err(error) => {
                self.settings.backup_status =
                    Some((false, format!("No se pudo leer el respaldo: {error}")));
                return;
            }
        };
        let backup = match decode_backup_json(&raw) {
            Ok(backup) => backup,
            Err(error) => {
                self.settings.backup_status = Some((false, error.to_string()));
                return;
            }
        };
        let now = crate::clock::now_rfc3339();
        let report = match catalog.import_backup(&backup, &now) {
            Ok(report) => report,
            Err(error) => {
                self.settings.backup_status = Some((false, error.to_string()));
                return;
            }
        };

        let mut added_searches = 0usize;
        for entry in &backup.saved_searches {
            let trimmed = entry.trim();
            if !trimmed.is_empty()
                && !self
                    .search_view
                    .saved
                    .iter()
                    .any(|known| known.eq_ignore_ascii_case(trimmed))
            {
                self.search_view.saved.push(trimmed.to_owned());
                added_searches += 1;
            }
        }
        if added_searches > 0 {
            self.library_view
                .saved_searches
                .clone_from(&self.search_view.saved);
            save_saved_searches(&self.data_dir, &self.search_view.saved);
        }

        self.refresh_library();
        self.settings.notice = None;
        let summary = if report.unmatched_documents > 0 {
            format!(
                "Respaldo importado: {} actualizados, {} búsquedas nuevas, {} sin coincidencia local.",
                report.updated_documents, added_searches, report.unmatched_documents
            )
        } else {
            format!(
                "Respaldo importado: {} actualizados, {} búsquedas nuevas.",
                report.updated_documents, added_searches
            )
        };
        self.settings.backup_status = Some((true, summary.clone()));
        self.show_toast(summary);
    }

    pub(super) fn update_settings(&mut self, ctx: &egui::Context) {
        let prev_ui_theme = self.settings_model.ui_theme;
        let action = render_settings(
            ctx,
            &mut self.settings,
            &mut self.settings_model,
            &self.counts,
        );
        // Aplica las preferencias al instante para que el usuario vea el efecto.
        let ui_theme_changed = self.settings_model.ui_theme != prev_ui_theme;
        let (next_light, next_warm) = if ui_theme_changed {
            resolve_ui_surface(ui_theme_from_preference(self.settings_model.ui_theme))
        } else {
            (
                woffices_ui::Theme::is_light_mode(),
                woffices_ui::Theme::is_warm_dark(),
            )
        };
        let next_accent = self.settings_model.accent;
        let theme_changed = (ui_theme_changed
            && (next_light != woffices_ui::Theme::is_light_mode()
                || next_warm != woffices_ui::Theme::is_warm_dark()))
            || next_accent != woffices_ui::Theme::accent_preset();
        if theme_changed {
            woffices_ui::Theme::set_light_mode(next_light);
            woffices_ui::Theme::set_warm_dark(next_warm);
            woffices_ui::Theme::set_accent_preset(next_accent);
            woffices_ui::Theme::apply(ctx);
        }
        self.apply_ui_font(ctx, ui_font_from_preference(self.settings_model.ui_font));
        woffices_ui::Theme::set_compact_density(matches!(
            self.settings_model.density,
            DensityPreference::Compact
        ));
        woffices_ui::Theme::set_reduce_motion(self.settings_model.reduce_motion);
        woffices_ui::set_locale(resolve_locale(language_from_preference(
            self.settings_model.language,
        )));
        if let Some(action) = action {
            match action {
                SettingsAction::Back => {
                    self.flush_settings();
                    self.screen = Screen::Library;
                }
                SettingsAction::AddRoot => {
                    if let Some(folder) = rfd::FileDialog::new()
                        .set_title(messages::ADD_LIBRARY_FOLDER_TITLE)
                        .pick_folder()
                    {
                        let path = folder.display().to_string();
                        if !self
                            .settings_model
                            .roots
                            .iter()
                            .any(|root| root.eq_ignore_ascii_case(&path))
                        {
                            self.settings_model.roots.push(path);
                        }
                    }
                }
                SettingsAction::Reconcile => self.start_reconcile(),
                SettingsAction::OpenDataFolder => {
                    self.settings.notice = crate::platform::open_folder(&self.data_dir)
                        .err()
                        .map(|e| e.to_string());
                }
                SettingsAction::ShowShortcuts => self.overlays.show_shortcuts = true,
                SettingsAction::ShowLicenses => self.overlays.show_licenses = true,
                SettingsAction::ResetStats => {
                    if let Some(catalog) = self.catalog.as_ref() {
                        match catalog.reset_reading_stats() {
                            Ok(()) => {
                                self.reading_session.mark_flushed();
                                self.refresh_library();
                                self.settings.notice = None;
                            }
                            Err(error) => self.settings.notice = Some(error.to_string()),
                        }
                    }
                }
                SettingsAction::AssociatePdf => match crate::platform::register_pdf_association() {
                    Ok(()) => {
                        self.settings.association =
                            crate::platform::pdf_association_status().into();
                        self.settings.notice = None;
                        self.show_toast(woffices_ui::tr(
                            "Woffices añadido a «Abrir con» para archivos .pdf.",
                            "Woffices added to “Open with” for .pdf files.",
                        ));
                    }
                    Err(error) => self.settings.notice = Some(error.to_string()),
                },
                SettingsAction::UnassociatePdf => {
                    match crate::platform::unregister_pdf_association() {
                        Ok(()) => {
                            self.settings.association =
                                crate::platform::pdf_association_status().into();
                            self.settings.notice = None;
                            self.show_toast(woffices_ui::tr(
                                "Asociación de Woffices retirada.",
                                "Woffices file association removed.",
                            ));
                        }
                        Err(error) => self.settings.notice = Some(error.to_string()),
                    }
                }
                SettingsAction::OpenDefaultApps => {
                    self.settings.notice = crate::platform::open_default_apps_settings()
                        .err()
                        .map(|e| e.to_string());
                }
                SettingsAction::ExportBackup => self.export_catalog_backup(),
                SettingsAction::ImportBackup => self.import_catalog_backup(),
                SettingsAction::TestNotification => match crate::platform::notify_test_pdf() {
                    Ok(()) => self.show_toast(woffices_ui::tr(
                        "Notificación de prueba enviada.",
                        "Test notification sent.",
                    )),
                    Err(error) => self.settings.notice = Some(error.to_string()),
                },
                SettingsAction::ProbeOcr => {
                    self.ocr_scheduler.refresh_capabilities(&self.config.ocr);
                    self.sync_ocr_ui_state();
                    self.show_toast(if self.ocr_scheduler.capabilities.has_any_engine() {
                        woffices_ui::tr("Motores OCR actualizados.", "OCR engines refreshed.")
                    } else {
                        woffices_ui::tr(
                            "No se detectó ningún motor OCR.",
                            "No OCR engine detected.",
                        )
                    });
                }
                SettingsAction::BrowseTesseract => {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_title(woffices_ui::tr(
                            "Seleccionar tesseract.exe",
                            "Select tesseract.exe",
                        ))
                        .add_filter("Executable", &["exe"])
                        .pick_file()
                    {
                        self.settings_model.ocr_tesseract_path = path.display().to_string();
                        self.save_settings();
                        self.ocr_scheduler.refresh_capabilities(&self.config.ocr);
                        self.sync_ocr_ui_state();
                    }
                }
                SettingsAction::ResumeOcrQueue => self.resume_all_ocr_jobs(),
                SettingsAction::ClearOcrQueue => self.clear_all_ocr_jobs(),
                SettingsAction::ClearThumbCache => {
                    if let Some(cache) = self.thumb_cache.as_ref() {
                        cache.clear();
                    }
                }
            }
        }

        if self.settings_model != self.settings_applied {
            let now = Instant::now();
            let since = *self.settings_changed_at.get_or_insert(now);
            if since.elapsed() >= SETTINGS_DEBOUNCE {
                self.save_settings();
            }
        } else {
            self.settings_changed_at = None;
        }
    }

    pub(super) fn update_onboarding(&mut self, ctx: &egui::Context) {
        if self.onboarding.folders.is_empty() && self.onboarding.step == OnboardingStep::Folders {
            self.onboarding.folders = suggested_folders();
        }

        let Some(action) = render_onboarding(ctx, &mut self.onboarding) else {
            return;
        };
        match action {
            OnboardingAction::Toggle(index) => {
                if let Some(folder) = self.onboarding.folders.get_mut(index) {
                    folder.selected = !folder.selected;
                }
            }
            OnboardingAction::AddFolder => {
                if let Some(folder) = rfd::FileDialog::new()
                    .set_title(messages::ADD_LIBRARY_FOLDER_TITLE)
                    .pick_folder()
                {
                    let path = folder.display().to_string();
                    if !self
                        .onboarding
                        .folders
                        .iter()
                        .any(|candidate| candidate.path.eq_ignore_ascii_case(&path))
                    {
                        let label = folder
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or(&path)
                            .to_owned();
                        self.onboarding.folders.push(OnboardingFolder {
                            label,
                            path,
                            selected: true,
                        });
                    }
                }
            }
            OnboardingAction::Scan => self.start_onboarding_scan(),
            OnboardingAction::Skip | OnboardingAction::Enter => self.screen = Screen::Library,
            OnboardingAction::Restart => {
                self.onboarding.step = OnboardingStep::Folders;
                self.onboarding.error = None;
            }
        }
    }

    /// Persiste las raíces elegidas y lanza la primera indexación.
    fn start_onboarding_scan(&mut self) {
        let folders: Vec<PathBuf> = self
            .onboarding
            .folders
            .iter()
            .filter(|folder| folder.selected)
            .map(|folder| PathBuf::from(&folder.path))
            .collect();
        if folders.is_empty() {
            self.onboarding.error = Some(messages::ONBOARDING_NO_FOLDERS.to_owned());
            return;
        }
        if self.worker != Worker::Idle {
            self.onboarding.error = Some(messages::TASK_IN_PROGRESS.to_owned());
            return;
        }

        self.config.library.roots.clone_from(&folders);
        if let Err(error) = crate::config::save(&self.config_file, &self.config) {
            self.onboarding.error = Some(error.to_string());
            return;
        }
        self.apply_config_live();
        self.onboarding.step = OnboardingStep::Indexing;
        self.onboarding.scanning = true;
        self.onboarding.error = None;
        self.start_import_folders(folders);
    }

    /// Atajos globales: no pisan la paleta ni el diálogo de atajos.
    pub(super) fn handle_global_shortcuts(&mut self, ctx: &egui::Context) {
        if self.overlays.any_open() || self.quick_look.is_some() {
            return;
        }

        let mut open_palette = false;
        let mut open_search = false;
        let mut open_settings = false;
        let mut import_folder = false;
        let mut reconcile = false;
        let mut shortcuts = false;
        let mut toggle_fullscreen = false;
        let mut toggle_presentation = false;
        let mut exit_book = false;
        let mut leave = false;
        let mut close_find = false;
        let mut reopen_tab = false;

        ctx.input(|input| {
            if input.modifiers.ctrl && input.key_pressed(egui::Key::K) {
                open_palette = true;
            }
            // En el lector, `Ctrl F` busca dentro del documento.
            if input.modifiers.ctrl
                && input.key_pressed(egui::Key::F)
                && self.screen != Screen::Reader
            {
                open_search = true;
            }
            if input.modifiers.ctrl && input.modifiers.shift && input.key_pressed(egui::Key::T) {
                reopen_tab = true;
            }
            if input.modifiers.ctrl && input.key_pressed(egui::Key::Comma) {
                open_settings = true;
            }
            if input.key_pressed(egui::Key::F1) {
                shortcuts = true;
            }
            let f5_pressed = input.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Key {
                        key: egui::Key::F5,
                        pressed: true,
                        repeat: false,
                        ..
                    }
                )
            });
            if f5_pressed {
                if self.screen == Screen::Reader && self.total_pages > 0 {
                    toggle_presentation = true;
                } else {
                    reconcile = true;
                }
            }
            let f11_pressed = input.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Key {
                        key: egui::Key::F11,
                        pressed: true,
                        repeat: false,
                        ..
                    }
                )
            });
            let esc_pressed = input.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Key {
                        key: egui::Key::Escape,
                        pressed: true,
                        repeat: false,
                        ..
                    }
                )
            });

            if f11_pressed {
                if self.presentation_mode {
                    toggle_presentation = true;
                } else {
                    toggle_fullscreen = true;
                }
            }
            // `Ctrl O` abre un PDF suelto fuera de la biblioteca; dentro, el
            // atajo importa una carpeta y lo atiende la propia biblioteca.
            if input.modifiers.ctrl
                && input.key_pressed(egui::Key::O)
                && self.screen != Screen::Library
            {
                import_folder = true;
            }
            // `Esc` sale primero de presentación, luego modo libro, búsqueda o pantalla completa.
            if esc_pressed && self.screen == Screen::Reader && self.presentation_mode {
                toggle_presentation = true;
            } else if esc_pressed && self.screen == Screen::Reader && self.book_mode {
                exit_book = true;
            } else if esc_pressed && self.screen == Screen::Reader && self.find.open {
                close_find = true;
            } else if esc_pressed && self.fullscreen {
                toggle_fullscreen = true;
            } else if esc_pressed && self.screen != Screen::Library {
                leave = true;
            }
        });

        if open_palette {
            self.overlays.open_palette();
            ctx.memory_mut(|memory| memory.request_focus(egui::Id::new(PALETTE_INPUT_ID)));
        }
        if exit_book {
            self.exit_book_mode();
        }
        if open_search {
            if self.screen == Screen::Library && !self.library_view.search.trim().is_empty() {
                let query = self.library_view.search.trim().to_owned();
                self.open_deep_search(&query);
            } else {
                self.go_to(Screen::Search);
                self.focus_search = true;
            }
        }
        if reopen_tab {
            self.reopen_closed_tab();
        }
        if open_settings {
            self.open_settings();
        }
        if shortcuts {
            self.overlays.show_shortcuts = true;
        }
        if toggle_presentation {
            self.toggle_presentation(ctx);
        }
        if toggle_fullscreen {
            self.toggle_fullscreen(ctx);
        }
        if import_folder {
            self.open_file_dialog();
        }
        if reconcile {
            self.start_reconcile();
        }
        if close_find {
            self.find.close();
            // El foco vuelve al documento para que las flechas sigan pasando páginas.
            ctx.memory_mut(|memory| memory.surrender_focus(egui::Id::new(FIND_INPUT_ID)));
        }
        if leave {
            self.leave_screen();
        }
    }
}

/// Rellena `out` con `(título_limpio, ruta)` resolviendo cada pestaña en `O(1)`
/// mediante `doc_index_by_path` y reutilizando el buffer existente.
pub(super) fn fill_open_tab_entries(
    out: &mut Vec<(String, String)>,
    tabs: &crate::tabs::Tabs,
    docs: &[LibraryDocument],
    doc_index_by_path: &FxHashMap<String, usize>,
) {
    out.clear();
    out.reserve(tabs.len());
    for tab in tabs.items() {
        let path_str = tab.path.display().to_string();
        let key = path_str.to_ascii_lowercase();
        let title = doc_index_by_path
            .get(&key)
            .and_then(|&idx| docs.get(idx))
            .map(|doc| woffices_ui::clean_display_title(&doc.title).to_owned())
            .unwrap_or_else(|| woffices_ui::clean_display_title(&tab.title()).to_owned());
        out.push((title, path_str));
    }
}

impl WofficesApp {
    pub(super) fn sync_open_tab_entries_cache(&mut self) {
        let key = (self.catalog_version, self.tabs.version());
        if self.tab_entries_cache_key == Some(key) {
            return;
        }
        fill_open_tab_entries(
            &mut self.tab_entries_cache,
            &self.tabs,
            &self.all_documents,
            &self.doc_index_by_path,
        );
        self.tab_entries_cache_key = Some(key);
    }

    pub(super) fn render_layers(&mut self, ctx: &egui::Context) {
        let doc_read = self.current_document_id.as_deref().is_some_and(|id| {
            self.records
                .iter()
                .any(|record| record.id == id && record.read)
        });
        let palette_ctx = PaletteContext {
            in_reader: self.screen == Screen::Reader && self.total_pages > 0,
            total_pages: self.total_pages,
            fullscreen: self.fullscreen,
            presentation_mode: self.presentation_mode,
            book_mode: self.book_mode,
            split_open: self.split.active,
            split_sync: self.split.sync_scroll,
            edit_mode: self.edit_mode,
            view_rotation_deg: u16::from(self.view_rotation_steps) * 90,
            doc_read,
            ingest_paused: self.config.ingest.paused,
        };
        if self.overlays.palette.open {
            self.sync_open_tab_entries_cache();
            let active_tab = self.tabs.active_index();
            let open_tabs: Vec<woffices_ui::PaletteTabItem<'_>> = self
                .tab_entries_cache
                .iter()
                .enumerate()
                .map(|(index, (title, path))| woffices_ui::PaletteTabItem {
                    index,
                    title: title.as_str(),
                    path: path.as_str(),
                    active: index == active_tab,
                })
                .collect();
            let session_items = sessions::session_items(&self.study_sessions);
            let cache_epoch = (
                self.catalog_version,
                self.tabs.version(),
                active_tab,
                self.study_sessions_version,
            );
            if let Some(action) = woffices_ui::render_palette_cached(
                ctx,
                &mut self.overlays.palette,
                &self.all_documents,
                palette_ctx,
                &open_tabs,
                &session_items,
                cache_epoch,
            ) {
                self.handle_palette_action(ctx, action);
            }
        }
        self.render_study_sessions_overlay(ctx);
        self.render_shortcuts_dialog_and_overlays(ctx);

        let hovering_files = ctx.input(|input| !input.raw.hovered_files.is_empty());
        if hovering_files {
            let screen = ctx.screen_rect();
            egui::Area::new(egui::Id::new("global_drop_overlay"))
                .order(egui::Order::Foreground)
                .fixed_pos(screen.min)
                .interactable(false)
                .show(ctx, |ui| {
                    let painter = ui.painter();
                    painter.rect_filled(
                        screen,
                        egui::Rounding::ZERO,
                        Theme::shadow_color(110, 145),
                    );
                    let box_rect =
                        egui::Rect::from_center_size(screen.center(), egui::vec2(340.0, 148.0));
                    let shadow = egui::Shadow {
                        offset: egui::vec2(0.0, 10.0),
                        blur: 28.0,
                        spread: 0.0,
                        color: Theme::shadow_color(34, 135),
                    }
                    .as_shape(
                        box_rect,
                        egui::Rounding::same(woffices_ui::theme::RADIUS_PANEL),
                    );
                    painter.add(shadow);
                    painter.rect(
                        box_rect,
                        egui::Rounding::same(woffices_ui::theme::RADIUS_PANEL),
                        Theme::bg_card(),
                        egui::Stroke::new(2.0_f32, Theme::accent()),
                    );
                    woffices_ui::theme::paint_top_highlight(
                        painter,
                        box_rect,
                        woffices_ui::theme::RADIUS_PANEL,
                    );
                    painter.text(
                        egui::pos2(box_rect.center().x, box_rect.center().y - 22.0),
                        egui::Align2::CENTER_CENTER,
                        woffices_ui::icons::FOLDER_PLUS,
                        egui::FontId::proportional(28.0),
                        Theme::accent_text(),
                    );
                    painter.text(
                        egui::pos2(box_rect.center().x, box_rect.center().y + 16.0),
                        egui::Align2::CENTER_CENTER,
                        messages::DROP_HINT,
                        egui::FontId::proportional(14.5),
                        Theme::text_primary(),
                    );
                });
        }
    }

    pub(super) fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .filter_map(|file| file.path.clone())
                .collect()
        });
        if dropped.is_empty() {
            return;
        }
        let mut folders = Vec::new();
        let mut pdfs = Vec::new();
        for path in dropped {
            if path.is_dir() {
                folders.push(path);
            } else if path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
            {
                pdfs.push(path);
            }
        }
        let had_folders = !folders.is_empty();
        if had_folders {
            self.start_import_folders(folders);
        }
        if let Some(first_pdf) = pdfs.first() {
            if self.screen == Screen::Reader {
                for pdf in pdfs {
                    if !self.open_in_new_tab(pdf) {
                        break;
                    }
                }
            } else {
                self.open_file(first_pdf);
            }
        } else if !had_folders {
            let msg = messages::DROP_NOT_PDF_OR_FOLDER.to_owned();
            if self.screen == Screen::Reader {
                self.error_message = Some(msg);
            } else {
                self.library_error = Some(msg);
            }
        }
    }

    fn render_library_notice(&mut self, ctx: &egui::Context) {
        let error = self
            .library_error
            .as_deref()
            .or(self.catalog_error.as_deref());
        let warning = self.config_warnings.as_deref();
        let status = self.import_status.as_deref();

        // Auto-oculta los avisos informativos tras 4 segundos.
        if error.is_none()
            && warning.is_none()
            && let Some(msg) = status
        {
            let notice_id = egui::Id::new("library_notice_timer");
            let now = std::time::Instant::now();
            let expired = ctx.data_mut(|data| {
                let entry = data.get_temp_mut_or_insert_with(notice_id, || (msg.to_owned(), now));
                if entry.0 != msg {
                    *entry = (msg.to_owned(), now);
                }
                entry.1.elapsed() >= std::time::Duration::from_secs(4)
            });
            if expired {
                self.import_status = None;
                return;
            }
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }

        let error = self
            .library_error
            .as_deref()
            .or(self.catalog_error.as_deref());
        let status = self.import_status.as_deref();
        let Some(message) = error.or(status).or(warning) else {
            return;
        };
        let color = if error.is_some() {
            Theme::danger()
        } else if warning.is_some() && status.is_none() {
            Theme::warning()
        } else {
            Theme::text_secondary()
        };

        let mut dismiss = false;
        let fade = woffices_ui::theme::animate_bool_smooth(
            ctx,
            egui::Id::new("library_notice_visible"),
            true,
            Theme::anim_time(0.18),
        );
        egui::Area::new(egui::Id::new("library_notice"))
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-16.0, -44.0))
            .show(ctx, |ui| {
                ui.set_opacity(fade);
                let resp = egui::Frame::none()
                    .fill(Theme::bg_card())
                    .stroke(egui::Stroke::new(1.0_f32, Theme::border_card()))
                    .rounding(egui::Rounding::same(7.0))
                    .inner_margin(egui::Margin::symmetric(12.0, 8.0))
                    .show(ui, |ui| {
                        ui.label(egui::RichText::new(message).size(11.0).color(color));
                    })
                    .response;
                if resp.interact(egui::Sense::click()).clicked() {
                    dismiss = true;
                }
            });

        if dismiss {
            self.import_status = None;
            self.library_error = None;
            self.config_warnings = None;
        }
    }
}
