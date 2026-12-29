//! Tipos puros y validación de rangos para la impresión local de documentos.

use crate::CoreError;

/// Orientación de salida seleccionada para el trabajo de impresión.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PrintOrientation {
    /// Adapta cada página automáticamente según su proporción frente a la hoja.
    #[default]
    Auto,
    /// Fuerza orientación vertical (retrato).
    Portrait,
    /// Fuerza orientación horizontal (apaisado).
    Landscape,
}

/// Modo de escalado sobre el área imprimible de la hoja.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PrintScale {
    /// Ajusta la página manteniendo su proporción dentro del área imprimible.
    #[default]
    FitToPage,
    /// Imprime al 100 % del tamaño físico original (72 pt = 1 pulgada).
    ActualSize,
}

/// Selección de páginas en el diálogo de impresión.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PrintRangeMode {
    /// Imprime todas las páginas del documento.
    #[default]
    All,
    /// Imprime solo la página actual.
    Current,
    /// Imprime un rango escrito por el usuario (p. ej. `1-3, 5, 8-10`).
    Custom,
}

/// Modo de impresión a doble cara (si el controlador de la impresora lo admite).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PrintDuplex {
    /// Una sola cara (por defecto).
    #[default]
    Simplex,
    /// Doble cara, volteo por el borde largo (libro).
    LongEdge,
    /// Doble cara, volteo por el borde corto (bloc).
    ShortEdge,
}

/// Información resumida de una impresora disponible en el sistema.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrinterInfo {
    /// Nombre de la impresora tal como lo expone Windows.
    pub name: String,
    /// `true` si es la impresora predeterminada del usuario.
    pub is_default: bool,
}

/// Especificación completa de un trabajo de impresión local.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PrintJob {
    /// Nombre de la impresora de destino.
    pub printer_name: String,
    /// Índices de página (base 0) a imprimir, en orden.
    pub pages: Vec<usize>,
    /// Número de copias intercaladas (`>= 1`).
    pub copies: u16,
    /// Orientación de página deseada.
    pub orientation: PrintOrientation,
    /// Modo de escalado.
    pub scale: PrintScale,
    /// Modo de doble cara solicitado al controlador.
    pub duplex: PrintDuplex,
    /// Si es `true`, rasteriza cada página a 300 DPI como respaldo para controladores antiguos.
    pub as_image: bool,
    /// Título legible enviado a la cola de impresión.
    pub document_title: String,
}

/// Límite defensivo de páginas por trabajo de impresión para evitar bucles excesivos.
pub const MAX_PRINT_PAGES: usize = 5_000;

/// Analiza una cadena de rangos 1-based (p. ej. `"1-3, 5, 8-10"`) en índices base 0.
///
/// # Errors
/// Devuelve [`CoreError::InvalidPrintRange`] si la cadena está vacía, contiene
/// tokens inválidos, rangos invertidos (`5-2`) o páginas fuera de `1..=total_pages`.
pub fn parse_page_ranges(spec: &str, total_pages: usize) -> Result<Vec<usize>, CoreError> {
    if total_pages == 0 {
        return Err(CoreError::InvalidPrintRange(
            "el documento no tiene páginas".to_owned(),
        ));
    }
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidPrintRange(
            "indica al menos una página o rango (p. ej. 1-3, 5)".to_owned(),
        ));
    }
    let mut pages = Vec::new();
    for raw_part in trimmed.split([',', ';']) {
        let part = raw_part.trim();
        if part.is_empty() {
            return Err(CoreError::InvalidPrintRange(
                "hay un separador sin número de página".to_owned(),
            ));
        }
        if let Some((a, b)) = part.split_once('-') {
            if b.contains('-') {
                return Err(CoreError::InvalidPrintRange(format!(
                    "rango inválido: «{part}»"
                )));
            }
            let start = parse_one_based(a.trim(), total_pages)?;
            let end = parse_one_based(b.trim(), total_pages)?;
            if start > end {
                return Err(CoreError::InvalidPrintRange(format!(
                    "rango invertido: «{part}»"
                )));
            }
            for page_one in start..=end {
                if pages.len() >= MAX_PRINT_PAGES {
                    return Err(CoreError::InvalidPrintRange(format!(
                        "el rango excede el máximo de {MAX_PRINT_PAGES} páginas"
                    )));
                }
                let zero = page_one - 1;
                if !pages.contains(&zero) {
                    pages.push(zero);
                }
            }
        } else {
            let page_one = parse_one_based(part, total_pages)?;
            let zero = page_one - 1;
            if pages.len() >= MAX_PRINT_PAGES {
                return Err(CoreError::InvalidPrintRange(format!(
                    "el rango excede el máximo de {MAX_PRINT_PAGES} páginas"
                )));
            }
            if !pages.contains(&zero) {
                pages.push(zero);
            }
        }
    }
    if pages.is_empty() {
        return Err(CoreError::InvalidPrintRange(
            "no se encontraron páginas válidas".to_owned(),
        ));
    }
    Ok(pages)
}

fn parse_one_based(raw: &str, total_pages: usize) -> Result<usize, CoreError> {
    let value: usize = raw
        .parse()
        .map_err(|_| CoreError::InvalidPrintRange(format!("número inválido: «{raw}»")))?;
    if value == 0 || value > total_pages {
        return Err(CoreError::InvalidPrintRange(format!(
            "página {value} fuera de rango (1–{total_pages})"
        )));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::parse_page_ranges;

    #[test]
    fn parses_single_pages_ranges_and_deduplicates_in_order() {
        assert_eq!(
            parse_page_ranges("1, 3-5, 4, 8-9", 10).ok(),
            Some(vec![0, 2, 3, 4, 7, 8])
        );
    }

    #[test]
    fn rejects_empty_inverted_and_out_of_range_specs() {
        assert!(parse_page_ranges("", 5).is_err());
        assert!(parse_page_ranges("0", 5).is_err());
        assert!(parse_page_ranges("6", 5).is_err());
        assert!(parse_page_ranges("4-2", 5).is_err());
        assert!(parse_page_ranges("1-2-3", 5).is_err());
        assert!(parse_page_ranges("1,,2", 5).is_err());
        assert!(parse_page_ranges("abc", 5).is_err());
    }
}
