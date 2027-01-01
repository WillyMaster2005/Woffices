use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};

use pdfium_render::prelude::*;
use woffices_core::{
    AnnotationKind, DocumentInfo, DocumentMetadata, ExtractedDocument, ExtractedPage, OutlineItem,
    PageAnnotation, PageObject, PageObjectKind, PageObjects, PageSize, PageText, PdfRect,
    RasterImage, ReaderTheme, RenderQuality, RenderedPage, RenderedTile, TextChar, TextHit,
    TextStyle, TileRect,
};

use crate::error::PdfError;
use crate::filters::{
    ImageOverlay, ImagePixelRect, ImageRegion, apply_page_theme_with_images,
    clip_image_regions_to_tile,
};

/// Factor de calidad de la pasada rápida (vista previa inmediata).
///
/// Se multiplica por `zoom * pixels_per_point` para obtener la resolución
/// física objetivo.
pub const RENDER_SCALE: f32 = 1.0;
/// Factor de calidad de la pasada nítida.
///
/// Se multiplica por `zoom * pixels_per_point`. A `1.0` la textura sale a
/// resolución física exacta (1:1), permitiendo que ClearType/LCD se alinee con
/// los subpíxeles reales sin mezcla bilineal y reduciendo ~75 % los píxeles,
/// tráfico IPC y RAM frente a `2.0`. El presupuesto (`MAX_PIXELS_SHARP`) recorta
/// en zooms extremos.
pub const SHARP_SCALE: f32 = 1.0;
/// Evita texturas gigantes que puedan agotar la VRAM en zooms altos.
const MAX_TEXTURE_DIM: f32 = 8192.0;
/// Presupuesto de píxeles por pasada: limita el coste de PDFium en zooms altos
/// sin cambiar el tamaño lógico con el que se dibuja la hoja.
const MAX_PIXELS_FAST: f32 = 6_500_000.0;
const MAX_PIXELS_SHARP: f32 = 16_000_000.0;
/// Tamaño del *tile* en píxeles físicos para renderizado selectivo en zoom alto.
pub const TILE_SIZE_PX: u32 = 512;
/// Umbral de píxeles físicos de la hoja completa a partir del cual se activan *tiles*.
pub const TILE_ACTIVATE_PIXELS: f32 = 4_000_000.0;
/// Presupuesto máximo de la capa base cuando la hoja se sirve con *tiles*.
pub const TILE_BASE_MAX_PIXELS: f32 = 4_000_000.0;
/// Tope de coincidencias por búsqueda: evita listas enormes con una palabra
/// común en un PDF largo. La barra muestra el recorte como tope.
const MAX_TEXT_HITS: usize = 500;
/// Tamaño máximo de un PDF temporal en memoria para vista previa de edición (128 MiB).
const MAX_PREVIEW_PDF_BYTES: usize = 128 * 1024 * 1024;

#[cfg(feature = "embedded-pdfium")]
const EMBEDDED_PDFIUM_DLL: &[u8] =
    include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../pdfium.dll"));

#[derive(Debug)]
pub enum RenderRequest {
    Open {
        path: PathBuf,
        generation: u64,
    },
    Render {
        page: usize,
        zoom: f32,
        /// Puntos lógicos a píxeles físicos (HiDPI). La textura se renderiza a
        /// `page_points * zoom * pixels_per_point` para verse nítida en pantalla.
        pixels_per_point: f32,
        theme: ReaderTheme,
        /// Conserva los colores originales de fotos/capturas en modos oscuros.
        preserve_images: bool,
        quality: RenderQuality,
        /// Rotación temporal de vista en pasos de 90° horarios (`0..=3`), sin mutar el PDF.
        rotation_quarter_turns: u8,
        generation: u64,
    },
    /// Renderiza un recorte (*tile*) a escala física 1:1 para zoom alto sin asignar la hoja entera.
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
    /// Lee título, autor y número de páginas sin abrir el documento en el lector.
    Probe {
        document_id: String,
        path: PathBuf,
    },
    /// Renderiza una miniatura de la primera página para la biblioteca/búsqueda.
    Thumbnail {
        document_id: String,
        path: PathBuf,
        max_width: u32,
        max_height: u32,
        theme: ReaderTheme,
    },
    /// Renderiza una miniatura de una página del documento abierto en el lector.
    PageThumbnail {
        page: usize,
        max_width: u32,
        max_height: u32,
        theme: ReaderTheme,
        preserve_images: bool,
        generation: u64,
    },
    /// Extrae la capa de texto de una página para seleccionar y copiar.
    Text {
        page: usize,
        generation: u64,
    },
    /// Enumera objetos visibles de una pagina (imagenes, trazados, XObjects).
    PageObjects {
        page: usize,
        generation: u64,
    },
    /// Lista todas las notas y marcados (`/Text`, `/Highlight`, `/Underline`, `/StrikeOut`) del documento.
    DocumentAnnotations {
        generation: u64,
    },
    /// Extrae una imagen de una pagina como bitmap RGBA.
    ExtractImage {
        page: usize,
        object_index: usize,
        generation: u64,
    },
    /// Renderiza una región de página como imagen (exportación raster).
    ExportRegion {
        page: usize,
        rect: PdfRect,
        scale: f32,
        theme: ReaderTheme,
        generation: u64,
    },
    /// Extrae metadatos y texto normalizado página a página para indexar en M2.
    ExtractText {
        document_id: String,
        path: PathBuf,
    },
    /// Renderiza una página en escala de grises (`Gray8`) para OCR local (`ADR-0022`).
    ///
    /// Si la página ya tiene `>= SCANNED_SPARSE_PAGE_CHARS` caracteres nativos,
    /// omite el rasterizado y devuelve `gray8` vacío junto con `native_text`.
    RenderOcrPage {
        document_id: String,
        path: PathBuf,
        page: u32,
        dpi: u16,
        max_dimension: u32,
    },
    /// Renderiza una página desde bytes PDF en memoria (vista previa de edición en vivo).
    RenderPreviewPage {
        pdf_bytes: Vec<u8>,
        page: usize,
        zoom: f32,
        pixels_per_point: f32,
        theme: ReaderTheme,
        preserve_images: bool,
        quality: RenderQuality,
        generation: u64,
        revision: u64,
    },
    /// Cierra el documento abierto en PDFium para liberar el handle de archivo en Windows.
    CloseDocument {
        reply_id: u64,
    },
    /// Imprime el documento mediante GDI (`FPDF_RenderPage`) en el hilo propietario de PDFium.
    PrintDocument {
        path: PathBuf,
        pdf_bytes: Option<Vec<u8>>,
        job: woffices_core::PrintJob,
        cancel: Arc<std::sync::atomic::AtomicBool>,
        job_id: u64,
    },
    /// Busca un texto en el documento abierto en el lector.
    Find {
        query: String,
        generation: u64,
        /// Identificador de esta búsqueda; si llega otra más nueva, esta se
        /// abandona a mitad para no bloquear el render de documentos largos.
        search_id: u64,
    },
}

#[derive(Debug)]
pub enum RenderResponse {
    Opened {
        generation: u64,
        info: DocumentInfo,
    },
    Rendered {
        generation: u64,
        page: usize,
        quality: RenderQuality,
        data: RenderedPage,
    },
    /// El worker descartó una petición obsoleta; la UI la quita de `pending`.
    Cancelled {
        generation: u64,
        page: usize,
        quality: RenderQuality,
    },
    /// *Tile* de alta resolución listo para superponer sobre la capa base.
    TileRendered {
        generation: u64,
        page: usize,
        zoom: f32,
        tile: RenderedTile,
    },
    /// El worker descartó u omitió un *tile* (obsoleto, rotado o página con formulario).
    TileCancelled {
        generation: u64,
        page: usize,
        rect: TileRect,
        /// `true` cuando la página no soporta *tiles* (rotada o con campos `AcroForm`).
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
    /// Texto normalizado por página y metadatos listos para `texts.redb` y Tantivy.
    ExtractedText {
        document_id: String,
        extracted: ExtractedDocument,
    },
    /// Error al extraer texto de un documento en segundo plano.
    ExtractFailed {
        document_id: String,
        message: String,
    },
    /// Página renderizada en `Gray8` lista para OCR (o texto nativo si ya existía).
    OcrPageRendered {
        document_id: String,
        page: u32,
        width: u32,
        height: u32,
        gray8: Vec<u8>,
        native_text: Option<String>,
    },
    /// Error al rasterizar una página para OCR.
    OcrPageFailed {
        document_id: String,
        page: u32,
        message: String,
    },
    Thumbnail {
        document_id: String,
        image: RasterImage,
    },
    ThumbnailFailed {
        document_id: String,
    },
    PageThumbnail {
        generation: u64,
        page: usize,
        image: RasterImage,
    },
    PageThumbnailFailed {
        generation: u64,
        page: usize,
    },
    /// Capa de texto de una página; vacía en hojas escaneadas sin OCR.
    Text {
        generation: u64,
        page: usize,
        text: PageText,
    },
    /// Objetos visibles de una pagina (imagenes, trazados, XObjects).
    PageObjects {
        generation: u64,
        page: usize,
        objects: PageObjects,
    },
    /// Anotaciones guardadas en todo el documento (notas y marcados).
    DocumentAnnotations {
        generation: u64,
        annotations: Vec<PageAnnotation>,
    },
    /// Imagen extraida de una pagina.
    ExtractedImage {
        generation: u64,
        page: usize,
        object_index: usize,
        image: RasterImage,
    },
    /// Error al extraer una imagen.
    ExtractImageFailed {
        generation: u64,
        page: usize,
        object_index: usize,
        message: String,
    },
    /// Región exportada como imagen.
    ExportedRegion {
        generation: u64,
        page: usize,
        rect: PdfRect,
        image: RasterImage,
    },
    /// Error al exportar región.
    ExportRegionFailed {
        generation: u64,
        page: usize,
        rect: PdfRect,
        message: String,
    },
    /// Página renderizada desde memoria para vista previa de edición en vivo.
    PreviewRendered {
        generation: u64,
        revision: u64,
        page: usize,
        data: RenderedPage,
    },
    /// Error al renderizar una vista previa de edición en memoria.
    PreviewFailed {
        generation: u64,
        revision: u64,
        page: usize,
        message: String,
    },
    /// Confirmación de que PDFium cerró el archivo abierto y liberó su handle.
    DocumentClosed {
        reply_id: u64,
    },
    /// Avance de páginas enviadas al spooler de impresión.
    PrintProgress {
        job_id: u64,
        done: usize,
        total: usize,
    },
    /// Trabajo de impresión finalizado correctamente.
    PrintFinished {
        job_id: u64,
        pages_printed: usize,
    },
    /// Trabajo de impresión cancelado por el usuario.
    PrintCancelled {
        job_id: u64,
    },
    /// Error al imprimir el documento.
    PrintFailed {
        job_id: u64,
        message: String,
    },
    /// Resultado de una búsqueda dentro del documento.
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

/// Directorio estable por versión y checksum para la DLL embebida de PDFium.
///
/// Usa `%LOCALAPPDATA%\Woffices\Docs\runtime\pdfium-<ver>-<hash>\` para que los
/// limpiadores de `%TEMP%` no borren la DLL en uso, y cae a `%TEMP%` solo si
/// `LOCALAPPDATA` no está definido.
#[cfg(feature = "embedded-pdfium")]
fn embedded_dll_dir(hash_prefix: &str) -> PathBuf {
    let leaf = format!("pdfium-{}-{hash_prefix}", env!("CARGO_PKG_VERSION"));
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        return PathBuf::from(local_app_data)
            .join("Woffices")
            .join("Docs")
            .join("runtime")
            .join(leaf);
    }
    std::env::temp_dir().join("woffices-runtime").join(leaf)
}

/// Extrae la DLL embebida a un directorio único por versión y hash BLAKE3, de forma
/// atómica, evitando sobrescribir una DLL en uso.
#[cfg(feature = "embedded-pdfium")]
fn ensure_embedded_dll() -> Result<PathBuf, PdfError> {
    let expected_len = EMBEDDED_PDFIUM_DLL.len();
    let expected_hash = blake3::hash(EMBEDDED_PDFIUM_DLL);
    let prefix = &expected_hash.to_hex()[..8];
    let dir = embedded_dll_dir(prefix);
    std::fs::create_dir_all(&dir).map_err(|error| PdfError::Extract(error.to_string()))?;
    let dest = dir.join("pdfium.dll");

    let is_valid = |path: &Path| {
        std::fs::metadata(path).is_ok_and(|metadata| metadata.len() as usize == expected_len)
            && std::fs::read(path).is_ok_and(|bytes| blake3::hash(&bytes) == expected_hash)
    };

    if is_valid(&dest) {
        return Ok(dest);
    }

    let staging = dest.with_extension(format!("dll.tmp{}", std::process::id()));
    std::fs::write(&staging, EMBEDDED_PDFIUM_DLL)
        .map_err(|error| PdfError::Extract(error.to_string()))?;

    if !is_valid(&staging) {
        let _ = std::fs::remove_file(&staging);
        return Err(PdfError::IncompleteExtraction);
    }

    if std::fs::rename(&staging, &dest).is_err() {
        // Otra instancia pudo ganar la carrera; si su fichero es válido, está bien.
        let valid = is_valid(&dest);
        let _ = std::fs::remove_file(&staging);
        if !valid {
            return Err(PdfError::InstallDll);
        }
    }

    Ok(dest)
}

/// Máximo de páginas cuyos metadatos/regiones de imagen se recuerdan por documento abierto.
const MAX_IMAGE_CACHE_PAGES: usize = 12;
/// Tope de memoria para overlays `SMask` cacheados dentro de una misma página (16 MiB).
const MAX_IMAGE_CACHE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug)]
struct CachedPageImages {
    /// `false` si la página no tiene ningún objeto de imagen relevante (evita iterarla de nuevo).
    has_images: bool,
    /// Índices de objetos de imagen ya verificados como opacos (evita extraer bitmap en `Sharp`).
    opaque_object_indices: HashSet<usize>,
    /// Regiones y overlays exactos para el último tamaño `(width, height)` renderizado.
    exact: Option<((usize, usize), Vec<ImageRegion>)>,
}

