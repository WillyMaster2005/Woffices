//! Marcadores personales del lector y exportación a Markdown / JSON.

use std::path::Path;

use rustc_hash::FxHashMap;

use woffices_core::{AnnotationKind, UserBookmark};
use woffices_ui::OutlineTab;

use super::{WofficesApp, annotations_export};

impl WofficesApp {
    pub(super) fn reload_bookmarks(&mut self) {
        self.bookmarks.clear();
        let (Some(catalog), Some(doc_id)) =
            (self.catalog.as_ref(), self.current_document_id.as_deref())
        else {
            return;
        };
        match catalog.list_bookmarks(doc_id) {
            Ok(list) => self.bookmarks = list,
            Err(error) => {
                self.show_toast(if woffices_ui::is_english() {
                    format!("Could not load bookmarks: {error}")
                } else {
                    format!("No se pudieron cargar los marcadores: {error}")
                });
            }
        }
    }

    pub(super) fn current_page_is_bookmarked(&self) -> bool {
        self.bookmarks
            .iter()
            .any(|bm| bm.page as usize == self.current_page)
    }

    fn make_bookmark(&mut self, document_id: String) -> UserBookmark {
        let seq = self.next_bookmark_seq;
        self.next_bookmark_seq = self.next_bookmark_seq.wrapping_add(1);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let label = if woffices_ui::is_english() {
            format!("Page {}", self.current_page + 1)
        } else {
            format!("Página {}", self.current_page + 1)
        };
        UserBookmark {
            id: format!("bm-{stamp}-{seq}"),
            document_id,
            page: u32::try_from(self.current_page).unwrap_or(u32::MAX),
            scroll_y: self.scroll_offset.y.max(0.0),
            label,
            created_at: crate::clock::now_rfc3339(),
        }
    }

    pub(super) fn add_bookmark_on_current_page(&mut self) {
        let (Some(catalog), Some(doc_id)) =
            (self.catalog.clone(), self.current_document_id.clone())
        else {
            self.show_toast(woffices_ui::tr(
                "Importa este PDF a la biblioteca para guardar marcadores.",
                "Import this PDF into the library to save bookmarks.",
            ));
            return;
        };
        let bookmark = self.make_bookmark(doc_id);
        let id = bookmark.id.clone();
        let label = bookmark.label.clone();
        if let Err(error) = catalog.upsert_bookmark(&bookmark) {
            self.show_toast(if woffices_ui::is_english() {
                format!("Could not save bookmark: {error}")
            } else {
                format!("No se pudo guardar el marcador: {error}")
            });
            return;
        }
        self.reload_bookmarks();
        self.outline_state.editing_bookmark_id = Some(id);
        self.outline_state.editing_bookmark_draft = label;
        self.outline_state.focus_bookmark_input = true;
        self.sidebar_open = true;
        self.outline_state.tab = OutlineTab::Bookmarks;
    }

    pub(super) fn toggle_bookmark_on_current_page(&mut self) {
        let (Some(catalog), Some(doc_id)) =
            (self.catalog.clone(), self.current_document_id.clone())
        else {
            self.show_toast(woffices_ui::tr(
                "Importa este PDF a la biblioteca para guardar marcadores.",
                "Import this PDF into the library to save bookmarks.",
            ));
            return;
        };
        let existing_ids: Vec<String> = self
            .bookmarks
            .iter()
            .filter(|bm| bm.page as usize == self.current_page)
            .map(|bm| bm.id.clone())
            .collect();
        if !existing_ids.is_empty() {
            for id in existing_ids {
                if let Err(error) = catalog.delete_bookmark(&id) {
                    self.show_toast(if woffices_ui::is_english() {
                        format!("Could not remove bookmark: {error}")
                    } else {
                        format!("No se pudo quitar el marcador: {error}")
                    });
                    return;
                }
            }
            self.reload_bookmarks();
            self.show_toast(woffices_ui::tr(
                "Marcador quitado de esta página.",
                "Bookmark removed from this page.",
            ));
            return;
        }
        let bookmark = self.make_bookmark(doc_id);
        if let Err(error) = catalog.upsert_bookmark(&bookmark) {
            self.show_toast(if woffices_ui::is_english() {
                format!("Could not save bookmark: {error}")
            } else {
                format!("No se pudo guardar el marcador: {error}")
            });
            return;
        }
        self.reload_bookmarks();
        self.show_toast(woffices_ui::tr(
            "Marcador añadido en esta página.",
            "Bookmark added on this page.",
        ));
    }

