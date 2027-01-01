//! Utilidades puras de presentación para limpiar títulos y autores visibles.
//!
//! No mutan el catálogo almacenado: solo ocultan extensiones `.pdf` y valores
//! genéricos generados por herramientas de exportación al renderizar la UI.

/// Autores genéricos que aportan ruido en lugar de autoría real.
const GENERIC_AUTHORS: &[&str] = &[
    "user",
    "admin",
    "administrator",
    "author",
    "unknown",
    "unknown author",
    "sin autor",
    "windows user",
    "usuario",
    "microsoft",
    "microsoft word",
    "libreoffice",
    "none",
    "n/a",
];

/// Devuelve el título listo para mostrar, recortando espacios y el sufijo
/// `.pdf` / `.PDF` cuando el nombre resultante no queda vacío.
#[must_use]
pub fn clean_display_title(raw: &str) -> &str {
    let trimmed = raw.trim();
    let Some(prefix) = trimmed.len().checked_sub(4) else {
        return trimmed;
    };
    if trimmed.is_char_boundary(prefix) && trimmed[prefix..].eq_ignore_ascii_case(".pdf") {
        let stem = trimmed[..prefix].trim();
        if !stem.is_empty() {
            return stem;
        }
    }
    trimmed
}

/// Filtra autores vacíos o genéricos (`User`, `Admin`, `Author`, etc.) para
/// mostrar un respaldo uniforme en la interfaz.
#[must_use]
pub fn clean_display_author(raw: Option<&str>) -> Option<&str> {
    let author = raw?.trim();
    if author.is_empty() {
        return None;
    }
    if GENERIC_AUTHORS
        .iter()
        .any(|noise| author.eq_ignore_ascii_case(noise))
    {
        return None;
    }
    Some(author)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_display_title_strips_pdf_extension_only_when_stem_exists() {
        assert_eq!(clean_display_title("CLASE 6.pdf"), "CLASE 6");
        assert_eq!(clean_display_title("  Manual.PDF  "), "Manual");
        assert_eq!(clean_display_title(".pdf"), ".pdf");
        assert_eq!(clean_display_title("   .PDF "), ".PDF");
        assert_eq!(
            clean_display_title("Don Quijote de la mancha"),
            "Don Quijote de la mancha"
        );
        assert_eq!(clean_display_title("archivo.pdf.bak"), "archivo.pdf.bak");
    }

    #[test]
    fn clean_display_author_hides_empty_and_generic_values() {
        assert_eq!(clean_display_author(None), None);
        assert_eq!(clean_display_author(Some("")), None);
        assert_eq!(clean_display_author(Some("   ")), None);
        assert_eq!(clean_display_author(Some("User")), None);
        assert_eq!(clean_display_author(Some("ADMIN")), None);
        assert_eq!(clean_display_author(Some("Author")), None);
        assert_eq!(clean_display_author(Some("Windows User")), None);
        assert_eq!(clean_display_author(Some("USUARIO")), None);
        assert_eq!(clean_display_author(Some("Sin autor")), None);
        assert_eq!(
            clean_display_author(Some("  Miguel de Cervantes  ")),
            Some("Miguel de Cervantes")
        );
    }
}
