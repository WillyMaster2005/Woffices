//! Caché persistente en disco de portadas de biblioteca (`<data_dir>/cache/thumbs/`).
//!
//! Cada portada se guarda indexada por el hash `BLAKE3` del contenido del PDF
//! (`<xx>/<hash>_240x312.jpg`, JPEG calidad 85) para evitar re-renderizar la
//! página 1 con PDFium en cada arranque, compartir portadas entre duplicados y
//! sobrevivir a archivos movidos o renombrados.
//!
//! Todas las lecturas, escrituras atómicas y podas de huérfanos/LRU ocurren en
//! un único hilo explícito (`woffices-thumb-cache`) con canales `mpsc`.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::SystemTime;

use image::codecs::jpeg::JpegEncoder;
use woffices_core::RasterImage;

/// Ancho máximo en píxeles de las portadas cacheadas.
pub const THUMB_MAX_WIDTH: u32 = 240;
/// Alto máximo en píxeles de las portadas cacheadas.
pub const THUMB_MAX_HEIGHT: u32 = 312;
/// Límite total de tamaño en disco (512 MiB, `05-datos-y-configuracion.md` §9).
pub const THUMB_CACHE_MAX_BYTES: u64 = 512 * 1024 * 1024;

const THUMB_JPEG_QUALITY: u8 = 85;
const THUMB_FILE_SUFFIX: &str = "_240x312.jpg";

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Estadísticas agregadas de la caché de portadas en disco (sin rutas personales).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ThumbCacheStats {
    /// Número de portadas JPEG válidas presentes en `cache/thumbs/`.
    pub files: usize,
    /// Tamaño total ocupado en bytes por dichas portadas.
    pub bytes: u64,
}

/// Resultado devuelto por el hilo de caché de portadas hacia la UI.
pub enum ThumbCacheEvent {
    /// Se encontró y decodificó la portada desde disco.
    Hit {
        document_id: String,
        content_hash: String,
        image: RasterImage,
    },
    /// No existe portada válida en disco; debe renderizarse con PDFium.
    Miss { document_id: String },
    /// Recuento y tamaño actual en disco calculado en segundo plano.
    Stats(ThumbCacheStats),
    /// Resultado tras vaciar la caché de portadas.
    Cleared {
        removed: usize,
        stats: ThumbCacheStats,
    },
}

enum ThumbCacheCommand {
    Load {
        document_id: String,
        content_hash: String,
    },
    Save {
        content_hash: String,
        image: RasterImage,
    },
    Prune {
        live_hashes: HashSet<String>,
        max_bytes: u64,
    },
    Stats,
    Clear,
}

/// Trabajador en segundo plano para leer, persistir y podar portadas en disco.
pub struct ThumbCacheWorker {
    tx: Sender<ThumbCacheCommand>,
    rx: Receiver<ThumbCacheEvent>,
}

impl ThumbCacheWorker {
    /// Inicia el hilo `woffices-thumb-cache`. Devuelve `None` si el SO no
    /// permitió crear el hilo, en cuyo caso la app cae sin error a PDFium.
    #[must_use]
    pub fn spawn(data_dir: PathBuf) -> Option<Self> {
        let (cmd_tx, cmd_rx) = mpsc::channel::<ThumbCacheCommand>();
        let (evt_tx, evt_rx) = mpsc::channel::<ThumbCacheEvent>();
        let spawned = thread::Builder::new()
            .name("woffices-thumb-cache".to_owned())
            .spawn(move || {
                while let Ok(cmd) = cmd_rx.recv() {
                    match cmd {
                        ThumbCacheCommand::Load {
                            document_id,
                            content_hash,
                        } => {
                            let event = match load_cached_thumbnail(&data_dir, &content_hash) {
                                Some(image) => ThumbCacheEvent::Hit {
                                    document_id,
                                    content_hash,
                                    image,
                                },
                                None => ThumbCacheEvent::Miss { document_id },
                            };
                            if evt_tx.send(event).is_err() {
                                break;
                            }
                        }
                        ThumbCacheCommand::Save {
                            content_hash,
                            image,
                        } => {
                            let _ = save_cached_thumbnail(&data_dir, &content_hash, &image);
                        }
                        ThumbCacheCommand::Prune {
                            live_hashes,
                            max_bytes,
                        } => {
                            let _ = prune_cache(&data_dir, &live_hashes, max_bytes);
                        }
                        ThumbCacheCommand::Stats => {
                            let stats = cache_stats(&data_dir);
                            if evt_tx.send(ThumbCacheEvent::Stats(stats)).is_err() {
                                break;
                            }
                        }
                        ThumbCacheCommand::Clear => {
                            let removed = clear_cache(&data_dir).unwrap_or(0);
                            let stats = cache_stats(&data_dir);
                            if evt_tx
                                .send(ThumbCacheEvent::Cleared { removed, stats })
                                .is_err()
                            {
                                break;
                            }
                        }
                    }
                }
            });
        spawned.ok().map(|_| Self {
            tx: cmd_tx,
            rx: evt_rx,
        })
    }

