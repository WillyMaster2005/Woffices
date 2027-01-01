//! Adaptador de PDFium.
//!
//! Es el único crate autorizado a tocar FFI. La instancia de PDFium y el
//! documento abierto viven en un hilo propietario; el resto del programa solo
//! ve mensajes y píxeles propiedad de Rust.

#![cfg_attr(test, allow(clippy::expect_used, clippy::unwrap_used, clippy::panic))]

mod child_worker;
pub mod engine;
pub mod error;
pub mod filters;
mod ipc;
#[cfg(target_os = "windows")]
#[expect(
    unsafe_code,
    reason = "Excepción documentada en AGENTS.md §4 y ADR-0020: FFI mínimo GDI + FPDF_RenderPage."
)]
mod print_win32;
#[cfg(target_os = "windows")]
mod win_sandbox;

pub use child_worker::{
    PdfWorkerStats, pdf_worker_stats, run_pdf_worker_stdio, spawn_render_worker_process,
};
pub use engine::{
    PdfEngine, RenderRequest, RenderResponse, TILE_ACTIVATE_PIXELS, TILE_BASE_MAX_PIXELS,
    TILE_SIZE_PX, spawn_render_worker,
};
pub use error::PdfError;
pub use filters::{
    ImageOverlay, ImagePixelRect, ImageRegion, apply_page_theme, apply_page_theme_with_images,
};

/// Lista las impresoras disponibles en el sistema operativo.
///
/// # Errors
/// Devuelve [`PdfError::Print`] si Windows no puede enumerar las impresoras o en
/// plataformas sin implementación nativa.
pub fn list_printers() -> Result<Vec<woffices_core::PrinterInfo>, PdfError> {
    #[cfg(target_os = "windows")]
    {
        print_win32::list_printers()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err(PdfError::Print(
            "impresión nativa solo disponible en Windows".to_owned(),
        ))
    }
}

/// Abre el diálogo nativo de propiedades del controlador de la impresora elegida.
///
/// # Errors
/// Devuelve [`PdfError::Print`] si la impresora no está disponible o en plataformas
/// sin implementación nativa.
pub fn open_printer_properties(printer_name: &str) -> Result<(), PdfError> {
    #[cfg(target_os = "windows")]
    {
        print_win32::open_printer_properties(printer_name)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = printer_name;
        Err(PdfError::Print(
            "impresión nativa solo disponible en Windows".to_owned(),
        ))
    }
}

/// Imprime los bytes de un PDF en la impresora indicada desde el hilo de PDFium.
///
/// # Errors
/// Devuelve [`PdfError::Print`] ante fallos de spooler/GDI o [`PdfError::PrintCancelled`]
/// si `cancel` se activa entre páginas.
#[cfg(target_os = "windows")]
pub(crate) fn print_pdf_bytes(
    loaded_dll: Option<&std::path::Path>,
    pdf_bytes: &[u8],
    job: &woffices_core::PrintJob,
    cancel: &std::sync::atomic::AtomicBool,
    on_progress: &mut dyn FnMut(usize, usize),
) -> Result<usize, PdfError> {
    print_win32::print_pdf_bytes(loaded_dll, pdf_bytes, job, cancel, on_progress)
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn print_pdf_bytes(
    _loaded_dll: Option<&std::path::Path>,
    _pdf_bytes: &[u8],
    _job: &woffices_core::PrintJob,
    _cancel: &std::sync::atomic::AtomicBool,
    _on_progress: &mut dyn FnMut(usize, usize),
) -> Result<usize, PdfError> {
    Err(PdfError::Print(
        "impresión nativa solo disponible en Windows".to_owned(),
    ))
}
