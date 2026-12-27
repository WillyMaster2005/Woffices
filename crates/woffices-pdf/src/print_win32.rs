//! Impresión nativa de Windows mediante GDI y `FPDF_RenderPage` (ADR-0020).
//!
//! Este módulo es la única extensión FFI adicional dentro de `woffices-pdf`.
//! Todas las llamadas a PDFium se serializan desde el hilo `pdf-render-worker`.

use std::ffi::{c_char, c_double, c_int, c_void};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};

use woffices_core::{PrintDuplex, PrintJob, PrintOrientation, PrintScale, PrinterInfo};

use crate::error::PdfError;

const PRINTER_ENUM_LOCAL: u32 = 0x0000_0002;
const PRINTER_ENUM_CONNECTIONS: u32 = 0x0000_0004;
const DM_OUT_BUFFER: u32 = 2;
const DM_IN_PROMPT: u32 = 4;
const DM_IN_BUFFER: u32 = 8;
const DM_ORIENTATION: u32 = 0x0000_0001;
const DM_DUPLEX: u32 = 0x0000_1000;
const DMORIENT_PORTRAIT: i16 = 1;
const DMORIENT_LANDSCAPE: i16 = 2;
const DMDUP_SIMPLEX: i16 = 1;
const DMDUP_VERTICAL: i16 = 2;
const DMDUP_HORIZONTAL: i16 = 3;
const DIB_RGB_COLORS: u32 = 0;
const SRCCOPY: u32 = 0x00CC_0020;
const BI_RGB: u32 = 0;
/// Resolución objetivo del modo respaldo «Imprimir como imagen».
const IMAGE_PRINT_DPI: f64 = 300.0;
/// Tope de dimensión por lado al rasterizar para impresión como imagen.
const MAX_PRINT_BITMAP_DIM: f64 = 4096.0;

const HORZRES: c_int = 8;
const VERTRES: c_int = 10;
const LOGPIXELSX: c_int = 88;
const LOGPIXELSY: c_int = 90;
const PHYSICALWIDTH: c_int = 110;
const PHYSICALHEIGHT: c_int = 111;
const PHYSICALOFFSETX: c_int = 112;
const PHYSICALOFFSETY: c_int = 113;

const FPDF_ANNOT: c_int = 0x01;
const FPDF_PRINTING: c_int = 0x0800;

/// Tope defensivo para cargar PDFs en `FPDF_LoadMemDocument` (512 MiB).
const MAX_PRINT_PDF_BYTES: usize = 512 * 1024 * 1024;

type Handle = *mut c_void;
type Hdc = *mut c_void;
type Hmodule = *mut c_void;
type FpdfDocument = *mut c_void;
type FpdfPage = *mut c_void;
type FpdfBitmap = *mut c_void;

#[repr(C)]
struct BitmapInfoHeader {
    bi_size: u32,
    bi_width: i32,
    bi_height: i32,
    bi_planes: u16,
    bi_bit_count: u16,
    bi_compression: u32,
    bi_size_image: u32,
    bi_x_pels_per_meter: i32,
    bi_y_pels_per_meter: i32,
    bi_clr_used: u32,
    bi_clr_important: u32,
}

#[repr(C)]
struct PrinterInfo4W {
    p_printer_name: *mut u16,
    p_server_name: *mut u16,
    attributes: u32,
}

#[repr(C)]
struct DocInfoW {
    cb_size: c_int,
    lpsz_doc_name: *const u16,
    lpsz_output: *const u16,
    lpsz_datatype: *const u16,
    fw_type: u32,
}

#[link(name = "winspool")]
unsafe extern "system" {
    fn EnumPrintersW(
        flags: u32,
        name: *const u16,
        level: u32,
        p_printer_enum: *mut u8,
        cb_buf: u32,
        pcb_needed: *mut u32,
        pc_returned: *mut u32,
    ) -> i32;
    fn GetDefaultPrinterW(psz_buffer: *mut u16, pcch_buffer: *mut u32) -> i32;
    fn OpenPrinterW(p_printer_name: *const u16, ph_printer: *mut Handle, p_default: Handle) -> i32;
    fn ClosePrinter(h_printer: Handle) -> i32;
    fn DocumentPropertiesW(
        hwnd: Handle,
        h_printer: Handle,
        p_device_name: *const u16,
        p_dev_mode_output: *mut u8,
        p_dev_mode_input: *const u8,
        f_mode: u32,
    ) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateDCW(
        pwsz_driver: *const u16,
        pwsz_device: *const u16,
        psz_port: *const u16,
        pdm: *const u8,
    ) -> Hdc;
    fn DeleteDC(hdc: Hdc) -> i32;
    fn GetDeviceCaps(hdc: Hdc, index: c_int) -> c_int;
    fn StartDocW(hdc: Hdc, lpdi: *const DocInfoW) -> c_int;
    fn EndDoc(hdc: Hdc) -> c_int;
    fn AbortDoc(hdc: Hdc) -> c_int;
    fn StartPage(hdc: Hdc) -> c_int;
    fn EndPage(hdc: Hdc) -> c_int;
    fn StretchDIBits(
        hdc: Hdc,
        x_dest: c_int,
        y_dest: c_int,
        dest_width: c_int,
        dest_height: c_int,
        x_src: c_int,
        y_src: c_int,
        src_width: c_int,
        src_height: c_int,
        lp_bits: *const c_void,
        lpbmi: *const BitmapInfoHeader,
        i_usage: u32,
        rop: u32,
    ) -> c_int;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(lp_module_name: *const u16) -> Hmodule;
    fn GetProcAddress(h_module: Hmodule, lp_proc_name: *const c_char) -> *mut c_void;
}