    /// Solicita buscar una portada en disco para `document_id`.
    pub fn request_load(&self, document_id: String, content_hash: String) -> bool {
        self.tx
            .send(ThumbCacheCommand::Load {
                document_id,
                content_hash,
            })
            .is_ok()
    }

    /// Encola el guardado atómico de una portada recién renderizada por PDFium.
    pub fn save(&self, content_hash: String, image: RasterImage) {
        let _ = self.tx.send(ThumbCacheCommand::Save {
            content_hash,
            image,
        });
    }

    /// Encola la limpieza de huérfanos y el recorte LRU al límite `max_bytes`.
    pub fn prune(&self, live_hashes: HashSet<String>, max_bytes: u64) {
        let _ = self.tx.send(ThumbCacheCommand::Prune {
            live_hashes,
            max_bytes,
        });
    }

    /// Solicita calcular en segundo plano el recuento y tamaño total en disco.
    pub fn request_stats(&self) {
        let _ = self.tx.send(ThumbCacheCommand::Stats);
    }

    /// Encola el vaciado completo de la caché de portadas en disco.
    pub fn clear(&self) {
        let _ = self.tx.send(ThumbCacheCommand::Clear);
    }

    /// Drena sin bloquear el siguiente evento disponible del hilo de caché.
    pub fn try_recv(&self) -> Result<ThumbCacheEvent, mpsc::TryRecvError> {
        self.rx.try_recv()
    }
}

/// Directorio raíz de las portadas cacheadas.
#[must_use]
pub fn thumbs_root(data_dir: &Path) -> PathBuf {
    data_dir.join("cache").join("thumbs")
}

/// Ruta en disco de la portada para `content_hash`.
///
/// Devuelve `None` si el hash es demasiado corto o contiene caracteres que no
/// sean hexadecimales ASCII, impidiendo recorridos de directorio.
#[must_use]
pub fn thumbnail_path(data_dir: &Path, content_hash: &str) -> Option<PathBuf> {
    if content_hash.len() < 4 || !content_hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let normalized = content_hash.to_ascii_lowercase();
    let shard = &normalized[..2];
    Some(
        thumbs_root(data_dir)
            .join(shard)
            .join(format!("{normalized}{THUMB_FILE_SUFFIX}")),
    )
}

/// Codifica una imagen `RGBA` en JPEG RGB con calidad calibrada para portadas.
fn encode_jpeg(image: &RasterImage) -> Option<Vec<u8>> {
    if image.width == 0 || image.height == 0 {
        return None;
    }
    let pixel_count = image.width.checked_mul(image.height)?;
    let expected_len = pixel_count.checked_mul(4)?;
    if image.rgba.len() != expected_len {
        return None;
    }
    let width = u16::try_from(image.width).ok()?;
    let height = u16::try_from(image.height).ok()?;

    let mut rgb = Vec::with_capacity(pixel_count.checked_mul(3)?);
    for px in image.rgba.as_chunks::<4>().0 {
        rgb.push(px[0]);
        rgb.push(px[1]);
        rgb.push(px[2]);
    }

    let mut out = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut out, THUMB_JPEG_QUALITY);
    encoder
        .encode(
            &rgb,
            u32::from(width),
            u32::from(height),
            image::ExtendedColorType::Rgb8,
        )
        .ok()?;
    Some(out)
}

