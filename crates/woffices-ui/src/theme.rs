use std::sync::atomic::{AtomicBool, Ordering};

use egui::{Color32, FontDefinitions, FontFamily, RichText};
use woffices_core::ReaderTheme;

/// Familia serif editorial que registra el anfitrión (Georgia en Windows).
pub const SERIF_FAMILY: &str = "serif";

/// `true` cuando el anfitrión instaló la familia serif. Sin ella, los títulos
/// usan la sans por defecto; pedir una familia no registrada hace paniquear a
/// epaint, así que la comprobación es obligatoria.
static SERIF_READY: AtomicBool = AtomicBool::new(false);
static LIGHT_MODE: AtomicBool = AtomicBool::new(false);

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
    /// Relleno de acciones destructivas; blanco encima cumple AA.
    pub const DANGER_FILL: Color32 = Color32::from_rgb(185, 28, 28);

    /// Instala las fuentes del sistema y anota si hay serif editorial.
    ///
    /// Las lee el anfitrión (`apps/woffices`): la UI no toca el disco.
    pub fn install_fonts(ctx: &egui::Context, fonts: FontDefinitions) {
        SERIF_READY.store(
            fonts
                .families
                .contains_key(&FontFamily::Name(SERIF_FAMILY.into())),
            Ordering::Relaxed,
        );
        ctx.set_fonts(fonts);
    }

    /// Título editorial: serif si está instalada, sans si no.
    ///
    /// El estudio de apariencia reserva la serif para los títulos de vista y
    /// las portadas; el cuerpo y los controles siguen en sans del sistema.
    #[must_use]
    pub fn display(text: impl Into<String>, size: f32) -> RichText {
        let text = RichText::new(text).size(size);
        if SERIF_READY.load(Ordering::Relaxed) {
            text.family(FontFamily::Name(SERIF_FAMILY.into()))
        } else {
            text
        }
    }

    pub fn set_light_mode(light: bool) {
        LIGHT_MODE.store(light, Ordering::Relaxed);
    }

    #[must_use]
    pub fn is_light_mode() -> bool {
        LIGHT_MODE.load(Ordering::Relaxed)
    }

    #[must_use]
    pub fn bg_canvas() -> Color32 {
        if Self::is_light_mode() {
            Color32::from_rgb(236, 238, 242)
        } else {
            Self::BG_CANVAS
        }
    }

    #[must_use]
    pub fn bg_surface() -> Color32 {
        if Self::is_light_mode() {
            Color32::from_rgb(245, 246, 248)
        } else {
            Self::BG_SURFACE
        }
    }

    #[must_use]
    pub fn bg_card() -> Color32 {
        if Self::is_light_mode() {
            Color32::WHITE
        } else {
            Self::BG_CARD
        }
    }

    #[must_use]
    pub fn bg_hover() -> Color32 {
        if Self::is_light_mode() {
            Color32::from_rgb(232, 235, 240)
        } else {
            Self::BG_HOVER
        }
    }

    #[must_use]
    pub fn border_card() -> Color32 {
        if Self::is_light_mode() {
            Color32::from_rgb(196, 202, 214)
        } else {
            Self::BORDER_CARD
        }
    }

    #[must_use]
    pub fn border_subtle() -> Color32 {
        if Self::is_light_mode() {
            Color32::from_rgb(220, 224, 232)
        } else {
            Self::BORDER_SUBTLE
        }
    }

    #[must_use]
    pub fn text_primary() -> Color32 {
        if Self::is_light_mode() {
            Color32::from_rgb(24, 26, 31)
        } else {
            Self::TEXT_PRIMARY
        }
    }

    #[must_use]
    pub fn text_secondary() -> Color32 {
        if Self::is_light_mode() {
            Color32::from_rgb(75, 85, 99)
        } else {
            Self::TEXT_SECONDARY
        }
    }

    pub fn apply(ctx: &egui::Context) {
        if Self::is_light_mode() {
            Self::apply_light(ctx);
            return;
        }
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

        // Escala tipográfica del estudio (body 13, caption 10, mono 10).
        use egui::{FontFamily::Monospace, FontFamily::Proportional, FontId, TextStyle};
        style.text_styles = [
            (TextStyle::Heading, FontId::new(21.0, Proportional)),
            (TextStyle::Body, FontId::new(13.0, Proportional)),
            (TextStyle::Button, FontId::new(12.5, Proportional)),
            (TextStyle::Small, FontId::new(10.5, Proportional)),
            (TextStyle::Monospace, FontId::new(10.5, Monospace)),
        ]
        .into();
        ctx.set_style(style);
    }

    fn apply_light(ctx: &egui::Context) {
        let mut visuals = egui::Visuals::light();
        visuals.override_text_color = None;
        visuals.panel_fill = Self::bg_surface();
        visuals.window_fill = Self::bg_card();
        visuals.faint_bg_color = Self::bg_canvas();
        visuals.extreme_bg_color = Self::bg_card();

        let border = Self::border_subtle();
        let text_primary = Self::text_primary();
        let text_secondary = Self::text_secondary();

        visuals.widgets.noninteractive.bg_fill = Self::bg_surface();
        visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, border);
        visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, text_secondary);
        visuals.widgets.noninteractive.rounding = egui::Rounding::same(6.0_f32);

        visuals.widgets.inactive.bg_fill = Self::bg_card();
        visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, border);
        visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, text_primary);
        visuals.widgets.inactive.rounding = egui::Rounding::same(6.0_f32);

        visuals.widgets.hovered.bg_fill = Color32::from_rgb(232, 235, 240);
        visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, Self::ACCENT);
        visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, text_primary);
        visuals.widgets.hovered.rounding = egui::Rounding::same(6.0_f32);

        visuals.widgets.active.bg_fill = Self::ACCENT_FILL;
        visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, Self::ACCENT_FILL_HOVER);
        visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, Color32::WHITE);
        visuals.widgets.active.rounding = egui::Rounding::same(6.0_f32);

        ctx.set_visuals(visuals);

        let mut style = (*ctx.style()).clone();
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(10.0, 6.0);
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