struct PdfiumPrintApi {
    load_mem_document: unsafe extern "C" fn(*const c_void, c_int, *const c_char) -> FpdfDocument,
    close_document: unsafe extern "C" fn(FpdfDocument),
    load_page: unsafe extern "C" fn(FpdfDocument, c_int) -> FpdfPage,
    close_page: unsafe extern "C" fn(FpdfPage),
    get_page_width: unsafe extern "C" fn(FpdfPage) -> c_double,
    get_page_height: unsafe extern "C" fn(FpdfPage) -> c_double,
    render_page: unsafe extern "C" fn(Hdc, FpdfPage, c_int, c_int, c_int, c_int, c_int, c_int),
    bitmap_create: unsafe extern "C" fn(c_int, c_int, c_int) -> FpdfBitmap,
    bitmap_fill_rect: unsafe extern "C" fn(FpdfBitmap, c_int, c_int, c_int, c_int, u32),
    bitmap_get_buffer: unsafe extern "C" fn(FpdfBitmap) -> *mut c_void,
    bitmap_get_stride: unsafe extern "C" fn(FpdfBitmap) -> c_int,
    bitmap_destroy: unsafe extern "C" fn(FpdfBitmap),
    render_page_bitmap:
        unsafe extern "C" fn(FpdfBitmap, FpdfPage, c_int, c_int, c_int, c_int, c_int, c_int),
}

struct PrinterGuard(Handle);
impl Drop for PrinterGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` fue devuelto por `OpenPrinterW` y se cierra una sola vez.
            unsafe {
                let _ = ClosePrinter(self.0);
            }
        }
    }
}

struct DcGuard(Hdc);
impl Drop for DcGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` fue creado por `CreateDCW` y se libera una sola vez.
            unsafe {
                let _ = DeleteDC(self.0);
            }
        }
    }
}

struct DocGuard {
    hdc: Hdc,
    active: bool,
}
impl Drop for DocGuard {
    fn drop(&mut self) {
        if self.active {
            // SAFETY: `self.hdc` tiene un trabajo abierto por `StartDocW` que aún no terminó.
            unsafe {
                let _ = AbortDoc(self.hdc);
            }
        }
    }
}

struct PdfDocGuard<'a> {
    api: &'a PdfiumPrintApi,
    doc: FpdfDocument,
}
impl Drop for PdfDocGuard<'_> {
    fn drop(&mut self) {
        if !self.doc.is_null() {
            // SAFETY: `self.doc` proviene de `FPDF_LoadMemDocument` y se cierra antes de soltar el buffer.
            unsafe {
                (self.api.close_document)(self.doc);
            }
        }
    }
}

struct PdfPageGuard<'a> {
    api: &'a PdfiumPrintApi,
    page: FpdfPage,
}
impl Drop for PdfPageGuard<'_> {
    fn drop(&mut self) {
        if !self.page.is_null() {
            // SAFETY: `self.page` proviene de `FPDF_LoadPage` del documento padre aún vivo.
            unsafe {
                (self.api.close_page)(self.page);
            }
        }
    }
}

struct PdfBitmapGuard<'a> {
    api: &'a PdfiumPrintApi,
    bitmap: FpdfBitmap,
}
impl Drop for PdfBitmapGuard<'_> {
    fn drop(&mut self) {
        if !self.bitmap.is_null() {
            // SAFETY: `self.bitmap` fue creado por `FPDFBitmap_Create` y se destruye una sola vez.
            unsafe {
                (self.api.bitmap_destroy)(self.bitmap);
            }
        }
    }
}

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Lee una cadena UTF-16 terminada en `\0` desde un puntero Win32.
///
/// # Safety
/// `ptr` debe ser nulo o apuntar a una cadena UTF-16 terminada en cero legible.
unsafe fn read_wide_ptr(ptr: *const u16) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    let mut len = 0_usize;
    // SAFETY: el contrato exige un terminador nulo antes de salir del búfer asignado por Windows.
    while unsafe { *ptr.add(len) } != 0 {
        len += 1;
        if len > 4096 {
            return None;
        }
    }
    // SAFETY: se comprobó la longitud hasta el terminador nulo.
    let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
    Some(String::from_utf16_lossy(slice))
}

