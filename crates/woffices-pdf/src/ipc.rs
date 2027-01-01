//! Protocolo IPC binario enmarcado entre el proceso principal y `--pdf-worker`.
//!
//! Cada trama tiene la forma:
//! `[magic: 4 bytes "WPF1"][header_len: u32 LE][payload_len: u32 LE][header JSON][payload binario]`
//!
//! Los metadatos estructurados viajan en JSON (`serde_json`) y los buffers grandes
//! (píxeles RGBA8 y bytes PDF en memoria) viajan crudos en el payload binario para
//! evitar el coste y la inflación de codificar megabytes en JSON.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use woffices_core::{
    DocumentInfo, DocumentMetadata, ExtractedDocument, PageAnnotation, PageObjects, PageText,
    PdfRect, PrintJob, RasterImage, ReaderTheme, RenderQuality, RenderedPage, RenderedTile,
    TextHit, TileRect,
};

use crate::engine::{RenderRequest, RenderResponse};

/// Firma mágica de versión 1 para tramas JSON + payload inline en el pipe.
const FRAME_MAGIC: [u8; 4] = *b"WPF1";
/// Firma mágica compacta para `IpcRequest::UpdateState` (28 bytes fijos, sin JSON).
const UPDATE_STATE_MAGIC: [u8; 4] = *b"WPU1";
/// Firma mágica de liberación de segmento de memoria compartida (12 bytes fijos).
const RELEASE_SHM_MAGIC: [u8; 4] = *b"WPR1";
/// Firma mágica para cabecera JSON + payload entregado por memoria compartida Win32.
#[cfg(target_os = "windows")]
const SHM_FRAME_MAGIC: [u8; 4] = *b"WPS1";
/// Umbral mínimo (4 MiB) para entregar el payload por memoria compartida en lugar del pipe.
#[cfg(target_os = "windows")]
const SHM_THRESHOLD_BYTES: usize = 4 * 1024 * 1024;
/// Tope defensivo para la cabecera JSON (128 MiB; cubre textos extraídos muy largos).
const MAX_HEADER_BYTES: usize = 128 * 1024 * 1024;
/// Tope defensivo para el payload binario (280 MiB; cubre 8192×8192 RGBA y PDFs de 128 MiB).
const MAX_PAYLOAD_BYTES: usize = 280 * 1024 * 1024;
/// Tope defensivo para el nombre UTF-8 del segmento de memoria compartida.
#[cfg(target_os = "windows")]
const MAX_SHM_NAME_BYTES: usize = 256;

/// Tabla de segmentos de memoria compartida salientes retenidos hasta recibir `WPR1`.
#[derive(Clone, Default)]
pub(crate) struct ShmPool {
    #[cfg(target_os = "windows")]
    inner: Arc<Mutex<HashMap<u64, shm::ShmMapping>>>,
    #[cfg(not(target_os = "windows"))]
    _unused: (),
}

impl ShmPool {
    #[cfg(target_os = "windows")]
    fn insert(&self, id: u64, mapping: shm::ShmMapping) {
        if let Ok(mut map) = self.inner.lock() {
            map.insert(id, mapping);
        }
    }

    pub(crate) fn release(&self, id: u64) {
        #[cfg(target_os = "windows")]
        if let Ok(mut map) = self.inner.lock() {
            map.remove(&id);
        }
        #[cfg(not(target_os = "windows"))]
        let _ = id;
    }

    pub(crate) fn clear(&self) {
        #[cfg(target_os = "windows")]
        if let Ok(mut map) = self.inner.lock() {
            map.clear();
        }
    }
}

/// Escritura compacta de liberación de memoria compartida (`WPR1`).
pub(crate) fn write_release_shm<W: Write>(writer: &mut W, id: u64) -> Result<(), IpcError> {
    writer.write_all(&RELEASE_SHM_MAGIC)?;
    writer.write_all(&id.to_le_bytes())?;
    writer.flush()?;
    Ok(())
}

/// Escribe `UpdateState` en 28 bytes binarios fijos (`WPU1`), evitando `serde_json`.
pub(crate) fn write_update_state_compact<W: Write>(
    writer: &mut W,
    generation: u64,
    visible_range: i64,
    search_generation: u64,
) -> Result<(), IpcError> {
    let mut buf = [0_u8; 28];
    buf[0..4].copy_from_slice(&UPDATE_STATE_MAGIC);
    buf[4..12].copy_from_slice(&generation.to_le_bytes());
    buf[12..20].copy_from_slice(&visible_range.to_le_bytes());
    buf[20..28].copy_from_slice(&search_generation.to_le_bytes());
    writer.write_all(&buf)?;
    writer.flush()?;
    Ok(())
}

#[cfg(target_os = "windows")]
#[expect(
    unsafe_code,
    reason = "Excepción documentada en AGENTS.md §4 y ADR-0021: memoria compartida Win32 para payloads IPC grandes (>= 4 MiB)."
)]
mod shm {
    use std::ffi::c_void;
    use std::ptr::{copy_nonoverlapping, null};
    use std::sync::atomic::{AtomicU64, Ordering};

    const INVALID_HANDLE_VALUE: *mut c_void = (-1_isize) as *mut c_void;
    const PAGE_READWRITE: u32 = 0x04;
    const FILE_MAP_WRITE: u32 = 0x0002;
    const FILE_MAP_READ: u32 = 0x0004;

    static NEXT_SHM_ID: AtomicU64 = AtomicU64::new(1);

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateFileMappingW(
            file: *mut c_void,
            attributes: *const c_void,
            protect: u32,
            max_size_high: u32,
            max_size_low: u32,
            name: *const u16,
        ) -> *mut c_void;
        fn OpenFileMappingW(
            desired_access: u32,
            inherit_handle: i32,
            name: *const u16,
        ) -> *mut c_void;
        fn MapViewOfFile(
            file_mapping: *mut c_void,
            desired_access: u32,
            offset_high: u32,
            offset_low: u32,
            num_bytes: usize,
        ) -> *mut c_void;
        fn UnmapViewOfFile(base_addr: *const c_void) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    /// Mapping de memoria compartida respaldado por el archivo de paginación.
    pub(super) struct ShmMapping {
        handle: usize,
    }

