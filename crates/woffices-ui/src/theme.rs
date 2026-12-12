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

/// Radio de los controles: un solo valor para los dos temas.
///
/// Antes el tema oscuro usaba 7 y el claro 6, así que el mismo botón cambiaba
/// de forma al cambiar de tema.
const RADIUS_CONTROL: f32 = 6.0;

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

    /// Paleta activa. Todas las vistas leen sus colores de aquí; nunca de las
    /// constantes oscuras, para que el tema claro funcione de verdad.
    #[must_use]
    pub fn tokens() -> &'static Tokens {
        if Self::is_light_mode() {
            &LIGHT_TOKENS
        } else {
            &DARK_TOKENS
        }
    }

    #[must_use]
    pub fn bg_canvas() -> Color32 {
        Self::tokens().bg_canvas
    }

    #[must_use]
    pub fn bg_surface() -> Color32 {
        Self::tokens().bg_surface
    }

    #[must_use]
    pub fn bg_card() -> Color32 {
        Self::tokens().bg_card
    }

    #[must_use]
    pub fn bg_subtle() -> Color32 {
        Self::tokens().bg_subtle
    }

    #[must_use]
    pub fn bg_hover() -> Color32 {
        Self::tokens().bg_hover
    }

    #[must_use]
    pub fn bg_active() -> Color32 {
        Self::tokens().bg_active
    }

    #[must_use]
    pub fn border_card() -> Color32 {
        Self::tokens().border_card
    }

    #[must_use]
    pub fn border_subtle() -> Color32 {
        Self::tokens().border_subtle
    }

    #[must_use]
    pub fn border_strong() -> Color32 {
        Self::tokens().border_strong
    }

    #[must_use]
    pub fn text_primary() -> Color32 {
        Self::tokens().text_primary
    }

    #[must_use]
    pub fn text_secondary() -> Color32 {
        Self::tokens().text_secondary
    }

    #[must_use]
    pub fn text_muted() -> Color32 {
        Self::tokens().text_muted
    }

    #[must_use]
    pub fn accent() -> Color32 {
        Self::tokens().accent
    }

    #[must_use]
    pub fn accent_fill() -> Color32 {
        Self::tokens().accent_fill
    }

    #[must_use]
    pub fn accent_fill_hover() -> Color32 {
        Self::tokens().accent_fill_hover
    }

    #[must_use]
    pub fn accent_text() -> Color32 {
        Self::tokens().accent_text
    }

    #[must_use]
    pub fn accent_subtle() -> Color32 {
        Self::tokens().accent_subtle
    }

    #[must_use]
    pub fn focus() -> Color32 {
        Self::tokens().focus
    }

    #[must_use]
    pub fn badge_bg() -> Color32 {
        Self::tokens().badge_bg
    }

    #[must_use]
    pub fn success() -> Color32 {
        Self::tokens().success
    }

    #[must_use]
    pub fn warning() -> Color32 {
        Self::tokens().warning
    }

    #[must_use]
    pub fn danger() -> Color32 {
        Self::tokens().danger
    }

    #[must_use]
    pub fn danger_fill() -> Color32 {
        Self::tokens().danger_fill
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
        visuals.widgets.noninteractive.rounding = egui::Rounding::same(RADIUS_CONTROL);

        // Widgets inactivos
        visuals.widgets.inactive.bg_fill = Self::BG_SUBTLE;
        visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, Self::BORDER_SUBTLE);
        visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, Self::TEXT_PRIMARY);
        visuals.widgets.inactive.rounding = egui::Rounding::same(RADIUS_CONTROL);

        // Hover
        visuals.widgets.hovered.bg_fill = Self::BG_HOVER;
        visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, Self::BORDER_CARD);
        visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, Color32::WHITE);
        visuals.widgets.hovered.rounding = egui::Rounding::same(RADIUS_CONTROL);

        // Pulsado / selección: relleno de acción, no el azul de foco.
        visuals.widgets.active.bg_fill = Self::ACCENT_FILL;
        visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, Self::ACCENT);
        visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, Color32::WHITE);
        visuals.widgets.active.rounding = egui::Rounding::same(RADIUS_CONTROL);

        visuals.widgets.open.bg_fill = Self::BG_HOVER;
        visuals.widgets.open.rounding = egui::Rounding::same(RADIUS_CONTROL);

        visuals.selection.bg_fill = Self::ACCENT_SUBTLE;
        visuals.selection.stroke = egui::Stroke::new(1.0_f32, Self::ACCENT);
        // Sombra con desplazamiento y desenfoque: da altura a menús y paletas.
        // Color de los enlaces, por ejemplo «Continuar en la página n».
        visuals.hyperlink_color = Self::ACCENT_TEXT;
        visuals.popup_shadow = egui::Shadow {
            offset: egui::vec2(0.0, 6.0),
            blur: 18.0,
            spread: 0.0,
            color: Color32::from_black_alpha(110),
        };

        ctx.set_visuals(visuals);
        Self::apply_style(ctx);
    }

    /// Espaciado común a los dos temas.
    ///
    /// Antes cada tema tenía su propio relleno de botón (12×7 y 10×6), así que
    /// los mismos controles cambiaban de tamaño al cambiar de tema.
    fn apply_style(ctx: &egui::Context) {
        let mut style = (*ctx.style()).clone();
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        // 10×6 y no 12×7: la barra del lector lleva diez controles y con el
        // relleno grande el último selector se salía de la ventana.
        style.spacing.button_padding = egui::vec2(10.0, 6.0);
        style.spacing.window_margin = egui::Margin::same(12.0);
        style.spacing.menu_margin = egui::Margin::same(8.0);
        ctx.set_style(style);
        Self::apply_type_scale(ctx);
    }

    /// Escala tipográfica del estudio (body 13, caption 10, mono 10).
    ///
    /// Compartida por los dos temas: cambiar de tema no debe cambiar el tamaño
    /// del texto.
    fn apply_type_scale(ctx: &egui::Context) {
        use egui::{FontFamily::Monospace, FontFamily::Proportional, FontId, TextStyle};
        let mut style = (*ctx.style()).clone();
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
        visuals.widgets.noninteractive.rounding = egui::Rounding::same(RADIUS_CONTROL);

        visuals.widgets.inactive.bg_fill = Self::bg_card();
        visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, border);
        visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, text_primary);
        visuals.widgets.inactive.rounding = egui::Rounding::same(RADIUS_CONTROL);

        visuals.widgets.hovered.bg_fill = Self::bg_hover();
        visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, Self::ACCENT);
        visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, text_primary);
        visuals.widgets.hovered.rounding = egui::Rounding::same(RADIUS_CONTROL);

        visuals.widgets.active.bg_fill = Self::ACCENT_FILL;
        visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, Self::ACCENT_FILL_HOVER);
        visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, Color32::WHITE);
        visuals.widgets.active.rounding = egui::Rounding::same(RADIUS_CONTROL);
        // En claro la sombra pesa menos: el fondo ya es luminoso.
        visuals.hyperlink_color = Self::accent_text();
        visuals.popup_shadow = egui::Shadow {
            offset: egui::vec2(0.0, 6.0),
            blur: 16.0,
            spread: 0.0,
            color: Color32::from_black_alpha(40),
        };

        ctx.set_visuals(visuals);
        Self::apply_style(ctx);
    }
}

