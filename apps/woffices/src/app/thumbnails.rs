//! Gestión de miniaturas de biblioteca (GPU LRU + disco) y del índice de páginas.

/// Calcula el color promedio `(superior, inferior)` de una miniatura RGBA,
/// evitando el margen exterior de 1–3 px para ignorar bordes de antialiasing.
pub(super) fn sample_edge_colors(image: &woffices_core::RasterImage) -> Option<[egui::Color32; 2]> {
    let w = image.width;
    let h = image.height;
    let expected = w.checked_mul(h)?.checked_mul(4)?;
    if w == 0 || h == 0 || image.rgba.len() < expected {
        return None;
    }
    let y_inset = (h / 32).min(h - 1);
    let x_inset = (w / 32).min(w.saturating_sub(1) / 2);
    let x_end = w - x_inset;
    let step = ((x_end - x_inset) / 48).max(1);
    let avg_row = |row: usize| -> egui::Color32 {
        let row_start = row * w * 4;
        let mut r = 0_u64;
        let mut g = 0_u64;
        let mut b = 0_u64;
        let mut count = 0_u64;
        for col in (x_inset..x_end).step_by(step) {
            let idx = row_start + col * 4;
            r += u64::from(image.rgba[idx]);
            g += u64::from(image.rgba[idx + 1]);
            b += u64::from(image.rgba[idx + 2]);
            count += 1;
        }
        if count == 0 {
            return egui::Color32::BLACK;
        }
        egui::Color32::from_rgb((r / count) as u8, (g / count) as u8, (b / count) as u8)
    };
    Some([avg_row(y_inset), avg_row(h - 1 - y_inset)])
}

use std::collections::HashSet;
use std::time::Duration;

use eframe::egui;
use woffices_pdf::RenderRequest;
use woffices_ui::OutlineTab;

use super::WofficesApp;

impl WofficesApp {
    /// Ejecuta la poda de huérfanos y LRU de portadas una vez tras la reconciliación inicial.
    pub(super) fn prune_thumb_cache_once(&mut self) {
        if self.thumb_cache_pruned || !self.initial_reconcile_done || self.catalog_error.is_some() {
            return;
        }
        self.prune_thumb_cache_now();
        self.thumb_cache_pruned = true;
    }

    /// Lanza en segundo plano la poda de portadas huérfanas tras bajas o cambios de hash.
    pub(super) fn prune_thumb_cache_now(&mut self) {
        if self.catalog_error.is_some() {
            return;
        }
        let Some(cache) = self.thumb_cache.as_ref() else {
            return;
        };
        let live_hashes: HashSet<String> = self
            .records
            .iter()
            .filter(|record| !record.content_hash.is_empty())
            .map(|record| record.content_hash.to_ascii_lowercase())
            .collect();
        cache.prune(live_hashes, crate::thumb_cache::THUMB_CACHE_MAX_BYTES);
    }

    pub(super) fn insert_thumbnail(
        &mut self,
        document_id: String,
        content_hash: Option<String>,
        texture: egui::TextureHandle,
        min_keep: usize,
    ) {
        self.thumb_tick = self.thumb_tick.wrapping_add(1);
        let tick = self.thumb_tick;
        let tex_id = texture.id();
        if let Some(hash) = content_hash.filter(|h| !h.is_empty()) {
            let key = hash.to_ascii_lowercase();
            self.hash_thumbnails.insert(key.clone(), texture);
            self.record_hash_alias(document_id.clone(), hash, key, tick);
        } else {
            self.thumbnails.insert(document_id.clone(), texture);
            self.thumbnail_lru
                .touch(ThumbKey::Doc(document_id.clone()), tick);
        }
        self.thumbnail_ids.insert(document_id, tex_id);
        self.evict_excess_thumbnails(min_keep);
    }