fn load_symbol<T: Copy>(module: Hmodule, name: &[u8]) -> Result<T, PdfError> {
    // SAFETY: `module` es un módulo válido en memoria y `name` termina en `\0`.
    let raw = unsafe { GetProcAddress(module, name.as_ptr().cast::<c_char>()) };
    if raw.is_null() {
        return Err(PdfError::Print(format!(
            "falta el símbolo {} en pdfium.dll",
            String::from_utf8_lossy(&name[..name.len().saturating_sub(1)])
        )));
    }
    // SAFETY: `T` es un tipo puntero a función `extern "C"` del mismo tamaño que `*mut c_void`
    // y el nombre coincide exactamente con la firma C pública de `fpdfview.h`.
    Ok(unsafe { std::mem::transmute_copy::<*mut c_void, T>(&raw) })
}

fn resolve_pdfium_api(loaded_dll: Option<&Path>) -> Result<PdfiumPrintApi, PdfError> {
    let mut module: Hmodule = null_mut();
    if let Some(path) = loaded_dll {
        let wide = wide_null(&path.to_string_lossy());
        // SAFETY: `wide` es una cadena UTF-16 terminada en cero.
        module = unsafe { GetModuleHandleW(wide.as_ptr()) };
        if module.is_null()
            && let Some(file_name) = path.file_name()
        {
            let wide_name = wide_null(&file_name.to_string_lossy());
            // SAFETY: `wide_name` es una cadena UTF-16 terminada en cero.
            module = unsafe { GetModuleHandleW(wide_name.as_ptr()) };
        }
    }
    if module.is_null() {
        let fallback = wide_null("pdfium.dll");
        // SAFETY: `fallback` es una cadena UTF-16 terminada en cero.
        module = unsafe { GetModuleHandleW(fallback.as_ptr()) };
    }
    if module.is_null() {
        return Err(PdfError::Print(
            "no se encontró pdfium.dll cargada en memoria".to_owned(),
        ));
    }

    Ok(PdfiumPrintApi {
        load_mem_document: load_symbol(module, b"FPDF_LoadMemDocument\0")?,
        close_document: load_symbol(module, b"FPDF_CloseDocument\0")?,
        load_page: load_symbol(module, b"FPDF_LoadPage\0")?,
        close_page: load_symbol(module, b"FPDF_ClosePage\0")?,
        get_page_width: load_symbol(module, b"FPDF_GetPageWidth\0")?,
        get_page_height: load_symbol(module, b"FPDF_GetPageHeight\0")?,
        render_page: load_symbol(module, b"FPDF_RenderPage\0")?,
        bitmap_create: load_symbol(module, b"FPDFBitmap_Create\0")?,
        bitmap_fill_rect: load_symbol(module, b"FPDFBitmap_FillRect\0")?,
        bitmap_get_buffer: load_symbol(module, b"FPDFBitmap_GetBuffer\0")?,
        bitmap_get_stride: load_symbol(module, b"FPDFBitmap_GetStride\0")?,
        bitmap_destroy: load_symbol(module, b"FPDFBitmap_Destroy\0")?,
        render_page_bitmap: load_symbol(module, b"FPDF_RenderPageBitmap\0")?,
    })
}

/// Enumera las impresoras locales y de red configuradas en Windows.
pub fn list_printers() -> Result<Vec<PrinterInfo>, PdfError> {
    let default_name = get_default_printer();
    let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
    let mut needed = 0_u32;
    let mut returned = 0_u32;
    // SAFETY: primera llamada de sondeo con búfer nulo para obtener `needed`.
    unsafe {
        let _ = EnumPrintersW(flags, null(), 4, null_mut(), 0, &mut needed, &mut returned);
    }
    if needed == 0 {
        return Ok(Vec::new());
    }
    let mut buf = vec![0_u8; needed as usize];
    // SAFETY: `buf` tiene exactamente `needed` bytes asignados para `EnumPrintersW`.
    let ok = unsafe {
        EnumPrintersW(
            flags,
            null(),
            4,
            buf.as_mut_ptr(),
            needed,
            &mut needed,
            &mut returned,
        )
    };
    if ok == 0 {
        return Err(PdfError::Print(
            "no se pudo consultar la lista de impresoras".to_owned(),
        ));
    }
    let count = returned as usize;
    let entry_size = std::mem::size_of::<PrinterInfo4W>();
    if count.saturating_mul(entry_size) > buf.len() {
        return Err(PdfError::Print(
            "búfer inesperado al enumerar impresoras".to_owned(),
        ));
    }
    let mut printers = Vec::with_capacity(count);
    for idx in 0..count {
        let ptr = buf
            .as_ptr()
            .wrapping_add(idx * entry_size)
            .cast::<PrinterInfo4W>();
        // SAFETY: `idx * entry_size + size_of::<PrinterInfo4W>() <= buf.len()`, y `read_unaligned`
        // evita exigir alineación más allá del `Vec<u8>`.
        let info = unsafe { ptr.read_unaligned() };
        // SAFETY: `p_printer_name` es un puntero válido devuelto por `EnumPrintersW`.
        if let Some(name) = unsafe { read_wide_ptr(info.p_printer_name) }
            && !name.trim().is_empty()
        {
            let is_default = default_name
                .as_deref()
                .is_some_and(|def| def.eq_ignore_ascii_case(&name));
            printers.push(PrinterInfo { name, is_default });
        }
    }
    printers.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(printers)
}

