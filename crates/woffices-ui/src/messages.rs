//! Diccionario de mensajes del sistema (estado, errores, avisos y diálogos).
//!
//! Los textos visibles viven aquí para revisarlos, evitar mojibake y preparar
//! su extracción a recursos es/en. Los mensajes con variables se construyen con
//! funciones; el resto son constantes.

/// Filtro de los diálogos para elegir un PDF.
pub const PDF_FILTER: &str = "Documento PDF (*.pdf)";
/// Título del diálogo para abrir un PDF en el lector.
pub const SELECT_PDF_TITLE: &str = "Seleccionar documento PDF";
/// Título del diálogo para abrir un PDF en una pestaña nueva.
pub const OPEN_TAB_TITLE: &str = "Abrir documento en una pestaña nueva";
/// Título del diálogo para importar una carpeta.
pub const IMPORT_FOLDER_TITLE: &str = "Importar carpeta con PDFs";
/// Título del diálogo para añadir una raíz a la biblioteca.
pub const ADD_LIBRARY_FOLDER_TITLE: &str = "Añadir carpeta a la biblioteca";
/// Aviso cuando el catálogo no está disponible.
pub const CATALOG_UNAVAILABLE: &str = "El catálogo no está disponible.";
/// Ficha de un documento cuyo archivo ya no está en su ruta.
pub const FILE_NOT_IN_PATH: &str = "El archivo ya no está en su ruta.";
/// Error al intentar mostrar un archivo que ya no está en la biblioteca.
pub const FILE_NOT_IN_LIBRARY: &str = "No se pudo mostrar el archivo: ya no está en la biblioteca.";
/// Estado: indexando carpetas.
pub const INDEXING_FOLDERS: &str = "Indexando carpetas…";
/// Estado: importando una carpeta.
pub const IMPORTING_FOLDER: &str = "Importando carpeta…";
/// Estado: reconciliando la biblioteca.
pub const RECONCILING_LIBRARY: &str = "Reconciliando biblioteca…";
/// Aviso al soltar archivos que no son PDF ni carpetas.
pub const DROP_NOT_PDF_OR_FOLDER: &str = "El archivo soltado no es un PDF (.pdf) ni una carpeta.";
/// Texto de la zona para soltar archivos.
pub const DROP_HINT: &str = "Suelta archivos o carpetas PDF aquí";
/// Aviso del onboarding si no hay ninguna carpeta seleccionada.
pub const ONBOARDING_NO_FOLDERS: &str = "Elige al menos una carpeta para indexar.";
/// Aviso si ya hay otra tarea en curso.
pub const TASK_IN_PROGRESS: &str = "Hay otra tarea en curso. Espera a que termine.";
/// Aviso breve tras copiar texto del lector.
pub const COPIED_TEXT: &str = "Texto copiado";
/// Resumen de importación cuando no se encontraron PDFs.
pub const IMPORT_NO_PDFS: &str = "No se encontraron PDFs en la carpeta.";
/// Resumen de reconciliación cuando no hubo cambios.
pub const RECONCILE_NO_CHANGES: &str = "Reconciliación completada: sin cambios.";

/// Mensaje cuando no caben más pestañas.
pub fn max_tabs_reached(max: usize) -> String {
    format!("No caben más pestañas: el máximo es {max}.")
}

/// Error al iniciar una importación en segundo plano.
pub fn import_start_failed(error: impl std::fmt::Display) -> String {
    format!("No se pudo iniciar la importación: {error}")
}

/// Error al iniciar una reconciliación en segundo plano.
pub fn reconcile_start_failed(error: impl std::fmt::Display) -> String {
    format!("No se pudo iniciar la reconciliación: {error}")
}

/// Resumen de una importación para la barra de estado.
pub fn import_summary(added: usize, updated: usize, duplicates: usize, unchanged: usize) -> String {
    let mut parts = Vec::new();
    if added > 0 {
        parts.push(format!("{added} nuevos"));
    }
    if updated > 0 {
        parts.push(format!("{updated} actualizados"));
    }
    if duplicates > 0 {
        parts.push(format!("{duplicates} duplicados"));
    }
    if unchanged > 0 {
        parts.push(format!("{unchanged} sin cambios"));
    }
    if parts.is_empty() {
        IMPORT_NO_PDFS.to_owned()
    } else {
        format!("Importación completada: {}.", parts.join(", "))
    }
}

/// Resumen de una reconciliación para la barra de estado.
pub fn reconcile_summary(
    added: usize,
    updated: usize,
    moved: usize,
    missing: usize,
    stale: usize,
) -> String {
    let mut parts = Vec::new();
    if added > 0 {
        parts.push(format!("{added} nuevos"));
    }
    if updated > 0 {
        parts.push(format!("{updated} actualizados"));
    }
    if moved > 0 {
        parts.push(format!("{moved} reenlazados"));
    }
    if missing > 0 {
        parts.push(format!("{missing} faltantes"));
    }
    if stale > 0 {
        parts.push(format!("{stale} obsoletos"));
    }
    if parts.is_empty() {
        RECONCILE_NO_CHANGES.to_owned()
    } else {
        format!("Reconciliación completada: {}.", parts.join(", "))
    }
}