    impl Drop for ShmMapping {
        fn drop(&mut self) {
            if self.handle != 0 {
                // SAFETY: `self.handle` fue devuelto por `CreateFileMappingW` o
                // `OpenFileMappingW` y solo se cierra una vez en `Drop`.
                unsafe {
                    let _ = CloseHandle(self.handle as *mut c_void);
                }
            }
        }
    }

    fn encode_wide_nul(name: &str) -> Vec<u16> {
        let mut wide: Vec<u16> = name.encode_utf16().collect();
        wide.push(0);
        wide
    }

    /// Crea un segmento único, copia `payload` y devuelve `(id, nombre, mapping)`.
    pub(super) fn create_and_write(payload: &[u8]) -> Option<(u64, String, ShmMapping)> {
        let len = payload.len();
        if len == 0 {
            return None;
        }
        let len_u64 = u64::try_from(len).ok()?;
        let high = u32::try_from(len_u64 >> 32).ok()?;
        let low = (len_u64 & 0xffff_ffff) as u32;
        let id = NEXT_SHM_ID.fetch_add(1, Ordering::Relaxed);
        let name = format!("Local\\woffices-shm-{}-{id}", std::process::id());
        let wide = encode_wide_nul(&name);
        // SAFETY: `INVALID_HANDLE_VALUE` solicita memoria respaldada por pagefile,
        // `attributes` es nulo y `wide` termina en NUL.
        let handle = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                null(),
                PAGE_READWRITE,
                high,
                low,
                wide.as_ptr(),
            )
        };
        if handle.is_null() {
            return None;
        }
        let mapping = ShmMapping {
            handle: handle as usize,
        };
        // SAFETY: `handle` es un mapping válido con al menos `len` bytes.
        let ptr = unsafe { MapViewOfFile(handle, FILE_MAP_WRITE, 0, 0, len) };
        if ptr.is_null() {
            return None;
        }
        // SAFETY: `payload` tiene exactamente `len` bytes y `ptr` es una vista
        // escribible exclusiva de `len` bytes que no solapa con `payload`.
        unsafe {
            copy_nonoverlapping(payload.as_ptr(), ptr.cast::<u8>(), len);
            let _ = UnmapViewOfFile(ptr);
        }
        Some((id, name, mapping))
    }

    /// Abre un segmento existente por nombre y copia exactamente `len` bytes.
    pub(super) fn open_and_read(name: &str, len: usize) -> Option<Vec<u8>> {
        let wide = encode_wide_nul(name);
        // SAFETY: `wide` termina en NUL y solo solicitamos acceso de lectura.
        let handle = unsafe { OpenFileMappingW(FILE_MAP_READ, 0, wide.as_ptr()) };
        if handle.is_null() {
            return None;
        }
        let _guard = ShmMapping {
            handle: handle as usize,
        };
        if len == 0 {
            return Some(Vec::new());
        }
        // SAFETY: `handle` es un mapping válido y pedimos una vista de solo lectura
        // de `len` bytes; si el tamaño real es menor, Windows devuelve NULL.
        let ptr = unsafe { MapViewOfFile(handle, FILE_MAP_READ, 0, 0, len) };
        if ptr.is_null() {
            return None;
        }
        // SAFETY: `ptr` es una vista de solo lectura válida de `len` bytes durante
        // esta copia y se desmapea inmediatamente después.
        let out = unsafe {
            let slice = std::slice::from_raw_parts(ptr.cast::<u8>(), len);
            let data = slice.to_vec();
            let _ = UnmapViewOfFile(ptr);
            data
        };
        Some(out)
    }
}

