//! Fuentes de interfaz (embebidas y del sistema) y del editor PDF.
//!
//! La UI soporta tres personalidades (`Editorial`, `Modern` y `System`) con
//! pesos reales (`Regular`, `SemiBold` y `Bold`). `Inter` se embebe únicamente
//! en el binario de la aplicación para la interfaz; no se expone al editor PDF.
//! Si falta alguna fuente de Windows, la app conserva el respaldo en cascada
//! o la tipografía por defecto de egui en lugar de fallar.

use rustc_hash::FxHashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use eframe::egui::{FontData, FontDefinitions, FontFamily};
use woffices_core::{PdfFontFamily, SystemFontHint};
use woffices_ui::theme::{
    DISPLAY_BOLD_FAMILY, SERIF_FAMILY, UI_BOLD_FAMILY, UI_SEMIBOLD_FAMILY,
    pdf_editor_font_family_name, system_editor_font_family_name,
};

const INTER_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf");
const INTER_BOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-Bold.ttf");

static INTER_REGULAR_NO_PUA: OnceLock<&'static [u8]> = OnceLock::new();
static INTER_SEMIBOLD_NO_PUA: OnceLock<&'static [u8]> = OnceLock::new();
static INTER_BOLD_NO_PUA: OnceLock<&'static [u8]> = OnceLock::new();

static SYSTEM_BASE_FONTS: OnceLock<Option<FontDefinitions>> = OnceLock::new();
static EDITORIAL_BASE_FONTS: OnceLock<Option<FontDefinitions>> = OnceLock::new();
static MODERN_BASE_FONTS: OnceLock<Option<FontDefinitions>> = OnceLock::new();
type FontFileCache = FxHashMap<PathBuf, Option<&'static [u8]>>;
static WIN_FONT_CACHE: OnceLock<Mutex<FontFileCache>> = OnceLock::new();

/// Carga las fuentes de interfaz junto con fuentes TrueType extraídas en vivo de un PDF.
///
/// Cada `(clave, bytes)` se registra como `FontFamily::Name(clave)` con la cadena
/// proporcional como respaldo técnico; el editor solo la activa mientras el 100 %
/// de los caracteres visibles del cuadro existan en la fuente extraída.
pub fn load_for_with_live_pdf_fonts(
    ui_font: crate::config::UiFont,
    live_fonts: &[(String, Vec<u8>)],
) -> FontDefinitions {
    let mut fonts = load_for(ui_font).unwrap_or_default();
    let prop_fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for (key, bytes) in live_fonts {
        fonts
            .font_data
            .insert(key.clone(), FontData::from_owned(bytes.clone()));
        let mut chain = Vec::with_capacity(1 + prop_fallback.len());
        chain.push(key.clone());
        chain.extend(prop_fallback.iter().cloned());
        fonts
            .families
            .insert(FontFamily::Name(key.clone().into()), chain);
    }
    fonts
}

/// Construye las definiciones tipográficas con la personalidad elegida
/// (`Editorial`, `Modern` o `System`) y pesos reales para títulos y etiquetas.
///
/// En modo `Editorial` antepone `Lora`, `Open Sans` y `JetBrains Mono` (OFL).
/// En modo `Modern` unifica interfaz y títulos en `Inter` (Regular/SemiBold/Bold)
/// manteniendo `JetBrains Mono` para rutas y metadatos.
pub fn load_for(ui_font: crate::config::UiFont) -> Option<FontDefinitions> {
    let slot = match ui_font {
        crate::config::UiFont::System => &SYSTEM_BASE_FONTS,
        crate::config::UiFont::Editorial => &EDITORIAL_BASE_FONTS,
        crate::config::UiFont::Modern => &MODERN_BASE_FONTS,
    };
    slot.get_or_init(|| build_base_fonts(ui_font)).clone()
}