    pub(super) fn record_hash_alias(
        &mut self,
        document_id: String,
        raw_hash: String,
        hash_key: String,
        tick: u64,
    ) {
        if let Some(old_hash) = self.thumbnail_hashes.insert(document_id.clone(), raw_hash) {
            let old_key = old_hash.to_ascii_lowercase();
            if old_key != hash_key
                && let Some(docs) = self.hash_thumbnail_docs.get_mut(&old_key)
            {
                docs.retain(|id| id != &document_id);
                if docs.is_empty() {
                    self.hash_thumbnail_docs.remove(&old_key);
                }
            }
        }
        let docs = self
            .hash_thumbnail_docs
            .entry(hash_key.clone())
            .or_default();
        if !docs.iter().any(|id| id == &document_id) {
            docs.push(document_id);
        }
        self.thumbnail_lru.touch(ThumbKey::Hash(hash_key), tick);
    }

    pub(super) fn remove_thumbnail(&mut self, document_id: &str) {
        self.thumbnails.remove(document_id);
        if let Some(tex_id) = self.thumbnail_ids.remove(document_id) {
            self.library_view.thumbnail_mats.remove(&tex_id);
        }
        if let Some(old_hash) = self.thumbnail_hashes.remove(document_id) {
            let key = old_hash.to_ascii_lowercase();
            if let Some(docs) = self.hash_thumbnail_docs.get_mut(&key) {
                docs.retain(|id| id != document_id);
                if docs.is_empty() {
                    self.hash_thumbnail_docs.remove(&key);
                }
            }
        }
        self.thumbnail_lru
            .remove(&ThumbKey::Doc(document_id.to_owned()));
    }

    fn evict_excess_thumbnails(&mut self, min_keep: usize) {
        const MAX_GPU_THUMBNAILS: usize = 400;
        let cap = MAX_GPU_THUMBNAILS.max(min_keep);
        let active_hash = self
            .current_document_id
            .as_deref()
            .and_then(|id| self.thumbnail_hashes.get(id))
            .map(|h| h.to_ascii_lowercase());
        while self.hash_thumbnails.len() + self.thumbnails.len() > cap {
            let Some(victim) = self
                .thumbnail_lru
                .pop_oldest_except(active_hash.as_deref(), self.current_document_id.as_deref())
            else {
                break;
            };
            match victim {
                ThumbKey::Hash(hash) => self.evict_hash_thumbnail(&hash),
                ThumbKey::Doc(doc_id) => self.remove_thumbnail(&doc_id),
            }
        }
    }

    fn evict_hash_thumbnail(&mut self, hash_key: &str) {
        if let Some(tex) = self.hash_thumbnails.remove(hash_key) {
            self.library_view.thumbnail_mats.remove(&tex.id());
        }
        self.thumbnail_lru
            .remove(&ThumbKey::Hash(hash_key.to_owned()));
        if let Some(stale_ids) = self.hash_thumbnail_docs.remove(hash_key) {
            for id in stale_ids {
                self.thumbnail_hashes.remove(&id);
                if let Some(tex_id) = self.thumbnail_ids.remove(&id) {
                    self.library_view.thumbnail_mats.remove(&tex_id);
                }
            }
        }
    }