/// Error de lectura, escritura o validación de tramas IPC.
#[derive(Debug, Error)]
pub(crate) enum IpcError {
    #[error("error de E/S en canal IPC: {0}")]
    Io(#[from] std::io::Error),
    #[error("firma mágica IPC inválida")]
    BadMagic,
    #[error("cabecera IPC excede el límite ({0} bytes)")]
    HeaderTooLarge(usize),
    #[error("payload IPC excede el límite ({0} bytes)")]
    PayloadTooLarge(usize),
    #[error("error de serialización IPC: {0}")]
    Codec(#[from] serde_json::Error),
    #[error("tamaño de imagen IPC inconsistente: esperado {expected} bytes, recibido {actual}")]
    BadImageSize { expected: usize, actual: usize },
    #[error("no se pudo leer el segmento de memoria compartida IPC")]
    ShmReadFailed,
}

/// Petición o mensaje de control enviado del proceso padre al hijo `--pdf-worker`.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) enum IpcRequest {
    Open {
        path: PathBuf,
        generation: u64,
    },
    Render {
        page: usize,
        zoom: f32,
        pixels_per_point: f32,
        theme: ReaderTheme,
        preserve_images: bool,
        quality: RenderQuality,
        #[serde(default)]
        rotation_quarter_turns: u8,
        generation: u64,
    },
    RenderTile {
        page: usize,
        rect: TileRect,
        zoom: f32,
        pixels_per_point: f32,
        theme: ReaderTheme,
        preserve_images: bool,
        rotation_quarter_turns: u8,
        generation: u64,
    },
    Probe {
        document_id: String,
        path: PathBuf,
    },
    Thumbnail {
        document_id: String,
        path: PathBuf,
        max_width: u32,
        max_height: u32,
        theme: ReaderTheme,
    },
    PageThumbnail {
        page: usize,
        max_width: u32,
        max_height: u32,
        theme: ReaderTheme,
        preserve_images: bool,
        generation: u64,
    },
    Text {
        page: usize,
        generation: u64,
    },
    PageObjects {
        page: usize,
        generation: u64,
    },
    DocumentAnnotations {
        generation: u64,
    },
    ExtractImage {
        page: usize,
        object_index: usize,
        generation: u64,
    },
    ExportRegion {
        page: usize,
        rect: PdfRect,
        scale: f32,
        theme: ReaderTheme,
        generation: u64,
    },
    ExtractText {
        document_id: String,
        path: PathBuf,
    },
    RenderOcrPage {
        document_id: String,
        path: PathBuf,
        page: u32,
        dpi: u16,
        max_dimension: u32,
    },
    RenderPreviewPage {
        has_pdf_bytes: bool,
        page: usize,
        zoom: f32,
        pixels_per_point: f32,
        theme: ReaderTheme,
        preserve_images: bool,
        quality: RenderQuality,
        generation: u64,
        revision: u64,
    },
    CloseDocument {
        reply_id: u64,
    },
    PrintDocument {
        path: PathBuf,
        has_pdf_bytes: bool,
        job: PrintJob,
        job_id: u64,
    },
    Find {
        query: String,
        generation: u64,
        search_id: u64,
    },
    /// Actualiza generación, rango visible y búsqueda activa sin esperar respuesta.
    UpdateState {
        generation: u64,
        visible_range: i64,
        search_generation: u64,
    },
    /// Solicita cancelar un trabajo de impresión en curso sin esperar respuesta.
    CancelPrint {
        job_id: u64,
    },
    /// Reabre en silencio el último documento tras relanzar un hijo caído (sin respuesta `Opened`).
    SilentReopen {
        path: PathBuf,
    },
    /// Cierra limpiamente el proceso hijo.
    Shutdown,
}

/// Respuesta enviada del proceso hijo `--pdf-worker` al padre.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) enum IpcResponse {
    Opened {
        generation: u64,
        info: DocumentInfo,
    },
    Rendered {
        generation: u64,
        page: usize,
        quality: RenderQuality,
        width: usize,
        height: usize,
        display_width: f32,
        display_height: f32,
    },
    Cancelled {
        generation: u64,
        page: usize,
        quality: RenderQuality,
    },
    TileRendered {
        generation: u64,
        page: usize,
        zoom: f32,
        rect: TileRect,
        full_width: u32,
        full_height: u32,
        width: usize,
        height: usize,
    },
    TileCancelled {
        generation: u64,
        page: usize,
        rect: TileRect,
        #[serde(default)]
        skip_page: bool,
    },
    Probed {
        document_id: String,
        metadata: DocumentMetadata,
    },
    ProbeFailed {
        document_id: String,
        message: String,
    },
    ExtractedText {
        document_id: String,
        extracted: ExtractedDocument,
    },
    ExtractFailed {
        document_id: String,
        message: String,
    },
    OcrPageRendered {
        document_id: String,
        page: u32,
        width: u32,
        height: u32,
        native_text: Option<String>,
    },
    OcrPageFailed {
        document_id: String,
        page: u32,
        message: String,
    },
    Thumbnail {
        document_id: String,
        width: usize,
        height: usize,
    },
    ThumbnailFailed {
        document_id: String,
    },
    PageThumbnail {
        generation: u64,
        page: usize,
        width: usize,
        height: usize,
    },
    PageThumbnailFailed {
        generation: u64,
        page: usize,
    },
    Text {
        generation: u64,
        page: usize,
        text: PageText,
    },
    PageObjects {
        generation: u64,
        page: usize,
        objects: PageObjects,
    },
    DocumentAnnotations {
        generation: u64,
        annotations: Vec<PageAnnotation>,
    },
    ExtractedImage {
        generation: u64,
        page: usize,
        object_index: usize,
        width: usize,
        height: usize,
    },
    ExtractImageFailed {
        generation: u64,
        page: usize,
        object_index: usize,
        message: String,
    },
    ExportedRegion {
        generation: u64,
        page: usize,
        rect: PdfRect,
        width: usize,
        height: usize,
    },
    ExportRegionFailed {
        generation: u64,
        page: usize,
        rect: PdfRect,
        message: String,
    },
    PreviewRendered {
        generation: u64,
        revision: u64,
        page: usize,
        width: usize,
        height: usize,
        display_width: f32,
        display_height: f32,
    },
    PreviewFailed {
        generation: u64,
        revision: u64,
        page: usize,
        message: String,
    },
    DocumentClosed {
        reply_id: u64,
    },
    PrintProgress {
        job_id: u64,
        done: usize,
        total: usize,
    },
    PrintFinished {
        job_id: u64,
        pages_printed: usize,
    },
    PrintCancelled {
        job_id: u64,
    },
    PrintFailed {
        job_id: u64,
        message: String,
    },
    Found {
        generation: u64,
        query: String,
        hits: Vec<TextHit>,
    },
    Error {
        generation: u64,
        message: String,
    },
}

#[cfg(test)]
pub(crate) fn write_frame<W: Write, H: Serialize>(
    writer: &mut W,
    header: &H,
    payload: &[u8],
) -> Result<(), IpcError> {
    let mut header_buf = Vec::new();
    write_frame_with_buf(writer, header, payload, &mut header_buf)
}

/// Escribe una trama usando `WPS1` (memoria compartida Win32) cuando el payload
/// supera [`SHM_THRESHOLD_BYTES`], con respaldo automático a `WPF1` inline.
pub(crate) fn write_frame_with_shm<W: Write, H: Serialize>(
    writer: &mut W,
    header: &H,
    payload: &[u8],
    header_buf: &mut Vec<u8>,
    outgoing_shm: &ShmPool,
) -> Result<(), IpcError> {
    #[cfg(target_os = "windows")]
    if payload.len() >= SHM_THRESHOLD_BYTES
        && payload.len() <= MAX_PAYLOAD_BYTES
        && let Some((shm_id, name, mapping)) = shm::create_and_write(payload)
    {
        header_buf.clear();
        serde_json::to_writer(&mut *header_buf, header)?;
        if header_buf.len() > MAX_HEADER_BYTES {
            return Err(IpcError::HeaderTooLarge(header_buf.len()));
        }
        let header_len = u32::try_from(header_buf.len())
            .map_err(|_| IpcError::HeaderTooLarge(header_buf.len()))?;
        let shm_len =
            u32::try_from(payload.len()).map_err(|_| IpcError::PayloadTooLarge(payload.len()))?;
        let name_bytes = name.as_bytes();
        let name_len = u16::try_from(name_bytes.len()).map_err(|_| IpcError::ShmReadFailed)?;
        outgoing_shm.insert(shm_id, mapping);
        let write_res = (|| -> Result<(), std::io::Error> {
            writer.write_all(&SHM_FRAME_MAGIC)?;
            writer.write_all(&header_len.to_le_bytes())?;
            writer.write_all(&shm_len.to_le_bytes())?;
            writer.write_all(&shm_id.to_le_bytes())?;
            writer.write_all(&name_len.to_le_bytes())?;
            writer.write_all(header_buf)?;
            writer.write_all(name_bytes)?;
            writer.flush()
        })();
        if let Err(err) = write_res {
            outgoing_shm.release(shm_id);
            return Err(IpcError::Io(err));
        }
        return Ok(());
    }
    #[cfg(not(target_os = "windows"))]
    let _ = outgoing_shm;
    write_frame_with_buf(writer, header, payload, header_buf)
}