fn get_default_printer() -> Option<String> {
    let mut len = 0_u32;
    // SAFETY: consulta inicial de tamaño con puntero nulo.
    unsafe {
        let _ = GetDefaultPrinterW(null_mut(), &mut len);
    }
    if len == 0 || len > 4096 {
        return None;
    }
    let mut buf = vec![0_u16; len as usize];
    // SAFETY: `buf` dispone de `len` unidades UTF-16.
    let ok = unsafe { GetDefaultPrinterW(buf.as_mut_ptr(), &mut len) };
    if ok == 0 {
        return None;
    }
    let trimmed = buf
        .iter()
        .position(|&ch| ch == 0)
        .map_or(&buf[..], |end| &buf[..end]);
    Some(String::from_utf16_lossy(trimmed))
}

/// Abre el diálogo nativo de propiedades del controlador de `printer_name`.
pub fn open_printer_properties(printer_name: &str) -> Result<(), PdfError> {
    if printer_name.trim().is_empty() {
        return Err(PdfError::Print("no se seleccionó una impresora".to_owned()));
    }
    let printer_wide = wide_null(printer_name);
    let mut h_printer: Handle = null_mut();
    // SAFETY: `printer_wide` termina en `\0` y `h_printer` recibe el handle si tiene éxito.
    if unsafe { OpenPrinterW(printer_wide.as_ptr(), &mut h_printer, null_mut()) } == 0
        || h_printer.is_null()
    {
        return Err(PdfError::Print(format!(
            "no se pudo abrir la impresora «{printer_name}»"
        )));
    }
    let _printer_guard = PrinterGuard(h_printer);
    // SAFETY: consulta del tamaño de `DEVMODEW`.
    let needed = unsafe {
        DocumentPropertiesW(
            null_mut(),
            h_printer,
            printer_wide.as_ptr(),
            null_mut(),
            null(),
            0,
        )
    };
    if needed < 80 {
        return Err(PdfError::Print(
            "la impresora no devolvió propiedades configurables".to_owned(),
        ));
    }
    let mut buf = vec![0_u8; needed as usize];
    // SAFETY: `buf` tiene `needed` bytes y `DM_IN_PROMPT | DM_OUT_BUFFER` muestra el diálogo nativo.
    let res = unsafe {
        DocumentPropertiesW(
            null_mut(),
            h_printer,
            printer_wide.as_ptr(),
            buf.as_mut_ptr(),
            buf.as_ptr(),
            DM_IN_PROMPT | DM_OUT_BUFFER,
        )
    };
    if res < 0 {
        return Err(PdfError::Print(
            "no se pudieron abrir las propiedades de la impresora".to_owned(),
        ));
    }
    Ok(())
}

fn build_devmode(
    printer_wide: &[u16],
    orientation: PrintOrientation,
    duplex: PrintDuplex,
) -> Option<Vec<u8>> {
    if orientation == PrintOrientation::Auto && duplex == PrintDuplex::Simplex {
        return None;
    }
    let mut h_printer: Handle = null_mut();
    // SAFETY: `printer_wide` termina en `\0` y `h_printer` recibe el handle si la llamada tiene éxito.
    if unsafe { OpenPrinterW(printer_wide.as_ptr(), &mut h_printer, null_mut()) } == 0
        || h_printer.is_null()
    {
        return None;
    }
    let _printer_guard = PrinterGuard(h_printer);

    // SAFETY: `f_mode == 0` devuelve el tamaño requerido para `DEVMODEW`.
    let needed = unsafe {
        DocumentPropertiesW(
            null_mut(),
            h_printer,
            printer_wide.as_ptr(),
            null_mut(),
            null(),
            0,
        )
    };
    if needed < 80 {
        return None;
    }
    let mut buf = vec![0_u8; needed as usize];
    // SAFETY: `buf` tiene exactamente `needed` bytes para recibir `DEVMODEW`.
    let res = unsafe {
        DocumentPropertiesW(
            null_mut(),
            h_printer,
            printer_wide.as_ptr(),
            buf.as_mut_ptr(),
            null(),
            DM_OUT_BUFFER,
        )
    };
    if res < 0 || buf.len() < 80 {
        return None;
    }
    // Offsets estándar de `DEVMODEW` en `wingdi.h`:
    // dmSize=68, dmFields=72, dmOrientation=76, dmDuplex=94.
    let dm_size = u16::from_ne_bytes([buf[68], buf[69]]);
    if dm_size < 78 {
        return None;
    }
    let mut dm_fields = u32::from_ne_bytes([buf[72], buf[73], buf[74], buf[75]]);
    if orientation != PrintOrientation::Auto {
        dm_fields |= DM_ORIENTATION;
        let orient = match orientation {
            PrintOrientation::Portrait => DMORIENT_PORTRAIT,
            PrintOrientation::Landscape => DMORIENT_LANDSCAPE,
            PrintOrientation::Auto => DMORIENT_PORTRAIT,
        };
        buf[76..78].copy_from_slice(&orient.to_ne_bytes());
    }
    if duplex != PrintDuplex::Simplex && dm_size >= 96 && buf.len() >= 96 {
        dm_fields |= DM_DUPLEX;
        let mode = match duplex {
            PrintDuplex::Simplex => DMDUP_SIMPLEX,
            PrintDuplex::LongEdge => DMDUP_VERTICAL,
            PrintDuplex::ShortEdge => DMDUP_HORIZONTAL,
        };
        buf[94..96].copy_from_slice(&mode.to_ne_bytes());
    }
    buf[72..76].copy_from_slice(&dm_fields.to_ne_bytes());
    // SAFETY: se pasa el mismo búfer válido para que el controlador valide/normalice `DEVMODEW`.
    let validated = unsafe {
        DocumentPropertiesW(
            null_mut(),
            h_printer,
            printer_wide.as_ptr(),
            buf.as_mut_ptr(),
            buf.as_ptr(),
            DM_IN_BUFFER | DM_OUT_BUFFER,
        )
    };
    (validated >= 0).then_some(buf)
}