fn build_base_fonts(ui_font: crate::config::UiFont) -> Option<FontDefinitions> {
    let mut fonts = FontDefinitions::default();
    let mut loaded = false;
    let dir = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .map(|root| root.join("Fonts"));

    let mut win_serif: Option<&'static str> = None;
    let mut win_serif_bold: Option<&'static str> = None;
    let mut win_sans_semibold: Option<&'static str> = None;
    let mut win_sans_bold: Option<&'static str> = None;

    if let Some(dir) = dir.as_deref() {
        // Segoe UI Variable en Windows 11; fallback a Segoe UI clásica en Windows 10.
        let sans = read(dir, "SegUIVar.ttf").or_else(|| read(dir, "segoeui.ttf"));
        if let Some(sans) = sans {
            fonts
                .font_data
                .insert("woffices-sans".to_owned(), FontData::from_static(sans));
            prepend(&mut fonts, FontFamily::Proportional, "woffices-sans");
            loaded = true;
        }
        // Solo leemos pesos estáticos de Windows (`seguisb`, `segoeuib`, `georgia*`)
        // cuando el preset los usa; así `Moderna` y `Editorial` evitan ~1,9–2,3 MB extra.
        let need_win_sans_weights = ui_font == crate::config::UiFont::System
            || (ui_font == crate::config::UiFont::Editorial
                && woffices_core::embedded_font_bytes(PdfFontFamily::OpenSans, true, false)
                    .is_none());
        if need_win_sans_weights {
            if let Some(sans_sb) = read(dir, "seguisb.ttf") {
                fonts.font_data.insert(
                    "woffices-sans-semibold".to_owned(),
                    FontData::from_static(sans_sb),
                );
                win_sans_semibold = Some("woffices-sans-semibold");
                loaded = true;
            }
            if let Some(sans_b) = read(dir, "segoeuib.ttf") {
                fonts.font_data.insert(
                    "woffices-sans-bold".to_owned(),
                    FontData::from_static(sans_b),
                );
                win_sans_bold = Some("woffices-sans-bold");
                loaded = true;
            }
        }

        // Georgia: títulos editoriales en `Sistema` y respaldo en `Editorial`.
        if matches!(
            ui_font,
            crate::config::UiFont::System | crate::config::UiFont::Editorial
        ) {
            if let Some(serif) = read(dir, "georgia.ttf") {
                fonts
                    .font_data
                    .insert("woffices-serif".to_owned(), FontData::from_static(serif));
                win_serif = Some("woffices-serif");
                loaded = true;
            }
            if let Some(serif_b) = read(dir, "georgiab.ttf") {
                fonts.font_data.insert(
                    "woffices-serif-bold".to_owned(),
                    FontData::from_static(serif_b),
                );
                win_serif_bold = Some("woffices-serif-bold");
                loaded = true;
            }
        }

        // Cascadia Mono primero (estudio-apariencia.md §5); Consolas como respaldo.
        let mono = read(dir, "CascadiaMono.ttf")
            .or_else(|| read(dir, "CascadiaCode.ttf"))
            .or_else(|| read(dir, "consola.ttf"));
        if let Some(mono) = mono {
            fonts
                .font_data
                .insert("woffices-mono".to_owned(), FontData::from_static(mono));
            prepend(&mut fonts, FontFamily::Monospace, "woffices-mono");
            loaded = true;
        }
    }

    let win_prop_fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    match ui_font {
        crate::config::UiFont::System => {
            if let Some(serif) = win_serif {
                set_family(&mut fonts, SERIF_FAMILY, &[serif], &win_prop_fallback);
            }
            if let Some(serif_b) = win_serif_bold.or(win_serif) {
                set_family(
                    &mut fonts,
                    DISPLAY_BOLD_FAMILY,
                    &[serif_b],
                    &win_prop_fallback,
                );
            }
            if let Some(sb) = win_sans_semibold.or(win_sans_bold) {
                set_family(&mut fonts, UI_SEMIBOLD_FAMILY, &[sb], &win_prop_fallback);
            }
            if let Some(bold) = win_sans_bold.or(win_sans_semibold) {
                set_family(&mut fonts, UI_BOLD_FAMILY, &[bold], &win_prop_fallback);
            }
        }
        crate::config::UiFont::Editorial => {
            let mut sans_primaries: Vec<&'static str> = Vec::with_capacity(2);
            if let Some(bytes) =
                woffices_core::embedded_font_bytes(PdfFontFamily::OpenSans, false, false)
            {
                fonts
                    .font_data
                    .insert("ui-editorial-sans".to_owned(), FontData::from_static(bytes));
                prepend(&mut fonts, FontFamily::Proportional, "ui-editorial-sans");
                sans_primaries.push("ui-editorial-sans");
                loaded = true;
            }
            let prop_fallback = fonts
                .families
                .get(&FontFamily::Proportional)
                .cloned()
                .unwrap_or_default();
            if let Some(bytes) =
                woffices_core::embedded_font_bytes(PdfFontFamily::OpenSans, true, false)
            {
                fonts.font_data.insert(
                    "ui-editorial-sans-bold".to_owned(),
                    FontData::from_static(bytes),
                );
                let mut chain = vec!["ui-editorial-sans-bold"];
                chain.extend(sans_primaries.iter().copied());
                set_family(&mut fonts, UI_SEMIBOLD_FAMILY, &chain, &win_prop_fallback);
                set_family(&mut fonts, UI_BOLD_FAMILY, &chain, &win_prop_fallback);
                loaded = true;
            } else {
                if let Some(sb) = win_sans_semibold.or(win_sans_bold) {
                    set_family(&mut fonts, UI_SEMIBOLD_FAMILY, &[sb], &prop_fallback);
                }
                if let Some(bold) = win_sans_bold.or(win_sans_semibold) {
                    set_family(&mut fonts, UI_BOLD_FAMILY, &[bold], &prop_fallback);
                }
            }
            if let Some(bytes) =
                woffices_core::embedded_font_bytes(PdfFontFamily::Lora, false, false)
            {
                fonts.font_data.insert(
                    "ui-editorial-serif".to_owned(),
                    FontData::from_static(bytes),
                );
                let mut chain = vec!["ui-editorial-serif"];
                if let Some(serif) = win_serif {
                    chain.push(serif);
                }
                set_family(&mut fonts, SERIF_FAMILY, &chain, &prop_fallback);
                loaded = true;
            } else if let Some(serif) = win_serif {
                set_family(&mut fonts, SERIF_FAMILY, &[serif], &prop_fallback);
            }
            if let Some(bytes) =
                woffices_core::embedded_font_bytes(PdfFontFamily::Lora, true, false)
            {
                fonts.font_data.insert(
                    "ui-editorial-serif-bold".to_owned(),
                    FontData::from_static(bytes),
                );
                let mut chain = vec!["ui-editorial-serif-bold"];
                if let Some(serif_b) = win_serif_bold {
                    chain.push(serif_b);
                }
                set_family(&mut fonts, DISPLAY_BOLD_FAMILY, &chain, &prop_fallback);
                loaded = true;
            } else if let Some(serif_b) = win_serif_bold.or(win_serif) {
                set_family(&mut fonts, DISPLAY_BOLD_FAMILY, &[serif_b], &prop_fallback);
            }
            if let Some(bytes) =
                woffices_core::embedded_font_bytes(PdfFontFamily::JetBrainsMono, false, false)
            {
                fonts
                    .font_data
                    .insert("ui-editorial-mono".to_owned(), FontData::from_static(bytes));
                prepend(&mut fonts, FontFamily::Monospace, "ui-editorial-mono");
                loaded = true;
            }
        }
        crate::config::UiFont::Modern => {
            // `Inter` v4.1 mapea 745 glifos en el área privada Unicode (U+E000..=U+F8FF),
            // 307 de ellos en colisión con `egui-phosphor`. Se enmascara ese rango solo
            // en memoria al cargar la UI para dejar intactos los `.ttf` de `assets/fonts/`.
            fonts.font_data.insert(
                "ui-modern-sans".to_owned(),
                cached_font_without_pua(&INTER_REGULAR_NO_PUA, INTER_REGULAR),
            );
            fonts.font_data.insert(
                "ui-modern-semibold".to_owned(),
                cached_font_without_pua(&INTER_SEMIBOLD_NO_PUA, INTER_SEMIBOLD),
            );
            fonts.font_data.insert(
                "ui-modern-bold".to_owned(),
                cached_font_without_pua(&INTER_BOLD_NO_PUA, INTER_BOLD),
            );
            prepend(&mut fonts, FontFamily::Proportional, "ui-modern-sans");
            set_family(
                &mut fonts,
                UI_SEMIBOLD_FAMILY,
                &["ui-modern-semibold", "ui-modern-sans"],
                &win_prop_fallback,
            );
            set_family(
                &mut fonts,
                UI_BOLD_FAMILY,
                &["ui-modern-bold", "ui-modern-semibold", "ui-modern-sans"],
                &win_prop_fallback,
            );
            // Títulos y cuerpo comparten Inter para la jerarquía neo-grotesca unificada.
            set_family(
                &mut fonts,
                SERIF_FAMILY,
                &["ui-modern-semibold", "ui-modern-sans"],
                &win_prop_fallback,
            );
            set_family(
                &mut fonts,
                DISPLAY_BOLD_FAMILY,
                &["ui-modern-bold", "ui-modern-semibold", "ui-modern-sans"],
                &win_prop_fallback,
            );
            if let Some(bytes) =
                woffices_core::embedded_font_bytes(PdfFontFamily::JetBrainsMono, false, false)
            {
                fonts
                    .font_data
                    .insert("ui-editorial-mono".to_owned(), FontData::from_static(bytes));
                prepend(&mut fonts, FontFamily::Monospace, "ui-editorial-mono");
            }
            loaded = true;
        }
    }

    let prop_fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mono_fallback = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    // Familias compatibles con las Base-14 del PDF (Arial / Times New Roman / Courier New)
    // para que el editor en línea muestre la familia, negrita y cursiva reales.
    let Some(dir) = dir.as_deref() else {
        // Sin directorio de fuentes de Windows, aún registramos las OFL embebidas.
        for family in PdfFontFamily::EMBEDDED {
            for bold in [false, true] {
                for italic in [false, true] {
                    let Some(bytes) = woffices_core::embedded_font_bytes(family, bold, italic)
                    else {
                        continue;
                    };
                    let key = pdf_editor_font_family_name(family, bold, italic);
                    fonts
                        .font_data
                        .insert(key.to_owned(), FontData::from_static(bytes));
                    let mut chain = vec![key.to_owned()];
                    chain.extend(
                        if family.is_monospace() {
                            &mono_fallback
                        } else {
                            &prop_fallback
                        }
                        .iter()
                        .cloned(),
                    );
                    fonts.families.insert(FontFamily::Name(key.into()), chain);
                    loaded = true;
                }
            }
        }
        return loaded.then_some(fonts);
    };
    let pdf_specs: [(PdfFontFamily, bool, bool, &[&str]); 12] = [
        (PdfFontFamily::Helvetica, false, false, &["arial.ttf"]),
        (PdfFontFamily::Helvetica, true, false, &["arialbd.ttf"]),
        (PdfFontFamily::Helvetica, false, true, &["ariali.ttf"]),
        (PdfFontFamily::Helvetica, true, true, &["arialbi.ttf"]),
        (
            PdfFontFamily::Times,
            false,
            false,
            &["times.ttf", "georgia.ttf"],
        ),
        (
            PdfFontFamily::Times,
            true,
            false,
            &["timesbd.ttf", "georgiab.ttf"],
        ),
        (
            PdfFontFamily::Times,
            false,
            true,
            &["timesi.ttf", "georgiai.ttf"],
        ),
        (
            PdfFontFamily::Times,
            true,
            true,
            &["timesbi.ttf", "georgiaz.ttf"],
        ),
        (
            PdfFontFamily::Courier,
            false,
            false,
            &["cour.ttf", "consola.ttf"],
        ),
        (PdfFontFamily::Courier, true, false, &["courbd.ttf"]),
        (PdfFontFamily::Courier, false, true, &["couri.ttf"]),
        (PdfFontFamily::Courier, true, true, &["courbi.ttf"]),
    ];
    for (family, bold, italic, candidates) in pdf_specs {
        let Some(bytes) = candidates.iter().find_map(|file| read(dir, file)) else {
            continue;
        };
        let key = pdf_editor_font_family_name(family, bold, italic);
        fonts
            .font_data
            .insert(key.to_owned(), FontData::from_static(bytes));
        let mut chain = vec![key.to_owned()];
        let fallback = if matches!(family, PdfFontFamily::Courier) {
            &mono_fallback
        } else {
            &prop_fallback
        };
        chain.extend(fallback.iter().cloned());
        fonts.families.insert(FontFamily::Name(key.into()), chain);
        loaded = true;
    }

    // Fuentes OFL embebidas en `assets/fonts/`: siempre disponibles en el editor
    // e idénticas bit a bit a las que se escriben en el PDF (`/FontFile2`).
    for family in PdfFontFamily::EMBEDDED {
        for bold in [false, true] {
            for italic in [false, true] {
                let Some(bytes) = woffices_core::embedded_font_bytes(family, bold, italic) else {
                    continue;
                };
                let key = pdf_editor_font_family_name(family, bold, italic);
                fonts
                    .font_data
                    .insert(key.to_owned(), FontData::from_static(bytes));
                let mut chain = vec![key.to_owned()];
                chain.extend(
                    if family.is_monospace() {
                        &mono_fallback
                    } else {
                        &prop_fallback
                    }
                    .iter()
                    .cloned(),
                );
                fonts.families.insert(FontFamily::Name(key.into()), chain);
                loaded = true;
            }
        }
    }

    // Fuentes frecuentes de Windows para reducir el salto visual al editar
    // párrafos cuya fuente original se intenta conservar (`preserve_original_font`).
    let sys_specs: [(SystemFontHint, bool, bool, &str, bool); 22] = [
        (SystemFontHint::Calibri, false, false, "calibri.ttf", false),
        (SystemFontHint::Calibri, true, false, "calibrib.ttf", false),
        (SystemFontHint::Calibri, false, true, "calibrii.ttf", false),
        (SystemFontHint::Calibri, true, true, "calibriz.ttf", false),
        (SystemFontHint::SegoeUi, false, false, "segoeui.ttf", false),
        (SystemFontHint::SegoeUi, true, false, "segoeuib.ttf", false),
        (SystemFontHint::SegoeUi, false, true, "segoeuii.ttf", false),
        (SystemFontHint::SegoeUi, true, true, "segoeuiz.ttf", false),
        (SystemFontHint::Georgia, false, false, "georgia.ttf", false),
        (SystemFontHint::Georgia, true, false, "georgiab.ttf", false),
        (SystemFontHint::Georgia, false, true, "georgiai.ttf", false),
        (SystemFontHint::Georgia, true, true, "georgiaz.ttf", false),
        (SystemFontHint::Verdana, false, false, "verdana.ttf", false),
        (SystemFontHint::Verdana, true, false, "verdanab.ttf", false),
        (SystemFontHint::Verdana, false, true, "verdanai.ttf", false),
        (SystemFontHint::Verdana, true, true, "verdanaz.ttf", false),
        (SystemFontHint::Tahoma, false, false, "tahoma.ttf", false),
        (SystemFontHint::Tahoma, true, false, "tahomabd.ttf", false),
        (SystemFontHint::Consolas, false, false, "consola.ttf", true),
        (SystemFontHint::Consolas, true, false, "consolab.ttf", true),
        (SystemFontHint::Consolas, false, true, "consolai.ttf", true),
        (SystemFontHint::Consolas, true, true, "consolaz.ttf", true),
    ];
    for (hint, bold, italic, file, is_mono) in sys_specs {
        let Some(bytes) = read(dir, file) else {
            continue;
        };
        let key = system_editor_font_family_name(hint, bold, italic);
        fonts
            .font_data
            .insert(key.to_owned(), FontData::from_static(bytes));
        let mut chain = vec![key.to_owned()];
        chain.extend(
            if is_mono {
                &mono_fallback
            } else {
                &prop_fallback
            }
            .iter()
            .cloned(),
        );
        fonts.families.insert(FontFamily::Name(key.into()), chain);
        loaded = true;
    }

    loaded.then_some(fonts)
}