    pub(super) fn rename_bookmark(&mut self, id: &str, raw_label: &str) {
        let Some(catalog) = self.catalog.clone() else {
            return;
        };
        let Some(mut bm) = self.bookmarks.iter().find(|bm| bm.id == id).cloned() else {
            return;
        };
        let clean = raw_label.trim();
        bm.label = if clean.is_empty() {
            if woffices_ui::is_english() {
                format!("Page {}", bm.page + 1)
            } else {
                format!("Página {}", bm.page + 1)
            }
        } else {
            clean.to_owned()
        };
        if let Err(error) = catalog.upsert_bookmark(&bm) {
            self.show_toast(if woffices_ui::is_english() {
                format!("Could not rename bookmark: {error}")
            } else {
                format!("No se pudo renombrar el marcador: {error}")
            });
            return;
        }
        self.reload_bookmarks();
    }

    pub(super) fn delete_bookmark_by_id(&mut self, id: &str) {
        let Some(catalog) = self.catalog.clone() else {
            return;
        };
        if let Err(error) = catalog.delete_bookmark(id) {
            self.show_toast(if woffices_ui::is_english() {
                format!("Could not delete bookmark: {error}")
            } else {
                format!("No se pudo eliminar el marcador: {error}")
            });
            return;
        }
        self.reload_bookmarks();
    }

    pub(super) fn export_annotations_dialog(&mut self, as_json: bool) {
        if self.document_annotations.is_empty() && self.bookmarks.is_empty() {
            self.show_toast(woffices_ui::tr(
                "No hay notas, marcas ni marcadores para exportar.",
                "There are no notes, markups, or bookmarks to export.",
            ));
            return;
        }
        let stem = self
            .current_path
            .as_ref()
            .and_then(|p| p.file_stem())
            .and_then(|s| s.to_str())
            .unwrap_or("documento");
        let (title, author) = self
            .current_document_id
            .as_deref()
            .and_then(|id| self.records.iter().find(|r| r.id == id))
            .map_or_else(
                || (stem.to_owned(), None),
                |r| (r.title.clone(), r.author.clone()),
            );
        let (ext, filter_name, suffix) = if as_json {
            ("json", "JSON", "notas")
        } else {
            ("md", "Markdown", "notas")
        };
        let Some(target) = rfd::FileDialog::new()
            .set_title(if as_json {
                woffices_ui::tr(
                    "Exportar anotaciones y marcadores (JSON)",
                    "Export annotations and bookmarks (JSON)",
                )
            } else {
                woffices_ui::tr(
                    "Exportar anotaciones y marcadores (Markdown)",
                    "Export annotations and bookmarks (Markdown)",
                )
            })
            .set_file_name(format!("{stem} ({suffix}).{ext}"))
            .add_filter(filter_name, &[ext])
            .save_file()
        else {
            return;
        };
        let meta = annotations_export::ExportDocMeta {
            title: &title,
            author: author.as_deref(),
            page_count: self.total_pages,
            exported_at: &crate::clock::now_rfc3339(),
        };
        let mut quotes = FxHashMap::default();
        for annot in &self.document_annotations {
            if annot.kind == AnnotationKind::Note {
                continue;
            }
            if let Some(page_text) = self.page_texts.get(&annot.page)
                && let Some(quote) =
                    annotations_export::extract_quoted_text(page_text, annot.bounds)
            {
                quotes.insert((annot.page, annot.annot_index), quote);
            }
        }
        let encoded = if as_json {
            match annotations_export::export_annotations_json(
                meta,
                &self.document_annotations,
                &self.bookmarks,
                &quotes,
            ) {
                Ok(text) => text,
                Err(error) => {
                    self.show_toast(if woffices_ui::is_english() {
                        format!("Could not generate JSON: {error}")
                    } else {
                        format!("No se pudo generar JSON: {error}")
                    });
                    return;
                }
            }
        } else {
            annotations_export::export_annotations_markdown(
                meta,
                &self.document_annotations,
                &self.bookmarks,
                &quotes,
                woffices_ui::is_english(),
            )
        };
        match annotations_export::write_text_atomic(&target, &encoded) {
            Ok(()) => self.show_toast(if woffices_ui::is_english() {
                format!("Exported to {}", target.display())
            } else {
                format!("Exportado en {}", target.display())
            }),
            Err(error) => self.show_toast(if woffices_ui::is_english() {
                format!("Could not save file: {error}")
            } else {
                format!("No se pudo guardar el archivo: {error}")
            }),
        }
    }

