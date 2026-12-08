use eframe::egui;

pub struct ImpeccableTheme;

impl ImpeccableTheme {
    // Paleta cromática profunda Obsidian & Slate (Zero AI-slop)
    pub const BG_CANVAS: egui::Color32 = egui::Color32::from_rgb(13, 14, 18);
    pub const BG_SURFACE: egui::Color32 = egui::Color32::from_rgb(22, 24, 30);
    pub const BG_CARD: egui::Color32 = egui::Color32::from_rgb(28, 31, 39);
    pub const BG_SUBTLE: egui::Color32 = egui::Color32::from_rgb(36, 40, 51);
    pub const BG_HOVER: egui::Color32 = egui::Color32::from_rgb(48, 54, 69);
    pub const BORDER_SUBTLE: egui::Color32 = egui::Color32::from_rgb(42, 47, 60);
    pub const BORDER_CARD: egui::Color32 = egui::Color32::from_rgb(52, 58, 74);
    #[allow(dead_code)]
    pub const BORDER_FOCUS: egui::Color32 = egui::Color32::from_rgb(59, 130, 246);
    pub const TEXT_PRIMARY: egui::Color32 = egui::Color32::from_rgb(243, 244, 246);
    pub const TEXT_SECONDARY: egui::Color32 = egui::Color32::from_rgb(180, 186, 196);
    pub const TEXT_MUTED: egui::Color32 = egui::Color32::from_rgb(140, 147, 160);
    pub const ACCENT: egui::Color32 = egui::Color32::from_rgb(59, 130, 246);
    pub const ACCENT_HOVER: egui::Color32 = egui::Color32::from_rgb(96, 165, 250);
    pub const ACCENT_SUBTLE: egui::Color32 = egui::Color32::from_rgba_premultiplied(59, 130, 246, 35);
    pub const BADGE_BG: egui::Color32 = egui::Color32::from_rgb(30, 34, 45);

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

        // Widgets inactivos (Pills y Botones reposo)
        visuals.widgets.inactive.bg_fill = Self::BG_SUBTLE;
        visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, Self::BORDER_SUBTLE);
        visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, Self::TEXT_PRIMARY);
        visuals.widgets.inactive.rounding = egui::Rounding::same(7.0_f32);

        // Widgets hover (Feedback táctil fluido)
        visuals.widgets.hovered.bg_fill = Self::BG_HOVER;
        visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, Self::BORDER_CARD);
        visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, egui::Color32::WHITE);
        visuals.widgets.hovered.rounding = egui::Rounding::same(7.0_f32);

        // Widgets activos (Pulsado / Selección)
        visuals.widgets.active.bg_fill = Self::ACCENT;
        visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, Self::ACCENT_HOVER);
        visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, egui::Color32::WHITE);
        visuals.widgets.active.rounding = egui::Rounding::same(7.0_f32);

        visuals.widgets.open.bg_fill = Self::BG_HOVER;
        visuals.widgets.open.rounding = egui::Rounding::same(7.0_f32);

        visuals.selection.bg_fill = Self::ACCENT_SUBTLE;
        visuals.selection.stroke = egui::Stroke::new(1.0_f32, Self::ACCENT);

        ctx.set_visuals(visuals);

        // Espaciado y ritmo vertical de 8px
        let mut style = (*ctx.style()).clone();
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 7.0);
        style.spacing.window_margin = egui::Margin::same(12.0);
        ctx.set_style(style);
    }
}