/// Regla de 1 px en el borde inferior de un panel.
///
/// Sustituye al marco completo de `Frame::stroke`: una barra necesita una línea,
/// no una caja de cuatro lados. `margin` es el relleno interior del panel.
pub fn bottom_rule(ui: &egui::Ui, margin: egui::Vec2) {
    let full = ui.max_rect().expand2(margin);
    ui.painter().hline(
        full.x_range(),
        full.bottom() - 0.5,
        egui::Stroke::new(1.0_f32, Theme::border_subtle()),
    );
}

/// Regla de 1 px en el borde superior de un panel.
pub fn top_rule(ui: &egui::Ui, margin: egui::Vec2) {
    let full = ui.max_rect().expand2(margin);
    ui.painter().hline(
        full.x_range(),
        full.top() + 0.5,
        egui::Stroke::new(1.0_f32, Theme::border_subtle()),
    );
}

/// Regla de 1 px en el borde derecho de un panel.
pub fn right_rule(ui: &egui::Ui, margin: egui::Vec2) {
    let full = ui.max_rect().expand2(margin);
    ui.painter().vline(
        full.right() - 0.5,
        full.y_range(),
        egui::Stroke::new(1.0_f32, Theme::border_subtle()),
    );
}

/// Colores de una paleta completa.
///
/// Existe dos veces, clara y oscura, para que ninguna vista tenga que saber en
/// qué tema está: pide el token y recibe el color correcto.
pub struct Tokens {
    pub bg_canvas: Color32,
    pub bg_surface: Color32,
    pub bg_card: Color32,
    pub bg_subtle: Color32,
    pub bg_hover: Color32,
    pub bg_active: Color32,
    pub border_subtle: Color32,
    pub border_card: Color32,
    pub border_strong: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub accent_fill: Color32,
    pub accent_fill_hover: Color32,
    pub accent_text: Color32,
    pub accent_subtle: Color32,
    pub focus: Color32,
    pub badge_bg: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub danger_fill: Color32,
}