#[derive(Default)]
struct ImageRegionCache {
    order: VecDeque<usize>,
    entries: HashMap<usize, CachedPageImages>,
}

impl ImageRegionCache {
    fn clear(&mut self) {
        self.order.clear();
        self.entries.clear();
    }

    fn get(&mut self, page_index: usize) -> Option<CachedPageImages> {
        let entry = self.entries.get(&page_index)?.clone();
        self.touch(page_index);
        Some(entry)
    }

    fn insert(&mut self, page_index: usize, entry: CachedPageImages) {
        self.entries.insert(page_index, entry);
        self.touch(page_index);
        while self.order.len() > MAX_IMAGE_CACHE_PAGES {
            if let Some(evicted) = self.order.pop_front() {
                self.entries.remove(&evicted);
            }
        }
    }

    fn touch(&mut self, page_index: usize) {
        self.order.retain(|&p| p != page_index);
        self.order.push_back(page_index);
    }
}

pub struct PdfEngine {
    // Box::leak nos da un préstamo 'static para que PdfDocument pueda vivir
    // en el mismo struct sin autorreferencia. Compartimos una única instancia
    // de PDFium por proceso: FPDF_InitLibrary no debe llamarse dos veces.
    pdfium: &'static Pdfium,
    current_doc: Option<PdfDocument<'static>>,
    image_region_cache: Mutex<ImageRegionCache>,
    ocr_doc_cache: Mutex<Option<OcrDocCacheEntry>>,
}

struct OcrDocCacheEntry {
    path: PathBuf,
    len: u64,
    doc: PdfDocument<'static>,
}

// Una sola inicialización de PDFium por proceso, incluso con tests en paralelo.
static SHARED_PDFIUM: OnceLock<Result<&'static Pdfium, Box<str>>> = OnceLock::new();
// Ruta o nombre exacto de la DLL de PDFium que cargó el proceso (para `GetModuleHandleW`).
static LOADED_PDFIUM_PATH: OnceLock<PathBuf> = OnceLock::new();

#[cfg(test)]
pub(crate) fn loaded_pdfium_path() -> Option<&'static Path> {
    LOADED_PDFIUM_PATH.get().map(PathBuf::as_path)
}

fn try_bind_pdfium(path: &Path) -> Result<Box<dyn PdfiumLibraryBindings>, PdfiumError> {
    let bindings = Pdfium::bind_to_library(path)?;
    let _ = LOADED_PDFIUM_PATH.set(path.to_path_buf());
    Ok(bindings)
}

fn init_bindings() -> Result<Box<dyn PdfiumLibraryBindings>, PdfError> {
    // 1. Preferimos `pdfium.dll` junto al ejecutable para evitar DLL hijacking desde CWD
    //    y mantener el binario libre del payload embebido por defecto.
    if let Ok(exe_path) = std::env::current_exe()
        && let Some(parent) = exe_path.parent()
    {
        let dll = parent.join("pdfium.dll");
        if dll.is_file()
            && let Ok(bindings) = try_bind_pdfium(&dll)
        {
            return Ok(bindings);
        }
    }

    // 2. En desarrollo/pruebas se permite el directorio de trabajo y la raíz del
    //    workspace. En release se omite para impedir DLL hijacking desde CWD.
    #[cfg(any(debug_assertions, test))]
    {
        let local_name = Pdfium::pdfium_platform_library_name_at_path("./");
        if let Ok(bindings) = try_bind_pdfium(Path::new(&local_name))
            .or_else(|_| try_bind_pdfium(Path::new("pdfium.dll")))
        {
            return Ok(bindings);
        }
        let workspace_dll = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../pdfium.dll");
        if workspace_dll.is_file()
            && let Ok(bindings) = try_bind_pdfium(&workspace_dll)
        {
            return Ok(bindings);
        }
    }

    // 4. Biblioteca instalada en el sistema.
    let _system_err = match Pdfium::bind_to_system_library() {
        Ok(bindings) => return Ok(bindings),
        Err(error) => error.to_string(),
    };

    // 5. Extracción embebida únicamente si se compiló con `--features embedded-pdfium`.
    #[cfg(feature = "embedded-pdfium")]
    {
        let temp_dll = ensure_embedded_dll()?;
        try_bind_pdfium(&temp_dll).map_err(|error| PdfError::Init(error.to_string()))
    }

    #[cfg(not(feature = "embedded-pdfium"))]
    Err(PdfError::Init(format!(
        "no se encontró pdfium.dll junto a woffices.exe ni en el sistema ({_system_err})"
    )))
}

const MAX_OUTLINE_DEPTH: usize = 8;
const MAX_OUTLINE_ITEMS: usize = 2000;

fn extract_outline(doc: &PdfDocument<'_>) -> Vec<OutlineItem> {
    let mut items = Vec::new();
    let Some(root) = doc.bookmarks().root() else {
        return items;
    };
    collect_bookmark(&root, 0, &mut items);
    items
}

fn collect_bookmark(bookmark: &PdfBookmark<'_>, depth: usize, out: &mut Vec<OutlineItem>) {
    let mut current = Some(bookmark.clone());
    while let Some(bm) = current {
        if out.len() >= MAX_OUTLINE_ITEMS {
            return;
        }
        let title = bm
            .title()
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "Sección".to_owned());
        let page = bm
            .destination()
            .and_then(|dest| dest.page_index().ok())
            .map(|idx| idx as usize);
        out.push(OutlineItem { title, page, depth });

        if depth + 1 < MAX_OUTLINE_DEPTH
            && let Some(child) = bm.first_child()
        {
            collect_bookmark(&child, depth + 1, out);
        }
        current = bm.next_sibling();
    }
}

impl PdfEngine {
    pub fn init() -> Result<Self, PdfError> {
        let pdfium = match SHARED_PDFIUM.get_or_init(|| {
            init_bindings()
                .map(|bindings| Box::leak(Box::new(Pdfium::new(bindings))) as &'static Pdfium)
                .map_err(|error| error.to_string().into_boxed_str())
        }) {
            Ok(pdfium) => *pdfium,
            Err(error) => return Err(PdfError::Init(error.as_ref().to_owned())),
        };

        Ok(Self {
            pdfium,
            current_doc: None,
            image_region_cache: Mutex::new(ImageRegionCache::default()),
            ocr_doc_cache: Mutex::new(None),
        })
    }

    /// Cierra el documento abierto liberando el descriptor de archivo en disco.
    pub fn close_document(&mut self) {
        self.current_doc = None;
        if let Ok(mut cache) = self.image_region_cache.lock() {
            cache.clear();
        }
        if let Ok(mut cache) = self.ocr_doc_cache.lock() {
            *cache = None;
        }
    }

    pub fn open_file<P: AsRef<Path>>(&mut self, path: P) -> Result<DocumentInfo, PdfError> {
        let doc = self
            .pdfium
            .load_pdf_from_file(path.as_ref(), None)
            .map_err(|error| PdfError::Open(error.to_string()))?;

        let pages = doc.pages();
        let total_pages = pages.len() as usize;

        // El tamaño de cada hoja se consulta sin cargarla: con 2 000 páginas,
        // cargarlas solo para medirlas costaba más de tres segundos al abrir.
        let sizes = pages
            .page_sizes()
            .map_err(|error| PdfError::Open(error.to_string()))?;
        let page_sizes = sizes
            .iter()
            .map(|rect| PageSize::new(rect.width().value, rect.height().value))
            .collect();
        let outline = extract_outline(&doc);
        if let Ok(mut cache) = self.image_region_cache.lock() {
            cache.clear();
        }
        self.current_doc = Some(doc);

        Ok(DocumentInfo {
            total_pages,
            page_sizes,
            outline,
        })
    }

    /// Inspecciona un PDF sin reemplazar el documento abierto en el lector.
    ///
    /// Se ejecuta en el hilo del worker para no compartir PDFium entre hilos.
    pub fn inspect_file<P: AsRef<Path>>(&self, path: P) -> Result<DocumentMetadata, PdfError> {
        let doc = self
            .pdfium
            .load_pdf_from_file(path.as_ref(), None)
            .map_err(|error| PdfError::Open(error.to_string()))?;

        let page_count = u32::from(doc.pages().len());
        let metadata = doc.metadata();
        let title = metadata
            .get(PdfDocumentMetadataTagType::Title)
            .map(|tag| tag.value().trim().to_owned())
            .filter(|value| !value.is_empty());
        let author = metadata
            .get(PdfDocumentMetadataTagType::Author)
            .map(|tag| tag.value().trim().to_owned())
            .filter(|value| !value.is_empty());

        Ok(DocumentMetadata::new(page_count, title, author))
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "recibe opciones de render de la vista incluyendo rotación temporal de lectura"
    )]
    pub fn render_page(
        &self,
        page_index: usize,
        zoom: f32,
        pixels_per_point: f32,
        theme: ReaderTheme,
        preserve_images: bool,
        quality: RenderQuality,
        rotation_quarter_turns: u8,
    ) -> Result<RenderedPage, PdfError> {
        let doc = self.current_doc.as_ref().ok_or(PdfError::NoDocument)?;

        let pages = doc.pages();
        let total_pages = pages.len() as usize;
        if page_index >= total_pages || page_index > u16::MAX as usize {
            return Err(PdfError::PageOutOfRange {
                page: page_index + 1,
                total: total_pages,
            });
        }

        let mut page = pages
            .get(page_index as u16)
            .map_err(|error| PdfError::Page {
                page: page_index + 1,
                detail: error.to_string(),
            })?;

        let cached = self
            .image_region_cache
            .lock()
            .ok()
            .and_then(|mut c| c.get(page_index));
        let (rendered, updated_cache) = render_pdf_page(
            doc,
            &mut page,
            page_index,
            zoom,
            pixels_per_point,
            theme,
            preserve_images,
            quality,
            rotation_quarter_turns,
            cached,
        )?;
        if let Some(entry) = updated_cache
            && let Ok(mut c) = self.image_region_cache.lock()
        {
            c.insert(page_index, entry);
        }
        Ok(rendered)
    }

