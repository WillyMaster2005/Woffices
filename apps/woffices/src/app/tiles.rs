//! Caché LRU y planificador de *tiles* para renderizado nítido en zoom alto (`200%–400%`).

use std::collections::{BTreeMap, HashSet};

use eframe::egui::{self, Vec2};
use rustc_hash::FxHashMap;
use woffices_core::TileRect;
use woffices_pdf::{TILE_ACTIVATE_PIXELS, TILE_BASE_MAX_PIXELS};
use woffices_ui::reader::PageTileView;

/// Presupuesto máximo global de píxeles en GPU para *tiles* (~48 MB en RGBA8).
pub(super) const MAX_TILE_PIXELS: usize = 12_000_000;
/// Tope de peticiones `RenderTile` simultáneas en vuelo para no saturar al worker.
pub(super) const MAX_TILES_IN_FLIGHT: usize = 8;

/// `true` cuando la hoja física supera `TILE_ACTIVATE_PIXELS` y no está rotada.
#[must_use]
pub(super) fn should_use_tiles(
    page_size_pt: Vec2,
    zoom: f32,
    ppp: f32,
    rotation_quarter_turns: u8,
) -> bool {
    if !rotation_quarter_turns.is_multiple_of(4) {
        return false;
    }
    let scale = zoom.clamp(0.25, 4.0) * ppp.clamp(0.5, 4.0);
    let full_px = (page_size_pt.x.max(1.0) * scale) * (page_size_pt.y.max(1.0) * scale);
    full_px > TILE_ACTIVATE_PIXELS
}

/// Zoom efectivo para la capa base de página completa cuando los *tiles* están activos.
#[must_use]
pub(super) fn base_layer_zoom(page_size_pt: Vec2, zoom: f32, ppp: f32) -> f32 {
    let clamped_zoom = zoom.clamp(0.25, 4.0);
    let scale = clamped_zoom * ppp.clamp(0.5, 4.0);
    let full_px = (page_size_pt.x.max(1.0) * scale) * (page_size_pt.y.max(1.0) * scale);
    if full_px > TILE_BASE_MAX_PIXELS {
        clamped_zoom * (TILE_BASE_MAX_PIXELS / full_px).sqrt()
    } else {
        clamped_zoom
    }
}