/// Registra una familia con nombres principales y la cadena de respaldo.
fn set_family(
    fonts: &mut FontDefinitions,
    family_name: &str,
    primaries: &[&str],
    fallback: &[String],
) {
    let mut chain = Vec::with_capacity(primaries.len() + fallback.len());
    for name in primaries {
        chain.push((*name).to_owned());
    }
    chain.extend(fallback.iter().cloned());
    fonts
        .families
        .insert(FontFamily::Name(family_name.into()), chain);
}

/// Pone una fuente al principio de la familia sin `unwrap`.
fn prepend(fonts: &mut FontDefinitions, family: FontFamily, name: &str) {
    if let Some(list) = fonts.families.get_mut(&family) {
        list.insert(0, name.to_owned());
    } else {
        fonts.families.insert(family, vec![name.to_owned()]);
    }
}

/// Carga una fuente estática enmascarando el área privada Unicode (PUA) una
/// sola vez por proceso para que `egui-phosphor` no quede sombreado por glifos
/// PUA de `Inter` y evitando re-procesar bytes en cada reconstrucción.
fn cached_font_without_pua(slot: &'static OnceLock<&'static [u8]>, raw: &'static [u8]) -> FontData {
    let bytes = *slot.get_or_init(|| {
        strip_pua_from_ttf(raw).map_or(raw, |owned| Box::leak(owned.into_boxed_slice()))
    });
    FontData::from_static(bytes)
}

