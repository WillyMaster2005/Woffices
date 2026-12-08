use egui::Color32;
use woffices_core::ReaderTheme;

/// Tokens visuales de Woffices Docs.
///
/// Los nombres coinciden con el estudio de apariencia y con el prototipo.
/// Se conserva la separación entre acento de interfaz (`ACCENT`) y relleno de
/// acción primaria (`ACCENT_FILL`): blanco sobre `ACCENT` no cumple AA.
pub struct Theme;

impl Theme {
    pub const BG_CANVAS: Color32 = Color32::from_rgb(13, 14, 18);
    pub const BG_SURFACE: Color32 = Color32::from_rgb(22, 24, 30);
    pub const BG_CARD: Color32 = Color32::from_rgb(28, 31, 39);
    pub const BG_SUBTLE: Color32 = Color32::from_rgb(36, 40, 51);
    pub const BG_HOVER: Color32 = Color32::from_rgb(48, 54, 69);
    pub const BG_ACTIVE: Color32 = Color32::from_rgb(52, 59, 74);
    pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(42, 47, 60);
    pub const BORDER_CARD: Color32 = Color32::from_rgb(52, 58, 74);
    pub const BORDER_STRONG: Color32 = Color32::from_rgb(70, 80, 102);
    pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(243, 244, 246);
    pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(180, 186, 196);
    pub const TEXT_MUTED: Color32 = Color32::from_rgb(140, 147, 160);
    /// Foco, selección y enlaces. Nunca lleva texto blanco encima.
    pub const ACCENT: Color32 = Color32::from_rgb(59, 130, 246);
    /// Relleno de la acción primaria; blanco encima cumple AA (5,17:1).
    pub const ACCENT_FILL: Color32 = Color32::from_rgb(37, 99, 235);
    pub const ACCENT_FILL_HOVER: Color32 = Color32::from_rgb(29, 78, 216);
    /// Texto de acento sobre fondo oscuro.
    pub const ACCENT_TEXT: Color32 = Color32::from_rgb(96, 165, 250);
    pub const FOCUS: Color32 = Color32::from_rgb(147, 197, 253);
    // `from_rgba_unmultiplied` no es const en egui 0.29; el alfa 35/255
    // premultiplicado de #3b82f6 da (8, 18, 34).
    pub const ACCENT_SUBTLE: Color32 = Color32::from_rgba_premultiplied(8, 18, 34, 35);
    pub const BADGE_BG: Color32 = Color32::from_rgb(30, 34, 45);
    pub const SUCCESS: Color32 = Color32::from_rgb(52, 211, 153);
    pub const WARNING: Color32 = Color32::from_rgb(251, 191, 36);
    pub const DANGER: Color32 = Color32::from_rgb(248, 113, 113);

    pub fn apply(ctx: &egui::Context) {
        let mut visuals = egui::Visuals::dark();

        // No usamos `override_text_color`: egui lo aplicaría también a strong/weak
        // y dejaría sin efecto el color configurado para texto no interactivo.
        visuals.override_text_color = None;
        visuals.panel_fill = Self::BG_SURFACE;
        visuals.window_fill = Self::BG_SURFACE;
        visuals.faint_bg_color = Self::BG_CANVAS;
        visuals.extreme_bg_color = Self::BG_CARD;

        // Widgets no interactivos
        visuals.widgets.noninteractive.bg_fill = Self::BG_SURFACE;
        visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, Self::BORDER_SUBTLE);
        visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, Self::TEXT_SECONDARY);
        visuals.widgets.noninteractive.rounding = egui::Rounding::same(7.0_f32);

        // Widgets inactivos
        visuals.widgets.inactive.bg_fill = Self::BG_SUBTLE;
        visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, Self::BORDER_SUBTLE);
        visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, Self::TEXT_PRIMARY);
        visuals.widgets.inactive.rounding = egui::Rounding::same(7.0_f32);

        // Hover
        visuals.widgets.hovered.bg_fill = Self::BG_HOVER;
        visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, Self::BORDER_CARD);
        visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, Color32::WHITE);
        visuals.widgets.hovered.rounding = egui::Rounding::same(7.0_f32);

        // Pulsado / selección: relleno de acción, no el azul de foco.
        visuals.widgets.active.bg_fill = Self::ACCENT_FILL;
        visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, Self::ACCENT);
        visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, Color32::WHITE);
        visuals.widgets.active.rounding = egui::Rounding::same(7.0_f32);

        visuals.widgets.open.bg_fill = Self::BG_HOVER;
        visuals.widgets.open.rounding = egui::Rounding::same(7.0_f32);

        visuals.selection.bg_fill = Self::ACCENT_SUBTLE;
        visuals.selection.stroke = egui::Stroke::new(1.0_f32, Self::ACCENT);

        ctx.set_visuals(visuals);

        // Espaciado y ritmo vertical de 8 px.
        let mut style = (*ctx.style()).clone();
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 7.0);
        style.spacing.window_margin = egui::Margin::same(12.0);
        ctx.set_style(style);
    }
}

/// Etiqueta del tema de hoja. La presentación vive en la UI, no en el dominio.
#[must_use]
pub const fn reader_theme_label(theme: ReaderTheme) -> &'static str {
    match theme {
        ReaderTheme::Light => "Claro (original)",
        ReaderTheme::DarkSoft => "Oscuro suave",
        ReaderTheme::DarkInverted => "Oscuro invertido",
        ReaderTheme::Sepia => "Sepia cálido",
    }
}
