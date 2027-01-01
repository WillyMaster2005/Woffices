//! Iconos de la interfaz: juego Phosphor en peso Regular (trazo lineal).
//!
//! Los glifos son caracteres de una fuente, así que heredan color, tamaño y
//! DPI del texto que los rodea. [`install`] añade esa fuente a las
//! definiciones tipográficas; el anfitrión lo hace antes de
//! `Theme::install_fonts`. Sin la fuente, las vistas muestran cuadros vacíos.

pub use egui_phosphor::regular::{
    ARROW_CLOCKWISE, ARROW_COUNTER_CLOCKWISE, ARROW_DOWN, ARROW_LEFT, ARROW_RIGHT,
    ARROW_SQUARE_OUT, ARROW_UP, ARROWS_CLOCKWISE, ARROWS_HORIZONTAL, ARROWS_LEFT_RIGHT,
    ARROWS_OUT_LINE_VERTICAL, BOOK, BOOK_OPEN, BOOKMARK_SIMPLE, BROOM, CARET_DOUBLE_LEFT,
    CARET_DOUBLE_RIGHT, CARET_DOWN, CARET_LEFT, CARET_RIGHT, CARET_UP, CHECK, CIRCLE_HALF,
    CLIPBOARD, CLIPBOARD_TEXT, CLOCK, COLUMNS, COMPASS, COPY, CORNERS_OUT, DOTS_THREE, ERASER, EYE,
    FILE_PDF, FILE_PLUS, FILE_TEXT, FLIP_HORIZONTAL, FLIP_VERTICAL, FLOPPY_DISK, FOLDER,
    FOLDER_OPEN, FOLDER_PLUS, GEAR, HIGHLIGHTER, HOUSE, IMAGE, INFO, KEYBOARD, LINK_SIMPLE, LIST,
    LIST_BULLETS, LIST_NUMBERS, MAGNIFYING_GLASS, MINUS, MOON, NOTE, NOTE_PENCIL, PAUSE,
    PENCIL_SIMPLE, PLAY, PLUS, PRESENTATION, PRINTER, PUSH_PIN, PUSH_PIN_SLASH, SCISSORS,
    SIDEBAR_SIMPLE, SQUARE, SQUARES_FOUR, STACK, STACK_PLUS, STAR, SUN, SWATCHES, TAG,
    TEXT_ALIGN_CENTER, TEXT_ALIGN_JUSTIFY, TEXT_ALIGN_LEFT, TEXT_ALIGN_RIGHT, TEXT_B, TEXT_INDENT,
    TEXT_ITALIC, TEXT_OUTDENT, TEXT_STRIKETHROUGH, TEXT_SUBSCRIPT, TEXT_SUPERSCRIPT, TEXT_T_SLASH,
    TEXT_UNDERLINE, TRASH, WARNING, X, X_CIRCLE,
};

/// Añade la fuente de iconos a las definiciones del anfitrión, incluidas las
/// familias tipográficas de peso (`display`, `display-bold`, `ui-semibold` y `ui-bold`).
pub fn install(fonts: &mut egui::FontDefinitions) {
    egui_phosphor::add_to_fonts(fonts, egui_phosphor::Variant::Regular);
    for family_name in [
        crate::theme::SERIF_FAMILY,
        crate::theme::DISPLAY_BOLD_FAMILY,
        crate::theme::UI_SEMIBOLD_FAMILY,
        crate::theme::UI_BOLD_FAMILY,
    ] {
        if let Some(keys) = fonts
            .families
            .get_mut(&egui::FontFamily::Name(family_name.into()))
            && !keys.iter().any(|k| k == "phosphor")
        {
            keys.insert(keys.len().min(1), "phosphor".to_owned());
        }
    }
}