const PUA_START: u32 = 0xE000;
const PUA_END: u32 = 0xF8FF;

#[derive(Clone, Copy)]
struct CmapRun {
    start: u32,
    end: u32,
    start_gid: u32,
}

fn read_u16_be(data: &[u8], off: usize) -> Option<u16> {
    let bytes = data.get(off..off.checked_add(2)?)?;
    Some(u16::from_be_bytes([bytes[0], bytes[1]]))
}

fn read_i16_be(data: &[u8], off: usize) -> Option<i16> {
    let bytes = data.get(off..off.checked_add(2)?)?;
    Some(i16::from_be_bytes([bytes[0], bytes[1]]))
}

fn read_u32_be(data: &[u8], off: usize) -> Option<u32> {
    let bytes = data.get(off..off.checked_add(4)?)?;
    Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn table_checksum(data: &[u8]) -> u32 {
    let mut sum = 0_u32;
    let (chunks, rem) = data.as_chunks::<4>();
    for chunk in chunks {
        sum = sum.wrapping_add(u32::from_be_bytes(*chunk));
    }
    if !rem.is_empty() {
        let mut last = [0_u8; 4];
        last[..rem.len()].copy_from_slice(rem);
        sum = sum.wrapping_add(u32::from_be_bytes(last));
    }
    sum
}

/// Reconstruye la tabla `cmap` de un `.ttf` omitiendo el rango PUA `U+E000..=U+F8FF`.
///
/// No altera ningún ID de glifo ni el resto de tablas (`glyf`, `GPOS`, `GSUB`),
/// solo añade la nueva `cmap` al final y actualiza su entrada en el directorio
/// junto con `head.checkSumAdjustment`.
fn strip_pua_from_ttf(raw: &[u8]) -> Option<Vec<u8>> {
    let num_tables = usize::from(read_u16_be(raw, 4)?);
    let mut cmap_entry_off = None;
    let mut cmap_off = None;
    let mut head_off = None;
    for i in 0..num_tables {
        let entry = 12_usize.checked_add(i.checked_mul(16)?)?;
        let tag = raw.get(entry..entry.checked_add(4)?)?;
        let offset = usize::try_from(read_u32_be(raw, entry.checked_add(8)?)?).ok()?;
        match tag {
            b"cmap" => {
                cmap_entry_off = Some(entry);
                cmap_off = Some(offset);
            }
            b"head" => head_off = Some(offset),
            _ => {}
        }
    }

    let cmap_entry = cmap_entry_off?;
    let cmap = cmap_off?;
    let runs = parse_cmap_runs_without_pua(raw, cmap)?;
    if runs.is_empty() {
        return None;
    }

    let bmp_runs = split_bmp_runs(&runs);
    let has_non_bmp = runs.iter().any(|r| r.end > u32::from(u16::MAX));
    let fmt4 = build_cmap_format4(&bmp_runs)?;
    let fmt12 = if has_non_bmp {
        Some(build_cmap_format12(&runs)?)
    } else {
        None
    };

    let num_records = if fmt12.is_some() { 4_u16 } else { 2_u16 };
    let header_len = 4_usize.checked_add(usize::from(num_records).checked_mul(8)?)?;
    let fmt4_off = u32::try_from(header_len).ok()?;
    let fmt12_off = u32::try_from(header_len.checked_add(fmt4.len())?).ok()?;

    let mut new_cmap =
        Vec::with_capacity(header_len + fmt4.len() + fmt12.as_ref().map_or(0, Vec::len));
    new_cmap.extend_from_slice(&0_u16.to_be_bytes());
    new_cmap.extend_from_slice(&num_records.to_be_bytes());
    // Registros ordenados por (platformID, encodingID) según especificación OpenType.
    new_cmap.extend_from_slice(&0_u16.to_be_bytes());
    new_cmap.extend_from_slice(&3_u16.to_be_bytes());
    new_cmap.extend_from_slice(&fmt4_off.to_be_bytes());
    if fmt12.is_some() {
        new_cmap.extend_from_slice(&0_u16.to_be_bytes());
        new_cmap.extend_from_slice(&4_u16.to_be_bytes());
        new_cmap.extend_from_slice(&fmt12_off.to_be_bytes());
    }
    new_cmap.extend_from_slice(&3_u16.to_be_bytes());
    new_cmap.extend_from_slice(&1_u16.to_be_bytes());
    new_cmap.extend_from_slice(&fmt4_off.to_be_bytes());
    if fmt12.is_some() {
        new_cmap.extend_from_slice(&3_u16.to_be_bytes());
        new_cmap.extend_from_slice(&10_u16.to_be_bytes());
        new_cmap.extend_from_slice(&fmt12_off.to_be_bytes());
    }
    new_cmap.extend_from_slice(&fmt4);
    if let Some(sub12) = fmt12 {
        new_cmap.extend_from_slice(&sub12);
    }

    let unpadded_len = u32::try_from(new_cmap.len()).ok()?;
    let new_cmap_sum = table_checksum(&new_cmap);
    while !new_cmap.len().is_multiple_of(4) {
        new_cmap.push(0);
    }

    let mut out = Vec::with_capacity(raw.len() + new_cmap.len() + 4);
    out.extend_from_slice(raw);
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
    let new_offset = u32::try_from(out.len()).ok()?;
    out.extend_from_slice(&new_cmap);

    out.get_mut(cmap_entry + 4..cmap_entry + 8)?
        .copy_from_slice(&new_cmap_sum.to_be_bytes());
    out.get_mut(cmap_entry + 8..cmap_entry + 12)?
        .copy_from_slice(&new_offset.to_be_bytes());
    out.get_mut(cmap_entry + 12..cmap_entry + 16)?
        .copy_from_slice(&unpadded_len.to_be_bytes());

    if let Some(head) = head_off {
        out.get_mut(head + 8..head + 12)?.fill(0);
        let adj = 0xB1B0_AFBA_u32.wrapping_sub(table_checksum(&out));
        out.get_mut(head + 8..head + 12)?
            .copy_from_slice(&adj.to_be_bytes());
    }

    Some(out)
}

fn push_run_excluding_pua(runs: &mut Vec<CmapRun>, start: u32, end: u32, start_gid: u32) {
    if start > end || start_gid == 0 {
        return;
    }
    // Antes de PUA
    if start < PUA_START {
        let before_end = end.min(PUA_START - 1);
        push_or_merge_run(runs, start, before_end, start_gid);
    }
    // Después de PUA
    if end > PUA_END {
        let after_start = start.max(PUA_END + 1);
        let gid_off = after_start - start;
        push_or_merge_run(runs, after_start, end, start_gid.wrapping_add(gid_off));
    }
}

fn push_or_merge_run(runs: &mut Vec<CmapRun>, start: u32, end: u32, start_gid: u32) {
    if start > end || start_gid == 0 {
        return;
    }
    if let Some(prev) = runs.last_mut() {
        let expected_next_gid = prev.start_gid.wrapping_add(prev.end - prev.start + 1);
        if start == prev.end.saturating_add(1) && start_gid == expected_next_gid {
            prev.end = end;
            return;
        }
    }
    runs.push(CmapRun {
        start,
        end,
        start_gid,
    });
}

fn parse_cmap_runs_without_pua(data: &[u8], cmap_off: usize) -> Option<Vec<CmapRun>> {
    let num_sub = usize::from(read_u16_be(data, cmap_off.checked_add(2)?)?);
    let mut fmt12_off = None;
    let mut fmt4_off = None;
    for i in 0..num_sub {
        let rec = cmap_off.checked_add(4)?.checked_add(i.checked_mul(8)?)?;
        let plat = read_u16_be(data, rec)?;
        let enc = read_u16_be(data, rec.checked_add(2)?)?;
        let rel = usize::try_from(read_u32_be(data, rec.checked_add(4)?)?).ok()?;
        let sub = cmap_off.checked_add(rel)?;
        let fmt = read_u16_be(data, sub)?;
        if fmt == 12 && ((plat == 3 && enc == 10) || (plat == 0 && enc == 4)) {
            fmt12_off = Some(sub);
        } else if fmt == 4 && ((plat == 3 && enc == 1) || (plat == 0 && enc == 3)) {
            fmt4_off = Some(sub);
        }
    }

    let mut runs = Vec::new();
    if let Some(sub) = fmt12_off {
        let num_groups = usize::try_from(read_u32_be(data, sub.checked_add(12)?)?).ok()?;
        for i in 0..num_groups {
            let g_off = sub.checked_add(16)?.checked_add(i.checked_mul(12)?)?;
            let start = read_u32_be(data, g_off)?;
            let end = read_u32_be(data, g_off.checked_add(4)?)?;
            let start_gid = read_u32_be(data, g_off.checked_add(8)?)?;
            push_run_excluding_pua(&mut runs, start, end, start_gid);
        }
    } else {
        let sub = fmt4_off?;
        let seg_count = usize::from(read_u16_be(data, sub.checked_add(6)?)?) / 2;
        let end_base = sub.checked_add(14)?;
        let start_base = end_base
            .checked_add(seg_count.checked_mul(2)?)?
            .checked_add(2)?;
        let delta_base = start_base.checked_add(seg_count.checked_mul(2)?)?;
        let range_base = delta_base.checked_add(seg_count.checked_mul(2)?)?;
        for i in 0..seg_count {
            let off = i.checked_mul(2)?;
            let start = read_u16_be(data, start_base.checked_add(off)?)?;
            let end = read_u16_be(data, end_base.checked_add(off)?)?;
            let delta = read_i16_be(data, delta_base.checked_add(off)?)?;
            let range_off = read_u16_be(data, range_base.checked_add(off)?)?;
            if start == 0xFFFF && end == 0xFFFF {
                break;
            }
            for cp in start..=end {
                let gid = if range_off == 0 {
                    cp.wrapping_add(delta as u16)
                } else {
                    let pos = range_base
                        .checked_add(off)?
                        .checked_add(usize::from(range_off))?
                        .checked_add(usize::from(cp - start).checked_mul(2)?)?;
                    let raw_gid = read_u16_be(data, pos)?;
                    if raw_gid == 0 {
                        0
                    } else {
                        raw_gid.wrapping_add(delta as u16)
                    }
                };
                if gid != 0 {
                    push_run_excluding_pua(&mut runs, u32::from(cp), u32::from(cp), u32::from(gid));
                }
            }
        }
    }

    runs.sort_by_key(|r| r.start);
    Some(runs)
}

fn split_bmp_runs(runs: &[CmapRun]) -> Vec<CmapRun> {
    let max_bmp = u32::from(u16::MAX) - 1;
    let mut bmp = Vec::with_capacity(runs.len());
    for run in runs {
        if run.start > max_bmp {
            break;
        }
        let end = run.end.min(max_bmp);
        bmp.push(CmapRun {
            start: run.start,
            end,
            start_gid: run.start_gid,
        });
    }
    bmp
}

fn build_cmap_format4(bmp_runs: &[CmapRun]) -> Option<Vec<u8>> {
    let seg_count = bmp_runs.len().checked_add(1)?;
    let seg_count_x2 = u16::try_from(seg_count.checked_mul(2)?).ok()?;
    let entry_selector = u16::try_from(seg_count.ilog2()).ok()?;
    let search_range = (1_u16.checked_shl(u32::from(entry_selector))?).checked_mul(2)?;
    let range_shift = seg_count_x2.checked_sub(search_range)?;
    let length = u16::try_from(16_usize.checked_add(seg_count.checked_mul(8)?)?).ok()?;

    let mut out = Vec::with_capacity(usize::from(length));
    out.extend_from_slice(&4_u16.to_be_bytes());
    out.extend_from_slice(&length.to_be_bytes());
    out.extend_from_slice(&0_u16.to_be_bytes());
    out.extend_from_slice(&seg_count_x2.to_be_bytes());
    out.extend_from_slice(&search_range.to_be_bytes());
    out.extend_from_slice(&entry_selector.to_be_bytes());
    out.extend_from_slice(&range_shift.to_be_bytes());

    for run in bmp_runs {
        out.extend_from_slice(&u16::try_from(run.end).ok()?.to_be_bytes());
    }
    out.extend_from_slice(&0xFFFF_u16.to_be_bytes());
    out.extend_from_slice(&0_u16.to_be_bytes()); // reservedPad

    for run in bmp_runs {
        out.extend_from_slice(&u16::try_from(run.start).ok()?.to_be_bytes());
    }
    out.extend_from_slice(&0xFFFF_u16.to_be_bytes());

    for run in bmp_runs {
        let start = u16::try_from(run.start).ok()?;
        let start_gid = u16::try_from(run.start_gid).ok()?;
        let delta = start_gid.wrapping_sub(start) as i16;
        out.extend_from_slice(&delta.to_be_bytes());
    }
    out.extend_from_slice(&1_i16.to_be_bytes());

    for _ in 0..seg_count {
        out.extend_from_slice(&0_u16.to_be_bytes());
    }

    Some(out)
}

fn build_cmap_format12(runs: &[CmapRun]) -> Option<Vec<u8>> {
    let num_groups = u32::try_from(runs.len()).ok()?;
    let length = u32::try_from(16_usize.checked_add(runs.len().checked_mul(12)?)?).ok()?;
    let mut out = Vec::with_capacity(usize::try_from(length).ok()?);
    out.extend_from_slice(&12_u16.to_be_bytes());
    out.extend_from_slice(&0_u16.to_be_bytes());
    out.extend_from_slice(&length.to_be_bytes());
    out.extend_from_slice(&0_u32.to_be_bytes());
    out.extend_from_slice(&num_groups.to_be_bytes());
    for run in runs {
        out.extend_from_slice(&run.start.to_be_bytes());
        out.extend_from_slice(&run.end.to_be_bytes());
        out.extend_from_slice(&run.start_gid.to_be_bytes());
    }
    Some(out)
}

/// Lee un archivo de fuente una sola vez por proceso y devuelve su slice estático;
/// un fallo solo significa «usa la de egui».
fn read(dir: &Path, file: &str) -> Option<&'static [u8]> {
    let path = dir.join(file);
    let cache = WIN_FONT_CACHE.get_or_init(|| Mutex::new(FxHashMap::default()));
    if let Ok(guard) = cache.lock()
        && let Some(&cached) = guard.get(&path)
    {
        return cached;
    }
    let loaded = std::fs::read(&path)
        .ok()
        .map(|bytes| -> &'static [u8] { Box::leak(bytes.into_boxed_slice()) });
    if let Ok(mut guard) = cache.lock() {
        guard.insert(path, loaded);
    }
    loaded
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "pruebas unitarias")]
mod tests {
    use super::*;

