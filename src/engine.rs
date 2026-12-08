use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, OnceLock};

use pdfium_render::prelude::*;

use crate::color_filter::{apply_page_theme, PageTheme};

/// Resolución de la pasada nítida por cada punto PDF. La pasada rápida usa 1.0.
pub const RENDER_SCALE: f32 = 1.5;
/// Evita texturas gigantes que puedan agotar la VRAM en zooms altos.
const MAX_TEXTURE_DIM: f32 = 8192.0;
/// Presupuesto de píxeles por pasada: limita el coste de PDFium en zooms altos
/// sin cambiar el tamaño lógico con el que se dibuja la hoja.
const MAX_PIXELS_FAST: f32 = 2_000_000.0;
const MAX_PIXELS_SHARP: f32 = 3_500_000.0;

const EMBEDDED_PDFIUM_DLL: &[u8] = include_bytes!("../pdfium.dll");

/// Calidad de una pasada de render. `Fast` aparece en ~1/4 del tiempo y se
/// usa mientras el usuario interactúa; `Sharp` se genera al estar quieto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderQuality {
    Fast,
    Sharp,
}

#[derive(Debug)]
pub struct RenderedPage {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
    /// Tamaño lógico (en puntos PDF ya escalados por el zoom) para dibujar la hoja.
    pub display_size: (f32, f32),
}

#[derive(Debug)]
pub struct DocumentInfo {
    pub total_pages: usize,
    /// (ancho, alto) en puntos PDF de cada página, sin aplicar zoom.
    pub page_sizes: Vec<(f32, f32)>,
}

#[derive(Debug)]
pub enum RenderRequest {
    Open {
        path: PathBuf,
        generation: u64,
    },
    Render {
        page: usize,
        zoom: f32,
        theme: PageTheme,
        quality: RenderQuality,
        generation: u64,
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
    Error {
        generation: u64,
        message: String,
    },
}

/// Extrae la DLL embebida a un nombre único por versión, de forma atómica.
/// Así dos instancias no comparten un fichero mutable y una actualización
/// de la app no reutiliza una DLL antigua.
fn ensure_embedded_dll() -> Result<PathBuf, String> {
    let expected_len = EMBEDDED_PDFIUM_DLL.len();
    let name = format!(
        "pdfium_impeccable_{}_{}.dll",
        env!("CARGO_PKG_VERSION"),
        expected_len
    );
    let dest = std::env::temp_dir().join(name);

    let is_valid = |p: &Path| {
        std::fs::metadata(p)
            .map(|m| m.len() as usize == expected_len)
            .unwrap_or(false)
    };

    if is_valid(&dest) {
        return Ok(dest);
    }

    let staging = dest.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&staging, EMBEDDED_PDFIUM_DLL).map_err(|e| {
        format!("No se pudo extraer PDFium a %TEMP%: {}", e)
    })?;

    if !is_valid(&staging) {
        let _ = std::fs::remove_file(&staging);
        return Err("La extracción de PDFium quedó incompleta".to_string());
    }

    if std::fs::rename(&staging, &dest).is_err() {
        // Otra instancia pudo ganar la carrera; si su fichero es válido, está bien.
        let valid = is_valid(&dest);
        let _ = std::fs::remove_file(&staging);
        if !valid {
            return Err("No se pudo instalar la DLL de PDFium en %TEMP%".to_string());
        }
    }

    Ok(dest)
}

pub struct PdfEngine {
    // Box::leak nos da un préstamo 'static para que PdfDocument pueda vivir
    // en el mismo struct sin autorreferencia. Compartimos una única instancia
    // de PDFium por proceso: FPDF_InitLibrary no debe llamarse dos veces.
    pdfium: &'static Pdfium,
    current_doc: Option<PdfDocument<'static>>,
}

// Una sola inicialización de PDFium por proceso, incluso con tests en paralelo.
static SHARED_PDFIUM: OnceLock<Result<&'static Pdfium, String>> = OnceLock::new();

fn init_bindings() -> Result<Box<dyn PdfiumLibraryBindings>, String> {
    let mut bindings = Pdfium::bind_to_library(Pdfium::pdfium_platform_library_name_at_path("./"))
        .or_else(|_| Pdfium::bind_to_library("pdfium.dll"))
        .or_else(|_| {
            if let Ok(exe_path) = std::env::current_exe() {
                if let Some(parent) = exe_path.parent() {
                    let dll = parent.join("pdfium.dll");
                    if dll.exists() {
                        return Pdfium::bind_to_library(dll);
                    }
                }
            }
            Pdfium::bind_to_system_library()
        });

    if bindings.is_err() {
        let temp_dll = ensure_embedded_dll()?;
        bindings = Pdfium::bind_to_library(&temp_dll);
    }

    let final_bindings = bindings
        .map_err(|e| format!("No se pudo inicializar el motor PDFium: {}", e))?;

    Ok(final_bindings)
}

