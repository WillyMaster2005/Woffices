/// Tema de la hoja del lector. Es independiente del tema de la interfaz:
/// se puede leer en sepia con la aplicación en oscuro.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReaderTheme {
    Light,
    DarkSoft,
    DarkInverted,
    Sepia,
}

/// Familia de acento de la interfaz. Solo hay un acento activo a la vez para
/// no competir con las portadas de los documentos.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum AccentPreset {
    /// Tinta monocroma editorial (predeterminado), sin competencia cromática con las portadas.
    #[default]
    Ink,
    /// Cobalto equilibrado.
    Cobalt,
    /// Verde bosque/salvia profundo, sereno y orgánico.
    Sage,
    /// Ámbar/ocre de encuadernación.
    Amber,
}

impl AccentPreset {
    /// Todos los presets en el orden en que se ofrecen al usuario.
    pub const ALL: [Self; 4] = [Self::Ink, Self::Cobalt, Self::Sage, Self::Amber];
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