    fn cmap_lookup_fmt4(data: &[u8], cp: u16) -> u16 {
        let num_tables = usize::from(read_u16_be(data, 4).expect("numTables"));
        let mut cmap_off = None;
        for i in 0..num_tables {
            let entry = 12 + i * 16;
            if data.get(entry..entry + 4) == Some(b"cmap") {
                cmap_off = Some(read_u32_be(data, entry + 8).expect("cmap off") as usize);
                break;
            }
        }
        let cmap = cmap_off.expect("cmap table");
        let num_sub = usize::from(read_u16_be(data, cmap + 2).expect("numSub"));
        let mut sub_off = None;
        for i in 0..num_sub {
            let rec = cmap + 4 + i * 8;
            let plat = read_u16_be(data, rec).expect("plat");
            let enc = read_u16_be(data, rec + 2).expect("enc");
            let sub = cmap + read_u32_be(data, rec + 4).expect("rel") as usize;
            if read_u16_be(data, sub) == Some(4) && plat == 3 && enc == 1 {
                sub_off = Some(sub);
                break;
            }
        }
        let sub = sub_off.expect("fmt4 (3,1)");
        let seg_count = usize::from(read_u16_be(data, sub + 6).expect("segCountX2")) / 2;
        let end_base = sub + 14;
        let start_base = end_base + seg_count * 2 + 2;
        let delta_base = start_base + seg_count * 2;
        for i in 0..seg_count {
            let off = i * 2;
            let start = read_u16_be(data, start_base + off).expect("start");
            let end = read_u16_be(data, end_base + off).expect("end");
            if cp >= start && cp <= end {
                let delta = read_i16_be(data, delta_base + off).expect("delta");
                return cp.wrapping_add(delta as u16);
            }
        }
        0
    }