impl PdfEngine {
    pub fn init() -> Result<Self, String> {
        let pdfium = match SHARED_PDFIUM.get_or_init(|| {
            init_bindings().map(|bindings| {
                Box::leak(Box::new(Pdfium::new(bindings))) as &'static Pdfium
            })
        }) {
            Ok(pdfium) => *pdfium,
            Err(err) => return Err(err.clone()),
        };

        Ok(Self {
            pdfium,
            current_doc: None,
        })
    }

    pub fn open_file<P: AsRef<Path>>(&mut self, path: P) -> Result<DocumentInfo, String> {
        let doc = self
            .pdfium
            .load_pdf_from_file(path.as_ref(), None)
            .map_err(|e| format!("Error al abrir PDF: {}", e))?;

        let pages = doc.pages();
        let total_pages = pages.len() as usize;
        let mut page_sizes = Vec::with_capacity(total_pages);

        for i in 0..pages.len() {
            let page = pages
                .get(i)
                .map_err(|e| format!("Error al leer página {}: {}", i + 1, e))?;
            page_sizes.push((page.width().value, page.height().value));
        }
        self.current_doc = Some(doc);

        Ok(DocumentInfo {
            total_pages,
            page_sizes,
        })
    }

    pub fn render_page(
        &self,
        page_index: usize,
        zoom: f32,
        theme: PageTheme,
        quality: RenderQuality,
    ) -> Result<RenderedPage, String> {
        let doc = self
            .current_doc
            .as_ref()
            .ok_or_else(|| "No hay ningún documento abierto".to_string())?;

        let pages = doc.pages();
        if page_index >= pages.len() as usize || page_index > u16::MAX as usize {
            return Err(format!(
                "Página {} fuera de rango (total {})",
                page_index + 1,
                pages.len()
            ));
        }

        let page = pages
            .get(page_index as u16)
            .map_err(|e| format!("Error al obtener página: {}", e))?;

        let base_w = page.width().value.max(1.0);
        let base_h = page.height().value.max(1.0);
        let clamped_zoom = zoom.clamp(0.25, 4.0);

        // Limitamos la resolución interna para no crear texturas descomunales.
        let (quality_scale, pixel_budget) = match quality {
            RenderQuality::Fast => (1.0, MAX_PIXELS_FAST),
            RenderQuality::Sharp => (RENDER_SCALE, MAX_PIXELS_SHARP),
        };
        let budget_scale = (pixel_budget / (base_w * base_h)).sqrt();
        let scale = (quality_scale * clamped_zoom)
            .min(MAX_TEXTURE_DIM / base_w)
            .min(budget_scale);
        let target_width = (base_w * scale).round().max(1.0) as i32;
        let render_config = PdfRenderConfig::new().set_target_width(target_width);
        let bitmap = page
            .render_with_config(&render_config)
            .map_err(|e| format!("Error al renderizar página: {}", e))?;

        let mut rgba_image = bitmap.as_image().into_rgba8();
        let width = rgba_image.width() as usize;
        let height = rgba_image.height() as usize;

        apply_page_theme(rgba_image.as_mut(), theme);

        Ok(RenderedPage {
            width,
            height,
            rgba: rgba_image.into_raw(),
            display_size: (base_w * clamped_zoom, base_h * clamped_zoom),
        })
    }
}