/// Calcula los *tiles* que cubren `[vis_min..vis_max]` en píxeles físicos de la
/// página (`full_w × full_h`), más `margin_tiles` de margen, ordenados por
/// distancia al centro visible.
#[must_use]
#[expect(
    clippy::too_many_arguments,
    reason = "recibe dimensiones de hoja, caja visible en píxeles, tamaño de tile y margen"
)]
pub(super) fn plan_visible_tiles(
    full_w: u32,
    full_h: u32,
    vis_min_x: f32,
    vis_min_y: f32,
    vis_max_x: f32,
    vis_max_y: f32,
    tile_size: u32,
    margin_tiles: u32,
) -> Vec<TileRect> {
    if full_w == 0
        || full_h == 0
        || tile_size == 0
        || vis_max_x <= vis_min_x
        || vis_max_y <= vis_min_y
    {
        return Vec::new();
    }
    let cols = full_w.div_ceil(tile_size);
    let rows = full_h.div_ceil(tile_size);
    let min_x = vis_min_x.clamp(0.0, full_w as f32);
    let min_y = vis_min_y.clamp(0.0, full_h as f32);
    let max_x = vis_max_x.clamp(0.0, full_w as f32);
    let max_y = vis_max_y.clamp(0.0, full_h as f32);
    if max_x <= min_x || max_y <= min_y {
        return Vec::new();
    }

    let c0 = ((min_x / tile_size as f32).floor() as u32).saturating_sub(margin_tiles);
    let r0 = ((min_y / tile_size as f32).floor() as u32).saturating_sub(margin_tiles);
    let c1 = (((max_x - 1.0).max(0.0) / tile_size as f32).floor() as u32)
        .saturating_add(margin_tiles)
        .min(cols - 1);
    let r1 = (((max_y - 1.0).max(0.0) / tile_size as f32).floor() as u32)
        .saturating_add(margin_tiles)
        .min(rows - 1);

    let center_x = (min_x + max_x) * 0.5;
    let center_y = (min_y + max_y) * 0.5;
    let mut tiles = Vec::with_capacity(((c1 - c0 + 1) * (r1 - r0 + 1)) as usize);
    for row in r0..=r1 {
        let y = row * tile_size;
        let height = tile_size.min(full_h - y);
        for col in c0..=c1 {
            let x = col * tile_size;
            let width = tile_size.min(full_w - x);
            if width > 0 && height > 0 {
                tiles.push(TileRect {
                    x,
                    y,
                    width,
                    height,
                });
            }
        }
    }
    tiles.sort_by(|a, b| {
        let da = (a.x as f32 + a.width as f32 * 0.5 - center_x).powi(2)
            + (a.y as f32 + a.height as f32 * 0.5 - center_y).powi(2);
        let db = (b.x as f32 + b.width as f32 * 0.5 - center_x).powi(2)
            + (b.y as f32 + b.height as f32 * 0.5 - center_y).powi(2);
        da.total_cmp(&db)
    });
    tiles
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
struct TileKey {
    page: usize,
    x: u32,
    y: u32,
}

/// Caché global de *tiles* en GPU acotada por [`MAX_TILE_PIXELS`] con LRU `O(log N)`.
#[derive(Default)]
pub(super) struct TileCache {
    by_page: FxHashMap<usize, Vec<PageTileView>>,
    last_used: FxHashMap<TileKey, u64>,
    lru: BTreeMap<(u64, TileKey), ()>,
    total_pixels: usize,
    tick: u64,
    pub(super) pending: HashSet<(usize, TileRect)>,
    skipped_pages: HashSet<usize>,
    generation: u64,
    zoom_bits: u32,
    ppp_bits: u32,
}

impl TileCache {
    pub(super) fn by_page(&self) -> &FxHashMap<usize, Vec<PageTileView>> {
        &self.by_page
    }

    pub(super) fn is_skipped(&self, page: usize) -> bool {
        self.skipped_pages.contains(&page)
    }

    pub(super) fn mark_skipped(&mut self, page: usize) {
        self.skipped_pages.insert(page);
    }

    pub(super) fn clear(&mut self) {
        if self.by_page.is_empty() && self.pending.is_empty() && self.skipped_pages.is_empty() {
            return;
        }
        self.by_page.clear();
        self.last_used.clear();
        self.lru.clear();
        self.pending.clear();
        self.skipped_pages.clear();
        self.total_pixels = 0;
    }

    /// Reinicia el caché cuando cambian `generation`, `zoom` o `ppp`.
    pub(super) fn sync_context(&mut self, generation: u64, zoom: f32, ppp: f32) {
        let zoom_bits = zoom.to_bits();
        let ppp_bits = ppp.to_bits();
        if self.generation != generation || self.zoom_bits != zoom_bits || self.ppp_bits != ppp_bits
        {
            self.clear();
            self.generation = generation;
            self.zoom_bits = zoom_bits;
            self.ppp_bits = ppp_bits;
        }
    }

    pub(super) fn matches_context(&self, generation: u64, zoom: f32, ppp: f32) -> bool {
        self.generation == generation
            && self.zoom_bits == zoom.to_bits()
            && self.ppp_bits == ppp.to_bits()
    }

    pub(super) fn next_tick(&mut self) -> u64 {
        self.tick = self.tick.wrapping_add(1);
        self.tick
    }

    /// Devuelve `true` y actualiza la antigüedad LRU si el *tile* ya está en caché.
    pub(super) fn touch_if_present(&mut self, page: usize, rect: TileRect, tick: u64) -> bool {
        let key = TileKey {
            page,
            x: rect.x,
            y: rect.y,
        };
        let Some(&prev) = self.last_used.get(&key) else {
            return false;
        };
        if prev != tick {
            self.lru.remove(&(prev, key));
            self.lru.insert((tick, key), ());
            self.last_used.insert(key, tick);
        }
        true
    }

    pub(super) fn insert(
        &mut self,
        page: usize,
        rect: TileRect,
        full_width: u32,
        full_height: u32,
        texture: egui::TextureHandle,
    ) {
        self.pending.remove(&(page, rect));
        let key = TileKey {
            page,
            x: rect.x,
            y: rect.y,
        };
        let new_px = (rect.width as usize).saturating_mul(rect.height as usize);
        let tick = self.next_tick();

        if let Some(prev_tick) = self.last_used.insert(key, tick) {
            self.lru.remove(&(prev_tick, key));
            if let Some(list) = self.by_page.get_mut(&page)
                && let Some(pos) = list
                    .iter()
                    .position(|t| t.rect_px[0] == rect.x && t.rect_px[1] == rect.y)
            {
                let old = list.remove(pos);
                let old_px = (old.rect_px[2] as usize).saturating_mul(old.rect_px[3] as usize);
                self.total_pixels = self.total_pixels.saturating_sub(old_px);
            }
        }
        self.lru.insert((tick, key), ());
        self.by_page.entry(page).or_default().push(PageTileView {
            rect_px: [rect.x, rect.y, rect.width, rect.height],
            full_size_px: [full_width, full_height],
            texture,
        });
        self.total_pixels = self.total_pixels.saturating_add(new_px);
        self.evict_over_budget(MAX_TILE_PIXELS);
    }

    fn evict_over_budget(&mut self, max_pixels: usize) {
        while self.total_pixels > max_pixels {
            let Some(&entry) = self.lru.keys().next() else {
                break;
            };
            self.lru.remove(&entry);
            let key = entry.1;
            self.last_used.remove(&key);
            if let Some(list) = self.by_page.get_mut(&key.page) {
                if let Some(pos) = list
                    .iter()
                    .position(|t| t.rect_px[0] == key.x && t.rect_px[1] == key.y)
                {
                    let removed = list.remove(pos);
                    let px =
                        (removed.rect_px[2] as usize).saturating_mul(removed.rect_px[3] as usize);
                    self.total_pixels = self.total_pixels.saturating_sub(px);
                }
                if list.is_empty() {
                    self.by_page.remove(&key.page);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_math_covers_page_edges_without_gaps_or_overlap() {
        for (fw, fh) in [(595_u32, 842_u32), (1001, 777), (2380, 3368)] {
            let tiles = plan_visible_tiles(fw, fh, 0.0, 0.0, fw as f32, fh as f32, 512, 0);
            let area: u64 = tiles
                .iter()
                .map(|t| u64::from(t.width) * u64::from(t.height))
                .sum();
            assert_eq!(area, u64::from(fw) * u64::from(fh));
            for i in 0..tiles.len() {
                let a = tiles[i];
                assert!(a.x + a.width <= fw && a.y + a.height <= fh);
                for b in &tiles[i + 1..] {
                    let ox = a.x < b.x + b.width && b.x < a.x + a.width;
                    let oy = a.y < b.y + b.height && b.y < a.y + a.height;
                    assert!(!(ox && oy), "solape entre {a:?} y {b:?}");
                }
            }
        }
    }

    #[test]
    fn plan_visible_tiles_orders_by_center_and_respects_margin() {
        let tiles = plan_visible_tiles(2048, 2048, 600.0, 600.0, 900.0, 900.0, 512, 1);
        assert_eq!(
            tiles.first().copied(),
            Some(TileRect {
                x: 512,
                y: 512,
                width: 512,
                height: 512,
            })
        );
        // Con margen 1 alrededor de la celda (1,1), cubre las celdas 0..=2 × 0..=2.
        assert_eq!(tiles.len(), 9);
    }

    #[test]
    fn tile_cache_lru_caps_pixels_and_evicts_oldest() {
        let ctx = egui::Context::default();
        let make_tex = |name: &str| {
            ctx.load_texture(
                name,
                egui::ColorImage::new([1, 1], egui::Color32::WHITE),
                egui::TextureOptions::LINEAR,
            )
        };
        let mut cache = TileCache::default();
        cache.sync_context(1, 3.0, 1.0);
        // 50 tiles de 512×512 = 13.1 Mpx > 12 Mpx; debe evictar los más antiguos.
        for i in 0..50_u32 {
            let rect = TileRect {
                x: i * 512,
                y: 0,
                width: 512,
                height: 512,
            };
            cache.insert(0, rect, 30_000, 512, make_tex(&format!("t{i}")));
        }
        assert!(cache.total_pixels <= MAX_TILE_PIXELS);
        assert!(!cache.touch_if_present(
            0,
            TileRect {
                x: 0,
                y: 0,
                width: 512,
                height: 512,
            },
            999
        ));
        assert!(cache.touch_if_present(
            0,
            TileRect {
                x: 49 * 512,
                y: 0,
                width: 512,
                height: 512,
            },
            999
        ));
    }

    #[test]
    fn should_use_tiles_and_base_zoom_respect_threshold_and_rotation() {
        let a4 = Vec2::new(595.0, 842.0);
        assert!(!should_use_tiles(a4, 1.0, 1.0, 0));
        assert!(!should_use_tiles(a4, 2.0, 1.0, 0));
        assert!(should_use_tiles(a4, 3.0, 1.0, 0));
        assert!(!should_use_tiles(a4, 3.0, 1.0, 1));
        let capped = base_layer_zoom(a4, 4.0, 1.5);
        assert!(capped < 4.0 && capped > 0.5);
    }
}
