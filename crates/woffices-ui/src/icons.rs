//! Iconos de la interfaz: juego Phosphor en peso Regular (trazo lineal).
//!
//! Los glifos son caracteres de una fuente, así que heredan color, tamaño y
//! DPI del texto que los rodea. [`install`] añade esa fuente a las
//! definiciones tipográficas; el anfitrión lo hace antes de
//! `Theme::install_fonts`. Sin la fuente, las vistas muestran cuadros vacíos.

pub use egui_phosphor::regular::{
    ARROW_DOWN, ARROW_LEFT, ARROW_RIGHT, ARROW_SQUARE_OUT, ARROW_UP, ARROWS_CLOCKWISE,
    ARROWS_HORIZONTAL, BOOK_OPEN, BOOKMARK_SIMPLE, CARET_DOUBLE_LEFT, CARET_DOUBLE_RIGHT,
    CARET_DOWN, CARET_LEFT, CARET_RIGHT, CHECK, CIRCLE_HALF, CLIPBOARD, CLOCK, COMPASS,
    CORNERS_OUT, ERASER, FILE_PDF, FILE_TEXT, FOLDER, FOLDER_OPEN, FOLDER_PLUS, GEAR, HOUSE, IMAGE,
    INFO, KEYBOARD, LIST, MAGNIFYING_GLASS, MINUS, MOON, PAUSE, PENCIL_SIMPLE, PLAY, PLUS,
    SIDEBAR_SIMPLE, SQUARES_FOUR, STAR, SUN, SWATCHES, TAG, WARNING, X, X_CIRCLE,
};

/// Añade la fuente de iconos a las definiciones del anfitrión.
pub fn install(fonts: &mut egui::FontDefinitions) {
    egui_phosphor::add_to_fonts(fonts, egui_phosphor::Variant::Regular);
}
