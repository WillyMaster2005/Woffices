//! Fuentes del sistema para acercar la tipografía al estudio de apariencia.
//!
//! El estudio pide Georgia para los títulos editoriales, Segoe UI para la
//! interfaz y una monoespaciada para rutas y metadatos. No se descarga ninguna
//! fuente: se leen del directorio de fuentes de Windows. Si falta alguna, la
//! app conserva la tipografía por defecto de egui en lugar de fallar.

use std::path::{Path, PathBuf};

use eframe::egui::{FontData, FontDefinitions, FontFamily};
use woffices_core::{PdfFontFamily, SystemFontHint};
use woffices_ui::theme::{
    SERIF_FAMILY, pdf_editor_font_family_name, system_editor_font_family_name,
};

/// Construye las definiciones tipográficas con la personalidad elegida (`Editorial` o `System`).
///
/// En modo `Editorial` antepone las fuentes OFL ya embebidas en el binario
/// (`Lora`, `Open Sans` y `JetBrains Mono`) conservando las del sistema como respaldo.
pub fn load_for(ui_font: crate::config::UiFont) -> Option<FontDefinitions> {
    let mut fonts = FontDefinitions::default();
    let mut loaded = false;
    let dir = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .map(|root| root.join("Fonts"));

    if let Some(dir) = dir.as_deref() {
        // Georgia: títulos editoriales (respaldo de Lora en modo Editorial).
        if let Some(serif) = read(dir, "georgia.ttf") {
            fonts
                .font_data
                .insert("woffices-serif".to_owned(), FontData::from_owned(serif));
            fonts.families.insert(
                FontFamily::Name(SERIF_FAMILY.into()),
                vec!["woffices-serif".to_owned()],
            );
            loaded = true;
        }

        // Segoe UI Variable en Windows 11; fallback a Segoe UI clásica en Windows 10.
        let sans = read(dir, "SegUIVar.ttf").or_else(|| read(dir, "segoeui.ttf"));
        if let Some(sans) = sans {
            fonts
                .font_data
                .insert("woffices-sans".to_owned(), FontData::from_owned(sans));
            prepend(&mut fonts, FontFamily::Proportional, "woffices-sans");
            loaded = true;
        }

        // Cascadia Mono primero (estudio-apariencia.md §5); Consolas como respaldo.
        let mono = read(dir, "CascadiaMono.ttf")
            .or_else(|| read(dir, "CascadiaCode.ttf"))
            .or_else(|| read(dir, "consola.ttf"));
        if let Some(mono) = mono {
            fonts
                .font_data
                .insert("woffices-mono".to_owned(), FontData::from_owned(mono));
            prepend(&mut fonts, FontFamily::Monospace, "woffices-mono");
            loaded = true;
        }
    }

    if ui_font == crate::config::UiFont::Editorial {
        if let Some(bytes) = woffices_core::embedded_font_bytes(PdfFontFamily::Lora, false, false) {
            fonts.font_data.insert(
                "ui-editorial-serif".to_owned(),
                FontData::from_static(bytes),
            );
            let mut chain = vec!["ui-editorial-serif".to_owned()];
            if let Some(existing) = fonts.families.get(&FontFamily::Name(SERIF_FAMILY.into())) {
                chain.extend(existing.iter().cloned());
            } else if let Some(prop) = fonts.families.get(&FontFamily::Proportional) {
                chain.extend(prop.iter().cloned());
            }
            fonts
                .families
                .insert(FontFamily::Name(SERIF_FAMILY.into()), chain);
            loaded = true;
        }
        if let Some(bytes) =
            woffices_core::embedded_font_bytes(PdfFontFamily::OpenSans, false, false)
        {
            fonts
                .font_data
                .insert("ui-editorial-sans".to_owned(), FontData::from_static(bytes));
            prepend(&mut fonts, FontFamily::Proportional, "ui-editorial-sans");
            loaded = true;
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
            .insert(key.to_owned(), FontData::from_owned(bytes));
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
            .insert(key.to_owned(), FontData::from_owned(bytes));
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

/// Pone una fuente al principio de la familia sin `unwrap`.
fn prepend(fonts: &mut FontDefinitions, family: FontFamily, name: &str) {
    if let Some(list) = fonts.families.get_mut(&family) {
        list.insert(0, name.to_owned());
    } else {
        fonts.families.insert(family, vec![name.to_owned()]);
    }
}

/// Lee un archivo de fuente; un fallo solo significa «usa la de egui».
fn read(dir: &Path, file: &str) -> Option<Vec<u8>> {
    std::fs::read(dir.join(file)).ok()
}