    /// Renderiza un *tile* rectangular a escala física 1:1 (`zoom * ppp`) sin
    /// asignar el bitmap completo de la página.
    ///
    /// Devuelve `Ok(None)` cuando la rotación es distinta de 0° o la página
    /// contiene campos de formulario interactivos (`AcroForm`), ya que
    /// `FPDF_RenderPageBitmapWithMatrix` desactiva el render de formularios.
    #[expect(
        clippy::too_many_arguments,
        reason = "recibe página, rectángulo del tile, escala física, tema, preservación de imágenes y rotación"
    )]
    pub fn render_page_tile(
        &self,
        page_index: usize,
        rect: TileRect,
        zoom: f32,
        pixels_per_point: f32,
        theme: ReaderTheme,
        preserve_images: bool,
        rotation_quarter_turns: u8,
    ) -> Result<Option<RenderedTile>, PdfError> {
        if !rotation_quarter_turns.is_multiple_of(4) {
            return Ok(None);
        }
        let doc = self.current_doc.as_ref().ok_or(PdfError::NoDocument)?;
        let pages = doc.pages();
        let total_pages = pages.len() as usize;
        if page_index >= total_pages || page_index > u16::MAX as usize {
            return Err(PdfError::PageOutOfRange {
                page: page_index + 1,
                total: total_pages,
            });
        }
        let mut page = pages
            .get(page_index as u16)
            .map_err(|error| PdfError::Page {
                page: page_index + 1,
                detail: error.to_string(),
            })?;
        // Los widgets de formulario no se dibujan con matriz personalizada.
        if page
            .annotations()
            .iter()
            .any(|annot| annot.annotation_type() == PdfPageAnnotationType::Widget)
        {
            return Ok(None);
        }

        let base_width = page.width().value.max(1.0);
        let base_height = page.height().value.max(1.0);
        let scale = zoom.clamp(0.25, 4.0) * pixels_per_point.clamp(0.5, 4.0);
        let full_w = (base_width * scale).round().max(1.0) as u32;
        let full_h = (base_height * scale).round().max(1.0) as u32;
        let Some(clamped) = clamp_tile_rect(rect, full_w, full_h) else {
            return Ok(None);
        };
        let tile_w = clamped.width as i32;
        let tile_h = clamped.height as i32;

        let render_config = PdfRenderConfig::new()
            .set_fixed_size(tile_w, tile_h)
            .transform(
                scale,
                0.0,
                0.0,
                scale,
                -(clamped.x as f32),
                -(clamped.y as f32),
            )
            .map_err(|error| PdfError::Render {
                page: page_index + 1,
                detail: error.to_string(),
            })?
            .clip(0, 0, tile_w, tile_h)
            .use_lcd_text_rendering(should_use_lcd_text(theme, 0));

        let bitmap = page
            .render_with_config(&render_config)
            .map_err(|error| PdfError::Render {
                page: page_index + 1,
                detail: error.to_string(),
            })?;

        let (width, height, mut rgba) = bitmap_to_rgba(&bitmap);
        drop(bitmap);

        let local_regions = if preserve_images && !matches!(theme, ReaderTheme::Light) {
            let cached = self
                .image_region_cache
                .lock()
                .ok()
                .and_then(|mut c| c.get(page_index));
            let (full_regions, next_cache) =
                collect_image_regions(doc, &mut page, full_w as usize, full_h as usize, cached);
            if let Ok(mut c) = self.image_region_cache.lock() {
                c.insert(page_index, next_cache);
            }
            clip_image_regions_to_tile(
                &full_regions,
                clamped.x as usize,
                clamped.y as usize,
                width,
                height,
            )
        } else {
            Vec::new()
        };
        apply_page_theme_with_images(
            &mut rgba,
            width,
            height,
            theme,
            preserve_images,
            &local_regions,
        );

        Ok(Some(RenderedTile {
            rect: clamped,
            full_width: full_w,
            full_height: full_h,
            image: RasterImage {
                width,
                height,
                rgba,
            },
        }))
    }

    /// Renderiza una página de un PDF en memoria sin reemplazar el documento abierto.
    #[expect(
        clippy::too_many_arguments,
        reason = "la vista previa en memoria recibe bytes, vista, tema, preservación de imágenes y calidad"
    )]
    pub fn render_page_from_bytes(
        &self,
        pdf_bytes: Vec<u8>,
        page_index: usize,
        zoom: f32,
        pixels_per_point: f32,
        theme: ReaderTheme,
        preserve_images: bool,
        quality: RenderQuality,
    ) -> Result<RenderedPage, PdfError> {
        if pdf_bytes.len() > MAX_PREVIEW_PDF_BYTES {
            return Err(PdfError::Open(
                "el PDF de vista previa excede el tamaño máximo permitido (128 MiB)".to_owned(),
            ));
        }
        let doc = self
            .pdfium
            .load_pdf_from_byte_vec(pdf_bytes, None)
            .map_err(|error| PdfError::Open(error.to_string()))?;
        let pages = doc.pages();
        let total_pages = pages.len() as usize;
        // Las vistas previas en memoria llegan como mini-PDF de 1 sola página
        // para no clonar libros de miles de páginas.
        let target_idx = if total_pages == 1 { 0 } else { page_index };
        if target_idx >= total_pages || target_idx > u16::MAX as usize {
            return Err(PdfError::PageOutOfRange {
                page: page_index + 1,
                total: total_pages,
            });
        }
        let mut page = pages
            .get(target_idx as u16)
            .map_err(|error| PdfError::Page {
                page: page_index + 1,
                detail: error.to_string(),
            })?;
        let (rendered, _) = render_pdf_page(
            &doc,
            &mut page,
            page_index,
            zoom,
            pixels_per_point,
            theme,
            preserve_images,
            quality,
            0,
            None,
        )?;
        Ok(rendered)
    }
    /// Busca `query` en el texto del documento abierto.
    ///
    /// Devuelve una caja por cada coincidencia, en orden de página y de lectura.
    /// Las páginas sin capa de texto se saltan. La búsqueda no distingue
    /// mayúsculas, como en el prototipo.
    pub fn find_text<F>(&self, query: &str, keep_going: F) -> Result<Vec<TextHit>, PdfError>
    where
        F: Fn() -> bool,
    {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }

        let doc = self.current_doc.as_ref().ok_or(PdfError::NoDocument)?;
        let pages = doc.pages();
        let options = PdfSearchOptions::new();
        let mut hits = Vec::new();

        for index in 0..pages.len() {
            if hits.len() >= MAX_TEXT_HITS {
                break;
            }
            // Cada pocas páginas se comprueba si llegó una búsqueda nueva: en un
            // documento de miles de páginas, una consulta vieja no debe tapar
            // el render de la página que el usuario está mirando.
            if index % 8 == 0 && !keep_going() {
                return Ok(Vec::new());
            }
            let page = pages.get(index).map_err(|error| PdfError::Page {
                page: index as usize + 1,
                detail: error.to_string(),
            })?;
            let height = page.height().value;
            // Un escaneo sin texto no es un error de la búsqueda: se omite.
            let Ok(text) = page.text() else {
                continue;
            };
            let Ok(search) = text.search(query, &options) else {
                continue;
            };

            for segments in search.iter(PdfSearchDirection::SearchForward) {
                for segment in segments.iter() {
                    let bounds = segment.bounds();
                    hits.push(TextHit {
                        page: index as usize,
                        x: bounds.left().value,
                        y: height - bounds.top().value,
                        width: bounds.width().value,
                        height: bounds.height().value,
                    });
                    if hits.len() >= MAX_TEXT_HITS {
                        return Ok(hits);
                    }
                }
            }
        }

        Ok(hits)
    }

    /// Extrae los caracteres de una página con su caja, para copiar texto.
    ///
    /// PDFium devuelve los caracteres en orden de lectura. Las cajas se convierten
    /// a coordenadas con el origen arriba a la izquierda, como el resto del
    /// lector. Los caracteres sin caja utilizable se descartan.
    pub fn page_text(&self, page_index: usize) -> Result<PageText, PdfError> {
        let doc = self.current_doc.as_ref().ok_or(PdfError::NoDocument)?;
        let pages = doc.pages();
        let total_pages = pages.len() as usize;
        if page_index >= total_pages || page_index > u16::MAX as usize {
            return Err(PdfError::PageOutOfRange {
                page: page_index + 1,
                total: total_pages,
            });
        }

        let page = pages
            .get(page_index as u16)
            .map_err(|error| PdfError::Page {
                page: page_index + 1,
                detail: error.to_string(),
            })?;
        let height = page.height().value;
        if !height.is_finite() {
            return Ok(PageText::default());
        }
        let Ok(text) = page.text() else {
            return Ok(PageText::default());
        };

        let mut chars = Vec::new();
        let mut char_font_ids: Vec<usize> = Vec::new();
        let mut font_ids: std::collections::HashMap<String, usize> =
            std::collections::HashMap::new();
        let mut font_names: Vec<String> = Vec::new();
        let mut font_stats: Vec<FontAdvanceStats> = Vec::new();
        for ch in text.chars().iter() {
            let Some(value) = ch.unicode_char() else {
                continue;
            };
            // El retorno de carro no aporta nada: el salto se deduce al copiar.
            if value == '\r' {
                continue;
            }
            let Ok(bounds) = ch.loose_bounds() else {
                continue;
            };
            let left = bounds.left().value;
            let top = bounds.top().value;
            let width = bounds.width().value;
            let char_height = bounds.height().value;
            let y = height - top;
            // Descarta glifos con geometría corrupta o no finita para no propagar NaN/inf a la UI.
            if !left.is_finite()
                || !top.is_finite()
                || !width.is_finite()
                || !char_height.is_finite()
                || !y.is_finite()
            {
                continue;
            }
            // Los espacios sin glifo tienen ancho cero; se conservan porque
            // separan palabras al copiar.
            if width <= 0.0 && !value.is_whitespace() {
                continue;
            }
            let raw_font_name = ch.font_name();
            let font_name = raw_font_name.to_ascii_lowercase();
            let is_monospace = ch.font_is_fixed_pitch()
                || font_name.contains("mono")
                || font_name.contains("courier")
                || font_name.contains("consolas");
            const SERIF_HINTS: &[&str] = &[
                "times",
                "georgia",
                "garamond",
                "cambria",
                "serif",
                "palatino",
                "baskerville",
                "minion",
                "century",
                "caslon",
                "bookman",
                "constantia",
                "calisto",
                "bodoni",
                "didot",
                "goudy",
                "sabon",
                "lora",
                "merriweather",
                "crimson",
                "bitter",
                "perpetua",
                "rockwell",
                "sylfaen",
                "utopia",
                "charter",
                "plantin",
                "antiqua",
                "roman",
                "nimbusrom",
                "cmr",
                "ptserif",
            ];
            let is_serif = !is_monospace
                && (ch.font_is_serif() || SERIF_HINTS.iter().any(|hint| font_name.contains(hint)));
            let font_hint = if font_name.contains("calibri") {
                Some(woffices_core::SystemFontHint::Calibri)
            } else if font_name.contains("segoe") {
                Some(woffices_core::SystemFontHint::SegoeUi)
            } else if font_name.contains("georgia") {
                Some(woffices_core::SystemFontHint::Georgia)
            } else if font_name.contains("verdana") {
                Some(woffices_core::SystemFontHint::Verdana)
            } else if font_name.contains("tahoma") {
                Some(woffices_core::SystemFontHint::Tahoma)
            } else if font_name.contains("consola") {
                Some(woffices_core::SystemFontHint::Consolas)
            } else {
                None
            };
            let weight = ch.font_weight();
            let font_weight = match weight {
                Some(PdfFontWeight::Weight100) => 100,
                Some(PdfFontWeight::Weight200) => 200,
                Some(PdfFontWeight::Weight300) => 300,
                Some(PdfFontWeight::Weight400Normal) => 400,
                Some(PdfFontWeight::Weight500) => 500,
                Some(PdfFontWeight::Weight600) => 600,
                Some(PdfFontWeight::Weight700Bold) => 700,
                Some(PdfFontWeight::Weight800) => 800,
                Some(PdfFontWeight::Weight900) => 900,
                Some(PdfFontWeight::Custom(w)) => w.min(u32::from(u16::MAX)) as u16,
                None => 0,
            };
            let is_bold = ch.font_is_bold_reenforced()
                || font_name_looks_bold(&font_name)
                || font_weight >= 600;
            let is_italic = ch.font_is_italic()
                || font_name.contains("italic")
                || font_name.contains("oblique");
            let color = ch
                .fill_color()
                .map(|c| [c.red(), c.green(), c.blue()])
                .unwrap_or([0, 0, 0]);
            let raw_font_size = ch.scaled_font_size().value;
            let font_size = if raw_font_size.is_finite() {
                raw_font_size.max(0.0)
            } else {
                0.0
            };

            let font_idx = if let Some(&idx) = font_ids.get(&font_name) {
                idx
            } else {
                let idx = font_stats.len();
                font_stats.push(FontAdvanceStats::default());
                font_names.push(raw_font_name.trim_start_matches('/').to_owned());
                font_ids.insert(font_name, idx);
                idx
            };
            if !value.is_whitespace() && width > 0.0 && font_size > 0.0 {
                font_stats[font_idx].record(value, width / font_size);
            }
            char_font_ids.push(font_idx);

            chars.push(TextChar {
                ch: value,
                x: left,
                y,
                width,
                height: char_height,
                style: TextStyle {
                    font_size,
                    is_serif,
                    is_monospace,
                    is_bold,
                    is_italic,
                    color,
                    font_hint,
                    font_weight,
                    font_id: (font_idx as u32).saturating_add(1),
                },
            });
        }

        // Algunos PDFs exportan fuentes monoespaciadas (p. ej. Supply) con
        // Flags=Serif y sin bit FixedPitch; si sus glifos estrechos y anchos
        // tienen el mismo avance relativo, prevalece la métrica real.
        let mono_fonts: Vec<bool> = font_stats
            .iter()
            .map(|stats| stats.looks_monospace())
            .collect();
        for (ch, font_idx) in chars.iter_mut().zip(char_font_ids) {
            if mono_fonts[font_idx] {
                ch.style.is_monospace = true;
                ch.style.is_serif = false;
            }
        }

        Ok(PageText { chars, font_names })
    }

    /// Enumera objetos visibles de una pagina (imagenes, XObjects, trazados, etc.).
    pub fn page_objects(&self, page_index: usize) -> Result<PageObjects, PdfError> {
        let doc = self.current_doc.as_ref().ok_or(PdfError::NoDocument)?;
        let pages = doc.pages();
        let total_pages = pages.len() as usize;
        if page_index >= total_pages || page_index > u16::MAX as usize {
            return Err(PdfError::PageOutOfRange {
                page: page_index + 1,
                total: total_pages,
            });
        }

        let page = pages
            .get(page_index as u16)
            .map_err(|error| PdfError::Page {
                page: page_index + 1,
                detail: error.to_string(),
            })?;
        let page_height = page.height().value;

        let mut items = Vec::new();
        for (index, object) in page.objects().iter().enumerate() {
            let kind = match object.object_type() {
                PdfPageObjectType::Image => PageObjectKind::Image,
                PdfPageObjectType::XObjectForm => PageObjectKind::FormXObject,
                PdfPageObjectType::Path => PageObjectKind::Path,
                PdfPageObjectType::Shading => PageObjectKind::Shading,
                _ => PageObjectKind::Other,
            };

            let Ok(bounds) = object.bounds() else {
                continue;
            };
            let x = bounds.left().value;
            let y = page_height - bounds.top().value;
            let width = bounds.width().value;
            let height = bounds.height().value;
            if !width.is_finite()
                || !height.is_finite()
                || !x.is_finite()
                || !y.is_finite()
                || width <= 0.0
                || height <= 0.0
            {
                continue;
            }

            items.push(PageObject {
                index,
                kind,
                bounds: PdfRect::new(x, y, width, height),
                pixel_width: None,
                pixel_height: None,
            });
        }

        let annotations = extract_page_annotations(&page, page_index, page_height);

        Ok(PageObjects { items, annotations })
    }

    /// Lista todas las notas y marcados de texto guardados en el documento abierto.
    pub fn document_annotations(&self) -> Result<Vec<PageAnnotation>, PdfError> {
        let doc = self.current_doc.as_ref().ok_or(PdfError::NoDocument)?;
        let pages = doc.pages();
        let mut all = Vec::new();
        for (page_index, page) in pages.iter().enumerate() {
            let page_height = page.height().value;
            let mut page_annots = extract_page_annotations(&page, page_index, page_height);
            all.append(&mut page_annots);
        }
        Ok(all)
    }

    /// Renderiza una región de la página (en puntos PDF sin escalar) como imagen RGBA.
    pub fn render_region(
        &self,
        page_index: usize,
        rect: PdfRect,
        target_scale: f32,
        theme: ReaderTheme,
    ) -> Result<RasterImage, PdfError> {
        let clamped_zoom = target_scale.clamp(0.25, 4.0);
        let rendered = self.render_page(
            page_index,
            clamped_zoom,
            1.0,
            theme,
            false,
            RenderQuality::Sharp,
            0,
        )?;
        let page_w = (rendered.display_width / clamped_zoom).max(1.0);
        let page_h = (rendered.display_height / clamped_zoom).max(1.0);
        let img_w = rendered.image.width.max(1);
        let img_h = rendered.image.height.max(1);

        let (x0, y0, x1, y1) = crop_bounds_for_region(rect, page_w, page_h, img_w, img_h);
        let out_w = x1 - x0;
        let out_h = y1 - y0;

        let mut rgba = vec![255_u8; out_w * out_h * 4];
        for row in 0..out_h {
            let src_y = y0 + row;
            let src_start = (src_y * img_w + x0) * 4;
            let src_end = src_start + out_w * 4;
            let dst_start = row * out_w * 4;
            let dst_end = dst_start + out_w * 4;
            if let (Some(src), Some(dst)) = (
                rendered.image.rgba.get(src_start..src_end),
                rgba.get_mut(dst_start..dst_end),
            ) {
                dst.copy_from_slice(src);
            }
        }

        Ok(RasterImage {
            width: out_w,
            height: out_h,
            rgba,
        })
    }

    /// Extrae una imagen de una pagina como bitmap RGBA.
    pub fn extract_page_image(
        &self,
        page_index: usize,
        object_index: usize,
    ) -> Result<RasterImage, PdfError> {
        let doc = self.current_doc.as_ref().ok_or(PdfError::NoDocument)?;
        let pages = doc.pages();
        let total_pages = pages.len() as usize;
        if page_index >= total_pages || page_index > u16::MAX as usize {
            return Err(PdfError::PageOutOfRange {
                page: page_index + 1,
                total: total_pages,
            });
        }

        let page = pages
            .get(page_index as u16)
            .map_err(|error| PdfError::Page {
                page: page_index + 1,
                detail: error.to_string(),
            })?;

        let object = page
            .objects()
            .iter()
            .nth(object_index)
            .ok_or_else(|| PdfError::Page {
                page: page_index + 1,
                detail: format!("No se encontró el objeto de imagen #{object_index}."),
            })?;

        let image_object = object.as_image_object().ok_or_else(|| PdfError::Page {
            page: page_index + 1,
            detail: format!("El objeto #{object_index} no es una imagen."),
        })?;

        let bitmap = image_object
            .get_raw_bitmap()
            .map_err(|error| PdfError::Page {
                page: page_index + 1,
                detail: format!("No se pudo extraer la imagen: {error}"),
            })?;
        let (width, height, rgba) = bitmap_to_rgba(&bitmap);
        Ok(RasterImage {
            width,
            height,
            rgba,
        })
    }

    /// Renderiza una miniatura de la primera página sin reemplazar el documento
    /// actualmente abierto en el lector.
    pub fn render_thumbnail(
        &self,
        path: &Path,
        max_width: u32,
        max_height: u32,
        theme: ReaderTheme,
    ) -> Result<RasterImage, PdfError> {
        let doc = self
            .pdfium
            .load_pdf_from_file(path, None)
            .map_err(|error| PdfError::Open(error.to_string()))?;

        let mut page = doc.pages().get(0).map_err(|error| PdfError::Page {
            page: 1,
            detail: error.to_string(),
        })?;

        let (img, _) = render_page_miniature(
            &doc, &mut page, 1, max_width, max_height, theme, false, None,
        )?;
        Ok(img)
    }

    /// Renderiza una miniatura de una página del documento abierto en el lector.
    pub fn render_page_thumbnail(
        &self,
        page_index: usize,
        max_width: u32,
        max_height: u32,
        theme: ReaderTheme,
        preserve_images: bool,
    ) -> Result<RasterImage, PdfError> {
        let doc = self.current_doc.as_ref().ok_or(PdfError::NoDocument)?;
        let pages = doc.pages();
        let total_pages = pages.len() as usize;
        if page_index >= total_pages || page_index > u16::MAX as usize {
            return Err(PdfError::PageOutOfRange {
                page: page_index + 1,
                total: total_pages,
            });
        }
        let page_number = page_index + 1;
        let mut page = pages
            .get(page_index as u16)
            .map_err(|error| PdfError::Page {
                page: page_number,
                detail: error.to_string(),
            })?;

        let cached = self
            .image_region_cache
            .lock()
            .ok()
            .and_then(|mut c| c.get(page_index));
        let (img, updated_cache) = render_page_miniature(
            doc,
            &mut page,
            page_number,
            max_width,
            max_height,
            theme,
            preserve_images,
            cached,
        )?;
        if let Some(entry) = updated_cache
            && let Ok(mut c) = self.image_region_cache.lock()
        {
            c.insert(page_index, entry);
        }
        Ok(img)
    }

    /// Extrae metadatos y texto normalizado de todas las páginas de `path` sin
    /// reemplazar el documento abierto en el lector.
    ///
    /// # Errors
    ///
    /// Devuelve [`PdfError::Open`] si el archivo no se puede abrir o
    /// [`PdfError::Page`] si falla el acceso a alguna página.
    pub fn extract_document_text(&self, path: &Path) -> Result<ExtractedDocument, PdfError> {
        let doc = self
            .pdfium
            .load_pdf_from_file(path, None)
            .map_err(|error| PdfError::Open(error.to_string()))?;

        let pages_ref = doc.pages();
        let total = pages_ref.len();
        let metadata = self.inspect_file(path)?;
        let mut extracted_pages = Vec::with_capacity(usize::from(total));

        for index in 0..total {
            let page = pages_ref.get(index).map_err(|error| PdfError::Page {
                page: usize::from(index) + 1,
                detail: error.to_string(),
            })?;
            let raw = page.text().map(|text| text.all()).unwrap_or_default();
            extracted_pages.push(ExtractedPage::from_raw(u32::from(index), &raw));
        }

        Ok(ExtractedDocument::new(metadata, extracted_pages))
    }

    /// Prepara una página de `path` para OCR local reutilizando el último documento abierto.
    ///
    /// Si la hoja ya posee al menos [`woffices_core::SCANNED_SPARSE_PAGE_CHARS`] caracteres
    /// nativos, omite el renderizado y devuelve `native_text = Some(...)`. En caso contrario
    /// devuelve el buffer `Gray8` a la resolución `dpi` solicitada (acotada por `max_dimension`).
    ///
    /// # Errors
    ///
    /// Devuelve [`PdfError::Open`], [`PdfError::PageOutOfRange`], [`PdfError::Page`] o
    /// [`PdfError::Render`] si el documento no se puede abrir o rasterizar.
    pub fn render_ocr_page(
        &self,
        path: &Path,
        page_index: u32,
        dpi: u16,
        max_dimension: u32,
    ) -> Result<(u32, u32, Vec<u8>, Option<String>), PdfError> {
        let file_len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        let mut cache = self
            .ocr_doc_cache
            .lock()
            .map_err(|_| PdfError::Init("caché OCR bloqueada".to_owned()))?;
        let needs_load = match cache.as_ref() {
            Some(entry) => entry.path != path || entry.len != file_len,
            None => true,
        };
        if needs_load {
            let doc = self
                .pdfium
                .load_pdf_from_file(path, None)
                .map_err(|error| PdfError::Open(error.to_string()))?;
            *cache = Some(OcrDocCacheEntry {
                path: path.to_path_buf(),
                len: file_len,
                doc,
            });
        }
        let Some(entry) = cache.as_ref() else {
            return Err(PdfError::NoDocument);
        };

        let pages = entry.doc.pages();
        let total = usize::from(pages.len());
        let idx = usize::try_from(page_index).unwrap_or(usize::MAX);
        if idx >= total || idx > usize::from(u16::MAX) {
            return Err(PdfError::PageOutOfRange {
                page: idx.saturating_add(1),
                total,
            });
        }
        let page = pages.get(idx as u16).map_err(|error| PdfError::Page {
            page: idx + 1,
            detail: error.to_string(),
        })?;

        let raw_text = page.text().map(|t| t.all()).unwrap_or_default();
        let normalized = woffices_core::normalize_page_text(&raw_text);
        let native_chars = u32::try_from(normalized.chars().count()).unwrap_or(u32::MAX);
        if native_chars >= woffices_core::SCANNED_SPARSE_PAGE_CHARS {
            return Ok((0, 0, Vec::new(), Some(normalized)));
        }

        let base_w = page.width().value.max(1.0);
        let base_h = page.height().value.max(1.0);
        let clamped_dpi = f32::from(woffices_core::clamp_ocr_dpi(dpi));
        let mut scale = clamped_dpi / 72.0;
        let max_side = max_dimension.max(64) as f32;
        if (base_w * scale).max(base_h * scale) > max_side {
            scale = max_side / base_w.max(base_h);
        }
        let target_w = (base_w * scale).round().max(1.0) as i32;
        let target_h = (base_h * scale).round().max(1.0) as i32;

        let render_config = PdfRenderConfig::new()
            .set_target_width(target_w)
            .set_target_height(target_h)
            .set_clear_color(pdfium_render::prelude::PdfColor::WHITE);
        let bitmap = page
            .render_with_config(&render_config)
            .map_err(|error| PdfError::Render {
                page: idx + 1,
                detail: error.to_string(),
            })?;
        let (width, height, rgba) = bitmap_to_rgba(&bitmap);
        drop(bitmap);

        let mut gray8 = rgba_to_gray8(&rgba);
        enhance_low_contrast_gray8(&mut gray8);
        let w_u32 = u32::try_from(width).unwrap_or(0);
        let h_u32 = u32::try_from(height).unwrap_or(0);
        Ok((w_u32, h_u32, gray8, None))
    }
}

