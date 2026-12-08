/// Tema de la hoja del lector. Es independiente del tema de la interfaz:
/// se puede leer en sepia con la aplicación en oscuro.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReaderTheme {
    Light,
    DarkSoft,
    DarkInverted,
    Sepia,
}

/// Calidad de una pasada de render.
///
/// `Fast` aparece primero mientras el usuario interactúa; `Sharp` la sustituye
/// cuando la interacción se detiene.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RenderQuality {
    Fast,
    Sharp,
}