/// Igual que [`write_frame`], pero reutiliza `header_buf` para evitar asignaciones por trama.
pub(crate) fn write_frame_with_buf<W: Write, H: Serialize>(
    writer: &mut W,
    header: &H,
    payload: &[u8],
    header_buf: &mut Vec<u8>,
) -> Result<(), IpcError> {
    header_buf.clear();
    serde_json::to_writer(&mut *header_buf, header)?;
    if header_buf.len() > MAX_HEADER_BYTES {
        return Err(IpcError::HeaderTooLarge(header_buf.len()));
    }
    if payload.len() > MAX_PAYLOAD_BYTES {
        return Err(IpcError::PayloadTooLarge(payload.len()));
    }
    let header_len =
        u32::try_from(header_buf.len()).map_err(|_| IpcError::HeaderTooLarge(header_buf.len()))?;
    let payload_len =
        u32::try_from(payload.len()).map_err(|_| IpcError::PayloadTooLarge(payload.len()))?;

    writer.write_all(&FRAME_MAGIC)?;
    writer.write_all(&header_len.to_le_bytes())?;
    writer.write_all(&payload_len.to_le_bytes())?;
    writer.write_all(header_buf)?;
    if !payload.is_empty() {
        writer.write_all(payload)?;
    }
    writer.flush()?;
    Ok(())
}

/// Lee una trama completa reutilizando `header_buf` para la cabecera JSON.
/// Devuelve `Ok(None)` ante EOF limpio al inicio de trama.
#[cfg(test)]
pub(crate) fn read_frame_with_buf<R: Read, H: for<'de> Deserialize<'de>>(
    reader: &mut R,
    header_buf: &mut Vec<u8>,
) -> Result<Option<(H, Vec<u8>)>, IpcError> {
    let outgoing = ShmPool::default();
    read_response_frame_with_shm(reader, header_buf, &outgoing, |_| {})
}

/// Lee una trama de petición (`WPF1`, `WPU1`, `WPR1` o `WPS1`).
pub(crate) fn read_request_frame_with_shm<R: Read>(
    reader: &mut R,
    header_buf: &mut Vec<u8>,
    outgoing_shm: &ShmPool,
    mut on_received_shm: impl FnMut(u64),
) -> Result<Option<(IpcRequest, Vec<u8>)>, IpcError> {
    loop {
        let mut magic = [0_u8; 4];
        match reader.read(&mut magic[..1])? {
            0 => return Ok(None),
            1 => reader.read_exact(&mut magic[1..])?,
            _ => return Err(IpcError::BadMagic),
        }
        if magic == RELEASE_SHM_MAGIC {
            let mut id_bytes = [0_u8; 8];
            reader.read_exact(&mut id_bytes)?;
            outgoing_shm.release(u64::from_le_bytes(id_bytes));
            continue;
        }
        if magic == UPDATE_STATE_MAGIC {
            let mut body = [0_u8; 24];
            reader.read_exact(&mut body)?;
            let generation = u64::from_le_bytes(body[0..8].try_into().unwrap_or([0; 8]));
            let visible_range = i64::from_le_bytes(body[8..16].try_into().unwrap_or([0; 8]));
            let search_generation = u64::from_le_bytes(body[16..24].try_into().unwrap_or([0; 8]));
            return Ok(Some((
                IpcRequest::UpdateState {
                    generation,
                    visible_range,
                    search_generation,
                },
                Vec::new(),
            )));
        }
        return read_frame_body_after_magic(reader, magic, header_buf, &mut on_received_shm)
            .map(Some);
    }
}

/// Lee una trama de respuesta (`WPF1`, `WPR1` o `WPS1`).
pub(crate) fn read_response_frame_with_shm<R: Read, H: for<'de> Deserialize<'de>>(
    reader: &mut R,
    header_buf: &mut Vec<u8>,
    outgoing_shm: &ShmPool,
    mut on_received_shm: impl FnMut(u64),
) -> Result<Option<(H, Vec<u8>)>, IpcError> {
    loop {
        let mut magic = [0_u8; 4];
        match reader.read(&mut magic[..1])? {
            0 => return Ok(None),
            1 => reader.read_exact(&mut magic[1..])?,
            _ => return Err(IpcError::BadMagic),
        }
        if magic == RELEASE_SHM_MAGIC {
            let mut id_bytes = [0_u8; 8];
            reader.read_exact(&mut id_bytes)?;
            outgoing_shm.release(u64::from_le_bytes(id_bytes));
            continue;
        }
        return read_frame_body_after_magic(reader, magic, header_buf, &mut on_received_shm)
            .map(Some);
    }
}