/// Decodifica una portada JPEG de disco a `RasterImage` (`RGBA`).
fn decode_jpeg(bytes: &[u8]) -> Option<RasterImage> {
    let decoded = image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg).ok()?;
    let rgba = decoded.to_rgba8();
    let width = rgba.width() as usize;
    let height = rgba.height() as usize;
    if width == 0 || height == 0 {
        return None;
    }
    Some(RasterImage {
        width,
        height,
        rgba: rgba.into_raw(),
    })
}

/// Lee una portada desde disco; si el archivo está corrupto lo elimina para
/// que PDFium genere una copia limpia en el siguiente paso.
pub fn load_cached_thumbnail(data_dir: &Path, content_hash: &str) -> Option<RasterImage> {
    let path = thumbnail_path(data_dir, content_hash)?;
    let bytes = fs::read(&path).ok()?;
    match decode_jpeg(&bytes) {
        Some(image) => Some(image),
        None => {
            let _ = fs::remove_file(&path);
            None
        }
    }
}

/// Guarda atómicamente una portada JPEG en su subcarpeta shard.
pub fn save_cached_thumbnail(
    data_dir: &Path,
    content_hash: &str,
    image: &RasterImage,
) -> std::io::Result<bool> {
    let Some(path) = thumbnail_path(data_dir, content_hash) else {
        return Ok(false);
    };
    let Some(parent) = path.parent() else {
        return Ok(false);
    };
    let Some(bytes) = encode_jpeg(image) else {
        return Ok(false);
    };
    fs::create_dir_all(parent)?;
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("thumb.jpg");
    let tmp = parent.join(format!("{file_name}.{}.{seq}.tmp", std::process::id()));
    if let Err(err) = fs::write(&tmp, &bytes) {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    // En Windows `rename` puede fallar si el destino ya existe.
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
    if let Err(err) = fs::rename(&tmp, &path) {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(true)
}

/// Elimina temporales huérfanos, portadas cuyo hash ya no existe en el
/// catálogo y las más antiguas si el total supera `max_bytes`.
pub fn prune_cache(
    data_dir: &Path,
    live_hashes: &HashSet<String>,
    max_bytes: u64,
) -> std::io::Result<usize> {
    let root = thumbs_root(data_dir);
    let Ok(shards) = fs::read_dir(&root) else {
        return Ok(0);
    };

    let mut removed = 0_usize;
    let mut kept: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total_bytes = 0_u64;

    for shard_entry in shards.flatten() {
        let shard_path = shard_entry.path();
        if !shard_entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let Ok(files) = fs::read_dir(&shard_path) else {
            continue;
        };
        for file_entry in files.flatten() {
            if !file_entry.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            let path = file_entry.path();
            let name = file_entry.file_name();
            let Some(name_str) = name.to_str() else {
                continue;
            };
            if name_str.ends_with(".tmp") {
                if fs::remove_file(&path).is_ok() {
                    removed += 1;
                }
                continue;
            }
            let Some(hash) = name_str.strip_suffix(THUMB_FILE_SUFFIX) else {
                continue;
            };
            if !live_hashes.contains(hash) {
                if fs::remove_file(&path).is_ok() {
                    removed += 1;
                }
                continue;
            }
            if let Ok(meta) = file_entry.metadata() {
                let len = meta.len();
                let ts = meta
                    .accessed()
                    .ok()
                    .zip(meta.modified().ok())
                    .map(|(a, m)| a.max(m))
                    .or_else(|| meta.modified().ok())
                    .unwrap_or(SystemTime::UNIX_EPOCH);
                total_bytes = total_bytes.saturating_add(len);
                kept.push((path, len, ts));
            }
        }
    }

    if total_bytes > max_bytes {
        kept.sort_by_key(|(_, _, ts)| *ts);
        for (path, len, _) in kept {
            if total_bytes <= max_bytes {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                total_bytes = total_bytes.saturating_sub(len);
                removed += 1;
            }
        }
    }

    Ok(removed)
}

/// Calcula el número de portadas JPEG y su peso total en `cache/thumbs/`.
#[must_use]
pub fn cache_stats(data_dir: &Path) -> ThumbCacheStats {
    let root = thumbs_root(data_dir);
    let Ok(shards) = fs::read_dir(&root) else {
        return ThumbCacheStats::default();
    };
    let mut stats = ThumbCacheStats::default();
    for shard_entry in shards.flatten() {
        if !shard_entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let Ok(files) = fs::read_dir(shard_entry.path()) else {
            continue;
        };
        for file_entry in files.flatten() {
            if !file_entry.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            let name = file_entry.file_name();
            if name
                .to_str()
                .is_some_and(|s| s.ends_with(THUMB_FILE_SUFFIX))
                && let Ok(meta) = file_entry.metadata()
            {
                stats.files = stats.files.saturating_add(1);
                stats.bytes = stats.bytes.saturating_add(meta.len());
            }
        }
    }
    stats
}

/// Elimina todas las portadas cacheadas y temporales bajo `cache/thumbs/`.
pub fn clear_cache(data_dir: &Path) -> std::io::Result<usize> {
    let root = thumbs_root(data_dir);
    let Ok(shards) = fs::read_dir(&root) else {
        return Ok(0);
    };
    let mut removed = 0_usize;
    for shard_entry in shards.flatten() {
        let shard_path = shard_entry.path();
        if !shard_entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        if let Ok(files) = fs::read_dir(&shard_path) {
            for file_entry in files.flatten() {
                if !file_entry.file_type().is_ok_and(|t| t.is_file()) {
                    continue;
                }
                let name = file_entry.file_name();
                let is_cache_file = name
                    .to_str()
                    .is_some_and(|s| s.ends_with(THUMB_FILE_SUFFIX) || s.ends_with(".tmp"));
                if is_cache_file && fs::remove_file(file_entry.path()).is_ok() {
                    removed += 1;
                }
            }
        }
        let _ = fs::remove_dir(&shard_path);
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn unique_temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "woffices_thumb_cache_{label}_{}_{}",
            std::process::id(),
            TMP_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample_image(r: u8, g: u8, b: u8) -> RasterImage {
        let width = 32;
        let height = 42;
        let mut rgba = Vec::with_capacity(width * height * 4);
        for _ in 0..(width * height) {
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
        RasterImage {
            width,
            height,
            rgba,
        }
    }

    #[test]
    fn thumbnail_path_validates_hash_and_shards_by_prefix() {
        let root = Path::new(r"C:\data");
        assert!(thumbnail_path(root, "").is_none());
        assert!(thumbnail_path(root, "../abc").is_none());
        assert!(thumbnail_path(root, "zzzz").is_none());
        let p = thumbnail_path(root, "A3F90123").unwrap();
        assert!(p.ends_with(Path::new("a3").join("a3f90123_240x312.jpg")));
    }

    #[test]
    fn saves_loads_and_removes_corrupt_cached_thumbnail() {
        let dir = unique_temp_dir("roundtrip");
        let hash = "deadbeef01234567";
        let image = sample_image(200, 100, 50);

        assert!(load_cached_thumbnail(&dir, hash).is_none());
        assert!(save_cached_thumbnail(&dir, hash, &image).unwrap());

        let loaded = load_cached_thumbnail(&dir, hash).unwrap();
        assert_eq!(loaded.width, image.width);
        assert_eq!(loaded.height, image.height);
        assert!((i16::from(loaded.rgba[0]) - 200).abs() <= 10);

        let path = thumbnail_path(&dir, hash).unwrap();
        fs::write(&path, b"not-a-jpeg").unwrap();
        assert!(load_cached_thumbnail(&dir, hash).is_none());
        assert!(!path.exists(), "el archivo corrupto debe borrarse");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn prune_removes_orphans_tmp_and_enforces_size_limit() {
        let dir = unique_temp_dir("prune");
        let img = sample_image(40, 80, 160);
        let h_keep_a = "aa11000000000001";
        let h_keep_b = "bb22000000000002";
        let h_orphan = "cc33000000000003";

        save_cached_thumbnail(&dir, h_keep_a, &img).unwrap();
        thread::sleep(Duration::from_millis(20));
        save_cached_thumbnail(&dir, h_keep_b, &img).unwrap();
        save_cached_thumbnail(&dir, h_orphan, &img).unwrap();

        let tmp = thumbnail_path(&dir, h_keep_a)
            .unwrap()
            .with_extension("jpg.99.tmp");
        fs::write(&tmp, b"stale").unwrap();

        let mut live = HashSet::new();
        live.insert(h_keep_a.to_owned());
        live.insert(h_keep_b.to_owned());

        let removed = prune_cache(&dir, &live, u64::MAX).unwrap();
        assert_eq!(removed, 2);
        assert!(thumbnail_path(&dir, h_keep_a).unwrap().exists());
        assert!(thumbnail_path(&dir, h_keep_b).unwrap().exists());
        assert!(!thumbnail_path(&dir, h_orphan).unwrap().exists());
        assert!(!tmp.exists());

        let size_b = fs::metadata(thumbnail_path(&dir, h_keep_b).unwrap())
            .unwrap()
            .len();
        let evicted = prune_cache(&dir, &live, size_b).unwrap();
        assert_eq!(evicted, 1);
        assert!(!thumbnail_path(&dir, h_keep_a).unwrap().exists());
        assert!(thumbnail_path(&dir, h_keep_b).unwrap().exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn worker_reports_miss_then_hit_after_save() {
        let dir = unique_temp_dir("worker");
        let worker = ThumbCacheWorker::spawn(dir.clone()).unwrap();
        let hash = "f00dbabe12345678".to_owned();

        assert!(worker.request_load("doc1".to_owned(), hash.clone()));
        let deadline = Instant::now() + Duration::from_secs(3);
        let first = loop {
            if let Ok(ev) = worker.try_recv() {
                break ev;
            }
            assert!(Instant::now() < deadline, "timeout esperando Miss");
            thread::sleep(Duration::from_millis(5));
        };
        assert!(matches!(first, ThumbCacheEvent::Miss { document_id } if document_id == "doc1"));

        worker.save(hash.clone(), sample_image(12, 34, 56));
        assert!(worker.request_load("doc1".to_owned(), hash));
        let deadline = Instant::now() + Duration::from_secs(3);
        let second = loop {
            if let Ok(ev) = worker.try_recv() {
                break ev;
            }
            assert!(Instant::now() < deadline, "timeout esperando Hit");
            thread::sleep(Duration::from_millis(5));
        };
        assert!(
            matches!(second, ThumbCacheEvent::Hit { document_id, .. } if document_id == "doc1")
        );

        drop(worker);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cache_stats_and_clear_remove_all_thumbnails() {
        let dir = unique_temp_dir("stats_clear");
        assert_eq!(cache_stats(&dir), ThumbCacheStats::default());

        let img = sample_image(15, 25, 35);
        save_cached_thumbnail(&dir, "1111000000000001", &img).unwrap();
        save_cached_thumbnail(&dir, "2222000000000002", &img).unwrap();

        let before = cache_stats(&dir);
        assert_eq!(before.files, 2);
        assert!(before.bytes > 0);

        let removed = clear_cache(&dir).unwrap();
        assert_eq!(removed, 2);
        assert_eq!(cache_stats(&dir), ThumbCacheStats::default());

        let _ = fs::remove_dir_all(&dir);
    }
}