/// Convierte píxeles `RGBA8` en `Gray8` componiendo sobre fondo blanco.
fn rgba_to_gray8(rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len() / 4);
    for px in rgba.as_chunks::<4>().0 {
        let a = u32::from(px[3]);
        let r = (u32::from(px[0]) * a + 255 * (255 - a)) / 255;
        let g = (u32::from(px[1]) * a + 255 * (255 - a)) / 255;
        let b = (u32::from(px[2]) * a + 255 * (255 - a)) / 255;
        let luma = (77 * r + 150 * g + 29 * b) >> 8;
        out.push(luma as u8);
    }
    out
}

/// Estira linealmente el contraste de escaneos apagados o amarillentos (`p99 - p1` en `16..180`).
///
/// Deja intactas las hojas en blanco (`< 16`) y las capturas ya nítidas (`>= 180`).
fn enhance_low_contrast_gray8(gray8: &mut [u8]) {
    if gray8.is_empty() {
        return;
    }
    let mut hist = [0_usize; 256];
    for &px in gray8.iter() {
        hist[usize::from(px)] += 1;
    }
    let total = gray8.len();
    let low_target = total / 100;
    let high_target = total.saturating_sub(total / 100);

    let mut acc = 0_usize;
    let mut p1 = 0_u8;
    let mut p99 = 255_u8;
    let mut found_low = false;
    for (level, &count) in hist.iter().enumerate() {
        acc = acc.saturating_add(count);
        if !found_low && acc >= low_target {
            p1 = level as u8;
            found_low = true;
        }
        if acc >= high_target {
            p99 = level as u8;
            break;
        }
    }

    let range = p99.saturating_sub(p1);
    if !(16..180).contains(&range) {
        return;
    }
    let denom = u32::from(range);
    let min_v = u32::from(p1);
    for px in gray8.iter_mut() {
        let stretched = u32::from(*px)
            .saturating_sub(min_v)
            .saturating_mul(255)
            .checked_div(denom)
            .unwrap_or(0)
            .min(255);
        *px = stretched as u8;
    }
}

/// Recolecta las regiones de objetos `Image` en píxeles junto con su bitmap
/// RGBA procesado (`SMask`/alfa real de PDFium) cuando la imagen tiene
/// transparencia y está alineada a los ejes.
///
/// Desactiva temporalmente la regeneración automática de contenido de
/// `pdfium-render` 0.8.37: `get_processed_bitmap_with_size` transforma el
/// objeto en memoria y dispara `FPDFPage_GenerateContent()` antes de restaurar
/// la matriz, lo que corrompe la escala/posición al recargar la página.
fn collect_image_regions(
    doc: &PdfDocument<'_>,
    page: &mut PdfPage<'_>,
    img_w: usize,
    img_h: usize,
    cached: Option<CachedPageImages>,
) -> (Vec<ImageRegion>, CachedPageImages) {
    if let Some(ref entry) = cached {
        if !entry.has_images {
            return (Vec::new(), entry.clone());
        }
        if let Some(((cw, ch), ref regions)) = entry.exact
            && cw == img_w
            && ch == img_h
        {
            return (regions.clone(), entry.clone());
        }
    }

    let mut opaque_object_indices = cached
        .as_ref()
        .map(|entry| entry.opaque_object_indices.clone())
        .unwrap_or_default();

    let prev_strategy = page.content_regeneration_strategy();
    page.set_content_regeneration_strategy(PdfPageContentRegenerationStrategy::Manual);

    let page_w = page.width().value.max(1.0);
    let page_h = page.height().value.max(1.0);
    let page_area = img_w.saturating_mul(img_h);
    let mut regions = Vec::new();
    let mut overlay_bytes = 0_usize;
    for (obj_idx, object) in page.objects().iter().enumerate() {
        if object.object_type() != PdfPageObjectType::Image {
            continue;
        }
        let Ok(bounds) = object.bounds() else {
            continue;
        };
        let x = bounds.left().value;
        let y = page_h - bounds.top().value;
        let width = bounds.width().value;
        let height = bounds.height().value;
        if !x.is_finite()
            || !y.is_finite()
            || !width.is_finite()
            || !height.is_finite()
            || width <= 0.0
            || height <= 0.0
        {
            continue;
        }
        let (x0, y0, x1, y1) = crop_bounds_for_region(
            PdfRect::new(x, y, width, height),
            page_w,
            page_h,
            img_w,
            img_h,
        );
        let rw = x1.saturating_sub(x0);
        let rh = y1.saturating_sub(y0);
        if rw < 4 || rh < 4 {
            continue;
        }
        // Evitamos extraer bitmaps de escaneos/fondos de página completa.
        if rw.saturating_mul(rh).saturating_mul(4) >= page_area.saturating_mul(3) {
            continue;
        }
        let known_opaque = opaque_object_indices.contains(&obj_idx);
        let overlay = if known_opaque {
            None
        } else {
            object.as_image_object().and_then(|img| {
                let m = img.matrix().ok()?;
                let axis_aligned =
                    m.b().abs() < 1e-4 && m.c().abs() < 1e-4 && m.a() > 0.0 && m.d() > 0.0;
                if !axis_aligned {
                    opaque_object_indices.insert(obj_idx);
                    return None;
                }
                let target_w = i32::try_from(rw).ok()?;
                let target_h = i32::try_from(rh).ok()?;
                let bmp = img
                    .get_processed_bitmap_with_size(doc, target_w, target_h)
                    .ok()?;
                let bw = bmp.width() as usize;
                let bh = bmp.height() as usize;
                if bw == 0 || bh == 0 {
                    opaque_object_indices.insert(obj_idx);
                    return None;
                }
                // `as_rgba_bytes` normaliza BGRA -> RGBA cuando reverse_byte_order es false.
                let bytes = bmp.as_rgba_bytes();
                let (chunks, _) = bytes.as_chunks::<4>();
                if chunks.len() < bw.saturating_mul(bh) {
                    return None;
                }
                let has_alpha = chunks.iter().any(|p| p[3] < 255);
                if has_alpha {
                    overlay_bytes = overlay_bytes.saturating_add(bytes.len());
                    Some(ImageOverlay {
                        width: bw,
                        height: bh,
                        rgba: bytes,
                    })
                } else {
                    opaque_object_indices.insert(obj_idx);
                    None
                }
            })
        };
        regions.push(ImageRegion {
            rect: ImagePixelRect::new(x0, y0, x1, y1),
            overlay,
        });
    }

    page.set_content_regeneration_strategy(prev_strategy);
    let has_images = !regions.is_empty();
    let exact = (overlay_bytes <= MAX_IMAGE_CACHE_BYTES).then(|| ((img_w, img_h), regions.clone()));
    let next_cache = CachedPageImages {
        has_images,
        opaque_object_indices,
        exact,
    };
    (regions, next_cache)
}