fn read_frame_body_after_magic<R: Read, H: for<'de> Deserialize<'de>>(
    reader: &mut R,
    magic: [u8; 4],
    header_buf: &mut Vec<u8>,
    on_received_shm: &mut impl FnMut(u64),
) -> Result<(H, Vec<u8>), IpcError> {
    if magic == FRAME_MAGIC {
        let mut lens = [0_u8; 8];
        reader.read_exact(&mut lens)?;
        let header_len = u32::from_le_bytes([lens[0], lens[1], lens[2], lens[3]]) as usize;
        let payload_len = u32::from_le_bytes([lens[4], lens[5], lens[6], lens[7]]) as usize;
        if header_len > MAX_HEADER_BYTES {
            return Err(IpcError::HeaderTooLarge(header_len));
        }
        if payload_len > MAX_PAYLOAD_BYTES {
            return Err(IpcError::PayloadTooLarge(payload_len));
        }
        header_buf.resize(header_len, 0);
        reader.read_exact(header_buf)?;
        let mut payload = vec![0_u8; payload_len];
        if payload_len > 0 {
            reader.read_exact(&mut payload)?;
        }
        let header: H = serde_json::from_slice(header_buf)?;
        return Ok((header, payload));
    }
    #[cfg(target_os = "windows")]
    if magic == SHM_FRAME_MAGIC {
        let mut meta = [0_u8; 18];
        reader.read_exact(&mut meta)?;
        let header_len = u32::from_le_bytes([meta[0], meta[1], meta[2], meta[3]]) as usize;
        let shm_len = u32::from_le_bytes([meta[4], meta[5], meta[6], meta[7]]) as usize;
        let shm_id = u64::from_le_bytes([
            meta[8], meta[9], meta[10], meta[11], meta[12], meta[13], meta[14], meta[15],
        ]);
        let name_len = u16::from_le_bytes([meta[16], meta[17]]) as usize;
        if header_len > MAX_HEADER_BYTES {
            on_received_shm(shm_id);
            return Err(IpcError::HeaderTooLarge(header_len));
        }
        if shm_len > MAX_PAYLOAD_BYTES {
            on_received_shm(shm_id);
            return Err(IpcError::PayloadTooLarge(shm_len));
        }
        if name_len > MAX_SHM_NAME_BYTES {
            on_received_shm(shm_id);
            return Err(IpcError::ShmReadFailed);
        }
        header_buf.resize(header_len, 0);
        reader.read_exact(header_buf)?;
        let mut name_bytes = vec![0_u8; name_len];
        reader.read_exact(&mut name_bytes)?;
        let name = std::str::from_utf8(&name_bytes).map_err(|_| {
            on_received_shm(shm_id);
            IpcError::ShmReadFailed
        })?;
        let payload = shm::open_and_read(name, shm_len);
        on_received_shm(shm_id);
        let payload = payload.ok_or(IpcError::ShmReadFailed)?;
        let header: H = serde_json::from_slice(header_buf)?;
        return Ok((header, payload));
    }
    let _ = on_received_shm;
    Err(IpcError::BadMagic)
}

#[cfg(test)]
pub(crate) fn read_frame<R: Read, H: for<'de> Deserialize<'de>>(
    reader: &mut R,
) -> Result<Option<(H, Vec<u8>)>, IpcError> {
    let mut header_buf = Vec::new();
    read_frame_with_buf(reader, &mut header_buf)
}

pub(crate) fn encode_render_request(req: RenderRequest) -> (IpcRequest, Vec<u8>) {
    match req {
        RenderRequest::Open { path, generation } => (IpcRequest::Open { path, generation }, vec![]),
        RenderRequest::Render {
            page,
            zoom,
            pixels_per_point,
            theme,
            preserve_images,
            quality,
            rotation_quarter_turns,
            generation,
        } => (
            IpcRequest::Render {
                page,
                zoom,
                pixels_per_point,
                theme,
                preserve_images,
                quality,
                rotation_quarter_turns,
                generation,
            },
            vec![],
        ),
        RenderRequest::RenderTile {
            page,
            rect,
            zoom,
            pixels_per_point,
            theme,
            preserve_images,
            rotation_quarter_turns,
            generation,
        } => (
            IpcRequest::RenderTile {
                page,
                rect,
                zoom,
                pixels_per_point,
                theme,
                preserve_images,
                rotation_quarter_turns,
                generation,
            },
            vec![],
        ),
        RenderRequest::Probe { document_id, path } => {
            (IpcRequest::Probe { document_id, path }, vec![])
        }
        RenderRequest::Thumbnail {
            document_id,
            path,
            max_width,
            max_height,
            theme,
        } => (
            IpcRequest::Thumbnail {
                document_id,
                path,
                max_width,
                max_height,
                theme,
            },
            vec![],
        ),
        RenderRequest::PageThumbnail {
            page,
            max_width,
            max_height,
            theme,
            preserve_images,
            generation,
        } => (
            IpcRequest::PageThumbnail {
                page,
                max_width,
                max_height,
                theme,
                preserve_images,
                generation,
            },
            vec![],
        ),
        RenderRequest::Text { page, generation } => (IpcRequest::Text { page, generation }, vec![]),
        RenderRequest::PageObjects { page, generation } => {
            (IpcRequest::PageObjects { page, generation }, vec![])
        }
        RenderRequest::DocumentAnnotations { generation } => {
            (IpcRequest::DocumentAnnotations { generation }, vec![])
        }
        RenderRequest::ExtractImage {
            page,
            object_index,
            generation,
        } => (
            IpcRequest::ExtractImage {
                page,
                object_index,
                generation,
            },
            vec![],
        ),
        RenderRequest::ExportRegion {
            page,
            rect,
            scale,
            theme,
            generation,
        } => (
            IpcRequest::ExportRegion {
                page,
                rect,
                scale,
                theme,
                generation,
            },
            vec![],
        ),
        RenderRequest::ExtractText { document_id, path } => {
            (IpcRequest::ExtractText { document_id, path }, vec![])
        }
        RenderRequest::RenderOcrPage {
            document_id,
            path,
            page,
            dpi,
            max_dimension,
        } => (
            IpcRequest::RenderOcrPage {
                document_id,
                path,
                page,
                dpi,
                max_dimension,
            },
            vec![],
        ),
        RenderRequest::RenderPreviewPage {
            pdf_bytes,
            page,
            zoom,
            pixels_per_point,
            theme,
            preserve_images,
            quality,
            generation,
            revision,
        } => (
            IpcRequest::RenderPreviewPage {
                has_pdf_bytes: true,
                page,
                zoom,
                pixels_per_point,
                theme,
                preserve_images,
                quality,
                generation,
                revision,
            },
            pdf_bytes,
        ),
        RenderRequest::CloseDocument { reply_id } => {
            (IpcRequest::CloseDocument { reply_id }, vec![])
        }
        RenderRequest::PrintDocument {
            path,
            pdf_bytes,
            job,
            cancel: _,
            job_id,
        } => {
            let (has_pdf_bytes, payload) = match pdf_bytes {
                Some(bytes) => (true, bytes),
                None => (false, Vec::new()),
            };
            (
                IpcRequest::PrintDocument {
                    path,
                    has_pdf_bytes,
                    job,
                    job_id,
                },
                payload,
            )
        }
        RenderRequest::Find {
            query,
            generation,
            search_id,
        } => (
            IpcRequest::Find {
                query,
                generation,
                search_id,
            },
            vec![],
        ),
    }
}