/// Contraste WCAG entre dos colores opacos, de 1.0 a 21.0.
///
/// Disponible en pruebas para que cualquier token nuevo se valide contra los
/// pares críticos del estudio de apariencia.
#[cfg(test)]
pub(crate) fn contrast_ratio(foreground: Color32, background: Color32) -> f32 {
    fn channel(value: u8) -> f32 {
        let value = f32::from(value) / 255.0;
        if value <= 0.040_45 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    }

    let luminance = |color: Color32| {
        0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
    };

    let a = luminance(foreground);
    let b = luminance(background);
    let (lighter, darker) = if a >= b { (a, b) } else { (b, a) };
    (lighter + 0.05) / (darker + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_contrast(foreground: Color32, background: Color32, minimum: f32, pair: &str) {
        let ratio = contrast_ratio(foreground, background);
        assert!(
            ratio >= minimum,
            "{pair}: {ratio:.2}:1 no alcanza {minimum:.1}:1"
        );
    }

    #[test]
    fn critical_pairs_meet_wcag_aa_or_aaa() {
        assert_contrast(
            Theme::TEXT_PRIMARY,
            Theme::BG_CANVAS,
            7.0,
            "primario/canvas",
        );
        assert_contrast(
            Theme::TEXT_SECONDARY,
            Theme::BG_CARD,
            7.0,
            "secundario/tarjeta",
        );
        assert_contrast(
            Theme::TEXT_MUTED,
            Theme::BG_SURFACE,
            4.5,
            "muted/superficie",
        );
        assert_contrast(Theme::ACCENT, Theme::BG_CANVAS, 4.5, "acento/canvas");
        assert_contrast(
            Theme::ACCENT_TEXT,
            Theme::BG_CANVAS,
            4.5,
            "acento texto/canvas",
        );
        assert_contrast(Theme::FOCUS, Theme::BG_CANVAS, 7.0, "foco/canvas");
        assert_contrast(
            Color32::WHITE,
            Theme::ACCENT_FILL,
            4.5,
            "blanco/relleno acento",
        );
        assert_contrast(
            Color32::WHITE,
            Theme::ACCENT_FILL_HOVER,
            4.5,
            "blanco/relleno acento hover",
        );
        assert_contrast(
            Color32::WHITE,
            Theme::DANGER_FILL,
            4.5,
            "blanco/relleno peligro",
        );
        assert_contrast(Theme::DANGER, Theme::BG_CARD, 4.5, "peligro/tarjeta");
    }

    #[test]
    fn white_is_never_used_on_the_ui_accent() {
        // El estudio lo marca explícitamente: blanco sobre #3b82f6 no cumple AA.
        let ratio = contrast_ratio(Color32::WHITE, Theme::ACCENT);
        assert!(ratio < 4.5, "blanco/acento dio {ratio:.2}:1");
    }
}