/// ClearType/LCD solo produce subpíxeles correctos sobre fondo claro y sin
/// rotación impar; invertir/tintar canales RGB o rotar 90°/270° genera halos.
const fn should_use_lcd_text(theme: ReaderTheme, rotation_quarter_turns: u8) -> bool {
    matches!(theme, ReaderTheme::Light) && rotation_quarter_turns.is_multiple_of(2)
}

const fn pdfium_rotation(rotation_quarter_turns: u8) -> PdfPageRenderRotation {
    match rotation_quarter_turns % 4 {
        1 => PdfPageRenderRotation::Degrees90,
        2 => PdfPageRenderRotation::Degrees180,
        3 => PdfPageRenderRotation::Degrees270,
        _ => PdfPageRenderRotation::None,
    }
}

/// `collect_image_regions` opera en coordenadas sin rotar; solo cuando se
/// preservan imágenes en tema oscuro/sepia usamos el respaldo en CPU tras
/// aplicar el tema. En el resto de casos PDFium rota nativamente sin copia extra.
const fn should_rotate_in_pdfium(steps: u8, theme: ReaderTheme, preserve_images: bool) -> bool {
    steps != 0 && !(preserve_images && !matches!(theme, ReaderTheme::Light))
}

fn clamp_tile_rect(rect: TileRect, full_width: u32, full_height: u32) -> Option<TileRect> {
    if rect.x >= full_width || rect.y >= full_height || rect.width == 0 || rect.height == 0 {
        return None;
    }
    let width = rect.width.min(full_width - rect.x);
    let height = rect.height.min(full_height - rect.y);
    (width > 0 && height > 0).then_some(TileRect {
        x: rect.x,
        y: rect.y,
        width,
        height,
    })
}

fn target_pixel_width(
    base_width: f32,
    base_height: f32,
    zoom: f32,
    pixels_per_point: f32,
    quality: RenderQuality,
) -> i32 {
    let clamped_zoom = zoom.clamp(0.25, 4.0);
    let ppp = pixels_per_point.clamp(0.5, 4.0);
    let (quality_scale, pixel_budget) = match quality {
        RenderQuality::Fast => (RENDER_SCALE, MAX_PIXELS_FAST),
        RenderQuality::Sharp => (SHARP_SCALE, MAX_PIXELS_SHARP),
    };
    let effective_zoom = clamped_zoom * ppp;
    let budget_scale = (pixel_budget / (base_width * base_height)).sqrt();
    let scale = (quality_scale * effective_zoom)
        .min(MAX_TEXTURE_DIM / base_width)
        .min(budget_scale);
    (base_width * scale).round().max(1.0) as i32
}

/// Renderiza una página ya abierta con el ajuste de calidad/HiDPI, rotación y tema.
#[expect(
    clippy::too_many_arguments,
    reason = "recibe documento para extraer máscaras alfa reales (`SMask`), página, caché y opciones de render"
)]
fn render_pdf_page(
    doc: &PdfDocument<'_>,
    page: &mut PdfPage<'_>,
    page_index: usize,
    zoom: f32,
    pixels_per_point: f32,
    theme: ReaderTheme,
    preserve_images: bool,
    quality: RenderQuality,
    rotation_quarter_turns: u8,
    cached_images: Option<CachedPageImages>,
) -> Result<(RenderedPage, Option<CachedPageImages>), PdfError> {
    let base_width = page.width().value.max(1.0);
    let base_height = page.height().value.max(1.0);
    let clamped_zoom = zoom.clamp(0.25, 4.0);
    let steps = rotation_quarter_turns % 4;
    let native_rotate = should_rotate_in_pdfium(steps, theme, preserve_images);
    let target_width = target_pixel_width(base_width, base_height, zoom, pixels_per_point, quality);

    let mut render_config = PdfRenderConfig::new()
        .set_target_width(target_width)
        .use_lcd_text_rendering(should_use_lcd_text(theme, steps));
    if native_rotate {
        render_config = render_config.rotate(pdfium_rotation(steps), true);
    }
    let bitmap = page
        .render_with_config(&render_config)
        .map_err(|error| PdfError::Render {
            page: page_index + 1,
            detail: error.to_string(),
        })?;

    let (mut width, mut height, mut rgba) = bitmap_to_rgba(&bitmap);
    drop(bitmap);
    let (image_regions, updated_cache) = if preserve_images && !matches!(theme, ReaderTheme::Light)
    {
        let (regions, next_cache) = collect_image_regions(doc, page, width, height, cached_images);
        (regions, Some(next_cache))
    } else {
        (Vec::new(), None)
    };
    apply_page_theme_with_images(
        &mut rgba,
        width,
        height,
        theme,
        preserve_images,
        &image_regions,
    );

    if steps != 0 && !native_rotate {
        let (rw, rh, r_rgba) = rotate_rgba_clockwise(width, height, rgba, steps);
        width = rw;
        height = rh;
        rgba = r_rgba;
    }

    let (display_width, display_height) = if steps % 2 == 1 {
        (base_height * clamped_zoom, base_width * clamped_zoom)
    } else {
        (base_width * clamped_zoom, base_height * clamped_zoom)
    };

    Ok((
        RenderedPage {
            image: RasterImage {
                width,
                height,
                rgba,
            },
            display_width,
            display_height,
        },
        updated_cache,
    ))
}

/// Rota un buffer RGBA en pasos de 90° en sentido horario sin tocar el PDF.
fn rotate_rgba_clockwise(
    width: usize,
    height: usize,
    rgba: Vec<u8>,
    quarter_turns: u8,
) -> (usize, usize, Vec<u8>) {
    let steps = quarter_turns % 4;
    if steps == 0 || width == 0 || height == 0 {
        return (width, height, rgba);
    }
    let Some(expected) = width.checked_mul(height).and_then(|px| px.checked_mul(4)) else {
        return (width, height, rgba);
    };
    if rgba.len() != expected {
        return (width, height, rgba);
    }
    let (dst_w, dst_h) = if steps % 2 == 1 {
        (height, width)
    } else {
        (width, height)
    };
    let mut out = vec![0_u8; expected];
    for y in 0..height {
        for x in 0..width {
            let (dx, dy) = match steps {
                1 => (height - 1 - y, x),
                2 => (width - 1 - x, height - 1 - y),
                3 => (y, width - 1 - x),
                _ => (x, y),
            };
            let src = (y * width + x) * 4;
            let dst = (dy * dst_w + dx) * 4;
            out[dst..dst + 4].copy_from_slice(&rgba[src..src + 4]);
        }
    }
    (dst_w, dst_h, out)
}

/// Renderiza una página como miniatura con el tema de lectura aplicado.
#[expect(
    clippy::too_many_arguments,
    reason = "recibe documento, página, dimensiones, tema, preservación de imágenes y caché opcional"
)]
fn render_page_miniature(
    doc: &PdfDocument<'_>,
    page: &mut PdfPage<'_>,
    page_number: usize,
    max_width: u32,
    max_height: u32,
    theme: ReaderTheme,
    preserve_images: bool,
    cached_images: Option<CachedPageImages>,
) -> Result<(RasterImage, Option<CachedPageImages>), PdfError> {
    let base_width = page.width().value.max(1.0);
    let base_height = page.height().value.max(1.0);
    let scale_w = (max_width.max(1) as f32) / base_width;
    let scale_h = (max_height.max(1) as f32) / base_height;
    let scale = scale_w.min(scale_h);
    let target_width = (base_width * scale).round().max(1.0) as i32;

    let render_config = PdfRenderConfig::new()
        .set_target_width(target_width)
        .use_lcd_text_rendering(should_use_lcd_text(theme, 0));
    let bitmap = page
        .render_with_config(&render_config)
        .map_err(|error| PdfError::Render {
            page: page_number,
            detail: error.to_string(),
        })?;

    let (width, height, mut rgba) = bitmap_to_rgba(&bitmap);
    drop(bitmap);
    let (image_regions, updated_cache) = if preserve_images && !matches!(theme, ReaderTheme::Light)
    {
        let (regions, next_cache) = collect_image_regions(doc, page, width, height, cached_images);
        (regions, Some(next_cache))
    } else {
        (Vec::new(), None)
    };
    apply_page_theme_with_images(
        &mut rgba,
        width,
        height,
        theme,
        preserve_images,
        &image_regions,
    );

    Ok((
        RasterImage {
            width,
            height,
            rgba,
        },
        updated_cache,
    ))
}

/// Convierte un `PdfBitmap` a RGBA8.
///
/// Ruta rápida para el caso por defecto: `PdfRenderConfig::new()` activa
/// `reverse_byte_order` (`FPDF_REVERSE_BYTE_ORDER`), así que PDFium ya entrega
/// RGBA en memoria. En ese caso devolvemos el buffer crudo sin copiar ni
/// permutar canales (la permutación extra era la causa de los colores alterados).
///
/// Para formatos no empaquetados en 4 bytes (BGR/Gray) se delega a
/// `as_rgba_bytes()`, que maneja stride y expansión.
fn crop_bounds_for_region(
    rect: PdfRect,
    page_w: f32,
    page_h: f32,
    img_w: usize,
    img_h: usize,
) -> (usize, usize, usize, usize) {
    let scale_x = img_w as f32 / page_w.max(1.0);
    let scale_y = img_h as f32 / page_h.max(1.0);
    let x0 = ((rect.x.max(0.0) * scale_x).floor() as usize).min(img_w.saturating_sub(1));
    let y0 = ((rect.y.max(0.0) * scale_y).floor() as usize).min(img_h.saturating_sub(1));
    let x1 = (((rect.x + rect.width).max(0.0) * scale_x).ceil() as usize).clamp(x0 + 1, img_w);
    let y1 = (((rect.y + rect.height).max(0.0) * scale_y).ceil() as usize).clamp(y0 + 1, img_h);
    (x0, y0, x1, y1)
}

fn bitmap_to_rgba(bitmap: &PdfBitmap<'_>) -> (usize, usize, Vec<u8>) {
    let width = bitmap.width() as usize;
    let height = bitmap.height() as usize;
    let format = bitmap.format().unwrap_or(PdfBitmapFormat::BGRA);

    match format {
        #[expect(
            deprecated,
            reason = "pdfium-render deprecó estas variantes, pero PDFium aún las devuelve en Windows"
        )]
        PdfBitmapFormat::BGRA | PdfBitmapFormat::BGRx | PdfBitmapFormat::BRGx => {
            // Con reverse_byte_order=true (default de nuestro render config)
            // los bytes ya están en orden RGBA. No tocar.
            (width, height, bitmap.as_raw_bytes())
        }
        _ => {
            let bytes = bitmap.as_rgba_bytes();
            let rgba = if bytes.len() == width * height {
                let mut rgba = Vec::with_capacity(width * height * 4);
                for gray in bytes {
                    rgba.extend_from_slice(&[gray, gray, gray, 255]);
                }
                rgba
            } else {
                bytes
            };
            (width, height, rgba)
        }
    }
}