pub(crate) fn encode_render_response(resp: RenderResponse) -> (IpcResponse, Vec<u8>) {
    match resp {
        RenderResponse::Opened { generation, info } => {
            (IpcResponse::Opened { generation, info }, vec![])
        }
        RenderResponse::Rendered {
            generation,
            page,
            quality,
            data,
        } => (
            IpcResponse::Rendered {
                generation,
                page,
                quality,
                width: data.image.width,
                height: data.image.height,
                display_width: data.display_width,
                display_height: data.display_height,
            },
            data.image.rgba,
        ),
        RenderResponse::Cancelled {
            generation,
            page,
            quality,
        } => (
            IpcResponse::Cancelled {
                generation,
                page,
                quality,
            },
            vec![],
        ),
        RenderResponse::TileRendered {
            generation,
            page,
            zoom,
            tile,
        } => (
            IpcResponse::TileRendered {
                generation,
                page,
                zoom,
                rect: tile.rect,
                full_width: tile.full_width,
                full_height: tile.full_height,
                width: tile.image.width,
                height: tile.image.height,
            },
            tile.image.rgba,
        ),
        RenderResponse::TileCancelled {
            generation,
            page,
            rect,
            skip_page,
        } => (
            IpcResponse::TileCancelled {
                generation,
                page,
                rect,
                skip_page,
            },
            vec![],
        ),
        RenderResponse::Probed {
            document_id,
            metadata,
        } => (
            IpcResponse::Probed {
                document_id,
                metadata,
            },
            vec![],
        ),
        RenderResponse::ProbeFailed {
            document_id,
            message,
        } => (
            IpcResponse::ProbeFailed {
                document_id,
                message,
            },
            vec![],
        ),
        RenderResponse::ExtractedText {
            document_id,
            extracted,
        } => (
            IpcResponse::ExtractedText {
                document_id,
                extracted,
            },
            vec![],
        ),
        RenderResponse::ExtractFailed {
            document_id,
            message,
        } => (
            IpcResponse::ExtractFailed {
                document_id,
                message,
            },
            vec![],
        ),
        RenderResponse::OcrPageRendered {
            document_id,
            page,
            width,
            height,
            gray8,
            native_text,
        } => (
            IpcResponse::OcrPageRendered {
                document_id,
                page,
                width,
                height,
                native_text,
            },
            gray8,
        ),
        RenderResponse::OcrPageFailed {
            document_id,
            page,
            message,
        } => (
            IpcResponse::OcrPageFailed {
                document_id,
                page,
                message,
            },
            vec![],
        ),
        RenderResponse::Thumbnail { document_id, image } => (
            IpcResponse::Thumbnail {
                document_id,
                width: image.width,
                height: image.height,
            },
            image.rgba,
        ),
        RenderResponse::ThumbnailFailed { document_id } => {
            (IpcResponse::ThumbnailFailed { document_id }, vec![])
        }
        RenderResponse::PageThumbnail {
            generation,
            page,
            image,
        } => (
            IpcResponse::PageThumbnail {
                generation,
                page,
                width: image.width,
                height: image.height,
            },
            image.rgba,
        ),
        RenderResponse::PageThumbnailFailed { generation, page } => (
            IpcResponse::PageThumbnailFailed { generation, page },
            vec![],
        ),
        RenderResponse::Text {
            generation,
            page,
            text,
        } => (
            IpcResponse::Text {
                generation,
                page,
                text,
            },
            vec![],
        ),
        RenderResponse::PageObjects {
            generation,
            page,
            objects,
        } => (
            IpcResponse::PageObjects {
                generation,
                page,
                objects,
            },
            vec![],
        ),
        RenderResponse::DocumentAnnotations {
            generation,
            annotations,
        } => (
            IpcResponse::DocumentAnnotations {
                generation,
                annotations,
            },
            vec![],
        ),
        RenderResponse::ExtractedImage {
            generation,
            page,
            object_index,
            image,
        } => (
            IpcResponse::ExtractedImage {
                generation,
                page,
                object_index,
                width: image.width,
                height: image.height,
            },
            image.rgba,
        ),
        RenderResponse::ExtractImageFailed {
            generation,
            page,
            object_index,
            message,
        } => (
            IpcResponse::ExtractImageFailed {
                generation,
                page,
                object_index,
                message,
            },
            vec![],
        ),
        RenderResponse::ExportedRegion {
            generation,
            page,
            rect,
            image,
        } => (
            IpcResponse::ExportedRegion {
                generation,
                page,
                rect,
                width: image.width,
                height: image.height,
            },
            image.rgba,
        ),
        RenderResponse::ExportRegionFailed {
            generation,
            page,
            rect,
            message,
        } => (
            IpcResponse::ExportRegionFailed {
                generation,
                page,
                rect,
                message,
            },
            vec![],
        ),
        RenderResponse::PreviewRendered {
            generation,
            revision,
            page,
            data,
        } => (
            IpcResponse::PreviewRendered {
                generation,
                revision,
                page,
                width: data.image.width,
                height: data.image.height,
                display_width: data.display_width,
                display_height: data.display_height,
            },
            data.image.rgba,
        ),
        RenderResponse::PreviewFailed {
            generation,
            revision,
            page,
            message,
        } => (
            IpcResponse::PreviewFailed {
                generation,
                revision,
                page,
                message,
            },
            vec![],
        ),
        RenderResponse::DocumentClosed { reply_id } => {
            (IpcResponse::DocumentClosed { reply_id }, vec![])
        }
        RenderResponse::PrintProgress {
            job_id,
            done,
            total,
        } => (
            IpcResponse::PrintProgress {
                job_id,
                done,
                total,
            },
            vec![],
        ),
        RenderResponse::PrintFinished {
            job_id,
            pages_printed,
        } => (
            IpcResponse::PrintFinished {
                job_id,
                pages_printed,
            },
            vec![],
        ),
        RenderResponse::PrintCancelled { job_id } => {
            (IpcResponse::PrintCancelled { job_id }, vec![])
        }
        RenderResponse::PrintFailed { job_id, message } => {
            (IpcResponse::PrintFailed { job_id, message }, vec![])
        }
        RenderResponse::Found {
            generation,
            query,
            hits,
        } => (
            IpcResponse::Found {
                generation,
                query,
                hits,
            },
            vec![],
        ),
        RenderResponse::Error {
            generation,
            message,
        } => (
            IpcResponse::Error {
                generation,
                message,
            },
            vec![],
        ),
    }
}