#[derive(Clone, Copy, Debug)]
struct DeviceMetrics {
    horz_res: i32,
    vert_res: i32,
    dpi_x: i32,
    dpi_y: i32,
    phys_w: i32,
    phys_h: i32,
    offset_x: i32,
    offset_y: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PrintPlacement {
    start_x: i32,
    start_y: i32,
    size_x: i32,
    size_y: i32,
    rotate: i32,
}

fn compute_print_placement(
    page_w_pt: f64,
    page_h_pt: f64,
    m: DeviceMetrics,
    orientation: PrintOrientation,
    scale: PrintScale,
) -> Option<PrintPlacement> {
    if !page_w_pt.is_finite()
        || !page_h_pt.is_finite()
        || page_w_pt <= 1.0
        || page_h_pt <= 1.0
        || m.horz_res <= 0
        || m.vert_res <= 0
        || m.dpi_x <= 0
        || m.dpi_y <= 0
    {
        return None;
    }
    let page_landscape = page_w_pt > page_h_pt;
    let sheet_landscape = m.horz_res > m.vert_res;
    let rotate = if orientation == PrintOrientation::Auto && page_landscape != sheet_landscape {
        1
    } else {
        0
    };
    let (eff_w_pt, eff_h_pt) = if rotate == 1 {
        (page_h_pt, page_w_pt)
    } else {
        (page_w_pt, page_h_pt)
    };

    let (start_x, start_y, size_x, size_y) = match scale {
        PrintScale::FitToPage => {
            let nat_w = (eff_w_pt / 72.0) * f64::from(m.dpi_x);
            let nat_h = (eff_h_pt / 72.0) * f64::from(m.dpi_y);
            let factor = (f64::from(m.horz_res) / nat_w).min(f64::from(m.vert_res) / nat_h);
            let w = (nat_w * factor).round().max(1.0) as i32;
            let h = (nat_h * factor).round().max(1.0) as i32;
            let x = (m.horz_res - w) / 2;
            let y = (m.vert_res - h) / 2;
            (x, y, w, h)
        }
        PrintScale::ActualSize => {
            let w = ((eff_w_pt / 72.0) * f64::from(m.dpi_x)).round().max(1.0) as i32;
            let h = ((eff_h_pt / 72.0) * f64::from(m.dpi_y)).round().max(1.0) as i32;
            let phys_w = if m.phys_w > 0 { m.phys_w } else { m.horz_res };
            let phys_h = if m.phys_h > 0 { m.phys_h } else { m.vert_res };
            let x = (phys_w - w) / 2 - m.offset_x;
            let y = (phys_h - h) / 2 - m.offset_y;
            (x, y, w, h)
        }
    };
    Some(PrintPlacement {
        start_x,
        start_y,
        size_x,
        size_y,
        rotate,
    })
}

/// Imprime los bytes de un PDF directamente al `HDC` de la impresora elegida.
///
/// Debe llamarse únicamente desde el hilo propietario de PDFium (`pdf-render-worker`).
pub fn print_pdf_bytes(
    loaded_dll: Option<&Path>,
    pdf_bytes: &[u8],
    job: &PrintJob,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(usize, usize),
) -> Result<usize, PdfError> {
    print_pdf_bytes_with_output(loaded_dll, pdf_bytes, job, None, cancel, on_progress)
}

fn print_pdf_bytes_with_output(
    loaded_dll: Option<&Path>,
    pdf_bytes: &[u8],
    job: &PrintJob,
    output_path: Option<&Path>,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(usize, usize),
) -> Result<usize, PdfError> {
    if pdf_bytes.is_empty() {
        return Err(PdfError::Print("el documento está vacío".to_owned()));
    }
    if pdf_bytes.len() > MAX_PRINT_PDF_BYTES {
        return Err(PdfError::Print(
            "el documento excede el límite de impresión en memoria (512 MiB)".to_owned(),
        ));
    }
    if job.pages.is_empty() {
        return Err(PdfError::Print("no hay páginas seleccionadas".to_owned()));
    }
    if job.printer_name.trim().is_empty() {
        return Err(PdfError::Print("no se seleccionó una impresora".to_owned()));
    }

    let api = resolve_pdfium_api(loaded_dll)?;
    // SAFETY: `pdf_bytes` permanece vivo durante toda la función hasta después de `PdfDocGuard::drop`.
    let pdf_doc = unsafe {
        (api.load_mem_document)(pdf_bytes.as_ptr().cast(), pdf_bytes.len() as c_int, null())
    };
    if pdf_doc.is_null() {
        return Err(PdfError::Print(
            "PDFium no pudo abrir el documento para imprimir".to_owned(),
        ));
    }
    let _pdf_doc_guard = PdfDocGuard {
        api: &api,
        doc: pdf_doc,
    };

    let driver = wide_null("WINSPOOL");
    let device = wide_null(&job.printer_name);
    let devmode = build_devmode(&device, job.orientation, job.duplex);
    let devmode_ptr = devmode.as_deref().map_or(null(), <[u8]>::as_ptr);

    // SAFETY: las cadenas UTF-16 terminan en `\0` y `devmode_ptr` es nulo o apunta a un `DEVMODEW` válido.
    let hdc = unsafe { CreateDCW(driver.as_ptr(), device.as_ptr(), null(), devmode_ptr) };
    if hdc.is_null() {
        return Err(PdfError::Print(format!(
            "no se pudo crear el contexto de impresión para «{}»",
            job.printer_name
        )));
    }
    let _dc_guard = DcGuard(hdc);

    // SAFETY: `hdc` es un DC de impresora válido.
    let metrics = unsafe {
        DeviceMetrics {
            horz_res: GetDeviceCaps(hdc, HORZRES),
            vert_res: GetDeviceCaps(hdc, VERTRES),
            dpi_x: GetDeviceCaps(hdc, LOGPIXELSX),
            dpi_y: GetDeviceCaps(hdc, LOGPIXELSY),
            phys_w: GetDeviceCaps(hdc, PHYSICALWIDTH),
            phys_h: GetDeviceCaps(hdc, PHYSICALHEIGHT),
            offset_x: GetDeviceCaps(hdc, PHYSICALOFFSETX),
            offset_y: GetDeviceCaps(hdc, PHYSICALOFFSETY),
        }
    };

    let doc_name = wide_null(&job.document_title);
    let output_wide = output_path.map(|p| wide_null(&p.to_string_lossy()));
    let doc_info = DocInfoW {
        cb_size: std::mem::size_of::<DocInfoW>() as c_int,
        lpsz_doc_name: doc_name.as_ptr(),
        lpsz_output: output_wide.as_ref().map_or(null(), Vec::as_ptr),
        lpsz_datatype: null(),
        fw_type: 0,
    };
    // SAFETY: `hdc` y `doc_info` (incl. `doc_name`) son válidos durante `StartDocW`.
    if unsafe { StartDocW(hdc, &doc_info) } <= 0 {
        return Err(PdfError::Print(
            "Windows no pudo iniciar el trabajo de impresión".to_owned(),
        ));
    }
    let mut doc_guard = DocGuard { hdc, active: true };

    let copies = job.copies.max(1);
    let total = job.pages.len().saturating_mul(usize::from(copies));
    let mut done = 0_usize;

    for _copy in 0..copies {
        for &page_index in &job.pages {
            if cancel.load(Ordering::Relaxed) {
                return Err(PdfError::PrintCancelled);
            }
            let page_idx = c_int::try_from(page_index).map_err(|_| {
                PdfError::Print(format!("índice de página inválido: {}", page_index + 1))
            })?;
            // SAFETY: `pdf_doc` es un documento válido cargado por PDFium.
            let page = unsafe { (api.load_page)(pdf_doc, page_idx) };
            if page.is_null() {
                return Err(PdfError::Print(format!(
                    "no se pudo cargar la página {} para imprimir",
                    page_index + 1
                )));
            }
            let _page_guard = PdfPageGuard { api: &api, page };

            // SAFETY: `page` es una página válida abierta por `FPDF_LoadPage`.
            let (pw, ph) = unsafe { ((api.get_page_width)(page), (api.get_page_height)(page)) };
            let Some(placement) =
                compute_print_placement(pw, ph, metrics, job.orientation, job.scale)
            else {
                return Err(PdfError::Print(format!(
                    "dimensiones de página inválidas en la página {}",
                    page_index + 1
                )));
            };

            // SAFETY: `hdc` tiene un documento activo iniciado con `StartDocW`.
            if unsafe { StartPage(hdc) } <= 0 {
                return Err(PdfError::Print(format!(
                    "no se pudo iniciar la página {} en la impresora",
                    page_index + 1
                )));
            }
            if job.as_image {
                render_page_as_bitmap_to_dc(&api, hdc, page, pw, ph, placement)?;
            } else {
                // SAFETY: `hdc` y `page` son válidos dentro del par `StartPage`/`EndPage`.
                unsafe {
                    (api.render_page)(
                        hdc,
                        page,
                        placement.start_x,
                        placement.start_y,
                        placement.size_x,
                        placement.size_y,
                        placement.rotate,
                        FPDF_PRINTING | FPDF_ANNOT,
                    );
                }
            }
            // SAFETY: cierra la página abierta por `StartPage`.
            if unsafe { EndPage(hdc) } <= 0 {
                return Err(PdfError::Print(format!(
                    "no se pudo finalizar la página {} en la impresora",
                    page_index + 1
                )));
            }

            done += 1;
            on_progress(done, total);
        }
    }

    doc_guard.active = false;
    // SAFETY: todas las páginas terminaron correctamente y cierra el trabajo abierto por `StartDocW`.
    if unsafe { EndDoc(hdc) } <= 0 {
        return Err(PdfError::Print(
            "Windows no pudo cerrar el trabajo de impresión".to_owned(),
        ));
    }
    Ok(done)
}

/// Renderiza una página como bitmap BGRx (hasta 300 DPI) y la vuelca en `hdc` mediante `StretchDIBits`.
fn render_page_as_bitmap_to_dc(
    api: &PdfiumPrintApi,
    hdc: Hdc,
    page: FpdfPage,
    page_w_pt: f64,
    page_h_pt: f64,
    placement: PrintPlacement,
) -> Result<(), PdfError> {
    let (eff_w_pt, eff_h_pt) = if placement.rotate == 1 {
        (page_h_pt, page_w_pt)
    } else {
        (page_w_pt, page_h_pt)
    };
    let raw_w = (eff_w_pt / 72.0) * IMAGE_PRINT_DPI;
    let raw_h = (eff_h_pt / 72.0) * IMAGE_PRINT_DPI;
    let clamp_scale = (MAX_PRINT_BITMAP_DIM / raw_w.max(1.0))
        .min(MAX_PRINT_BITMAP_DIM / raw_h.max(1.0))
        .min(1.0);
    let bmp_w = (raw_w * clamp_scale).round().max(1.0) as c_int;
    let bmp_h = (raw_h * clamp_scale).round().max(1.0) as c_int;

    // SAFETY: `bmp_w` y `bmp_h` son positivos y acotados por `MAX_PRINT_BITMAP_DIM`.
    let bitmap = unsafe { (api.bitmap_create)(bmp_w, bmp_h, 0) };
    if bitmap.is_null() {
        return Err(PdfError::Print(
            "no se pudo crear el bitmap temporal de impresión".to_owned(),
        ));
    }
    let _bmp_guard = PdfBitmapGuard { api, bitmap };

    // SAFETY: `bitmap` y `page` son válidos; el relleno blanco evita transparencias oscuras.
    unsafe {
        (api.bitmap_fill_rect)(bitmap, 0, 0, bmp_w, bmp_h, 0xFFFF_FFFF);
        (api.render_page_bitmap)(
            bitmap,
            page,
            0,
            0,
            bmp_w,
            bmp_h,
            placement.rotate,
            FPDF_PRINTING | FPDF_ANNOT,
        );
    }
    // SAFETY: `bitmap` sigue vivo y su búfer tiene al menos `stride * bmp_h` bytes.
    let (buffer, stride) = unsafe {
        (
            (api.bitmap_get_buffer)(bitmap),
            (api.bitmap_get_stride)(bitmap),
        )
    };
    if buffer.is_null() || stride != bmp_w.saturating_mul(4) {
        return Err(PdfError::Print(
            "el formato del bitmap temporal de impresión no es compatible".to_owned(),
        ));
    }
    let bmi = BitmapInfoHeader {
        bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
        bi_width: bmp_w,
        // Altura negativa = DIB de arriba hacia abajo, igual que PDFium.
        bi_height: -bmp_h,
        bi_planes: 1,
        bi_bit_count: 32,
        bi_compression: BI_RGB,
        bi_size_image: 0,
        bi_x_pels_per_meter: 0,
        bi_y_pels_per_meter: 0,
        bi_clr_used: 0,
        bi_clr_important: 0,
    };
    // SAFETY: `hdc`, `buffer` y `bmi` permanecen válidos durante `StretchDIBits`.
    let copied = unsafe {
        StretchDIBits(
            hdc,
            placement.start_x,
            placement.start_y,
            placement.size_x,
            placement.size_y,
            0,
            0,
            bmp_w,
            bmp_h,
            buffer,
            &bmi,
            DIB_RGB_COLORS,
            SRCCOPY,
        )
    };
    if copied <= 0 {
        return Err(PdfError::Print(
            "Windows no pudo enviar la página rasterizada a la impresora".to_owned(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{DeviceMetrics, compute_print_placement};
    use woffices_core::{PrintDuplex, PrintOrientation, PrintScale};

    fn letter_300dpi() -> DeviceMetrics {
        DeviceMetrics {
            horz_res: 2400,
            vert_res: 3150,
            dpi_x: 300,
            dpi_y: 300,
            phys_w: 2550,
            phys_h: 3300,
            offset_x: 75,
            offset_y: 75,
        }
    }

    #[test]
    fn fit_to_page_rotates_landscape_page_in_auto_mode() {
        let p = compute_print_placement(
            792.0,
            612.0,
            letter_300dpi(),
            PrintOrientation::Auto,
            PrintScale::FitToPage,
        )
        .expect("ubicación válida");
        assert_eq!(p.rotate, 1);
        assert_eq!(p.size_x, 2400);
        assert!(p.size_y <= 3150);
    }

    #[test]
    fn actual_size_centers_on_physical_sheet_subtracting_margins() {
        let p = compute_print_placement(
            612.0,
            792.0,
            letter_300dpi(),
            PrintOrientation::Portrait,
            PrintScale::ActualSize,
        )
        .expect("ubicación válida");
        assert_eq!(p.rotate, 0);
        assert_eq!((p.size_x, p.size_y), (2550, 3300));
        assert_eq!((p.start_x, p.start_y), (-75, -75));
    }

    #[test]
    fn lists_printers_and_prints_sample_pdf_via_gdi_when_virtual_printer_exists() {
        let printers = super::list_printers().expect("list_printers debe funcionar en Windows");
        let Some(pdf_printer) = printers
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case("Microsoft Print to PDF"))
        else {
            eprintln!("Microsoft Print to PDF no disponible; omitiendo prueba GDI real");
            return;
        };

        let mut engine = crate::PdfEngine::init().expect("PDFium init");
        // PDF mínimo de 1 página (en memoria) para no depender de archivos ignorados en CI.
        let pdf_bytes: &[u8] = b"%PDF-1.4\n\
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n\
2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n\
3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >> endobj\n\
4 0 obj << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> endobj\n\
5 0 obj << /Length 48 >> stream\n\
BT /F1 18 Tf 72 720 Td (Woffices GDI Test) Tj ET\n\
endstream endobj\n\
trailer << /Root 1 0 R >>\n%%EOF\n";
        let out_path =
            std::env::temp_dir().join(format!("woffices_gdi_smoke_{}.pdf", std::process::id()));
        let _ = std::fs::remove_file(&out_path);

        let job = woffices_core::PrintJob {
            printer_name: pdf_printer.name.clone(),
            pages: vec![0],
            copies: 1,
            orientation: PrintOrientation::Portrait,
            scale: PrintScale::FitToPage,
            duplex: PrintDuplex::Simplex,
            as_image: false,
            document_title: "Woffices Smoke Test".to_owned(),
        };
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let mut progress_events = Vec::new();
        let printed = super::print_pdf_bytes_with_output(
            crate::engine::loaded_pdfium_path(),
            pdf_bytes,
            &job,
            Some(&out_path),
            &cancel,
            &mut |done, total| progress_events.push((done, total)),
        )
        .expect("impresión GDI real a Microsoft Print to PDF");

        assert_eq!(printed, 1);
        assert_eq!(progress_events, vec![(1, 1)]);
        let out_bytes = std::fs::read(&out_path).expect("PDF impreso debe existir");
        assert!(
            out_bytes.starts_with(b"%PDF-"),
            "la salida no empieza con %PDF- ({} bytes)",
            out_bytes.len()
        );
        let info = engine
            .open_file(&out_path)
            .expect("PDFium debe poder abrir el PDF impreso");
        assert_eq!(info.total_pages, 1);
        let _ = std::fs::remove_file(&out_path);
        eprintln!(
            "OK GDI real -> «{}»: {} bytes generados y reabiertos en PDFium",
            pdf_printer.name,
            out_bytes.len()
        );

        // Verifica también el modo respaldo «Imprimir como imagen (300 DPI)».
        let img_out_path =
            std::env::temp_dir().join(format!("woffices_gdi_img_smoke_{}.pdf", std::process::id()));
        let _ = std::fs::remove_file(&img_out_path);
        let img_job = woffices_core::PrintJob {
            as_image: true,
            ..job
        };
        let img_printed = super::print_pdf_bytes_with_output(
            crate::engine::loaded_pdfium_path(),
            pdf_bytes,
            &img_job,
            Some(&img_out_path),
            &cancel,
            &mut |_, _| {},
        )
        .expect("impresión como imagen 300 DPI a Microsoft Print to PDF");
        assert_eq!(img_printed, 1);
        let img_bytes = std::fs::read(&img_out_path).expect("PDF imagen debe existir");
        assert!(img_bytes.starts_with(b"%PDF-"));
        let img_info = engine
            .open_file(&img_out_path)
            .expect("PDFium debe abrir el PDF rasterizado");
        assert_eq!(img_info.total_pages, 1);
        let _ = std::fs::remove_file(&img_out_path);
        eprintln!(
            "OK GDI imagen 300 DPI -> «{}»: {} bytes generados y reabiertos en PDFium",
            pdf_printer.name,
            img_bytes.len()
        );
    }
}