    pub(super) fn export_document_text_dialog(
        &mut self,
        doc_id: Option<&str>,
        stem_fallback: &str,
        as_json: bool,
    ) {
        let mut pages: Vec<(u32, String)> = doc_id
            .and_then(|id| {
                self.texts
                    .as_ref()
                    .and_then(|ts| ts.document_pages(id).ok())
            })
            .unwrap_or_default();
        if pages.is_empty() && doc_id == self.current_document_id.as_deref() {
            let mut loaded: Vec<(usize, String)> = self
                .page_texts
                .iter()
                .filter_map(|(&page, text)| {
                    if text.chars.is_empty() {
                        return None;
                    }
                    let reconstructed = text.text_between(0, text.chars.len() - 1);
                    let trimmed = reconstructed.trim();
                    (!trimmed.is_empty()).then(|| (page, trimmed.to_owned()))
                })
                .collect();
            loaded.sort_by_key(|(page, _)| *page);
            pages = loaded
                .into_iter()
                .map(|(page, text)| (u32::try_from(page).unwrap_or(u32::MAX), text))
                .collect();
        }
        if pages.is_empty() {
            self.show_toast(woffices_ui::tr(
                "Este PDF no tiene texto extraído todavía o es un escaneo.",
                "This PDF has no extracted text yet or is a scan.",
            ));
            return;
        }

        let record = doc_id.and_then(|id| self.records.iter().find(|r| r.id == id));
        let title = record.map_or_else(|| stem_fallback.to_owned(), |r| r.title.clone());
        let author = record.and_then(|r| r.author.clone());
        let page_count = record.map_or_else(
            || {
                if doc_id == self.current_document_id.as_deref() {
                    self.total_pages
                } else {
                    pages.len()
                }
            },
            |r| r.page_count as usize,
        );
        let stem = record
            .and_then(|r| Path::new(&r.path).file_stem().and_then(|s| s.to_str()))
            .unwrap_or(stem_fallback);
        let (ext, filter_name) = if as_json {
            ("json", "JSON")
        } else {
            ("md", "Markdown")
        };
        let Some(target) = rfd::FileDialog::new()
            .set_title(if as_json {
                woffices_ui::tr("Exportar texto completo (JSON)", "Export full text (JSON)")
            } else {
                woffices_ui::tr(
                    "Exportar texto completo (Markdown)",
                    "Export full text (Markdown)",
                )
            })
            .set_file_name(format!("{stem} (texto).{ext}"))
            .add_filter(filter_name, &[ext])
            .save_file()
        else {
            return;
        };

        let meta = annotations_export::ExportDocMeta {
            title: &title,
            author: author.as_deref(),
            page_count,
            exported_at: &crate::clock::now_rfc3339(),
        };
        let encoded = if as_json {
            match annotations_export::export_document_text_json(meta, &pages) {
                Ok(text) => text,
                Err(error) => {
                    self.show_toast(if woffices_ui::is_english() {
                        format!("Could not generate JSON: {error}")
                    } else {
                        format!("No se pudo generar JSON: {error}")
                    });
                    return;
                }
            }
        } else {
            annotations_export::export_document_text_markdown(
                meta,
                &pages,
                woffices_ui::is_english(),
            )
        };
        match annotations_export::write_text_atomic(&target, &encoded) {
            Ok(()) => self.show_toast(if woffices_ui::is_english() {
                format!("Full text exported to {}", target.display())
            } else {
                format!("Texto completo exportado en {}", target.display())
            }),
            Err(error) => self.show_toast(if woffices_ui::is_english() {
                format!("Could not save file: {error}")
            } else {
                format!("No se pudo guardar el archivo: {error}")
            }),
        }
    }
}
