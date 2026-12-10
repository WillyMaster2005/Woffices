//! Forma de texto de las rutas que se guardan y se muestran.

/// Quita el prefijo verbatim de Windows (`\\?\`) de una ruta ya canonizada.
///
/// `std::fs::canonicalize` devuelve en Windows una ruta verbatim
/// (`\\?\C:\...` o `\\?\UNC\servidor\recurso\...`). Ese prefijo no aporta nada
/// al usuario y no coincide con las rutas que se escriben a mano, así que se
/// quita al guardar. La ruta sigue siendo absoluta y sin `..` ni enlaces.
///
/// En otras plataformas el texto se devuelve sin cambios.
#[must_use]
pub fn strip_verbatim_prefix(text: &str) -> String {
    let Some(rest) = text.strip_prefix(r"\\?\") else {
        return text.to_owned();
    };
    match rest.strip_prefix(r"UNC\") {
        Some(share) => format!(r"\\{share}"),
        None => rest.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_normal_path_is_untouched() {
        assert_eq!(
            strip_verbatim_prefix(r"C:\docs\uno.pdf"),
            r"C:\docs\uno.pdf"
        );
        assert_eq!(
            strip_verbatim_prefix("/home/ana/uno.pdf"),
            "/home/ana/uno.pdf"
        );
        assert_eq!(
            strip_verbatim_prefix(r"\\servidor\recurso\uno.pdf"),
            r"\\servidor\recurso\uno.pdf"
        );
    }

    #[test]
    fn a_verbatim_drive_loses_the_prefix() {
        assert_eq!(
            strip_verbatim_prefix(r"\\?\C:\docs\uno.pdf"),
            r"C:\docs\uno.pdf"
        );
        assert_eq!(
            strip_verbatim_prefix(r"\\?\C:\xampp_lite_8_5\www\Woffices\sample.pdf"),
            r"C:\xampp_lite_8_5\www\Woffices\sample.pdf"
        );
    }

    #[test]
    fn a_verbatim_unc_path_keeps_its_double_separator() {
        assert_eq!(
            strip_verbatim_prefix(r"\\?\UNC\servidor\recurso\uno.pdf"),
            r"\\servidor\recurso\uno.pdf"
        );
    }
}