/// Hilo de render: el documento y PDFium viven aquí, nunca en el hilo de UI.
/// `Pdfium` y `PdfDocument` son `Send` con la feature `sync` de pdfium-render.
pub fn spawn_render_worker(
    engine: Option<PdfEngine>,
    requests: Receiver<RenderRequest>,
    responses: Sender<RenderResponse>,
    current_generation: Arc<AtomicU64>,
    visible_range: Arc<AtomicI64>,
    search_generation: Arc<AtomicU64>,
) -> Result<(), PdfError> {
    let has_engine = engine.is_some();
    let (bg_tx, bg_rx) = std::sync::mpsc::channel::<RenderRequest>();
    let bg_responses = responses.clone();
    std::thread::Builder::new()
        .name("pdf-background-worker".to_string())
        .spawn(move || {
            let bg_engine = if has_engine {
                PdfEngine::init().ok()
            } else {
                None
            };
            while let Ok(req) = bg_rx.recv() {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match req {
                    RenderRequest::Probe { document_id, path } => {
                        let response = match &bg_engine {
                            Some(eng) => match eng.inspect_file(&path) {
                                Ok(metadata) => RenderResponse::Probed {
                                    document_id,
                                    metadata,
                                },
                                Err(error) => RenderResponse::ProbeFailed {
                                    document_id,
                                    message: error.to_string(),
                                },
                            },
                            None => RenderResponse::ProbeFailed {
                                document_id,
                                message: "el motor PDFium no está disponible".to_string(),
                            },
                        };
                        let _ = bg_responses.send(response);
                    }
                    RenderRequest::ExtractText { document_id, path } => {
                        let response = match &bg_engine {
                            Some(eng) => match eng.extract_document_text(&path) {
                                Ok(extracted) => RenderResponse::ExtractedText {
                                    document_id,
                                    extracted,
                                },
                                Err(error) => RenderResponse::ExtractFailed {
                                    document_id,
                                    message: error.to_string(),
                                },
                            },
                            None => RenderResponse::ExtractFailed {
                                document_id,
                                message: "el motor PDFium no está disponible".to_string(),
                            },
                        };
                        let _ = bg_responses.send(response);
                    }
                    RenderRequest::RenderOcrPage {
                        document_id,
                        path,
                        page,
                        dpi,
                        max_dimension,
                    } => {
                        let response = match &bg_engine {
                            Some(eng) => match eng.render_ocr_page(&path, page, dpi, max_dimension)
                            {
                                Ok((width, height, gray8, native_text)) => {
                                    RenderResponse::OcrPageRendered {
                                        document_id,
                                        page,
                                        width,
                                        height,
                                        gray8,
                                        native_text,
                                    }
                                }
                                Err(error) => RenderResponse::OcrPageFailed {
                                    document_id,
                                    page,
                                    message: error.to_string(),
                                },
                            },
                            None => RenderResponse::OcrPageFailed {
                                document_id,
                                page,
                                message: "el motor PDFium no está disponible".to_string(),
                            },
                        };
                        let _ = bg_responses.send(response);
                    }
                    RenderRequest::Thumbnail {
                        document_id,
                        path,
                        max_width,
                        max_height,
                        theme,
                    } => {
                        let response = match &bg_engine {
                            Some(eng) => {
                                match eng.render_thumbnail(&path, max_width, max_height, theme) {
                                    Ok(image) => RenderResponse::Thumbnail { document_id, image },
                                    Err(_) => RenderResponse::ThumbnailFailed { document_id },
                                }
                            }
                            None => RenderResponse::ThumbnailFailed { document_id },
                        };
                        let _ = bg_responses.send(response);
                    }
                    _ => {}
                }));
            }
        })
        .map_err(|error| PdfError::Init(error.to_string()))?;

    std::thread::Builder::new()
        .name("pdf-render-worker".to_string())
        .spawn(move || {
            let mut engine = engine;
            let mut high_priority = std::collections::VecDeque::new();

            loop {
                while let Ok(req) = requests.try_recv() {
                    match req {
                        RenderRequest::Probe { .. }
                        | RenderRequest::ExtractText { .. }
                        | RenderRequest::RenderOcrPage { .. }
                        | RenderRequest::Thumbnail { .. } => {
                            let _ = bg_tx.send(req);
                        }
                        _ => {
                            high_priority.push_back(req);
                        }
                    }
                }

                let request = match high_priority.pop_front() {
                    Some(req) => req,
                    None => match requests.recv() {
                        Ok(req) => match req {
                            RenderRequest::Probe { .. }
                            | RenderRequest::ExtractText { .. }
                            | RenderRequest::RenderOcrPage { .. }
                            | RenderRequest::Thumbnail { .. } => {
                                let _ = bg_tx.send(req);
                                continue;
                            }
                            other => other,
                        },
                        Err(_) => break,
                    },
                };

                handle_render_request(
                    &mut engine,
                    request,
                    &responses,
                    &current_generation,
                    &visible_range,
                    &search_generation,
                );
            }
        })
        .map(|_handle| ())
        .map_err(|error| PdfError::Thread(error.to_string()))
}

/// Ejecuta una única petición de [`RenderRequest`] sobre el propietario de PDFium.
///
/// Reutilizada tanto por el worker en proceso ([`spawn_render_worker`]) como por
/// el proceso hijo aislado (`--pdf-worker`).
pub(crate) fn handle_render_request(
    engine: &mut Option<PdfEngine>,
    request: RenderRequest,
    responses: &Sender<RenderResponse>,
    current_generation: &AtomicU64,
    visible_range: &AtomicI64,
    search_generation: &AtomicU64,
) {
    match request {
        RenderRequest::CloseDocument { reply_id } => {
            if let Some(engine) = engine.as_mut() {
                engine.close_document();
            }
            let _ = responses.send(RenderResponse::DocumentClosed { reply_id });
        }
        RenderRequest::PrintDocument {
            path,
            pdf_bytes,
            job,
            cancel,
            job_id,
        } => {
            let loaded_dll = LOADED_PDFIUM_PATH.get().map(PathBuf::as_path);
            let source_bytes = match pdf_bytes {
                Some(bytes) => Ok(bytes),
                None => std::fs::read(&path)
                    .map_err(|err| PdfError::Print(format!("no se pudo leer el PDF: {err}"))),
            };
            let result = source_bytes.and_then(|bytes| {
                let mut on_progress = |done: usize, total: usize| {
                    let _ = responses.send(RenderResponse::PrintProgress {
                        job_id,
                        done,
                        total,
                    });
                };
                crate::print_pdf_bytes(loaded_dll, &bytes, &job, &cancel, &mut on_progress)
            });
            let response = match result {
                Ok(pages_printed) => RenderResponse::PrintFinished {
                    job_id,
                    pages_printed,
                },
                Err(PdfError::PrintCancelled) => RenderResponse::PrintCancelled { job_id },
                Err(err) => RenderResponse::PrintFailed {
                    job_id,
                    message: err.to_string(),
                },
            };
            let _ = responses.send(response);
        }
        RenderRequest::Open {
            path,
            generation: request_generation,
        } => {
            let result = match engine.as_mut() {
                Some(engine) => engine.open_file(&path),
                None => Err(PdfError::Init(
                    "el motor PDFium no está disponible".to_string(),
                )),
            };

            let response = match result {
                Ok(info) => RenderResponse::Opened {
                    generation: request_generation,
                    info,
                },
                Err(error) => RenderResponse::Error {
                    generation: request_generation,
                    message: error.to_string(),
                },
            };
            let _ = responses.send(response);
        }
        RenderRequest::Probe { document_id, path } => {
            let response = match &engine {
                Some(engine) => match engine.inspect_file(&path) {
                    Ok(metadata) => RenderResponse::Probed {
                        document_id,
                        metadata,
                    },
                    Err(error) => RenderResponse::ProbeFailed {
                        document_id,
                        message: error.to_string(),
                    },
                },
                None => RenderResponse::ProbeFailed {
                    document_id,
                    message: "el motor PDFium no está disponible".to_string(),
                },
            };
            let _ = responses.send(response);
        }
        RenderRequest::Thumbnail {
            document_id,
            path,
            max_width,
            max_height,
            theme,
        } => {
            let response = match &engine {
                Some(engine) => {
                    match engine.render_thumbnail(&path, max_width, max_height, theme) {
                        Ok(image) => RenderResponse::Thumbnail { document_id, image },
                        Err(_) => RenderResponse::ThumbnailFailed { document_id },
                    }
                }
                None => RenderResponse::ThumbnailFailed { document_id },
            };
            let _ = responses.send(response);
        }
        RenderRequest::PageThumbnail {
            page,
            max_width,
            max_height,
            theme,
            preserve_images,
            generation: request_generation,
        } => {
            if request_generation != current_generation.load(Ordering::Relaxed) {
                let _ = responses.send(RenderResponse::PageThumbnailFailed {
                    generation: request_generation,
                    page,
                });
                return;
            }
            let response = match &engine {
                Some(engine) => match engine.render_page_thumbnail(
                    page,
                    max_width,
                    max_height,
                    theme,
                    preserve_images,
                ) {
                    Ok(image) => RenderResponse::PageThumbnail {
                        generation: request_generation,
                        page,
                        image,
                    },
                    Err(_) => RenderResponse::PageThumbnailFailed {
                        generation: request_generation,
                        page,
                    },
                },
                None => RenderResponse::PageThumbnailFailed {
                    generation: request_generation,
                    page,
                },
            };
            let _ = responses.send(response);
        }
        RenderRequest::Text {
            page,
            generation: request_generation,
        } => {
            let text = match &engine {
                Some(engine) => engine.page_text(page).unwrap_or_default(),
                None => PageText::default(),
            };
            let _ = responses.send(RenderResponse::Text {
                generation: request_generation,
                page,
                text,
            });
        }
        RenderRequest::PageObjects {
            page,
            generation: request_generation,
        } => {
            let objects = match &engine {
                Some(engine) => engine.page_objects(page).unwrap_or_default(),
                None => PageObjects::default(),
            };
            let _ = responses.send(RenderResponse::PageObjects {
                generation: request_generation,
                page,
                objects,
            });
        }
        RenderRequest::DocumentAnnotations {
            generation: request_generation,
        } => {
            let annotations = match &engine {
                Some(engine)
                    if request_generation == current_generation.load(Ordering::Relaxed) =>
                {
                    engine.document_annotations().unwrap_or_default()
                }
                _ => Vec::new(),
            };
            let _ = responses.send(RenderResponse::DocumentAnnotations {
                generation: request_generation,
                annotations,
            });
        }
        RenderRequest::ExtractImage {
            page,
            object_index,
            generation: request_generation,
        } => {
            let response = match &engine {
                Some(engine) => match engine.extract_page_image(page, object_index) {
                    Ok(image) => RenderResponse::ExtractedImage {
                        generation: request_generation,
                        page,
                        object_index,
                        image,
                    },
                    Err(error) => RenderResponse::ExtractImageFailed {
                        generation: request_generation,
                        page,
                        object_index,
                        message: error.to_string(),
                    },
                },
                None => RenderResponse::ExtractImageFailed {
                    generation: request_generation,
                    page,
                    object_index,
                    message: "el motor PDFium no está disponible".to_owned(),
                },
            };
            let _ = responses.send(response);
        }
        RenderRequest::ExportRegion {
            page,
            rect,
            scale,
            theme,
            generation: request_generation,
        } => {
            let response = match &engine {
                Some(engine) => match engine.render_region(page, rect, scale, theme) {
                    Ok(image) => RenderResponse::ExportedRegion {
                        generation: request_generation,
                        page,
                        rect,
                        image,
                    },
                    Err(error) => RenderResponse::ExportRegionFailed {
                        generation: request_generation,
                        page,
                        rect,
                        message: error.to_string(),
                    },
                },
                None => RenderResponse::ExportRegionFailed {
                    generation: request_generation,
                    page,
                    rect,
                    message: "el motor PDFium no está disponible".to_owned(),
                },
            };
            let _ = responses.send(response);
        }
        RenderRequest::Find {
            query,
            generation,
            search_id,
        } => {
            let hits = match &engine {
                Some(engine) => engine
                    .find_text(&query, || {
                        search_generation.load(Ordering::Relaxed) == search_id
                    })
                    .unwrap_or_default(),
                None => Vec::new(),
            };
            let _ = responses.send(RenderResponse::Found {
                generation,
                query,
                hits,
            });
        }
        RenderRequest::Render {
            page,
            zoom,
            pixels_per_point,
            theme,
            preserve_images,
            quality,
            rotation_quarter_turns,
            generation: request_generation,
        } => {
            // Descartamos trabajos de una generación ya superada o de
            // páginas que salieron de pantalla mientras esperaban en la cola.
            let is_stale = request_generation != current_generation.load(Ordering::Relaxed) || {
                let packed = visible_range.load(Ordering::Relaxed);
                let first = packed >> 32;
                let last = packed & 0xffff_ffff;
                (page as i64) < first || (page as i64) > last
            };

            if is_stale {
                let _ = responses.send(RenderResponse::Cancelled {
                    generation: request_generation,
                    page,
                    quality,
                });
                return;
            }

            let result = match &engine {
                Some(engine) => engine.render_page(
                    page,
                    zoom,
                    pixels_per_point,
                    theme,
                    preserve_images,
                    quality,
                    rotation_quarter_turns,
                ),
                None => Err(PdfError::Init(
                    "el motor PDFium no está disponible".to_string(),
                )),
            };

            let response = match result {
                Ok(data) => RenderResponse::Rendered {
                    generation: request_generation,
                    page,
                    quality,
                    data,
                },
                Err(error) => RenderResponse::Error {
                    generation: request_generation,
                    message: error.to_string(),
                },
            };
            let _ = responses.send(response);
        }
        RenderRequest::RenderTile {
            page,
            rect,
            zoom,
            pixels_per_point,
            theme,
            preserve_images,
            rotation_quarter_turns,
            generation: request_generation,
        } => {
            let is_stale = request_generation != current_generation.load(Ordering::Relaxed) || {
                let packed = visible_range.load(Ordering::Relaxed);
                let first = packed >> 32;
                let last = packed & 0xffff_ffff;
                (page as i64) < first || (page as i64) > last
            };
            if is_stale {
                let _ = responses.send(RenderResponse::TileCancelled {
                    generation: request_generation,
                    page,
                    rect,
                    skip_page: false,
                });
                return;
            }
            let response = match &engine {
                Some(engine) => match engine.render_page_tile(
                    page,
                    rect,
                    zoom,
                    pixels_per_point,
                    theme,
                    preserve_images,
                    rotation_quarter_turns,
                ) {
                    Ok(Some(tile)) => RenderResponse::TileRendered {
                        generation: request_generation,
                        page,
                        zoom,
                        tile,
                    },
                    Ok(None) | Err(_) => RenderResponse::TileCancelled {
                        generation: request_generation,
                        page,
                        rect,
                        skip_page: true,
                    },
                },
                None => RenderResponse::TileCancelled {
                    generation: request_generation,
                    page,
                    rect,
                    skip_page: true,
                },
            };
            let _ = responses.send(response);
        }
        RenderRequest::RenderPreviewPage {
            pdf_bytes,
            page,
            zoom,
            pixels_per_point,
            theme,
            preserve_images,
            quality,
            generation: request_generation,
            revision,
        } => {
            if request_generation != current_generation.load(Ordering::Relaxed) {
                return;
            }
            let response = match &engine {
                Some(engine) => match engine.render_page_from_bytes(
                    pdf_bytes,
                    page,
                    zoom,
                    pixels_per_point,
                    theme,
                    preserve_images,
                    quality,
                ) {
                    Ok(data) => RenderResponse::PreviewRendered {
                        generation: request_generation,
                        revision,
                        page,
                        data,
                    },
                    Err(error) => RenderResponse::PreviewFailed {
                        generation: request_generation,
                        revision,
                        page,
                        message: error.to_string(),
                    },
                },
                None => RenderResponse::PreviewFailed {
                    generation: request_generation,
                    revision,
                    page,
                    message: "el motor PDFium no está disponible".to_owned(),
                },
            };
            let _ = responses.send(response);
        }
        RenderRequest::ExtractText { document_id, path } => {
            let response = match engine.as_ref() {
                Some(eng) => match eng.extract_document_text(&path) {
                    Ok(extracted) => RenderResponse::ExtractedText {
                        document_id,
                        extracted,
                    },
                    Err(error) => RenderResponse::ExtractFailed {
                        document_id,
                        message: error.to_string(),
                    },
                },
                None => RenderResponse::ExtractFailed {
                    document_id,
                    message: "el motor PDFium no está disponible".to_string(),
                },
            };
            let _ = responses.send(response);
        }
        RenderRequest::RenderOcrPage {
            document_id,
            path,
            page,
            dpi,
            max_dimension,
        } => {
            let response = match engine.as_ref() {
                Some(eng) => match eng.render_ocr_page(&path, page, dpi, max_dimension) {
                    Ok((width, height, gray8, native_text)) => RenderResponse::OcrPageRendered {
                        document_id,
                        page,
                        width,
                        height,
                        gray8,
                        native_text,
                    },
                    Err(error) => RenderResponse::OcrPageFailed {
                        document_id,
                        page,
                        message: error.to_string(),
                    },
                },
                None => RenderResponse::OcrPageFailed {
                    document_id,
                    page,
                    message: "el motor PDFium no está disponible".to_string(),
                },
            };
            let _ = responses.send(response);
        }
    }
}

