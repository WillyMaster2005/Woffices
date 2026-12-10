//! Fuentes del sistema para acercar la tipografía al estudio de apariencia.
//!
//! El estudio pide Georgia para los títulos editoriales, Segoe UI para la
//! interfaz y una monoespaciada para rutas y metadatos. No se descarga ninguna
//! fuente: se leen del directorio de fuentes de Windows. Si falta alguna, la
//! app conserva la tipografía por defecto de egui en lugar de fallar.

use std::path::{Path, PathBuf};

use eframe::egui::{FontData, FontDefinitions, FontFamily};
use woffices_ui::theme::SERIF_FAMILY;

/// Construye las definiciones tipográficas con las fuentes del sistema.
///
/// Devuelve `None` si no hay directorio de fuentes o no se pudo leer ninguna,
/// de modo que el llamante deje las fuentes por defecto de egui.
pub fn load() -> Option<FontDefinitions> {
    let dir = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .map(|root| root.join("Fonts"))?;

    let mut fonts = FontDefinitions::default();
    let mut loaded = false;

    // Georgia: títulos editoriales.
    if let Some(serif) = read(&dir, "georgia.ttf") {
        fonts
            .font_data
            .insert("woffices-serif".to_owned(), FontData::from_owned(serif));
        fonts.families.insert(
            FontFamily::Name(SERIF_FAMILY.into()),
            vec!["woffices-serif".to_owned()],
        );
        loaded = true;
    }

    // Segoe UI: texto y controles.
    if let Some(sans) = read(&dir, "segoeui.ttf") {
        fonts
            .font_data
            .insert("woffices-sans".to_owned(), FontData::from_owned(sans));
        prepend(&mut fonts, FontFamily::Proportional, "woffices-sans");
        loaded = true;
    }

    // Consolas si existe (Cascadia Mono no siempre está en Fuentes).
    let mono = read(&dir, "consola.ttf").or_else(|| read(&dir, "CascadiaMono.ttf"));
    if let Some(mono) = mono {
        fonts
            .font_data
            .insert("woffices-mono".to_owned(), FontData::from_owned(mono));
        prepend(&mut fonts, FontFamily::Monospace, "woffices-mono");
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