    #[test]
    fn stripped_inter_has_no_pua_collisions_and_keeps_spanish_glyphs() {
        let icons = [
            woffices_ui::icons::HOUSE,
            woffices_ui::icons::CLOCK,
            woffices_ui::icons::STAR,
            woffices_ui::icons::BOOK_OPEN,
            woffices_ui::icons::FOLDER,
            woffices_ui::icons::FOLDER_PLUS,
            woffices_ui::icons::GEAR,
            woffices_ui::icons::ARROW_LEFT,
            woffices_ui::icons::ARROW_RIGHT,
            woffices_ui::icons::ARROW_COUNTER_CLOCKWISE,
            woffices_ui::icons::ARROW_CLOCKWISE,
            woffices_ui::icons::CARET_RIGHT,
            woffices_ui::icons::WARNING,
            woffices_ui::icons::CHECK,
            woffices_ui::icons::SUN,
            woffices_ui::icons::MOON,
            woffices_ui::icons::MAGNIFYING_GLASS,
            woffices_ui::icons::X,
            woffices_ui::icons::PLUS,
            woffices_ui::icons::MINUS,
            woffices_ui::icons::LIST,
            woffices_ui::icons::FILE_TEXT,
            woffices_ui::icons::SQUARES_FOUR,
        ];
        for (name, raw) in [
            ("Regular", INTER_REGULAR),
            ("SemiBold", INTER_SEMIBOLD),
            ("Bold", INTER_BOLD),
        ] {
            let stripped = strip_pua_from_ttf(raw).expect("stripped inter");
            for cp in PUA_START..=PUA_END {
                assert_eq!(
                    cmap_lookup_fmt4(&stripped, cp as u16),
                    0,
                    "Inter {name} conservó PUA U+{cp:04X}"
                );
            }
            for icon in icons {
                let ch = icon.chars().next().expect("icon char");
                assert_eq!(
                    cmap_lookup_fmt4(&stripped, ch as u16),
                    0,
                    "Inter {name} colisiona con icono U+{:04X}",
                    ch as u32
                );
            }
            for ch in "AaZz09áéíóúüñÁÉÍÓÚÜÑ¿¡«»–—…€·→←".chars() {
                assert_ne!(
                    cmap_lookup_fmt4(&stripped, ch as u16),
                    0,
                    "Inter {name} perdió el glifo {ch:?}"
                );
            }
        }
    }