/// Paleta oscura, la del estudio de apariencia.
pub(crate) const DARK_TOKENS: Tokens = Tokens {
    bg_canvas: Theme::BG_CANVAS,
    bg_surface: Theme::BG_SURFACE,
    bg_card: Theme::BG_CARD,
    bg_subtle: Theme::BG_SUBTLE,
    bg_hover: Theme::BG_HOVER,
    bg_active: Theme::BG_ACTIVE,
    border_subtle: Theme::BORDER_SUBTLE,
    border_card: Theme::BORDER_CARD,
    border_strong: Theme::BORDER_STRONG,
    text_primary: Theme::TEXT_PRIMARY,
    text_secondary: Theme::TEXT_SECONDARY,
    text_muted: Theme::TEXT_MUTED,
    accent: Theme::ACCENT,
    accent_fill: Theme::ACCENT_FILL,
    accent_fill_hover: Theme::ACCENT_FILL_HOVER,
    accent_text: Theme::ACCENT_TEXT,
    accent_subtle: Theme::ACCENT_SUBTLE,
    focus: Theme::FOCUS,
    badge_bg: Theme::BADGE_BG,
    success: Theme::SUCCESS,
    warning: Theme::WARNING,
    danger: Theme::DANGER,
    danger_fill: Theme::DANGER_FILL,
};

/// Paleta clara. Mantiene los mismos pares de contraste que la oscura.
pub(crate) const LIGHT_TOKENS: Tokens = Tokens {
    // Valores de `04-ui-ux.md` §4.2: lienzo cálido, no blanco puro.
    bg_canvas: Color32::from_rgb(0xf5, 0xf4, 0xf1),
    bg_surface: Color32::from_rgb(0xff, 0xff, 0xff),
    bg_card: Color32::from_rgb(0xfb, 0xfa, 0xf8),
    bg_subtle: Color32::from_rgb(0xec, 0xeb, 0xe7),
    bg_hover: Color32::from_rgb(0xe2, 0xe0, 0xda),
    bg_active: Color32::from_rgb(0xdb, 0xd8, 0xd1),
    border_subtle: Color32::from_rgb(0xd9, 0xd6, 0xcf),
    border_card: Color32::from_rgb(0xc9, 0xc5, 0xbc),
    border_strong: Color32::from_rgb(0xb3, 0xae, 0xa4),
    text_primary: Color32::from_rgb(0x1b, 0x1c, 0x1f),
    text_secondary: Color32::from_rgb(0x4a, 0x4c, 0x52),
    text_muted: Color32::from_rgb(0x6f, 0x72, 0x7a),
    accent: Color32::from_rgb(0x25, 0x63, 0xeb),
    accent_fill: Color32::from_rgb(0x25, 0x63, 0xeb),
    accent_fill_hover: Color32::from_rgb(0x1d, 0x4e, 0xd8),
    accent_text: Color32::from_rgb(0x1d, 0x4e, 0xd8),
    accent_subtle: Color32::from_rgba_premultiplied(4, 10, 24, 26),
    focus: Color32::from_rgb(0x1d, 0x4e, 0xd8),
    badge_bg: Color32::from_rgb(0xec, 0xeb, 0xe7),
    success: Color32::from_rgb(0x04, 0x78, 0x57),
    warning: Color32::from_rgb(0x92, 0x40, 0x0e),
    danger: Color32::from_rgb(0xb9, 0x1c, 0x1c),
    danger_fill: Color32::from_rgb(0xb9, 0x1c, 0x1c),
};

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
    fn light_pairs_meet_wcag_aa_or_aaa() {
        let light = LIGHT_TOKENS;
        assert_contrast(
            light.text_primary,
            light.bg_canvas,
            7.0,
            "claro: primario/canvas",
        );
        assert_contrast(
            light.text_secondary,
            light.bg_card,
            7.0,
            "claro: secundario/tarjeta",
        );
        assert_contrast(
            light.text_muted,
            light.bg_surface,
            4.5,
            "claro: muted/superficie",
        );
        assert_contrast(
            light.accent_text,
            light.bg_card,
            4.5,
            "claro: acento texto/tarjeta",
        );
        assert_contrast(
            light.text_primary,
            light.bg_card,
            7.0,
            "claro: primario/tarjeta",
        );
        assert_contrast(light.danger, light.bg_card, 4.5, "claro: peligro/tarjeta");
        assert_contrast(light.success, light.bg_card, 4.5, "claro: éxito/tarjeta");
        assert_contrast(light.warning, light.bg_card, 4.5, "claro: aviso/tarjeta");
        assert_contrast(
            Color32::WHITE,
            light.accent_fill,
            4.5,
            "claro: blanco/relleno acento",
        );
    }

    #[test]
    fn white_is_never_used_on_the_ui_accent() {
        // El estudio lo marca explícitamente: blanco sobre #3b82f6 no cumple AA.
        let ratio = contrast_ratio(Color32::WHITE, Theme::ACCENT);
        assert!(ratio < 4.5, "blanco/acento dio {ratio:.2}:1");
    }
}