fn validate_rgba(width: usize, height: usize, rgba: Vec<u8>) -> Result<RasterImage, IpcError> {
    let expected = width
        .checked_mul(height)
        .and_then(|px| px.checked_mul(4))
        .ok_or(IpcError::BadImageSize {
            expected: usize::MAX,
            actual: rgba.len(),
        })?;
    if rgba.len() != expected {
        return Err(IpcError::BadImageSize {
            expected,
            actual: rgba.len(),
        });
    }
    Ok(RasterImage {
        width,
        height,
        rgba,
    })
}

pub(crate) fn decode_render_response(
    header: IpcResponse,
    payload: Vec<u8>,
) -> Result<RenderResponse, IpcError> {
    let resp = match header {
        IpcResponse::Opened { generation, info } => RenderResponse::Opened { generation, info },
        IpcResponse::Rendered {
            generation,
            page,
            quality,
            width,
            height,
            display_width,
            display_height,
        } => RenderResponse::Rendered {
            generation,
            page,
            quality,
            data: RenderedPage {
                image: validate_rgba(width, height, payload)?,
                display_width,
                display_height,
            },
        },
        IpcResponse::Cancelled {
            generation,
            page,
            quality,
        } => RenderResponse::Cancelled {
            generation,
            page,
            quality,
        },
        IpcResponse::TileRendered {
            generation,
            page,
            zoom,
            rect,
            full_width,
            full_height,
            width,
            height,
        } => RenderResponse::TileRendered {
            generation,
            page,
            zoom,
            tile: RenderedTile {
                rect,
                full_width,
                full_height,
                image: validate_rgba(width, height, payload)?,
            },
        },
        IpcResponse::TileCancelled {
            generation,
            page,
            rect,
            skip_page,
        } => RenderResponse::TileCancelled {
            generation,
            page,
            rect,
            skip_page,
        },
        IpcResponse::Probed {
            document_id,
            metadata,
        } => RenderResponse::Probed {
            document_id,
            metadata,
        },
        IpcResponse::ProbeFailed {
            document_id,
            message,
        } => RenderResponse::ProbeFailed {
            document_id,
            message,
        },
        IpcResponse::ExtractedText {
            document_id,
            extracted,
        } => RenderResponse::ExtractedText {
            document_id,
            extracted,
        },
        IpcResponse::ExtractFailed {
            document_id,
            message,
        } => RenderResponse::ExtractFailed {
            document_id,
            message,
        },
        IpcResponse::OcrPageRendered {
            document_id,
            page,
            width,
            height,
            native_text,
        } => {
            let expected = (width as usize).saturating_mul(height as usize);
            if native_text.is_none() && payload.len() != expected {
                return Err(IpcError::BadImageSize {
                    expected,
                    actual: payload.len(),
                });
            }
            RenderResponse::OcrPageRendered {
                document_id,
                page,
                width,
                height,
                gray8: payload,
                native_text,
            }
        }
        IpcResponse::OcrPageFailed {
            document_id,
            page,
            message,
        } => RenderResponse::OcrPageFailed {
            document_id,
            page,
            message,
        },
        IpcResponse::Thumbnail {
            document_id,
            width,
            height,
        } => RenderResponse::Thumbnail {
            document_id,
            image: validate_rgba(width, height, payload)?,
        },
        IpcResponse::ThumbnailFailed { document_id } => {
            RenderResponse::ThumbnailFailed { document_id }
        }
        IpcResponse::PageThumbnail {
            generation,
            page,
            width,
            height,
        } => RenderResponse::PageThumbnail {
            generation,
            page,
            image: validate_rgba(width, height, payload)?,
        },
        IpcResponse::PageThumbnailFailed { generation, page } => {
            RenderResponse::PageThumbnailFailed { generation, page }
        }
        IpcResponse::Text {
            generation,
            page,
            text,
        } => RenderResponse::Text {
            generation,
            page,
            text,
        },
        IpcResponse::PageObjects {
            generation,
            page,
            objects,
        } => RenderResponse::PageObjects {
            generation,
            page,
            objects,
        },
        IpcResponse::DocumentAnnotations {
            generation,
            annotations,
        } => RenderResponse::DocumentAnnotations {
            generation,
            annotations,
        },
        IpcResponse::ExtractedImage {
            generation,
            page,
            object_index,
            width,
            height,
        } => RenderResponse::ExtractedImage {
            generation,
            page,
            object_index,
            image: validate_rgba(width, height, payload)?,
        },
        IpcResponse::ExtractImageFailed {
            generation,
            page,
            object_index,
            message,
        } => RenderResponse::ExtractImageFailed {
            generation,
            page,
            object_index,
            message,
        },
        IpcResponse::ExportedRegion {
            generation,
            page,
            rect,
            width,
            height,
        } => RenderResponse::ExportedRegion {
            generation,
            page,
            rect,
            image: validate_rgba(width, height, payload)?,
        },
        IpcResponse::ExportRegionFailed {
            generation,
            page,
            rect,
            message,
        } => RenderResponse::ExportRegionFailed {
            generation,
            page,
            rect,
            message,
        },
        IpcResponse::PreviewRendered {
            generation,
            revision,
            page,
            width,
            height,
            display_width,
            display_height,
        } => RenderResponse::PreviewRendered {
            generation,
            revision,
            page,
            data: RenderedPage {
                image: validate_rgba(width, height, payload)?,
                display_width,
                display_height,
            },
        },
        IpcResponse::PreviewFailed {
            generation,
            revision,
            page,
            message,
        } => RenderResponse::PreviewFailed {
            generation,
            revision,
            page,
            message,
        },
        IpcResponse::DocumentClosed { reply_id } => RenderResponse::DocumentClosed { reply_id },
        IpcResponse::PrintProgress {
            job_id,
            done,
            total,
        } => RenderResponse::PrintProgress {
            job_id,
            done,
            total,
        },
        IpcResponse::PrintFinished {
            job_id,
            pages_printed,
        } => RenderResponse::PrintFinished {
            job_id,
            pages_printed,
        },
        IpcResponse::PrintCancelled { job_id } => RenderResponse::PrintCancelled { job_id },
        IpcResponse::PrintFailed { job_id, message } => {
            RenderResponse::PrintFailed { job_id, message }
        }
        IpcResponse::Found {
            generation,
            query,
            hits,
        } => RenderResponse::Found {
            generation,
            query,
            hits,
        },
        IpcResponse::Error {
            generation,
            message,
        } => RenderResponse::Error {
            generation,
            message,
        },
    };
    Ok(resp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn frame_round_trips_preview_pdf_and_rendered_rgba() {
        let pdf_bytes = vec![b'%', b'P', b'D', b'F', b'-', b'1', b'.', b'7'];
        let (req, payload) = encode_render_request(RenderRequest::RenderPreviewPage {
            pdf_bytes: pdf_bytes.clone(),
            page: 2,
            zoom: 1.5,
            pixels_per_point: 1.0,
            theme: ReaderTheme::DarkSoft,
            preserve_images: true,
            quality: RenderQuality::Sharp,
            generation: 9,
            revision: 4,
        });
        let mut wire = Vec::new();
        write_frame(&mut wire, &req, &payload).expect("write req");
        let (dec_req, dec_payload): (IpcRequest, Vec<u8>) = read_frame(&mut Cursor::new(&wire))
            .expect("read req")
            .expect("some");
        assert!(matches!(
            dec_req,
            IpcRequest::RenderPreviewPage {
                page: 2,
                generation: 9,
                revision: 4,
                preserve_images: true,
                ..
            }
        ));
        assert_eq!(dec_payload, pdf_bytes);

        let rgba = vec![10, 20, 30, 255, 40, 50, 60, 255];
        let (resp, r_payload) = encode_render_response(RenderResponse::Rendered {
            generation: 9,
            page: 2,
            quality: RenderQuality::Fast,
            data: RenderedPage {
                image: RasterImage {
                    width: 2,
                    height: 1,
                    rgba: rgba.clone(),
                },
                display_width: 200.0,
                display_height: 100.0,
            },
        });
        let mut wire_resp = Vec::new();
        write_frame(&mut wire_resp, &resp, &r_payload).expect("write resp");
        let (dec_hdr, dec_r_payload): (IpcResponse, Vec<u8>) =
            read_frame(&mut Cursor::new(&wire_resp))
                .expect("read resp")
                .expect("some");
        let decoded = decode_render_response(dec_hdr, dec_r_payload).expect("decode resp");
        match decoded {
            RenderResponse::Rendered { data, page, .. } => {
                assert_eq!(page, 2);
                assert_eq!(data.image.rgba, rgba);
            }
            other => panic!("inesperado: {other:?}"),
        }
    }

    #[test]
    fn frame_rejects_bad_magic_and_truncated_rgba() {
        let mut bad = b"NOPE\0\0\0\x02\0\0\0\0{}".to_vec();
        assert!(matches!(
            read_frame::<_, IpcRequest>(&mut Cursor::new(&mut bad)),
            Err(IpcError::BadMagic)
        ));
        let err = decode_render_response(
            IpcResponse::Thumbnail {
                document_id: "d".to_owned(),
                width: 2,
                height: 2,
            },
            vec![0; 8],
        );
        assert!(matches!(err, Err(IpcError::BadImageSize { .. })));
    }

    #[test]
    fn update_state_uses_compact_28_byte_binary_frame() {
        let mut wire = Vec::new();
        write_update_state_compact(&mut wire, 42, (12_i64 << 32) | 19, 7).expect("compact write");
        assert_eq!(wire.len(), 28);
        assert_eq!(&wire[0..4], b"WPU1");
        let outgoing = ShmPool::default();
        let mut buf = Vec::new();
        let (req, payload) =
            read_request_frame_with_shm(&mut Cursor::new(&wire), &mut buf, &outgoing, |_| {})
                .expect("read")
                .expect("some");
        assert!(payload.is_empty());
        assert!(matches!(
            req,
            IpcRequest::UpdateState {
                generation: 42,
                visible_range,
                search_generation: 7,
            } if visible_range == ((12_i64 << 32) | 19)
        ));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn shared_memory_frame_round_trips_large_payload_and_releases() {
        let payload: Vec<u8> = (0..(SHM_THRESHOLD_BYTES + 128))
            .map(|i| (i % 251) as u8)
            .collect();
        let outgoing = ShmPool::default();
        let mut wire = Vec::new();
        let mut hdr_buf = Vec::new();
        let header = IpcRequest::RenderPreviewPage {
            has_pdf_bytes: true,
            page: 3,
            zoom: 1.0,
            pixels_per_point: 1.0,
            theme: ReaderTheme::Light,
            preserve_images: false,
            quality: RenderQuality::Sharp,
            generation: 5,
            revision: 2,
        };
        write_frame_with_shm(&mut wire, &header, &payload, &mut hdr_buf, &outgoing)
            .expect("write shm");
        assert_eq!(&wire[0..4], b"WPS1");
        assert!(
            wire.len() < 4096,
            "el pipe solo debe llevar cabecera y nombre"
        );

        let mut released_ids = Vec::new();
        let (dec_hdr, dec_payload) =
            read_request_frame_with_shm(&mut Cursor::new(&wire), &mut hdr_buf, &outgoing, |id| {
                released_ids.push(id)
            })
            .expect("read shm")
            .expect("some");
        assert_eq!(released_ids.len(), 1);
        assert!(matches!(
            dec_hdr,
            IpcRequest::RenderPreviewPage {
                page: 3,
                generation: 5,
                revision: 2,
                ..
            }
        ));
        assert_eq!(dec_payload, payload);

        let mut ack = Vec::new();
        write_release_shm(&mut ack, released_ids[0]).expect("write release");
        assert_eq!(ack.len(), 12);
        assert!(
            read_response_frame_with_shm::<_, IpcResponse>(
                &mut Cursor::new(&ack),
                &mut hdr_buf,
                &outgoing,
                |_| {},
            )
            .expect("read release")
            .is_none()
        );
    }
}