    #[test]
    fn modern_preset_unifies_display_and_ui_weights_in_inter_with_phosphor() {
        let mut fonts = load_for(crate::config::UiFont::Modern).expect("modern fonts");
        woffices_ui::icons::install(&mut fonts);

        let prop = fonts
            .families
            .get(&FontFamily::Proportional)
            .expect("proportional");
        assert_eq!(prop.first().map(String::as_str), Some("ui-modern-sans"));
        assert!(prop.iter().any(|k| k == "phosphor"));

        for (family, expected_head) in [
            (SERIF_FAMILY, "ui-modern-semibold"),
            (DISPLAY_BOLD_FAMILY, "ui-modern-bold"),
            (UI_SEMIBOLD_FAMILY, "ui-modern-semibold"),
            (UI_BOLD_FAMILY, "ui-modern-bold"),
        ] {
            let chain = fonts
                .families
                .get(&FontFamily::Name(family.into()))
                .expect("named family");
            assert_eq!(chain.first().map(String::as_str), Some(expected_head));
            assert!(
                chain.iter().any(|k| k == "phosphor"),
                "{family} sin phosphor"
            );
        }
    }

    #[test]
    fn modern_preset_skips_unused_windows_weight_fonts() {
        let fonts = load_for(crate::config::UiFont::Modern).expect("modern fonts");
        for unused in [
            "woffices-sans-semibold",
            "woffices-sans-bold",
            "woffices-serif",
            "woffices-serif-bold",
        ] {
            assert!(
                !fonts.font_data.contains_key(unused),
                "Moderna cargó fuente de Windows sin usar: {unused}"
            );
        }
        // Segunda llamada reutiliza los mismos slices estáticos cacheados (sin releer ni re-limpiar PUA).
        let fonts_again = load_for(crate::config::UiFont::Modern).expect("modern fonts cached");
        let a = fonts.font_data.get("ui-modern-sans").expect("a");
        let b = fonts_again.font_data.get("ui-modern-sans").expect("b");
        assert_eq!(a.font.as_ptr(), b.font.as_ptr());
    }