    pub(super) fn request_missing_thumbnails(&mut self, from_library: bool) {
        const MAX_IN_FLIGHT: usize = 8;
        const MAX_PER_FRAME: usize = 4;
        const MAX_DISK_PER_FRAME: usize = 48;
        const PREFETCH_MARGIN: usize = 32;
        const INITIAL_WINDOW: usize = 48;

        let total = if from_library {
            self.visible_indices.len()
        } else {
            self.search_results.len()
        };
        let raw_range = if from_library {
            &self.library_view.visible_doc_range
        } else {
            &self.search_view.visible_doc_range
        };
        let (start, end) = if total == 0 {
            (0, 0)
        } else if raw_range.start >= raw_range.end || raw_range.start >= total {
            (0, total.min(INITIAL_WINDOW))
        } else {
            (
                raw_range.start.saturating_sub(PREFETCH_MARGIN),
                raw_range.end.saturating_add(PREFETCH_MARGIN).min(total),
            )
        };

        self.thumb_tick = self.thumb_tick.wrapping_add(1);
        let tick = self.thumb_tick;
        let mut stale_ids: Vec<String> = Vec::new();
        let mut disk_requests: Vec<(String, String)> = Vec::new();
        let mut pdf_requests: Vec<(String, String, std::path::PathBuf)> = Vec::new();
        let pending_pdf_count = self.pending_thumbnails.len();

        let mut queued_hashes: HashSet<String> = self
            .pending_thumbnail_hashes
            .values()
            .filter(|h| !h.is_empty())
            .map(|h| h.to_ascii_lowercase())
            .collect();

        for idx in start..end {
            let doc = if from_library {
                let Some(&doc_idx) = self.visible_indices.get(idx) else {
                    continue;
                };
                let Some(doc) = self.all_documents.get(doc_idx) else {
                    continue;
                };
                doc
            } else {
                &self.search_results[idx].doc
            };
            if !matches!(doc.status, woffices_core::DocumentStatus::Ready) {
                continue;
            }
            if self.thumbnail_ids.contains_key(&doc.id) {
                if self.thumbnail_hashes.get(&doc.id) == Some(&doc.content_hash) {
                    if !doc.content_hash.is_empty() {
                        let key = doc.content_hash.to_ascii_lowercase();
                        self.thumbnail_lru
                            .touch_if_present(ThumbKey::Hash(key), tick);
                    } else {
                        self.thumbnail_lru
                            .touch_if_present(ThumbKey::Doc(doc.id.clone()), tick);
                    }
                    continue;
                }
                stale_ids.push(doc.id.clone());
            }
            if !doc.content_hash.is_empty() {
                let key = doc.content_hash.to_ascii_lowercase();
                if let Some(texture) = self.hash_thumbnails.get(&key) {
                    let tex_id = texture.id();
                    self.thumbnail_ids.insert(doc.id.clone(), tex_id);
                    self.record_hash_alias(doc.id.clone(), doc.content_hash.clone(), key, tick);
                    continue;
                }
                if queued_hashes.contains(&key) {
                    continue;
                }
            }
            if self.pending_thumbnails.contains(&doc.id)
                || self.pending_disk_thumbnails.contains(&doc.id)
                || self.failed_thumbnails.contains(&doc.id)
            {
                continue;
            }

            let needs_disk_probe = self.thumb_cache.is_some()
                && !doc.content_hash.is_empty()
                && !self.missed_disk_thumbnails.contains(&doc.id);
            if needs_disk_probe {
                if disk_requests.len() < MAX_DISK_PER_FRAME {
                    queued_hashes.insert(doc.content_hash.to_ascii_lowercase());
                    disk_requests.push((doc.id.clone(), doc.content_hash.clone()));
                }
                continue;
            }

            if pending_pdf_count + pdf_requests.len() < MAX_IN_FLIGHT
                && pdf_requests.len() < MAX_PER_FRAME
            {
                if !doc.content_hash.is_empty() {
                    queued_hashes.insert(doc.content_hash.to_ascii_lowercase());
                }
                pdf_requests.push((
                    doc.id.clone(),
                    doc.content_hash.clone(),
                    std::path::PathBuf::from(&doc.path),
                ));
            }
        }

        // Cuando la vista de búsqueda está vacía también muestra hasta 4 sugerencias.
        if !from_library && total == 0 {
            for pos in 0..self.search_suggestions.len() {
                let idx = self.search_suggestions[pos];
                let Some(doc) = self.all_documents.get(idx) else {
                    continue;
                };
                if !matches!(doc.status, woffices_core::DocumentStatus::Ready) {
                    continue;
                }
                if self.thumbnail_ids.contains_key(&doc.id) {
                    if self.thumbnail_hashes.get(&doc.id) == Some(&doc.content_hash) {
                        if !doc.content_hash.is_empty() {
                            let key = doc.content_hash.to_ascii_lowercase();
                            self.thumbnail_lru
                                .touch_if_present(ThumbKey::Hash(key), tick);
                        } else {
                            self.thumbnail_lru
                                .touch_if_present(ThumbKey::Doc(doc.id.clone()), tick);
                        }
                        continue;
                    }
                    stale_ids.push(doc.id.clone());
                }
                if !doc.content_hash.is_empty() {
                    let key = doc.content_hash.to_ascii_lowercase();
                    if let Some(texture) = self.hash_thumbnails.get(&key) {
                        let tex_id = texture.id();
                        let doc_id = doc.id.clone();
                        let raw_hash = doc.content_hash.clone();
                        self.thumbnail_ids.insert(doc_id.clone(), tex_id);
                        self.record_hash_alias(doc_id, raw_hash, key, tick);
                        continue;
                    }
                    if queued_hashes.contains(&key) {
                        continue;
                    }
                }
                if self.pending_thumbnails.contains(&doc.id)
                    || self.pending_disk_thumbnails.contains(&doc.id)
                    || self.failed_thumbnails.contains(&doc.id)
                {
                    continue;
                }
                let needs_disk_probe = self.thumb_cache.is_some()
                    && !doc.content_hash.is_empty()
                    && !self.missed_disk_thumbnails.contains(&doc.id);
                if needs_disk_probe {
                    if disk_requests.len() < MAX_DISK_PER_FRAME {
                        queued_hashes.insert(doc.content_hash.to_ascii_lowercase());
                        disk_requests.push((doc.id.clone(), doc.content_hash.clone()));
                    }
                } else if pending_pdf_count + pdf_requests.len() < MAX_IN_FLIGHT
                    && pdf_requests.len() < MAX_PER_FRAME
                {
                    if !doc.content_hash.is_empty() {
                        queued_hashes.insert(doc.content_hash.to_ascii_lowercase());
                    }
                    pdf_requests.push((
                        doc.id.clone(),
                        doc.content_hash.clone(),
                        std::path::PathBuf::from(&doc.path),
                    ));
                }
            }
        }

        for id in stale_ids {
            self.remove_thumbnail(&id);
        }
        for (id, hash) in disk_requests {
            if let Some(cache) = self.thumb_cache.as_ref()
                && cache.request_load(id.clone(), hash)
            {
                self.pending_disk_thumbnails.insert(id);
            } else {
                self.missed_disk_thumbnails.insert(id);
            }
        }
        for (id, hash, path) in pdf_requests {
            if self
                .requests
                .send(RenderRequest::Thumbnail {
                    document_id: id.clone(),
                    path,
                    max_width: crate::thumb_cache::THUMB_MAX_WIDTH,
                    max_height: crate::thumb_cache::THUMB_MAX_HEIGHT,
                    theme: woffices_core::ReaderTheme::Light,
                })
                .is_ok()
            {
                self.missed_disk_thumbnails.remove(&id);
                self.pending_thumbnails.insert(id.clone());
                self.pending_thumbnail_hashes.insert(id, hash);
            }
        }
    }