/// Hilo de render: el documento y PDFium viven aquí, nunca en el hilo de UI.
/// `Pdfium` y `PdfDocument` son `Send` cuando pdfium-render usa su feature
/// `thread_safe` (activada por defecto).
pub fn spawn_render_worker(
    engine: Option<PdfEngine>,
    requests: Receiver<RenderRequest>,
    responses: Sender<RenderResponse>,
    current_generation: Arc<AtomicU64>,
    visible_range: Arc<AtomicI64>,
) {
    std::thread::Builder::new()
        .name("pdf-render-worker".to_string())
        .spawn(move || {
            let mut engine = engine;

            while let Ok(request) = requests.recv() {
                match request {
                    RenderRequest::Open {
                        path,
                        generation: req_generation,
                    } => {
                        let result = match &mut engine {
                            Some(eng) => eng.open_file(&path),
                            None => Err("El motor PDFium no está disponible".to_string()),
                        };

                        match result {
                            Ok(info) => {
                                let _ = responses.send(RenderResponse::Opened {
                                    generation: req_generation,
                                    info,
                                });
                            }
                            Err(message) => {
                                let _ = responses.send(RenderResponse::Error {
                                    generation: req_generation,
                                    message,
                                });
                            }
                        }
                    }
                    RenderRequest::Render {
                        page,
                        zoom,
                        theme,
                        quality,
                        generation: req_generation,
                    } => {
                        // Descartamos trabajos de una generación ya superada o de
                        // páginas que salieron de pantalla mientras esperaban en la cola.
                        let is_stale = req_generation != current_generation.load(Ordering::Relaxed)
                            || {
                                let packed = visible_range.load(Ordering::Relaxed);
                                let first = packed >> 32;
                                let last = packed & 0xffff_ffff;
                                (page as i64) < first || (page as i64) > last
                            };

                        if is_stale {
                            let _ = responses.send(RenderResponse::Cancelled {
                                generation: req_generation,
                                page,
                                quality,
                            });
                            continue;
                        }

                        let result = match &engine {
                            Some(eng) => eng.render_page(page, zoom, theme, quality),
                            None => Err("El motor PDFium no está disponible".to_string()),
                        };

                        match result {
                            Ok(data) => {
                                let _ = responses.send(RenderResponse::Rendered {
                                    generation: req_generation,
                                    page,
                                    quality,
                                    data,
                                });
                            }
                            Err(message) => {
                                let _ = responses.send(RenderResponse::Error {
                                    generation: req_generation,
                                    message,
                                });
                            }
                        }
                    }
                }
            }
        })
        .expect("No se pudo lanzar el hilo de renderizado");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pdf_engine_open_and_render() {
        let sample_path = Path::new("sample.pdf");
        assert!(
            sample_path.exists(),
            "sample.pdf debe existir en la raíz del crate para este test"
        );

        let mut engine = PdfEngine::init().expect("PDFium should initialize");
        let info = engine.open_file(sample_path).expect("Should open sample.pdf");
        assert!(info.total_pages > 0);
        assert_eq!(info.page_sizes.len(), info.total_pages);
        assert!(info.page_sizes.iter().all(|&(w, h)| w > 0.0 && h > 0.0));

        let rendered = engine
            .render_page(0, 1.0, PageTheme::DarkSoft, RenderQuality::Sharp)
            .expect("Should render dark page");
        assert!(rendered.width > 0 && rendered.height > 0);
        assert_eq!(rendered.rgba.len(), rendered.width * rendered.height * 4);
        assert!(rendered.display_size.0 > 0.0 && rendered.display_size.1 > 0.0);

        let inverted = engine
            .render_page(0, 1.0, PageTheme::DarkInverted, RenderQuality::Sharp)
            .expect("Should render inverted");
        assert_eq!(inverted.rgba.len(), rendered.rgba.len());

        assert!(engine
            .render_page(info.total_pages, 1.0, PageTheme::Light, RenderQuality::Fast)
            .is_err());
    }

    /// PDF mínimo de N páginas, generado sin dependencias externas.
    fn build_multipage_pdf(page_count: usize) -> Vec<u8> {
        let font_number = 3 + 2 * page_count;
        let kids: Vec<String> = (0..page_count)
            .map(|i| format!("{} 0 R", 3 + 2 * i))
            .collect();

        let mut objects = vec![
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            format!(
                "<< /Type /Pages /Kids [{}] /Count {} >>",
                kids.join(" "),
                page_count
            ),
        ];

        for i in 0..page_count {
            objects.push(format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] \
                 /Resources << /Font << /F1 {} 0 R >> >> /Contents {} 0 R >>",
                font_number,
                4 + 2 * i
            ));
            let content = format!("BT /F1 24 Tf 72 700 Td (PAGINA {}) Tj ET", i + 1);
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
            pdf.extend_from_slice(
                format!("{} 0 obj\n{}\nendobj\n", index + 1, object).as_bytes(),
            );
        }

        let xref_offset = pdf.len();
        let size = objects.len() + 1;
        pdf.extend_from_slice(format!("xref\n0 {}\n", size).as_bytes());
        pdf.extend_from_slice(b"0000000000 65535 f\r\n");
        for offset in offsets.iter().skip(1) {
            pdf.extend_from_slice(format!("{:010} 00000 n\r\n", offset).as_bytes());
        }
        pdf.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
                size, xref_offset
            )
            .as_bytes(),
        );
        pdf
    }

    /// Medición manual: `cargo test bench_render_timing -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn bench_render_timing() {
        let mut engine = PdfEngine::init().expect("PDFium should initialize");
        engine.open_file("sample.pdf").expect("Should open sample.pdf");
        for quality in [RenderQuality::Fast, RenderQuality::Sharp] {
            for zoom in [0.5_f32, 1.0, 2.0] {
                let start = std::time::Instant::now();
                let page = engine
                    .render_page(0, zoom, PageTheme::DarkSoft, quality)
                    .expect("Should render");
                println!(
                    "{:?} zoom {:.1}: {}x{} en {:?}",
                    quality,
                    zoom,
                    page.width,
                    page.height,
                    start.elapsed()
                );
            }
        }
    }

    #[test]
    fn test_multipage_document_sizes_and_last_page() {
        let path = std::env::temp_dir()
            .join(format!("pdf_viewer_multipage_{}.pdf", std::process::id()));
        std::fs::write(&path, build_multipage_pdf(3)).expect("Should write temp PDF");

        let mut engine = PdfEngine::init().expect("PDFium should initialize");
        let info = engine.open_file(&path).expect("Should open generated PDF");
        assert_eq!(info.total_pages, 3);
        assert_eq!(info.page_sizes.len(), 3);
        assert!(info.page_sizes.iter().all(|&(w, h)| w > 0.0 && h > 0.0));

        let last = engine
            .render_page(2, 1.0, PageTheme::Light, RenderQuality::Sharp)
            .expect("Should render last page");
        assert_eq!(
            last.rgba.len(),
            last.width * last.height * 4,
            "La última página debe renderizarse íntegramente"
        );

        let _ = std::fs::remove_file(&path);
    }
}
