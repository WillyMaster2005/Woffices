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
    if crate::i18n::is_english() {
        format!("Cannot open more tabs: maximum is {max}. Close one to open another document.")
    } else {
        format!(
            "No caben más pestañas: el máximo es {max}. Cierra alguna para abrir otro documento."
        )
    }
}

/// Error al iniciar una importación en segundo plano.
pub fn import_start_failed(error: impl std::fmt::Display) -> String {
    if crate::i18n::is_english() {
        format!("Could not start import: {error}")
    } else {
        format!("No se pudo iniciar la importación: {error}")
    }
}

/// Error al iniciar una reconciliación en segundo plano.
pub fn reconcile_start_failed(error: impl std::fmt::Display) -> String {
    if crate::i18n::is_english() {
        format!("Could not start reconciliation: {error}")
    } else {
        format!("No se pudo iniciar la reconciliación: {error}")
    }
}

/// Resumen de una importación para la barra de estado.
pub fn import_summary(added: usize, updated: usize, duplicates: usize, unchanged: usize) -> String {
    let en = crate::i18n::is_english();
    let mut parts = Vec::new();
    if added > 0 {
        parts.push(if en {
            format!("{added} added")
        } else {
            format!("{added} nuevos")
        });
    }
    if updated > 0 {
        parts.push(if en {
            format!("{updated} updated")
        } else {
            format!("{updated} actualizados")
        });
    }
    if duplicates > 0 {
        parts.push(if en {
            format!("{duplicates} duplicates")
        } else {
            format!("{duplicates} duplicados")
        });
    }
    if unchanged > 0 {
        parts.push(if en {
            format!("{unchanged} unchanged")
        } else {
            format!("{unchanged} sin cambios")
        });
    }
    if parts.is_empty() {
        crate::i18n::tr(IMPORT_NO_PDFS, "No PDFs found in the folder.").to_owned()
    } else if en {
        format!("Import complete: {}.", parts.join(", "))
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
    let en = crate::i18n::is_english();
    let mut parts = Vec::new();
    if added > 0 {
        parts.push(if en {
            format!("{added} added")
        } else {
            format!("{added} nuevos")
        });
    }
    if updated > 0 {
        parts.push(if en {
            format!("{updated} updated")
        } else {
            format!("{updated} actualizados")
        });
    }
    if moved > 0 {
        parts.push(if en {
            format!("{moved} relinked")
        } else {
            format!("{moved} reenlazados")
        });
    }
    if missing > 0 {
        parts.push(if en {
            format!("{missing} missing")
        } else {
            format!("{missing} faltantes")
        });
    }
    if stale > 0 {
        parts.push(if en {
            format!("{stale} stale")
        } else {
            format!("{stale} obsoletos")
        });
    }
    if parts.is_empty() {
        crate::i18n::tr(RECONCILE_NO_CHANGES, "Reconciliation complete: no changes.").to_owned()
    } else if en {
        format!("Reconciliation complete: {}.", parts.join(", "))
    } else {
        format!("Reconciliación completada: {}.", parts.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Locale, set_locale};

    #[test]
    fn summaries_follow_active_locale() {
        set_locale(Locale::Es);
        assert_eq!(
            import_summary(2, 1, 0, 3),
            "Importación completada: 2 nuevos, 1 actualizados, 3 sin cambios."
        );
        assert_eq!(reconcile_summary(0, 0, 0, 0, 0), RECONCILE_NO_CHANGES);

        set_locale(Locale::En);
        assert_eq!(
            import_summary(2, 1, 0, 3),
            "Import complete: 2 added, 1 updated, 3 unchanged."
        );
        assert_eq!(
            reconcile_summary(0, 0, 0, 0, 0),
            "Reconciliation complete: no changes."
        );
        set_locale(Locale::Es);
    }
}