    /// Pide miniaturas de las filas visibles del índice de páginas.
    pub(super) fn request_outline_thumbnails(&mut self, ctx: &egui::Context) {
        const MAX_IN_FLIGHT: usize = 8;
        const MAX_PER_FRAME: usize = 4;
        let max_cached: usize = self.total_pages.clamp(128, 384);
        const PREFETCH: usize = 4;
        const THUMB_WIDTH: u32 = 64;
        const THUMB_HEIGHT: u32 = 88;

        if self.total_pages == 0
            || !self.sidebar_open
            || self.outline_state.tab != OutlineTab::Pages
        {
            return;
        }
        let (start, end) = self.outline_state.visible_pages;
        if start >= end {
            return;
        }
        let from = start.saturating_sub(PREFETCH);
        let to = end.saturating_add(PREFETCH).min(self.total_pages);

        if self.outline_thumbnails.len() > max_cached {
            let center = (from + to) / 2;
            let mut keys: Vec<usize> = self.outline_thumbnails.keys().copied().collect();
            keys.sort_by_key(|page| std::cmp::Reverse(page.abs_diff(center)));
            for page in keys {
                if self.outline_thumbnails.len() <= max_cached {
                    break;
                }
                if (from..to).contains(&page) {
                    continue;
                }
                self.outline_thumbnails.remove(&page);
            }
        }

        let mut sent = 0;
        for page in from..to {
            if self.outline_thumbnails_pending.len() >= MAX_IN_FLIGHT || sent >= MAX_PER_FRAME {
                break;
            }
            if self.outline_thumbnails.contains_key(&page)
                || self.outline_thumbnails_pending.contains(&page)
                || self.outline_thumbnails_failed.contains(&page)
            {
                continue;
            }
            let _ = self.requests.send(RenderRequest::PageThumbnail {
                page,
                max_width: THUMB_WIDTH,
                max_height: THUMB_HEIGHT,
                theme: self.page_theme,
                preserve_images: self.preserve_images_for_theme(self.page_theme),
                generation: self.generation,
            });
            self.outline_thumbnails_pending.insert(page);
            sent += 1;
        }
        if !self.outline_thumbnails_pending.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum ThumbKey {
    Hash(String),
    Doc(String),
}

/// Índice LRU estricto `O(log N)` sin entradas obsoletas ni barridos lineales.
#[derive(Default)]
pub(super) struct ThumbLru {
    last_used: rustc_hash::FxHashMap<ThumbKey, u64>,
    order: std::collections::BTreeMap<(u64, ThumbKey), ()>,
}

impl ThumbLru {
    pub(super) fn touch(&mut self, key: ThumbKey, tick: u64) {
        if let Some(old_tick) = self.last_used.get_mut(&key) {
            if *old_tick == tick {
                return;
            }
            let prev = *old_tick;
            *old_tick = tick;
            self.order.remove(&(prev, key.clone()));
            self.order.insert((tick, key), ());
            return;
        }
        self.last_used.insert(key.clone(), tick);
        self.order.insert((tick, key), ());
    }

    pub(super) fn touch_if_present(&mut self, key: ThumbKey, tick: u64) {
        let Some(old_tick) = self.last_used.get_mut(&key) else {
            return;
        };
        if *old_tick == tick {
            return;
        }
        let prev = *old_tick;
        *old_tick = tick;
        self.order.remove(&(prev, key.clone()));
        self.order.insert((tick, key), ());
    }

    pub(super) fn remove(&mut self, key: &ThumbKey) {
        if let Some(old_tick) = self.last_used.remove(key) {
            self.order.remove(&(old_tick, key.clone()));
        }
    }

    pub(super) fn pop_oldest_except(
        &mut self,
        skip_hash: Option<&str>,
        skip_doc: Option<&str>,
    ) -> Option<ThumbKey> {
        let chosen = self
            .order
            .keys()
            .find(|(_, key)| match key {
                ThumbKey::Hash(h) => skip_hash != Some(h.as_str()),
                ThumbKey::Doc(d) => skip_doc != Some(d.as_str()),
            })
            .cloned()?;
        self.order.remove(&chosen);
        self.last_used.remove(&chosen.1);
        Some(chosen.1)
    }

    pub(super) fn clear(&mut self) {
        self.last_used.clear();
        self.order.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumb_lru_evicts_oldest_respecting_active_and_reverse_index() {
        let mut lru = ThumbLru::default();
        lru.touch(ThumbKey::Hash("h1".to_owned()), 1);
        lru.touch(ThumbKey::Doc("d1".to_owned()), 2);
        lru.touch(ThumbKey::Hash("h2".to_owned()), 3);
        // Mismo tick: no-op.
        lru.touch_if_present(ThumbKey::Hash("h1".to_owned()), 1);
        // Re-tocar h1 la vuelve la más reciente.
        lru.touch_if_present(ThumbKey::Hash("h1".to_owned()), 5);

        // Con d1 protegida, debe salir h2 antes que h1.
        assert_eq!(
            lru.pop_oldest_except(None, Some("d1")),
            Some(ThumbKey::Hash("h2".to_owned()))
        );
        assert_eq!(lru.pop_oldest_except(Some("h1"), Some("d1")), None);
        assert_eq!(
            lru.pop_oldest_except(None, None),
            Some(ThumbKey::Doc("d1".to_owned()))
        );
        assert_eq!(
            lru.pop_oldest_except(None, None),
            Some(ThumbKey::Hash("h1".to_owned()))
        );
    }

    #[test]
    fn thumb_lru_outperforms_linear_scan_on_evictions() {
        const TOTAL: usize = 4_000;
        const EVICT: usize = 1_000;

        let mut legacy_hashes: rustc_hash::FxHashMap<String, u64> =
            rustc_hash::FxHashMap::default();
        let mut legacy_aliases: rustc_hash::FxHashMap<String, String> =
            rustc_hash::FxHashMap::default();
        for i in 0..TOTAL {
            let h = format!("hash_{i:04}");
            legacy_hashes.insert(h.clone(), i as u64);
            legacy_aliases.insert(format!("doc_{i:04}"), h);
        }

        let t_legacy = std::time::Instant::now();
        let mut legacy_evicted = 0_usize;
        for _ in 0..EVICT {
            let oldest = legacy_hashes
                .iter()
                .filter(|(h, _)| h.as_str() != "hash_0000")
                .min_by_key(|(_, tick)| **tick)
                .map(|(h, _)| h.clone());
            let Some(h) = oldest else {
                break;
            };
            legacy_hashes.remove(&h);
            let stale: Vec<String> = legacy_aliases
                .iter()
                .filter(|(_, v)| v.eq_ignore_ascii_case(&h))
                .map(|(id, _)| id.clone())
                .collect();
            for id in stale {
                legacy_aliases.remove(&id);
            }
            legacy_evicted += 1;
        }
        let legacy_us = t_legacy.elapsed().as_micros();

        let mut lru = ThumbLru::default();
        let mut rev: rustc_hash::FxHashMap<String, Vec<String>> = rustc_hash::FxHashMap::default();
        let mut aliases: rustc_hash::FxHashMap<String, String> = rustc_hash::FxHashMap::default();
        for i in 0..TOTAL {
            let h = format!("hash_{i:04}");
            let d = format!("doc_{i:04}");
            lru.touch(ThumbKey::Hash(h.clone()), i as u64);
            aliases.insert(d.clone(), h.clone());
            rev.entry(h).or_default().push(d);
        }

        let t_opt = std::time::Instant::now();
        let mut opt_evicted = 0_usize;
        for _ in 0..EVICT {
            let Some(ThumbKey::Hash(h)) = lru.pop_oldest_except(Some("hash_0000"), None) else {
                break;
            };
            if let Some(docs) = rev.remove(&h) {
                for id in docs {
                    aliases.remove(&id);
                }
            }
            opt_evicted += 1;
        }
        let opt_us = t_opt.elapsed().as_micros();

        assert_eq!(opt_evicted, legacy_evicted);
        assert_eq!(aliases.len(), legacy_aliases.len());
        println!(
            "[perf] thumb_lru ({TOTAL} entries, {EVICT} evictions): legacy={} µs, optimized={} µs (speedup {:.1}x)",
            legacy_us,
            opt_us,
            legacy_us as f64 / opt_us.max(1) as f64
        );
        assert!(
            opt_us * 5 < legacy_us,
            "se esperaba >=5x mejora: legacy={legacy_us} µs, optimized={opt_us} µs"
        );
    }

    #[test]
    fn sample_edge_colors_skips_outer_antialias_border() {
        let w = 64;
        let h = 64;
        let mut rgba = vec![0_u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let idx = (y * w + x) * 4;
                let (r, g, b) = if y == 0 || y == h - 1 || x == 0 || x == w - 1 {
                    (255, 255, 255)
                } else if y < h / 2 {
                    (12, 24, 48)
                } else {
                    (20, 30, 52)
                };
                rgba[idx..idx + 4].copy_from_slice(&[r, g, b, 255]);
            }
        }
        let img = woffices_core::RasterImage {
            width: w,
            height: h,
            rgba,
        };
        let [top, bottom] = sample_edge_colors(&img).expect("should sample edge colors");
        assert_eq!(top, egui::Color32::from_rgb(12, 24, 48));
        assert_eq!(bottom, egui::Color32::from_rgb(20, 30, 52));
    }

    #[test]
    fn sample_edge_colors_rejects_empty_or_truncated_buffers() {
        assert_eq!(
            sample_edge_colors(&woffices_core::RasterImage {
                width: 0,
                height: 10,
                rgba: Vec::new(),
            }),
            None
        );
        assert_eq!(
            sample_edge_colors(&woffices_core::RasterImage {
                width: 10,
                height: 10,
                rgba: vec![0; 16],
            }),
            None
        );
    }
}