fn extract_page_annotations(
    page: &PdfPage<'_>,
    page_index: usize,
    page_height: f32,
) -> Vec<PageAnnotation> {
    let mut annotations = Vec::new();
    for (annot_index, annot) in page.annotations().iter().enumerate() {
        let kind = match annot.annotation_type() {
            PdfPageAnnotationType::Text => AnnotationKind::Note,
            PdfPageAnnotationType::Highlight => AnnotationKind::Highlight,
            PdfPageAnnotationType::Underline => AnnotationKind::Underline,
            PdfPageAnnotationType::Strikeout => AnnotationKind::StrikeOut,
            _ => continue,
        };
        let contents = annot
            .contents()
            .map(|text| text.trim().to_owned())
            .unwrap_or_default();
        if kind == AnnotationKind::Note && contents.is_empty() {
            continue;
        }
        let Ok(bounds) = annot.bounds() else {
            continue;
        };
        let x = bounds.left().value;
        let y = page_height - bounds.top().value;
        let width = bounds.width().value;
        let height = bounds.height().value;
        if !x.is_finite()
            || !y.is_finite()
            || !width.is_finite()
            || !height.is_finite()
            || width <= 0.0
            || height <= 0.0
        {
            continue;
        }
        // Evitamos `annot.fill_color()` / `annot.stroke_color()`: en `pdfium-render 0.8.37`
        // (`annotation/private.rs`), cuando `FPDFAnnot_GetColor` devuelve `false` (p. ej. en
        // anotaciones con stream de apariencia `/AP`), el crate convierte erróneamente
        // `FPDF_ANNOTATION` en `FPDF_PAGEOBJECT` y llama a `FPDFPageObj_Get{Fill,Stroke}Color`,
        // provocando `STATUS_ACCESS_VIOLATION` (`0xC0000005`). La UI (`annotation_swatch_color`)
        // y la exportación ya usan colores por defecto cuando `color` es `None`.
        let color = None;
        annotations.push(PageAnnotation {
            page: page_index,
            annot_index,
            kind,
            bounds: PdfRect::new(x, y, width, height),
            contents,
            color,
        });
    }
    annotations
}

fn font_name_looks_bold(lower: &str) -> bool {
    lower.contains("bold")
        || lower.contains("black")
        || lower.contains("heavy")
        || lower.contains("semibold")
        || lower.contains("demi")
        || lower.contains("extrabold")
        || lower.contains("ultrabold")
        || lower.contains("-bd")
        || lower.contains("_bd")
        || lower.ends_with("-b")
        || lower.ends_with("_b")
        || lower.contains("-600")
        || lower.contains("-700")
        || lower.contains("-800")
        || lower.contains("-900")
        || lower.ends_with("w6")
        || lower.ends_with("w7")
        || lower.ends_with("w8")
        || lower.ends_with("w9")
}

/// Estadísticas de avance relativo (`width / font_size`) por fuente para
/// reconocer fuentes monoespaciadas cuyos descriptores PDF omiten `FixedPitch`.
#[derive(Clone, Copy, Default)]
struct FontAdvanceStats {
    min_em: f32,
    max_em: f32,
    total: usize,
    has_narrow: bool,
    has_wide: bool,
}

impl FontAdvanceStats {
    fn record(&mut self, ch: char, em: f32) {
        if !em.is_finite() || em <= 0.0 {
            return;
        }
        if self.total == 0 {
            self.min_em = em;
            self.max_em = em;
        } else {
            self.min_em = self.min_em.min(em);
            self.max_em = self.max_em.max(em);
        }
        self.total = self.total.saturating_add(1);
        if matches!(
            ch,
            'i' | 'l' | 'j' | 'I' | 't' | 'f' | 'r' | '.' | ',' | ':' | ';' | '!' | '|' | '\''
        ) {
            self.has_narrow = true;
        } else if ch.is_ascii_alphabetic() {
            self.has_wide = true;
        }
    }

    fn looks_monospace(self) -> bool {
        self.total >= 6
            && self.has_narrow
            && self.has_wide
            && self.min_em > 0.1
            && (self.max_em / self.min_em) <= 1.08
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// PDFium no es seguro entre hilos: los tests comparten una sola biblioteca,
    /// así que se serializan aunque el harness los lance en paralelo.
    static PDFIUM_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn sample_pdf() -> PathBuf {
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../sample.pdf")).to_path_buf()
    }

    #[test]
    fn opens_and_renders_sample_pdf() {
        let _guard = PDFIUM_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let sample_path = sample_pdf();
        assert!(
            sample_path.exists(),
            "sample.pdf debe existir en la raíz del workspace para este test"
        );

        let mut engine = PdfEngine::init().expect("PDFium should initialize");
        let info = engine
            .open_file(&sample_path)
            .expect("Should open sample.pdf");
        assert!(info.total_pages > 0);
        assert_eq!(info.page_sizes.len(), info.total_pages);
        assert!(
            info.page_sizes
                .iter()
                .all(|size| size.width > 0.0 && size.height > 0.0)
        );

        let rendered = engine
            .render_page(
                0,
                1.0,
                1.0,
                ReaderTheme::DarkSoft,
                true,
                RenderQuality::Sharp,
                0,
            )
            .expect("Should render dark page");
        assert!(rendered.image.width > 0 && rendered.image.height > 0);
        assert_eq!(
            rendered.image.rgba.len(),
            rendered.image.width * rendered.image.height * 4
        );
        assert!(rendered.display_width > 0.0 && rendered.display_height > 0.0);

        let inverted = engine
            .render_page(
                0,
                1.0,
                1.0,
                ReaderTheme::DarkInverted,
                true,
                RenderQuality::Sharp,
                0,
            )
            .expect("Should render inverted");
        assert_eq!(inverted.image.rgba.len(), rendered.image.rgba.len());

        assert!(
            engine
                .render_page(
                    info.total_pages,
                    1.0,
                    1.0,
                    ReaderTheme::Light,
                    true,
                    RenderQuality::Fast,
                    0,
                )
                .is_err()
        );
    }

    #[test]
    fn extracts_page_text_with_boxes() {
        let _guard = PDFIUM_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let path = std::env::temp_dir().join(format!("woffices_text_{}.pdf", std::process::id()));
        std::fs::write(&path, build_multipage_pdf(2)).expect("Should write temp PDF");

        let mut engine = PdfEngine::init().expect("PDFium should initialize");
        engine.open_file(&path).expect("Should open generated PDF");

        let text = engine.page_text(0).expect("Should extract text");
        assert!(!text.chars.is_empty(), "la hoja tiene texto");
        let joined = text.text_between(0, text.chars.len() - 1);
        assert!(joined.contains("PAGINA 1"), "texto extraído: {joined}");
        assert!(
            text.chars
                .iter()
                .all(|ch| ch.x >= 0.0 && ch.y >= 0.0 && ch.height > 0.0)
        );
        // Un punto sobre el texto cae en algún carácter.
        assert!(text.char_at(80.0, 80.0).is_some());

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn lists_page_objects_without_error() {
        let _guard = PDFIUM_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let path =
            std::env::temp_dir().join(format!("woffices_objects_{}.pdf", std::process::id()));
        std::fs::write(&path, build_multipage_pdf(2)).expect("Should write temp PDF");

        let mut engine = PdfEngine::init().expect("PDFium should initialize");
        engine.open_file(&path).expect("Should open generated PDF");

        let objects = engine.page_objects(0).expect("Should list page objects");
        for object in &objects.items {
            assert!(object.bounds.width > 0.0);
            assert!(object.bounds.height > 0.0);
            assert!(object.bounds.x.is_finite());
            assert!(object.bounds.y.is_finite());
        }

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn inspects_metadata_without_replacing_open_document() {
        let _guard = PDFIUM_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let path = std::env::temp_dir().join(format!("woffices_probe_{}.pdf", std::process::id()));
        std::fs::write(&path, build_multipage_pdf(3)).expect("Should write temp PDF");

        let mut engine = PdfEngine::init().expect("PDFium should initialize");
        engine
            .open_file(sample_pdf())
            .expect("Should open sample.pdf");

        let metadata = engine
            .inspect_file(&path)
            .expect("Should inspect generated PDF");
        assert_eq!(metadata.page_count, 3);

        // El documento abierto sigue siendo el del lector.
        assert!(
            engine
                .render_page(
                    0,
                    1.0,
                    1.0,
                    ReaderTheme::DarkSoft,
                    true,
                    RenderQuality::Fast,
                    0,
                )
                .is_ok()
        );

        let _ = std::fs::remove_file(&path);
    }

    /// PDF mínimo de N páginas, generado sin dependencias externas.
    fn build_multipage_pdf(page_count: usize) -> Vec<u8> {
        let font_number = 3 + 2 * page_count;
        let kids: Vec<String> = (0..page_count)
            .map(|index| format!("{} 0 R", 3 + 2 * index))
            .collect();

        let mut objects = vec![
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            format!(
                "<< /Type /Pages /Kids [{}] /Count {} >>",
                kids.join(" "),
                page_count
            ),
        ];

        for index in 0..page_count {
            objects.push(format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] \
                 /Resources << /Font << /F1 {} 0 R >> >> /Contents {} 0 R >>",
                font_number,
                4 + 2 * index
            ));
            let content = format!("BT /F1 24 Tf 72 700 Td (PAGINA {}) Tj ET", index + 1);
            objects.push(format!(
                "<< /Length {} >>\nstream\n{}\nendstream",
                content.len(),
                content
            ));
        }
        objects.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string());

        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offsets = vec![0usize];
        for (index, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.extend_from_slice(format!("{} 0 obj\n{}\nendobj\n", index + 1, object).as_bytes());
        }

        let xref_offset = pdf.len();
        let size = objects.len() + 1;
        pdf.extend_from_slice(format!("xref\n0 {size}\n").as_bytes());
        pdf.extend_from_slice(b"0000000000 65535 f\r\n");
        for offset in offsets.iter().skip(1) {
            pdf.extend_from_slice(format!("{offset:010} 00000 n\r\n").as_bytes());
        }
        pdf.extend_from_slice(
            format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n")
                .as_bytes(),
        );
        pdf
    }