    #[test]
    fn editorial_preset_registers_real_bold_weights_for_serif_and_sans() {
        let mut fonts = load_for(crate::config::UiFont::Editorial).expect("editorial fonts");
        woffices_ui::icons::install(&mut fonts);

        assert_eq!(
            fonts
                .families
                .get(&FontFamily::Name(SERIF_FAMILY.into()))
                .and_then(|c| c.first())
                .map(String::as_str),
            Some("ui-editorial-serif")
        );
        assert_eq!(
            fonts
                .families
                .get(&FontFamily::Name(DISPLAY_BOLD_FAMILY.into()))
                .and_then(|c| c.first())
                .map(String::as_str),
            Some("ui-editorial-serif-bold")
        );
        for family in [UI_SEMIBOLD_FAMILY, UI_BOLD_FAMILY] {
            let chain = fonts
                .families
                .get(&FontFamily::Name(family.into()))
                .expect("ui weight family");
            assert_eq!(
                chain.first().map(String::as_str),
                Some("ui-editorial-sans-bold")
            );
            assert!(
                chain.iter().any(|k| k == "phosphor"),
                "{family} sin phosphor"
            );
        }
    }

    #[test]
    fn system_preset_registers_weight_families_when_windows_fonts_exist() {
        let Some(mut fonts) = load_for(crate::config::UiFont::System) else {
            return;
        };
        woffices_ui::icons::install(&mut fonts);
        let has_ui_sb = fonts
            .families
            .get(&FontFamily::Name(UI_SEMIBOLD_FAMILY.into()));
        if let Some(chain) = has_ui_sb {
            assert!(chain.iter().any(|k| k == "phosphor"));
        }
    }

    #[test]
    fn egui_parses_extracted_keylab_mk3_fonts_when_present() {
        let path = Path::new(
            r"C:\Users\User\Documents\Image-Line\FL Studio\Settings\Hardware\Arturia KeyLab mk3\KeyLab_mk3__1_0__2024_08_27__FL_Studio__DAW_User_Guide.pdf",
        );
        if !path.exists() {
            return;
        }
        let extracted = woffices_pdf_edit::extract_page_fonts(path, 0).unwrap_or_default();
        if extracted.is_empty() {
            return;
        }
        let extras: Vec<(String, Vec<u8>)> = extracted
            .iter()
            .enumerate()
            .map(|(idx, f)| (format!("pdf-live-test-{idx}"), f.ttf_bytes.clone()))
            .collect();
        let mut defs = load_for_with_live_pdf_fonts(crate::config::UiFont::Modern, &extras);
        woffices_ui::icons::install(&mut defs);
        let ctx = eframe::egui::Context::default();
        woffices_ui::Theme::install_fonts(&ctx, defs);
        let _ = ctx.run(eframe::egui::RawInput::default(), |ctx| {
            eframe::egui::CentralPanel::default().show(ctx, |ui| {
                for (key, _) in &extras {
                    ui.label(eframe::egui::RichText::new("Loop / Play").font(
                        eframe::egui::FontId::new(12.0, FontFamily::Name(key.clone().into())),
                    ));
                }
            });
        });
    }
}