    /// Medición manual: `cargo test bench_render_timing -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn bench_render_timing() {
        let _guard = PDFIUM_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let mut engine = PdfEngine::init().expect("PDFium should initialize");
        engine
            .open_file(sample_pdf())
            .expect("Should open sample.pdf");
        for quality in [RenderQuality::Fast, RenderQuality::Sharp] {
            for zoom in [0.5_f32, 1.0, 2.0] {
                let start = std::time::Instant::now();
                let page = engine
                    .render_page(0, zoom, 1.0, ReaderTheme::DarkSoft, true, quality, 0)
                    .expect("Should render");
                println!(
                    "{quality:?} zoom {zoom:.1}: {}x{} en {:?}",
                    page.image.width,
                    page.image.height,
                    start.elapsed()
                );
            }
        }
    }

    #[test]
    fn renders_last_page_of_generated_document() {
        let _guard = PDFIUM_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let path =
            std::env::temp_dir().join(format!("woffices_multipage_{}.pdf", std::process::id()));
        std::fs::write(&path, build_multipage_pdf(3)).expect("Should write temp PDF");

        let mut engine = PdfEngine::init().expect("PDFium should initialize");
        let info = engine.open_file(&path).expect("Should open generated PDF");
        assert_eq!(info.total_pages, 3);
        assert_eq!(info.page_sizes.len(), 3);
        assert!(
            info.page_sizes
                .iter()
                .all(|size| size.width > 0.0 && size.height > 0.0)
        );

        let last = engine
            .render_page(
                2,
                1.0,
                1.0,
                ReaderTheme::Light,
                true,
                RenderQuality::Sharp,
                0,
            )
            .expect("Should render last page");
        assert_eq!(
            last.image.rgba.len(),
            last.image.width * last.image.height * 4,
            "La última página debe renderizarse íntegramente"
        );

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn crop_bounds_map_pdf_points_independent_of_render_scale() {
        // Página de 600×800 pt renderizada a 3× (1800×2400 px).
        let object = PdfRect::new(100.0, 200.0, 250.0, 150.0);
        assert_eq!(
            crop_bounds_for_region(object, 600.0, 800.0, 1800, 2400),
            (300, 600, 1050, 1050)
        );
        // Rectángulo de página completa cubre toda la imagen.
        let full = PdfRect::new(0.0, 0.0, 600.0, 800.0);
        assert_eq!(
            crop_bounds_for_region(full, 600.0, 800.0, 1800, 2400),
            (0, 0, 1800, 2400)
        );
    }

    #[test]
    fn font_advance_stats_detects_misflagged_monospace_without_false_positives() {
        // Supply-Light ("1.Setting up your unit"): avance fijo 0.56 em con 'i', 't', '.', 'r'.
        let mut supply = FontAdvanceStats::default();
        for ch in "1.Setting up your unit"
            .chars()
            .filter(|c| !c.is_whitespace())
        {
            supply.record(ch, 0.56);
        }
        assert!(supply.looks_monospace());

        // Variación mínima (p. ej. Supply-Medium '3' = 0.60 vs resto 0.62) sigue siendo mono.
        let mut supply_med = FontAdvanceStats::default();
        for (ch, em) in [
            ('K', 0.62),
            ('e', 0.62),
            ('y', 0.62),
            ('L', 0.62),
            ('i', 0.62),
            ('t', 0.62),
            ('3', 0.60),
        ] {
            supply_med.record(ch, em);
        }
        assert!(supply_med.looks_monospace());

        // Helvetica con solo letras medias ("page node"): sin glifos estrechos -> NO mono.
        let mut helv_medium = FontAdvanceStats::default();
        for ch in "pagenode".chars() {
            helv_medium.record(ch, 0.556);
        }
        assert!(!helv_medium.looks_monospace());

        // Helvetica normal con 'i'/'t'/'.' -> dispersión grande -> NO mono.
        let mut helv = FontAdvanceStats::default();
        for (ch, em) in [
            ('S', 0.667),
            ('e', 0.556),
            ('t', 0.278),
            ('i', 0.222),
            ('n', 0.556),
            ('g', 0.556),
        ] {
            helv.record(ch, em);
        }
        assert!(!helv.looks_monospace());

        // Cifras tabulares ("123456.78") sin letras anchas -> NO mono.
        let mut digits = FontAdvanceStats::default();
        for ch in "123456.78".chars() {
            digits.record(ch, 0.50);
        }
        assert!(!digits.looks_monospace());
    }

    #[test]
    fn enhance_low_contrast_gray8_leaves_blank_and_sharp_and_stretches_muted() {
        let mut blank = vec![250_u8; 400];
        enhance_low_contrast_gray8(&mut blank);
        assert!(blank.iter().all(|&b| b == 250));

        let mut sharp = vec![0_u8; 200];
        sharp.extend(std::iter::repeat_n(255_u8, 200));
        enhance_low_contrast_gray8(&mut sharp);
        assert_eq!(sharp[0], 0);
        assert_eq!(sharp[399], 255);

        // Escaneo apagado: texto gris (90) sobre fondo crema/gris claro (210) -> rango 120.
        let mut muted = vec![90_u8; 200];
        muted.extend(std::iter::repeat_n(210_u8, 200));
        enhance_low_contrast_gray8(&mut muted);
        assert_eq!(muted[0], 0);
        assert_eq!(muted[399], 255);
    }

    #[test]
    fn rotate_rgba_clockwise_maps_corners_and_returns_home_after_four_turns() {
        // 2×3: TL=1, TR=2, ML=3, MR=4, BL=5, BR=6 (guardado en el canal R).
        let src: Vec<u8> = [1_u8, 2, 3, 4, 5, 6]
            .into_iter()
            .flat_map(|v| [v, 0, 0, 255])
            .collect();
        let reds = |buf: &[u8]| {
            buf.as_chunks::<4>()
                .0
                .iter()
                .map(|p| p[0])
                .collect::<Vec<_>>()
        };

        let (w1, h1, r1) = rotate_rgba_clockwise(2, 3, src.clone(), 1);
        assert_eq!((w1, h1), (3, 2));
        assert_eq!(reds(&r1), vec![5, 3, 1, 6, 4, 2]);

        let (w2, h2, r2) = rotate_rgba_clockwise(2, 3, src.clone(), 2);
        assert_eq!((w2, h2), (2, 3));
        assert_eq!(reds(&r2), vec![6, 5, 4, 3, 2, 1]);

        let (w3, h3, r3) = rotate_rgba_clockwise(2, 3, src.clone(), 3);
        assert_eq!((w3, h3), (3, 2));
        assert_eq!(reds(&r3), vec![2, 4, 6, 1, 3, 5]);

        let (w4, h4, r4) = rotate_rgba_clockwise(w3, h3, r3, 1);
        assert_eq!((w4, h4), (2, 3));
        assert_eq!(r4, src);
    }

    fn build_highlight_with_appearance_pdf() -> Vec<u8> {
        let mut pdf = Vec::from(b"%PDF-1.4\n".as_slice());
        let mut offsets = vec![0usize];
        let mut push_obj = |body: &str| {
            offsets.push(pdf.len());
            pdf.extend_from_slice(body.as_bytes());
        };
        let ap_stream = "q 1 1 0 rg 10 10 100 20 re f Q";
        push_obj("1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
        push_obj("2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");
        push_obj(
            "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Annots [4 0 R] >>\nendobj\n",
        );
        push_obj(
            "4 0 obj\n<< /Type /Annot /Subtype /Highlight /Rect [10 10 110 30] /QuadPoints [10 30 110 30 10 10 110 10] /AP << /N 5 0 R >> >>\nendobj\n",
        );
        push_obj(&format!(
            "5 0 obj\n<< /Type /XObject /Subtype /Form /BBox [0 0 200 200] /Length {} >>\nstream\n{ap_stream}\nendstream\nendobj\n",
            ap_stream.len()
        ));
        let xref_pos = pdf.len();
        pdf.extend_from_slice(format!("xref\n0 {}\n", offsets.len()).as_bytes());
        pdf.extend_from_slice(b"0000000000 65535 f \n");
        for off in &offsets[1..] {
            pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n",
                offsets.len()
            )
            .as_bytes(),
        );
        pdf
    }

    #[test]
    fn extracts_highlight_annotation_with_appearance_stream_without_crashing() {
        let _guard = PDFIUM_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let path =
            std::env::temp_dir().join(format!("woffices_highlight_ap_{}.pdf", std::process::id()));
        std::fs::write(&path, build_highlight_with_appearance_pdf()).expect("write temp PDF");

        let mut engine = PdfEngine::init().expect("PDFium should initialize");
        engine.open_file(&path).expect("open temp PDF");

        let objects = engine.page_objects(0).expect("page_objects should succeed");
        assert_eq!(objects.annotations.len(), 1);
        assert_eq!(objects.annotations[0].kind, AnnotationKind::Highlight);

        let all = engine
            .document_annotations()
            .expect("document_annotations should succeed");
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].kind, AnnotationKind::Highlight);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn lcd_text_is_enabled_only_for_light_theme_and_even_rotations() {
        for theme in [
            ReaderTheme::Light,
            ReaderTheme::DarkSoft,
            ReaderTheme::DarkInverted,
            ReaderTheme::Sepia,
        ] {
            for steps in 0..=3_u8 {
                let expected = matches!(theme, ReaderTheme::Light) && steps.is_multiple_of(2);
                assert_eq!(
                    should_use_lcd_text(theme, steps),
                    expected,
                    "theme={theme:?}, steps={steps}"
                );
            }
        }
    }

    #[test]
    fn native_pdfium_rotation_skips_only_dark_preserve_images() {
        assert!(!should_rotate_in_pdfium(0, ReaderTheme::Light, false));
        assert!(should_rotate_in_pdfium(1, ReaderTheme::Light, false));
        assert!(should_rotate_in_pdfium(1, ReaderTheme::Light, true));
        assert!(should_rotate_in_pdfium(2, ReaderTheme::DarkSoft, false));
        assert!(should_rotate_in_pdfium(3, ReaderTheme::Sepia, false));
        assert!(!should_rotate_in_pdfium(1, ReaderTheme::DarkSoft, true));
        assert!(!should_rotate_in_pdfium(2, ReaderTheme::DarkInverted, true));
        assert!(!should_rotate_in_pdfium(3, ReaderTheme::Sepia, true));
    }

    #[test]
    fn sharp_target_pixel_width_drops_pixel_count_vs_2x() {
        let base_w = 595.0_f32;
        let base_h = 842.0_f32;
        let w_new = target_pixel_width(base_w, base_h, 1.0, 1.0, RenderQuality::Sharp) as f64;
        let h_new = (base_h * (w_new as f32 / base_w)).round() as f64;
        let px_new = w_new * h_new;

        let w_old = (base_w * 2.0).round() as f64;
        let h_old = (base_h * 2.0).round() as f64;
        let px_old = w_old * h_old;

        let reduction = 1.0 - (px_new / px_old);
        println!(
            "[render] A4 Sharp (zoom=1.0, ppp=1.0): {:.0}×{:.0} ({:.2} MB RGBA) vs 2.0x {:.0}×{:.0} ({:.2} MB RGBA) — reducción {:.1}%",
            w_new,
            h_new,
            (px_new * 4.0) / (1024.0 * 1024.0),
            w_old,
            h_old,
            (px_old * 4.0) / (1024.0 * 1024.0),
            reduction * 100.0
        );
        assert!(reduction >= 0.55, "reducción esperada >=55%: {reduction}");
    }

    fn build_asymmetric_corner_pdf() -> Vec<u8> {
        let mut pdf = Vec::from(b"%PDF-1.4\n".as_slice());
        let mut offsets = vec![0usize];
        let mut push_obj = |body: &str| {
            offsets.push(pdf.len());
            pdf.extend_from_slice(body.as_bytes());
        };
        // Página 200×100 pt con rectángulo rojo en la esquina superior izquierda (x:0..60, y:60..100).
        let stream = "q 1 0 0 rg 0 60 60 40 re f Q";
        push_obj("1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
        push_obj("2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");
        push_obj(
            "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R >>\nendobj\n",
        );
        push_obj(&format!(
            "4 0 obj\n<< /Length {} >>\nstream\n{stream}\nendstream\nendobj\n",
            stream.len()
        ));
        let xref_pos = pdf.len();
        pdf.extend_from_slice(format!("xref\n0 {}\n", offsets.len()).as_bytes());
        pdf.extend_from_slice(b"0000000000 65535 f \n");
        for off in &offsets[1..] {
            pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n",
                offsets.len()
            )
            .as_bytes(),
        );
        pdf
    }

    #[test]
    fn render_page_native_rotation_matches_dimensions_and_orientation() {
        let _guard = PDFIUM_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let path =
            std::env::temp_dir().join(format!("woffices_native_rotate_{}.pdf", std::process::id()));
        std::fs::write(&path, build_asymmetric_corner_pdf()).expect("write temp PDF");

        let mut engine = PdfEngine::init().expect("PDFium should initialize");
        engine.open_file(&path).expect("open temp PDF");

        let is_red = |img: &RasterImage, x: usize, y: usize| {
            let i = (y * img.width + x) * 4;
            img.rgba[i] > 200 && img.rgba[i + 1] < 60 && img.rgba[i + 2] < 60
        };
        let base = engine
            .render_page(
                0,
                1.0,
                1.0,
                ReaderTheme::Light,
                false,
                RenderQuality::Fast,
                0,
            )
            .expect("render 0 deg");
        assert!(base.image.width > base.image.height);
        assert!(is_red(&base.image, 10, 10));

        let r90 = engine
            .render_page(
                0,
                1.0,
                1.0,
                ReaderTheme::Light,
                false,
                RenderQuality::Fast,
                1,
            )
            .expect("render 90 deg");
        assert!(r90.image.height > r90.image.width);
        assert!(r90.display_height > r90.display_width);
        assert!(is_red(&r90.image, r90.image.width - 11, 10));

        let r180 = engine
            .render_page(
                0,
                1.0,
                1.0,
                ReaderTheme::Light,
                false,
                RenderQuality::Fast,
                2,
            )
            .expect("render 180 deg");
        assert!(r180.image.width > r180.image.height);
        assert!(is_red(
            &r180.image,
            r180.image.width - 11,
            r180.image.height - 11
        ));

        let r270 = engine
            .render_page(
                0,
                1.0,
                1.0,
                ReaderTheme::Light,
                false,
                RenderQuality::Fast,
                3,
            )
            .expect("render 270 deg");
        assert!(r270.image.height > r270.image.width);
        assert!(is_red(&r270.image, 10, r270.image.height - 11));

        let fallback = engine
            .render_page(
                0,
                1.0,
                1.0,
                ReaderTheme::DarkSoft,
                true,
                RenderQuality::Fast,
                1,
            )
            .expect("render 90 deg fallback");
        assert!(fallback.image.height > fallback.image.width);
        assert_eq!(
            (fallback.image.width, fallback.image.height),
            (r90.image.width, r90.image.height)
        );

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn render_page_tile_matches_full_page_quadrants() {
        let _guard = PDFIUM_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let path =
            std::env::temp_dir().join(format!("woffices_tile_quad_{}.pdf", std::process::id()));
        std::fs::write(&path, build_asymmetric_corner_pdf()).expect("write temp PDF");

        let mut engine = PdfEngine::init().expect("PDFium should initialize");
        engine.open_file(&path).expect("open temp PDF");

        let full = engine
            .render_page(
                0,
                2.0,
                1.0,
                ReaderTheme::Light,
                false,
                RenderQuality::Sharp,
                0,
            )
            .expect("full render");
        let fw = full.image.width as u32;
        let fh = full.image.height as u32;
        let mid_x = fw / 2;
        let mid_y = fh / 2;
        let quads = [
            TileRect {
                x: 0,
                y: 0,
                width: mid_x,
                height: mid_y,
            },
            TileRect {
                x: mid_x,
                y: 0,
                width: fw - mid_x,
                height: mid_y,
            },
            TileRect {
                x: 0,
                y: mid_y,
                width: mid_x,
                height: fh - mid_y,
            },
            TileRect {
                x: mid_x,
                y: mid_y,
                width: fw - mid_x,
                height: fh - mid_y,
            },
        ];

        for q in quads {
            let tile = engine
                .render_page_tile(0, q, 2.0, 1.0, ReaderTheme::Light, false, 0)
                .expect("tile render")
                .expect("tile present");
            assert_eq!(tile.full_width, fw);
            assert_eq!(tile.full_height, fh);
            assert_eq!(tile.image.width as u32, q.width);
            assert_eq!(tile.image.height as u32, q.height);
            for y in 0..q.height as usize {
                for x in 0..q.width as usize {
                    let ti = (y * tile.image.width + x) * 4;
                    let fi = ((q.y as usize + y) * full.image.width + (q.x as usize + x)) * 4;
                    assert_eq!(
                        &tile.image.rgba[ti..ti + 4],
                        &full.image.rgba[fi..fi + 4],
                        "mismatch en tile ({}, {}) local ({x}, {y})",
                        q.x,
                        q.y
                    );
                }
            }
        }
        let _ = std::fs::remove_file(&path);
    }
}
