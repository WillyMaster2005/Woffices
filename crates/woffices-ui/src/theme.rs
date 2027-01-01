use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};

use egui::{Color32, FontDefinitions, FontFamily, FontId, RichText};
use woffices_core::{AccentPreset, PdfFontFamily, ReaderTheme, SystemFontHint};

/// Familia de títulos/display que registra el anfitrión (serif en Editorial/Sistema,
/// Inter SemiBold en Moderna).
pub const SERIF_FAMILY: &str = "serif";
/// Familia de títulos en negrita (`Lora Bold` / `Georgia Bold` / `Inter Bold`).
pub const DISPLAY_BOLD_FAMILY: &str = "display-bold";
/// Familia de interfaz en seminegrita (`Inter SemiBold` / `Segoe UI Semibold` / `Open Sans Bold`).
pub const UI_SEMIBOLD_FAMILY: &str = "ui-semibold";
/// Familia de interfaz en negrita (`Inter Bold` / `Segoe UI Bold` / `Open Sans Bold`).
pub const UI_BOLD_FAMILY: &str = "ui-bold";

/// Índice de bit (0..40) para las variantes tipográficas del editor PDF.
const fn pdf_font_bit(family: PdfFontFamily, bold: bool, italic: bool) -> u64 {
    let base = match family {
        PdfFontFamily::Helvetica => 0,
        PdfFontFamily::Times => 4,
        PdfFontFamily::Courier => 8,
        PdfFontFamily::OpenSans => 12,
        PdfFontFamily::Montserrat => 16,
        PdfFontFamily::Lora => 20,
        PdfFontFamily::Roboto => 24,
        PdfFontFamily::Poppins => 28,
        PdfFontFamily::Merriweather => 32,
        PdfFontFamily::JetBrainsMono => 36,
    };
    let style = (if bold { 1 } else { 0 }) + (if italic { 2 } else { 0 });
    1_u64 << (base + style)
}

/// Nombre interno de la familia tipográfica registrada para el editor PDF.
#[must_use]
pub const fn pdf_editor_font_family_name(
    family: PdfFontFamily,
    bold: bool,
    italic: bool,
) -> &'static str {
    match (family, bold, italic) {
        (PdfFontFamily::Helvetica, false, false) => "pdf-helvetica",
        (PdfFontFamily::Helvetica, true, false) => "pdf-helvetica-bold",
        (PdfFontFamily::Helvetica, false, true) => "pdf-helvetica-italic",
        (PdfFontFamily::Helvetica, true, true) => "pdf-helvetica-bi",
        (PdfFontFamily::Times, false, false) => "pdf-times",
        (PdfFontFamily::Times, true, false) => "pdf-times-bold",
        (PdfFontFamily::Times, false, true) => "pdf-times-italic",
        (PdfFontFamily::Times, true, true) => "pdf-times-bi",
        (PdfFontFamily::Courier, false, false) => "pdf-courier",
        (PdfFontFamily::Courier, true, false) => "pdf-courier-bold",
        (PdfFontFamily::Courier, false, true) => "pdf-courier-italic",
        (PdfFontFamily::Courier, true, true) => "pdf-courier-bi",
        (PdfFontFamily::OpenSans, false, false) => "pdf-opensans",
        (PdfFontFamily::OpenSans, true, false) => "pdf-opensans-bold",
        (PdfFontFamily::OpenSans, false, true) => "pdf-opensans-italic",
        (PdfFontFamily::OpenSans, true, true) => "pdf-opensans-bi",
        (PdfFontFamily::Montserrat, false, false) => "pdf-montserrat",
        (PdfFontFamily::Montserrat, true, false) => "pdf-montserrat-bold",
        (PdfFontFamily::Montserrat, false, true) => "pdf-montserrat-italic",
        (PdfFontFamily::Montserrat, true, true) => "pdf-montserrat-bi",
        (PdfFontFamily::Lora, false, false) => "pdf-lora",
        (PdfFontFamily::Lora, true, false) => "pdf-lora-bold",
        (PdfFontFamily::Lora, false, true) => "pdf-lora-italic",
        (PdfFontFamily::Lora, true, true) => "pdf-lora-bi",
        (PdfFontFamily::Roboto, false, false) => "pdf-roboto",
        (PdfFontFamily::Roboto, true, false) => "pdf-roboto-bold",
        (PdfFontFamily::Roboto, false, true) => "pdf-roboto-italic",
        (PdfFontFamily::Roboto, true, true) => "pdf-roboto-bi",
        (PdfFontFamily::Poppins, false, false) => "pdf-poppins",
        (PdfFontFamily::Poppins, true, false) => "pdf-poppins-bold",
        (PdfFontFamily::Poppins, false, true) => "pdf-poppins-italic",
        (PdfFontFamily::Poppins, true, true) => "pdf-poppins-bi",
        (PdfFontFamily::Merriweather, false, false) => "pdf-merriweather",
        (PdfFontFamily::Merriweather, true, false) => "pdf-merriweather-bold",
        (PdfFontFamily::Merriweather, false, true) => "pdf-merriweather-italic",
        (PdfFontFamily::Merriweather, true, true) => "pdf-merriweather-bi",
        (PdfFontFamily::JetBrainsMono, false, false) => "pdf-jetbrains",
        (PdfFontFamily::JetBrainsMono, true, false) => "pdf-jetbrains-bold",
        (PdfFontFamily::JetBrainsMono, false, true) => "pdf-jetbrains-italic",
        (PdfFontFamily::JetBrainsMono, true, true) => "pdf-jetbrains-bi",
    }
}

/// Índice de bit (0..24) para las variantes tipográficas de fuentes del sistema.
const fn system_font_bit(hint: SystemFontHint, bold: bool, italic: bool) -> u32 {
    let style = (if bold { 1 } else { 0 }) + (if italic { 2 } else { 0 });
    1_u32 << (hint.index() * 4 + style)
}

/// Nombre interno de la familia registrada para una fuente del sistema Windows.
#[must_use]
pub const fn system_editor_font_family_name(
    hint: SystemFontHint,
    bold: bool,
    italic: bool,
) -> &'static str {
    match (hint, bold, italic) {
        (SystemFontHint::Calibri, false, false) => "sys-calibri",
        (SystemFontHint::Calibri, true, false) => "sys-calibri-bold",
        (SystemFontHint::Calibri, false, true) => "sys-calibri-italic",
        (SystemFontHint::Calibri, true, true) => "sys-calibri-bi",
        (SystemFontHint::SegoeUi, false, false) => "sys-segoe",
        (SystemFontHint::SegoeUi, true, false) => "sys-segoe-bold",
        (SystemFontHint::SegoeUi, false, true) => "sys-segoe-italic",
        (SystemFontHint::SegoeUi, true, true) => "sys-segoe-bi",
        (SystemFontHint::Georgia, false, false) => "sys-georgia",
        (SystemFontHint::Georgia, true, false) => "sys-georgia-bold",
        (SystemFontHint::Georgia, false, true) => "sys-georgia-italic",
        (SystemFontHint::Georgia, true, true) => "sys-georgia-bi",
        (SystemFontHint::Verdana, false, false) => "sys-verdana",
        (SystemFontHint::Verdana, true, false) => "sys-verdana-bold",
        (SystemFontHint::Verdana, false, true) => "sys-verdana-italic",
        (SystemFontHint::Verdana, true, true) => "sys-verdana-bi",
        (SystemFontHint::Tahoma, false, false) => "sys-tahoma",
        (SystemFontHint::Tahoma, true, false) => "sys-tahoma-bold",
        (SystemFontHint::Tahoma, false, true) => "sys-tahoma-italic",
        (SystemFontHint::Tahoma, true, true) => "sys-tahoma-bi",
        (SystemFontHint::Consolas, false, false) => "sys-consolas",
        (SystemFontHint::Consolas, true, false) => "sys-consolas-bold",
        (SystemFontHint::Consolas, false, true) => "sys-consolas-italic",
        (SystemFontHint::Consolas, true, true) => "sys-consolas-bi",
    }
}

/// `true` cuando el anfitrión instaló la familia serif. Sin ella, los títulos
/// usan la sans por defecto; pedir una familia no registrada hace paniquear a
/// epaint, así que la comprobación es obligatoria.
static SERIF_READY: AtomicBool = AtomicBool::new(false);
static DISPLAY_BOLD_READY: AtomicBool = AtomicBool::new(false);
static UI_SEMIBOLD_READY: AtomicBool = AtomicBool::new(false);
static UI_BOLD_READY: AtomicBool = AtomicBool::new(false);
static PDF_FONT_MASK: AtomicU64 = AtomicU64::new(0);
static SYSTEM_FONT_MASK: AtomicU32 = AtomicU32::new(0);
static LIGHT_MODE: AtomicBool = AtomicBool::new(false);
static WARM_DARK: AtomicBool = AtomicBool::new(false);
static REDUCE_MOTION: AtomicBool = AtomicBool::new(false);
static COMPACT_DENSITY: AtomicBool = AtomicBool::new(false);
static ACCENT_PRESET: AtomicU8 = AtomicU8::new(preset_code(AccentPreset::Ink));

/// Colores derivados de un preset de acento en claro u oscuro.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AccentColors {
    pub accent: Color32,
    pub accent_fill: Color32,
    pub accent_fill_hover: Color32,
    pub accent_text: Color32,
    pub accent_subtle: Color32,
    pub focus: Color32,
}

const fn premultiply_alpha(color: Color32, alpha: u8) -> Color32 {
    let a = alpha as u16;
    let r = ((color.r() as u16 * a + 127) / 255) as u8;
    let g = ((color.g() as u16 * a + 127) / 255) as u8;
    let b = ((color.b() as u16 * a + 127) / 255) as u8;
    Color32::from_rgba_premultiplied(r, g, b, alpha)
}

const fn preset_code(preset: AccentPreset) -> u8 {
    match preset {
        AccentPreset::Cobalt => 0,
        AccentPreset::Ink => 1,
        AccentPreset::Sage => 2,
        AccentPreset::Amber => 3,
    }
}

const fn preset_from_code(code: u8) -> AccentPreset {
    match code {
        0 => AccentPreset::Cobalt,
        2 => AccentPreset::Sage,
        3 => AccentPreset::Amber,
        _ => AccentPreset::Ink,
    }
}

/// Paleta de acento verificada para contraste AA/AAA en ambos temas.
pub(crate) const fn accent_colors(preset: AccentPreset, light: bool) -> AccentColors {
    if light {
        let (accent, accent_fill, accent_fill_hover, accent_text, focus) = match preset {
            AccentPreset::Cobalt => (
                Color32::from_rgb(0x25, 0x63, 0xeb),
                Color32::from_rgb(0x25, 0x63, 0xeb),
                Color32::from_rgb(0x1d, 0x4e, 0xd8),
                Color32::from_rgb(0x1d, 0x4e, 0xd8),
                Color32::from_rgb(0x1d, 0x4e, 0xd8),
            ),
            AccentPreset::Ink => (
                Color32::from_rgb(0x2b, 0x30, 0x3a),
                Color32::from_rgb(0x23, 0x27, 0x30),
                Color32::from_rgb(0x18, 0x1b, 0x22),
                Color32::from_rgb(0x1a, 0x1c, 0x20),
                Color32::from_rgb(0x1a, 0x1c, 0x20),
            ),
            AccentPreset::Sage => (
                Color32::from_rgb(0x24, 0x68, 0x50),
                Color32::from_rgb(0x24, 0x68, 0x50),
                Color32::from_rgb(0x1d, 0x55, 0x41),
                Color32::from_rgb(0x1b, 0x50, 0x3d),
                Color32::from_rgb(0x1b, 0x50, 0x3d),
            ),
            AccentPreset::Amber => (
                Color32::from_rgb(0x9a, 0x5a, 0x13),
                Color32::from_rgb(0x9a, 0x5a, 0x13),
                Color32::from_rgb(0x7d, 0x47, 0x0d),
                Color32::from_rgb(0x7a, 0x44, 0x0b),
                Color32::from_rgb(0x7a, 0x44, 0x0b),
            ),
        };
        AccentColors {
            accent,
            accent_fill,
            accent_fill_hover,
            accent_text,
            accent_subtle: premultiply_alpha(accent, 30),
            focus,
        }
    } else {
        let (accent, accent_fill, accent_fill_hover, accent_text, focus) = match preset {
            AccentPreset::Cobalt => (
                Color32::from_rgb(0x3b, 0x82, 0xf6),
                Color32::from_rgb(0x25, 0x63, 0xeb),
                Color32::from_rgb(0x1d, 0x4e, 0xd8),
                Color32::from_rgb(0x6e, 0xaa, 0xfc),
                Color32::from_rgb(0x93, 0xc5, 0xfd),
            ),
            AccentPreset::Ink => (
                Color32::from_rgb(0x9a, 0xa4, 0xb5),
                Color32::from_rgb(0x47, 0x50, 0x61),
                Color32::from_rgb(0x56, 0x61, 0x75),
                Color32::from_rgb(0xdf, 0xe3, 0xec),
                Color32::from_rgb(0xe5, 0xe8, 0xef),
            ),
            AccentPreset::Sage => (
                Color32::from_rgb(0x3f, 0x9e, 0x7a),
                Color32::from_rgb(0x24, 0x68, 0x50),
                Color32::from_rgb(0x1d, 0x55, 0x41),
                Color32::from_rgb(0x76, 0xcf, 0xa9),
                Color32::from_rgb(0x9f, 0xe0, 0xc4),
            ),
            AccentPreset::Amber => (
                Color32::from_rgb(0xd4, 0x8a, 0x2a),
                Color32::from_rgb(0x9a, 0x5a, 0x13),
                Color32::from_rgb(0x7d, 0x47, 0x0d),
                Color32::from_rgb(0xf0, 0xb8, 0x6e),
                Color32::from_rgb(0xf6, 0xcf, 0x99),
            ),
        };
        AccentColors {
            accent,
            accent_fill,
            accent_fill_hover,
            accent_text,
            accent_subtle: premultiply_alpha(accent, 44),
            focus,
        }
    }
}

/// Nombre visible del preset de acento.
#[must_use]
pub fn accent_preset_label(preset: AccentPreset) -> &'static str {
    match preset {
        AccentPreset::Cobalt => crate::i18n::tr("Cobalto", "Cobalt"),
        AccentPreset::Ink => crate::i18n::tr("Tinta", "Ink"),
        AccentPreset::Sage => crate::i18n::tr("Salvia", "Sage"),
        AccentPreset::Amber => crate::i18n::tr("Ámbar", "Amber"),
    }
}

/// Descripción corta del carácter visual del acento activo.
#[must_use]
pub fn accent_preset_description(preset: AccentPreset) -> &'static str {
    match preset {
        AccentPreset::Ink => crate::i18n::tr(
            "Predeterminado. Monocromo editorial: cede el protagonismo a las portadas y armoniza con el icono.",
            "Default. Editorial monochrome: lets PDF covers shine and matches the app icon.",
        ),
        AccentPreset::Cobalt => crate::i18n::tr(
            "Acento clásico equilibrado y bien separado de los estados.",
            "Balanced classic blue accent clearly distinct from status colors.",
        ),
        AccentPreset::Sage => crate::i18n::tr(
            "Verde bosque sereno, pensado para sesiones largas de lectura.",
            "Calm forest green tuned for long reading sessions.",
        ),
        AccentPreset::Amber => crate::i18n::tr(
            "Ocre cálido de encuadernación, afinado sobre oscuro y marfil.",
            "Warm bookbinding ochre calibrated for dark and ivory surfaces.",
        ),
    }
}

/// Radios de la interfaz. Escala contemporánea armónica (4 / 8 / 10 / 14 / 18 / 999).
pub const RADIUS_XS: f32 = 4.0;
pub const RADIUS_SM: f32 = 8.0;
pub const RADIUS_CONTROL: f32 = 10.0;
pub const RADIUS_CARD: f32 = 14.0;
pub const RADIUS_PANEL: f32 = 18.0;
pub const RADIUS_LG: f32 = 18.0;
pub const RADIUS_PILL: f32 = 999.0;

/// Tokens visuales de Woffices Docs.
///
/// Los nombres coinciden con el estudio de apariencia y con el prototipo.
/// Se conserva la separación entre acento de interfaz (`ACCENT`) y relleno de
/// acción primaria (`ACCENT_FILL`): blanco sobre `ACCENT` no cumple AA.
pub struct Theme;

impl Theme {
    // Paleta oscura cercana al negro (obsidiana/grafito calibrado): evita el
    // deslumbramiento de #000000 puro manteniendo separación nítida por capas.
    pub const BG_READER: Color32 = Color32::from_rgb(6, 7, 10);
    pub const BG_CANVAS: Color32 = Color32::from_rgb(8, 9, 12);
    pub const BG_SURFACE: Color32 = Color32::from_rgb(16, 19, 24);
    pub const BG_CARD: Color32 = Color32::from_rgb(23, 27, 34);
    pub const BG_SUBTLE: Color32 = Color32::from_rgb(31, 36, 46);
    pub const BG_HOVER: Color32 = Color32::from_rgb(38, 44, 56);
    pub const BG_ACTIVE: Color32 = Color32::from_rgb(46, 53, 67);
    pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(34, 38, 48);
    pub const BORDER_CARD: Color32 = Color32::from_rgb(46, 52, 66);
    pub const BORDER_STRONG: Color32 = Color32::from_rgb(64, 74, 94);
    pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(242, 244, 247);
    pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(182, 188, 198);
    pub const TEXT_MUTED: Color32 = Color32::from_rgb(138, 146, 160);
    /// Constante base de la paleta `Cobalto` (foco, selección y enlaces).
    /// Nunca lleva texto blanco encima; el preset activo por defecto es `Tinta`.
    pub const ACCENT: Color32 = Color32::from_rgb(59, 130, 246);
    /// Relleno de acción primaria de la paleta `Cobalto`; blanco encima cumple AA (5,17:1).
    pub const ACCENT_FILL: Color32 = Color32::from_rgb(37, 99, 235);
    pub const ACCENT_FILL_HOVER: Color32 = Color32::from_rgb(29, 78, 216);
    /// Texto de acento sobre fondo oscuro (`Cobalto`).
    pub const ACCENT_TEXT: Color32 = Color32::from_rgb(110, 170, 252);
    pub const FOCUS: Color32 = Color32::from_rgb(147, 197, 253);
    // `from_rgba_unmultiplied` no es const en egui 0.29; el alfa 44/255
    // premultiplicado de #3b82f6 da (10, 22, 42).
    pub const ACCENT_SUBTLE: Color32 = Color32::from_rgba_premultiplied(10, 22, 42, 44);
    pub const BADGE_BG: Color32 = Color32::from_rgb(22, 26, 34);
    pub const SUCCESS: Color32 = Color32::from_rgb(52, 211, 153);
    pub const WARNING: Color32 = Color32::from_rgb(251, 191, 36);
    pub const DANGER: Color32 = Color32::from_rgb(248, 113, 113);
    /// Relleno de acciones destructivas; blanco encima cumple AA.
    pub const DANGER_FILL: Color32 = Color32::from_rgb(185, 28, 28);

    /// Instala las fuentes del sistema y anota si hay serif editorial y familias del editor PDF.
    ///
    /// Las lee el anfitrión (`apps/woffices`): la UI no toca el disco.
    pub fn install_fonts(ctx: &egui::Context, fonts: FontDefinitions) {
        SERIF_READY.store(
            fonts
                .families
                .contains_key(&FontFamily::Name(SERIF_FAMILY.into())),
            Ordering::Relaxed,
        );
        DISPLAY_BOLD_READY.store(
            fonts
                .families
                .contains_key(&FontFamily::Name(DISPLAY_BOLD_FAMILY.into())),
            Ordering::Relaxed,
        );
        UI_SEMIBOLD_READY.store(
            fonts
                .families
                .contains_key(&FontFamily::Name(UI_SEMIBOLD_FAMILY.into())),
            Ordering::Relaxed,
        );
        UI_BOLD_READY.store(
            fonts
                .families
                .contains_key(&FontFamily::Name(UI_BOLD_FAMILY.into())),
            Ordering::Relaxed,
        );
        let mut mask = 0_u64;
        for family in PdfFontFamily::ALL {
            for bold in [false, true] {
                for italic in [false, true] {
                    let name = pdf_editor_font_family_name(family, bold, italic);
                    if fonts.families.contains_key(&FontFamily::Name(name.into())) {
                        mask |= pdf_font_bit(family, bold, italic);
                    }
                }
            }
        }
        PDF_FONT_MASK.store(mask, Ordering::Relaxed);
        let mut sys_mask = 0_u32;
        for hint in SystemFontHint::ALL {
            for bold in [false, true] {
                for italic in [false, true] {
                    let name = system_editor_font_family_name(hint, bold, italic);
                    if fonts.families.contains_key(&FontFamily::Name(name.into())) {
                        sys_mask |= system_font_bit(hint, bold, italic);
                    }
                }
            }
        }
        SYSTEM_FONT_MASK.store(sys_mask, Ordering::Relaxed);
        ctx.set_fonts(fonts);
    }

    /// Indica si el anfitrión registró la variante exacta (con sugerencia de fuente del sistema opcional).
    #[must_use]
    pub fn has_pdf_editor_font_hinted(
        family: PdfFontFamily,
        bold: bool,
        italic: bool,
        hint: Option<SystemFontHint>,
    ) -> bool {
        if let Some(h) = hint {
            let sys_mask = SYSTEM_FONT_MASK.load(Ordering::Relaxed);
            if (sys_mask & system_font_bit(h, bold, italic)) != 0 {
                return true;
            }
        }
        Self::has_pdf_editor_font(family, bold, italic)
    }

    /// Devuelve el `FontId` del editor PDF priorizando la fuente del sistema coincidente.
    #[must_use]
    pub fn pdf_editor_font_hinted(
        family: PdfFontFamily,
        bold: bool,
        italic: bool,
        hint: Option<SystemFontHint>,
        size: f32,
    ) -> FontId {
        if let Some(h) = hint {
            let sys_mask = SYSTEM_FONT_MASK.load(Ordering::Relaxed);
            if (sys_mask & system_font_bit(h, bold, italic)) != 0 {
                return FontId::new(
                    size,
                    FontFamily::Name(system_editor_font_family_name(h, bold, italic).into()),
                );
            }
            if bold && italic && (sys_mask & system_font_bit(h, true, false)) != 0 {
                return FontId::new(
                    size,
                    FontFamily::Name(system_editor_font_family_name(h, true, false).into()),
                );
            }
            if (sys_mask & system_font_bit(h, false, false)) != 0 {
                return FontId::new(
                    size,
                    FontFamily::Name(system_editor_font_family_name(h, false, false).into()),
                );
            }
        }
        Self::pdf_editor_font(family, bold, italic, size)
    }

    /// Indica si el anfitrión registró la variante exacta para el editor PDF.
    #[must_use]
    pub fn has_pdf_editor_font(family: PdfFontFamily, bold: bool, italic: bool) -> bool {
        (PDF_FONT_MASK.load(Ordering::Relaxed) & pdf_font_bit(family, bold, italic)) != 0
    }

    /// Devuelve el `FontId` del editor PDF compatible con las fuentes Base-14.
    #[must_use]
    pub fn pdf_editor_font(family: PdfFontFamily, bold: bool, italic: bool, size: f32) -> FontId {
        let mask = PDF_FONT_MASK.load(Ordering::Relaxed);
        if (mask & pdf_font_bit(family, bold, italic)) != 0 {
            return FontId::new(
                size,
                FontFamily::Name(pdf_editor_font_family_name(family, bold, italic).into()),
            );
        }
        if (mask & pdf_font_bit(family, false, false)) != 0 {
            return FontId::new(
                size,
                FontFamily::Name(pdf_editor_font_family_name(family, false, false).into()),
            );
        }
        match family {
            f if f.is_serif() && SERIF_READY.load(Ordering::Relaxed) => {
                FontId::new(size, FontFamily::Name(SERIF_FAMILY.into()))
            }
            f if f.is_monospace() => FontId::monospace(size),
            _ => FontId::proportional(size),
        }
    }

    /// Título editorial: usa la familia de display registrada, o sans si falta.
    ///
    /// El estudio reserva este slot para títulos de vista y portadas; en modo
    /// `Moderna` se unifica con `Inter SemiBold` para un estilo neo-grotesco.
    #[must_use]
    pub fn display(text: impl Into<String>, size: f32) -> RichText {
        let text = RichText::new(text).size(size);
        if SERIF_READY.load(Ordering::Relaxed) {
            text.family(FontFamily::Name(SERIF_FAMILY.into()))
        } else {
            text
        }
    }

    /// `FontId` del slot de display en negrita real (con respaldo en cascada).
    #[must_use]
    pub fn display_bold_font(size: f32) -> FontId {
        let family = if DISPLAY_BOLD_READY.load(Ordering::Relaxed) {
            FontFamily::Name(DISPLAY_BOLD_FAMILY.into())
        } else if SERIF_READY.load(Ordering::Relaxed) {
            FontFamily::Name(SERIF_FAMILY.into())
        } else if UI_BOLD_READY.load(Ordering::Relaxed) {
            FontFamily::Name(UI_BOLD_FAMILY.into())
        } else if UI_SEMIBOLD_READY.load(Ordering::Relaxed) {
            FontFamily::Name(UI_SEMIBOLD_FAMILY.into())
        } else {
            FontFamily::Proportional
        };
        FontId::new(size, family)
    }

    /// Título de display en negrita real (`Lora Bold`, `Inter Bold` o `Georgia Bold`).
    #[must_use]
    pub fn display_bold(text: impl Into<String>, size: f32) -> RichText {
        let family = Self::display_bold_font(size).family;
        RichText::new(text).size(size).family(family).strong()
    }

    /// `FontId` de interfaz en seminegrita real (respaldo a negrita o proporcional).
    #[must_use]
    pub fn semibold_font(size: f32) -> FontId {
        let family = if UI_SEMIBOLD_READY.load(Ordering::Relaxed) {
            FontFamily::Name(UI_SEMIBOLD_FAMILY.into())
        } else if UI_BOLD_READY.load(Ordering::Relaxed) {
            FontFamily::Name(UI_BOLD_FAMILY.into())
        } else {
            FontFamily::Proportional
        };
        FontId::new(size, family)
    }

    /// Texto de interfaz en seminegrita real (para títulos de fila, botones y etiquetas).
    #[must_use]
    pub fn semibold(text: impl Into<String>, size: f32) -> RichText {
        let family = Self::semibold_font(size).family;
        RichText::new(text).size(size).family(family).strong()
    }

    /// `FontId` de interfaz en negrita real (respaldo a seminegrita o proporcional).
    #[must_use]
    pub fn bold_font(size: f32) -> FontId {
        let family = if UI_BOLD_READY.load(Ordering::Relaxed) {
            FontFamily::Name(UI_BOLD_FAMILY.into())
        } else if UI_SEMIBOLD_READY.load(Ordering::Relaxed) {
            FontFamily::Name(UI_SEMIBOLD_FAMILY.into())
        } else {
            FontFamily::Proportional
        };
        FontId::new(size, family)
    }

    /// Texto de interfaz en negrita real (para cifras destacadas y encabezados de diálogo).
    #[must_use]
    pub fn bold(text: impl Into<String>, size: f32) -> RichText {
        let family = Self::bold_font(size).family;
        RichText::new(text).size(size).family(family).strong()
    }

    pub fn set_light_mode(light: bool) {
        LIGHT_MODE.store(light, Ordering::Relaxed);
        if light {
            WARM_DARK.store(false, Ordering::Relaxed);
        }
    }

    #[must_use]
    pub fn is_light_mode() -> bool {
        LIGHT_MODE.load(Ordering::Relaxed)
    }

    pub fn set_warm_dark(warm: bool) {
        WARM_DARK.store(warm, Ordering::Relaxed);
        if warm {
            LIGHT_MODE.store(false, Ordering::Relaxed);
        }
    }

    #[must_use]
    pub fn is_warm_dark() -> bool {
        !Self::is_light_mode() && WARM_DARK.load(Ordering::Relaxed)
    }

    pub fn set_accent_preset(preset: AccentPreset) {
        ACCENT_PRESET.store(preset_code(preset), Ordering::Relaxed);
    }

    #[must_use]
    pub fn accent_preset() -> AccentPreset {
        preset_from_code(ACCENT_PRESET.load(Ordering::Relaxed))
    }

    #[must_use]
    fn active_accent() -> AccentColors {
        accent_colors(Self::accent_preset(), Self::is_light_mode())
    }

    pub fn set_reduce_motion(reduce: bool) {
        REDUCE_MOTION.store(reduce, Ordering::Relaxed);
    }

    #[must_use]
    pub fn reduce_motion() -> bool {
        REDUCE_MOTION.load(Ordering::Relaxed)
    }

    /// Duración de animación; 0 cuando el usuario pide reducir movimiento.
    #[must_use]
    pub fn anim_time(normal: f32) -> f32 {
        if Self::reduce_motion() { 0.0 } else { normal }
    }

    pub fn set_compact_density(compact: bool) {
        COMPACT_DENSITY.store(compact, Ordering::Relaxed);
    }

    #[must_use]
    pub fn is_compact_density() -> bool {
        COMPACT_DENSITY.load(Ordering::Relaxed)
    }

    /// Paleta activa. Todas las vistas leen sus colores de aquí; nunca de las
    /// constantes oscuras, para que el tema claro funcione de verdad.
    #[must_use]
    pub fn tokens() -> &'static Tokens {
        if Self::is_light_mode() {
            &LIGHT_TOKENS
        } else if Self::is_warm_dark() {
            &WARM_DARK_TOKENS
        } else {
            &DARK_TOKENS
        }
    }

    /// Color de sombra ambiental calibrado por superficie: sepia en claro,
    /// espresso cálido en Noche cálida y neutro en Obsidiana.
    #[must_use]
    pub fn shadow_color(alpha_light: u8, alpha_dark: u8) -> Color32 {
        if Self::is_light_mode() {
            Color32::from_rgba_unmultiplied(36, 30, 22, alpha_light)
        } else if Self::is_warm_dark() {
            Color32::from_rgba_unmultiplied(12, 8, 4, alpha_dark)
        } else {
            Color32::from_black_alpha(alpha_dark)
        }
    }

    #[must_use]
    pub fn bg_canvas() -> Color32 {
        Self::tokens().bg_canvas
    }

    /// Fondo de mesa de lectura, ligeramente más profundo que el lienzo general.
    #[must_use]
    pub fn bg_reader() -> Color32 {
        Self::tokens().bg_reader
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
        Self::active_accent().accent
    }

    #[must_use]
    pub fn accent_fill() -> Color32 {
        Self::active_accent().accent_fill
    }

    #[must_use]
    pub fn accent_fill_hover() -> Color32 {
        Self::active_accent().accent_fill_hover
    }

    #[must_use]
    pub fn accent_text() -> Color32 {
        Self::active_accent().accent_text
    }

    #[must_use]
    pub fn accent_subtle() -> Color32 {
        Self::active_accent().accent_subtle
    }

    #[must_use]
    pub fn focus() -> Color32 {
        Self::active_accent().focus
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
        // Evita que `Ctrl + +/-/0` escale toda la interfaz además de hacer zoom en el PDF.
        ctx.options_mut(|opts| opts.zoom_with_keyboard = false);
        if Self::is_light_mode() {
            Self::apply_light(ctx);
            return;
        }
        let mut visuals = egui::Visuals::dark();

        // No usamos `override_text_color`: egui lo aplicaría también a strong/weak
        // y dejaría sin efecto el color configurado para texto no interactivo.
        let bg_surface = Self::bg_surface();
        let bg_canvas = Self::bg_canvas();
        let bg_card = Self::bg_card();
        let bg_subtle = Self::bg_subtle();
        let bg_hover = Self::bg_hover();
        let border_subtle = Self::border_subtle();
        let border_card = Self::border_card();
        let text_primary = Self::text_primary();
        let text_secondary = Self::text_secondary();

        visuals.override_text_color = None;
        visuals.panel_fill = bg_surface;
        visuals.window_fill = bg_surface;
        visuals.faint_bg_color = bg_canvas;
        visuals.extreme_bg_color = bg_card;

        // Widgets no interactivos
        visuals.widgets.noninteractive.bg_fill = bg_surface;
        visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, border_subtle);
        visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, text_secondary);
        visuals.widgets.noninteractive.rounding = egui::Rounding::same(RADIUS_CONTROL);

        // Widgets inactivos
        visuals.widgets.inactive.bg_fill = bg_subtle;
        visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, border_subtle);
        visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, text_primary);
        visuals.widgets.inactive.rounding = egui::Rounding::same(RADIUS_CONTROL);

        // Hover
        visuals.widgets.hovered.bg_fill = bg_hover;
        visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, border_card);
        visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, Color32::WHITE);
        visuals.widgets.hovered.rounding = egui::Rounding::same(RADIUS_CONTROL);

        // Pulsado / selección: relleno de acción, no el acento de foco.
        visuals.widgets.active.bg_fill = Self::accent_fill();
        visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, Self::accent());
        visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, Color32::WHITE);
        visuals.widgets.active.rounding = egui::Rounding::same(RADIUS_CONTROL);

        visuals.widgets.open.bg_fill = bg_hover;
        visuals.widgets.open.rounding = egui::Rounding::same(RADIUS_CONTROL);

        visuals.selection.bg_fill = Self::accent_subtle();
        visuals.selection.stroke = egui::Stroke::new(1.0_f32, Self::accent());
        // Sombra con desplazamiento y desenfoque: da altura a menús y paletas.
        // Color de los enlaces, por ejemplo «Continuar en la página n».
        visuals.hyperlink_color = Self::accent_text();
        visuals.popup_shadow = egui::Shadow {
            offset: egui::vec2(0.0, 8.0),
            blur: 24.0,
            spread: 0.0,
            color: Self::shadow_color(35, 120),
        };
        visuals.window_shadow = egui::Shadow {
            offset: egui::vec2(0.0, 10.0),
            blur: 28.0,
            spread: 0.0,
            color: Self::shadow_color(28, 110),
        };
        visuals.window_rounding = egui::Rounding::same(RADIUS_PANEL);
        visuals.menu_rounding = egui::Rounding::same(RADIUS_CARD);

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
        // Barras de desplazamiento flotantes, finas y silenciosas en reposo;
        // sin carril opaco para no competir con los paneles estrechos.
        style.spacing.scroll = egui::style::ScrollStyle {
            floating: true,
            bar_width: 6.0,
            floating_width: 3.5,
            floating_allocated_width: 0.0,
            handle_min_length: 44.0,
            bar_inner_margin: 2.0,
            bar_outer_margin: 2.0,
            foreground_color: true,
            dormant_background_opacity: 0.0,
            active_background_opacity: 0.0,
            interact_background_opacity: 0.0,
            dormant_handle_opacity: 0.22,
            active_handle_opacity: 0.42,
            interact_handle_opacity: 0.78,
        };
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
        visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, Self::border_card());
        visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, text_primary);
        visuals.widgets.hovered.rounding = egui::Rounding::same(RADIUS_CONTROL);

        visuals.widgets.active.bg_fill = Self::bg_active();
        visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, Self::border_strong());
        // En claro, el tirador de scroll flotante lee `active.fg_stroke`: si fuera
        // blanco desaparecería sobre el lienzo marfil. Los botones primarios fijan
        // su propio relleno y texto blanco explícitamente.
        visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, text_primary);
        visuals.widgets.active.rounding = egui::Rounding::same(RADIUS_CONTROL);
        // En claro la sombra pesa menos: el fondo ya es luminoso.
        visuals.hyperlink_color = Self::accent_text();
        visuals.popup_shadow = egui::Shadow {
            offset: egui::vec2(0.0, 8.0),
            blur: 20.0,
            spread: 0.0,
            color: Self::shadow_color(35, 120),
        };
        visuals.window_shadow = egui::Shadow {
            offset: egui::vec2(0.0, 10.0),
            blur: 24.0,
            spread: 0.0,
            color: Self::shadow_color(28, 110),
        };
        visuals.window_rounding = egui::Rounding::same(RADIUS_PANEL);
        visuals.menu_rounding = egui::Rounding::same(RADIUS_CARD);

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

/// Regla de 1 px en el borde izquierdo de un panel derecho.
pub fn left_rule(ui: &egui::Ui, margin: egui::Vec2) {
    let full = ui.max_rect().expand2(margin);
    ui.painter().vline(
        full.left() + 0.5,
        full.y_range(),
        egui::Stroke::new(1.0_f32, Theme::border_subtle()),
    );
}

/// Marco de tarjeta flotante redondeada compartido por paneles laterales (detalles,
/// previsualización de búsqueda, navegación de ajustes).
pub fn floating_panel_frame(inner_margin: egui::Margin) -> egui::Frame {
    let shadow_color = Theme::shadow_color(28, 120);
    egui::Frame::none()
        .fill(Theme::bg_surface())
        .stroke(egui::Stroke::new(1.0_f32, Theme::border_card()))
        .rounding(egui::Rounding::same(RADIUS_PANEL))
        .shadow(egui::Shadow {
            offset: egui::vec2(0.0, 6.0),
            blur: 18.0,
            spread: 0.0,
            color: shadow_color,
        })
        .inner_margin(inner_margin)
}

/// Reserva un canal derecho de 12 px para que la barra de scroll flotante no
/// roce botones ni separadores manteniendo la simetría visual del panel.
pub fn scroll_gutter(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::none()
        .inner_margin(egui::Margin {
            right: 12.0,
            ..Default::default()
        })
        .show(ui, add_contents);
}

/// Separador horizontal fino calibrado al ritmo de paneles y tarjetas.
pub fn hairline_divider(ui: &mut egui::Ui) {
    hairline_divider_spaced(ui, 12.0);
}

/// Separador horizontal fino con espacio vertical configurable arriba y abajo.
pub fn hairline_divider_spaced(ui: &mut egui::Ui, space: f32) {
    if space > 0.0 {
        ui.add_space(space);
    }
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 1.0), egui::Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        egui::Stroke::new(1.0_f32, Theme::border_subtle()),
    );
    if space > 0.0 {
        ui.add_space(space);
    }
}

const LAST_EXTERNAL_SCROLL_ID: &str = "__woffices_last_external_scroll";

/// Registra un desplazamiento gestionado fuera de `egui::InputState` (p. ej.
/// interceptado en `raw_input_hook` para `ScrollSpring`), de modo que los
/// tooltips no aparezcan a mitad de un scroll ni lancen `ControlFlow::Poll`.
pub fn note_external_scroll(ctx: &egui::Context) {
    let now = ctx.input(|input| input.time);
    ctx.data_mut(|data| data.insert_temp(egui::Id::new(LAST_EXTERNAL_SCROLL_ID), now));
}

/// Segundos transcurridos desde el último desplazamiento externo registrado.
#[must_use]
pub fn time_since_external_scroll(ctx: &egui::Context) -> f32 {
    let now = ctx.input(|input| input.time);
    ctx.data(|data| data.get_temp::<f64>(egui::Id::new(LAST_EXTERNAL_SCROLL_ID)))
        .map_or(f32::INFINITY, |prev| (now - prev).max(0.0) as f32)
}

/// Muestra un tooltip no interactivo junto al cursor sin capturar el puntero.
///
/// En `egui 0.29`, `Response::on_hover_text` crea un `Area` en `Order::Tooltip`
/// con `Sense::hover()`. Cuando el widget es grande (p. ej. una tarjeta de
/// biblioteca en una ventana estrecha o con escala HiDPI alta) y el tooltip se
/// coloca sobre el cursor, `hovered()` oscila `true ↔ false` cada fotograma y
/// fuerza repintados continuos a `0 ns` de espera.
pub fn non_interactive_hover_text(response: egui::Response, text: &str) -> egui::Response {
    if text.is_empty() || !response.enabled || !response.hovered() {
        return response;
    }
    let ctx = &response.ctx;
    if ctx.memory(egui::Memory::any_popup_open) {
        return response;
    }
    let (pointer_pos, has_pointer, time_since_scroll, time_since_click, time_since_move) = ctx
        .input(|i| {
            (
                i.pointer.hover_pos(),
                i.pointer.has_pointer(),
                i.time_since_last_scroll(),
                i.pointer.time_since_last_click(),
                i.pointer.time_since_last_movement(),
            )
        });
    if !has_pointer || pointer_pos.is_none() {
        return response;
    }
    // Igual que `egui`: no mostrar inmediatamente tras un clic en el widget.
    if time_since_click < time_since_move + 0.1 {
        return response;
    }
    let time_since_scroll = time_since_scroll.min(time_since_external_scroll(ctx));
    let delay = ctx.style().interaction.tooltip_delay;
    let time_since_interaction = time_since_scroll.min(time_since_move).min(time_since_click);
    if time_since_interaction < delay {
        let predicted = ctx.input(|i| i.predicted_dt).clamp(0.0, 0.033);
        let wait = (delay - time_since_interaction).max(0.020);
        ctx.request_repaint_after(std::time::Duration::from_secs_f32(predicted + wait));
        return response;
    }
    let max_width = (ctx.screen_rect().width() - 24.0).clamp(140.0, 340.0);
    show_non_interactive_tooltip_ui(ctx, response.id.with("ni_tooltip"), max_width, |ui| {
        ui.add(egui::Label::new(text).wrap());
    });
    response
}

/// Muestra un contenedor de tooltip en `Order::Tooltip` con `interactable(false)`
/// para que nunca intercepte el *hover* del widget subyacente.
pub fn show_non_interactive_tooltip_ui(
    ctx: &egui::Context,
    id: egui::Id,
    max_width: f32,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let Some(pointer_pos) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let screen_rect = ctx.screen_rect();
    let tip_size = ctx
        .memory(|m| m.area_rect(id))
        .map_or(egui::vec2(180.0, 28.0), |rect| rect.size());
    let margin = 6.0_f32;
    let below_y = pointer_pos.y + 18.0;
    let y = if below_y + tip_size.y <= screen_rect.bottom() - margin {
        below_y
    } else {
        (pointer_pos.y - tip_size.y - 10.0).max(screen_rect.top() + margin)
    };
    let x = (pointer_pos.x + 12.0).clamp(
        screen_rect.left() + margin,
        (screen_rect.right() - margin - tip_size.x).max(screen_rect.left() + margin),
    );

    let frame = egui::Frame::popup(&ctx.style());
    egui::Area::new(id)
        .order(egui::Order::Tooltip)
        .interactable(false)
        .movable(false)
        // Sin `fade_in`: en `egui 0.29`, `Area::fade_in` llama a `request_repaint()`
        // (`ControlFlow::Poll`), lo que bloquea la inercia de `WM_MOUSEWHEEL` en Windows.
        .fade_in(false)
        .constrain_to(screen_rect)
        .fixed_pos(egui::pos2(x, y))
        .show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_max_width(max_width);
                add_contents(ui);
            });
        });
}

#[derive(Clone, Copy)]
struct SmoothBoolState {
    target: bool,
    value: f32,
    last_time: f64,
}

/// Anima un booleano hacia `1.0` o `0.0` usando `request_repaint_after`
/// (`ControlFlow::WaitUntil`) en lugar de `ctx.animate_bool_with_time` (que
/// llama a `request_repaint()` / `ControlFlow::Poll` y hace que Windows/Alps
/// retenga la inercia de `WM_MOUSEWHEEL` mientras se desplazan tarjetas bajo
/// el cursor).
#[must_use]
pub fn animate_bool_smooth(ctx: &egui::Context, id: egui::Id, value: bool, duration: f32) -> f32 {
    if duration <= 0.0 {
        return f32::from(value);
    }
    let target_f = f32::from(value);
    let now = ctx.input(|input| input.time);
    let state_id = id.with("__smooth_bool");
    let mut state = ctx
        .data(|data| data.get_temp::<SmoothBoolState>(state_id))
        .unwrap_or(SmoothBoolState {
            target: value,
            value: target_f,
            last_time: now,
        });
    let dt = if state.target != value {
        state.target = value;
        0.0
    } else {
        ((now - state.last_time) as f32).clamp(0.0, 0.05)
    };
    state.last_time = now;
    let step = dt / duration;
    let diff = target_f - state.value;
    let animating = if diff.abs() <= step || diff.abs() < 0.001 {
        state.value = target_f;
        false
    } else {
        state.value += diff.signum() * step;
        true
    };
    ctx.data_mut(|data| data.insert_temp(state_id, state));
    if animating {
        let predicted = std::time::Duration::from_secs_f32(
            ctx.input(|input| input.predicted_dt).clamp(0.0, 0.033),
        );
        // Margen positivo tras `update()` para permanecer en `ControlFlow::WaitUntil`
        // y no activar `ControlFlow::Poll` en Windows.
        ctx.request_repaint_after(predicted.saturating_add(std::time::Duration::from_millis(14)));
    }
    state.value
}

/// Botón circular discreto de cierre (`×`) para cabeceras de paneles flotantes.
pub fn close_icon_button(ui: &mut egui::Ui, tooltip: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(28.0), egui::Sense::click());
    let response = non_interactive_hover_text(
        response.on_hover_cursor(egui::CursorIcon::PointingHand),
        tooltip,
    );
    let hover_t = animate_bool_smooth(
        ui.ctx(),
        response.id.with("hover"),
        response.hovered(),
        Theme::anim_time(0.12),
    );
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if hover_t > 0.0 {
            let fill = lerp_color(Color32::TRANSPARENT, Theme::bg_hover(), hover_t);
            painter.rect_filled(rect, egui::Rounding::same(RADIUS_PILL), fill);
        }
        if response.has_focus() {
            paint_focus_ring(painter, rect, egui::Rounding::same(RADIUS_PILL));
        }
        let icon_color = lerp_color(Theme::text_muted(), Theme::text_primary(), hover_t);
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            crate::icons::X,
            egui::FontId::proportional(13.5),
            icon_color,
        );
    }
    response.clicked()
}

/// Pastilla semántica con icono, texto y tinte suave (color + texto + forma).
pub fn semantic_pill(ui: &mut egui::Ui, icon: &str, label: &str, color: Color32) {
    let bg = lerp_color(Theme::bg_surface(), color, 0.12);
    let border = lerp_color(Theme::bg_surface(), color, 0.30);
    egui::Frame::none()
        .fill(bg)
        .stroke(egui::Stroke::new(1.0_f32, border))
        .rounding(egui::Rounding::same(RADIUS_PILL))
        .inner_margin(egui::Margin::symmetric(8.0, 3.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.label(RichText::new(icon).size(10.5).color(color));
                ui.label(Theme::semibold(label, 10.5).color(color));
            });
        });
}

/// Acción primaria sólida de panel con hover calibrado y anillo de foco visible.
pub fn panel_primary_button(ui: &mut egui::Ui, width: f32, label: &str) -> bool {
    ui.scope(|ui| {
        let visuals = ui.visuals_mut();
        visuals.widgets.inactive.weak_bg_fill = Theme::accent_fill();
        visuals.widgets.inactive.bg_fill = Theme::accent_fill();
        visuals.widgets.hovered.weak_bg_fill = Theme::accent_fill_hover();
        visuals.widgets.hovered.bg_fill = Theme::accent_fill_hover();
        visuals.widgets.active.weak_bg_fill = Theme::accent_fill_hover();
        visuals.widgets.active.bg_fill = Theme::accent_fill_hover();
        let button = egui::Button::new(Theme::semibold(label, 12.5).color(Color32::WHITE))
            .stroke(egui::Stroke::NONE)
            .rounding(egui::Rounding::same(RADIUS_CONTROL));
        let response = ui
            .add_sized([width, 36.0], button)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.has_focus() {
            paint_focus_ring(
                ui.painter(),
                response.rect,
                egui::Rounding::same(RADIUS_CONTROL),
            );
        }
        response.clicked()
    })
    .inner
}

/// Acción primaria sólida de panel con icono y etiqueta separados.
pub fn panel_primary_button_icon(ui: &mut egui::Ui, width: f32, icon: &str, label: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 36.0), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let fill = if response.is_pointer_button_down_on() || response.hovered() {
            Theme::accent_fill_hover()
        } else {
            Theme::accent_fill()
        };
        let rounding = egui::Rounding::same(RADIUS_CONTROL);
        let painter = ui.painter();
        painter.rect_filled(rect, rounding, fill);
        if response.has_focus() {
            paint_focus_ring(painter, rect, rounding);
        }
        let icon_galley = painter.layout_no_wrap(
            icon.to_owned(),
            egui::FontId::proportional(13.0),
            Color32::WHITE,
        );
        let label_galley =
            painter.layout_no_wrap(label.to_owned(), Theme::semibold_font(12.5), Color32::WHITE);
        let gap = 7.0_f32;
        let total_w = icon_galley.size().x + gap + label_galley.size().x;
        let start_x = rect.center().x - total_w * 0.5;
        let icon_pos = egui::pos2(start_x, rect.center().y - icon_galley.size().y * 0.5);
        let label_pos = egui::pos2(
            start_x + icon_galley.size().x + gap,
            rect.center().y - label_galley.size().y * 0.5,
        );
        painter.galley(icon_pos, icon_galley, Color32::WHITE);
        painter.galley(label_pos, label_galley, Color32::WHITE);
    }
    response.clicked()
}

/// Acción secundaria con contorno suave para paneles flotantes.
pub fn panel_secondary_button(ui: &mut egui::Ui, width: f32, label: &str) -> bool {
    let button = egui::Button::new(RichText::new(label).size(12.0).color(Theme::text_primary()))
        .fill(Theme::bg_card())
        .stroke(egui::Stroke::new(1.0_f32, Theme::border_subtle()))
        .rounding(egui::Rounding::same(RADIUS_CONTROL));
    let response = ui
        .add_sized([width, 32.0], button)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.has_focus() {
        paint_focus_ring(
            ui.painter(),
            response.rect,
            egui::Rounding::same(RADIUS_CONTROL),
        );
    }
    response.clicked()
}

/// Fila de acción ligera sin borde en reposo; evita la saturación de cajas apiladas.
pub fn panel_action_row(ui: &mut egui::Ui, width: f32, label: &str, color: Color32) -> bool {
    paint_panel_action_row(ui, width, None, label, color)
}

/// Fila de acción ligera con icono alineado en columna fija y etiqueta separada.
pub fn panel_action_row_icon(
    ui: &mut egui::Ui,
    width: f32,
    icon: &str,
    label: &str,
    color: Color32,
) -> bool {
    paint_panel_action_row(ui, width, Some(icon), label, color)
}

fn paint_panel_action_row(
    ui: &mut egui::Ui,
    width: f32,
    icon: Option<&str>,
    label: &str,
    color: Color32,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 30.0), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hover_t = animate_bool_smooth(
        ui.ctx(),
        response.id.with("hover"),
        response.hovered(),
        Theme::anim_time(0.12),
    );
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if hover_t > 0.0 {
            let fill = lerp_color(Color32::TRANSPARENT, Theme::bg_hover(), hover_t);
            painter.rect_filled(rect, egui::Rounding::same(RADIUS_CONTROL), fill);
        }
        if response.has_focus() {
            paint_focus_ring(painter, rect, egui::Rounding::same(RADIUS_CONTROL));
        }
        let text_color = if color == Theme::text_secondary() {
            lerp_color(Theme::text_secondary(), Theme::text_primary(), hover_t)
        } else {
            color
        };
        let label_x = if let Some(glyph) = icon {
            painter.text(
                egui::pos2(rect.left() + 17.0, rect.center().y),
                egui::Align2::CENTER_CENTER,
                glyph,
                egui::FontId::proportional(13.0),
                text_color,
            );
            rect.left() + 31.0
        } else {
            rect.left() + 10.0
        };
        painter.text(
            egui::pos2(label_x, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(12.0),
            text_color,
        );
    }
    response.clicked()
}

/// Celda de métrica abierta para retículas de metadatos dentro de paneles.
pub fn metric_cell(ui: &mut egui::Ui, width: f32, label: &str, value: &str, prominent: bool) {
    ui.allocate_ui_with_layout(
        egui::vec2(width, 0.0),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.set_min_width(width);
            ui.label(Theme::semibold(label, 9.0).color(Theme::text_muted()));
            ui.add_space(2.0);
            let text = if prominent {
                Theme::semibold(value, 13.5).color(Theme::text_primary())
            } else {
                RichText::new(value)
                    .size(11.5)
                    .monospace()
                    .color(Theme::text_secondary())
            };
            ui.add(egui::Label::new(text).truncate());
        },
    );
}

/// Tono semántico de cabecera y avisos dentro de un diálogo modal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModalTone {
    /// Acción informativa o de utilidad sin riesgo.
    Neutral,
    /// Acción principal alineada con el acento activo.
    Accent,
    /// Aviso o decisión que requiere atención (cambios sin guardar, duplicados).
    Warning,
    /// Acción destructiva o de sobrescritura de archivos.
    Danger,
}

impl ModalTone {
    fn color(self) -> Color32 {
        match self {
            Self::Neutral => Theme::text_secondary(),
            Self::Accent => Theme::accent_text(),
            Self::Warning => Theme::warning(),
            Self::Danger => Theme::danger(),
        }
    }

    fn badge_colors(self) -> (Color32, Color32) {
        match self {
            Self::Neutral => (Theme::bg_subtle(), Theme::border_subtle()),
            other => {
                let c = other.color();
                (
                    lerp_color(Theme::bg_card(), c, 0.13),
                    lerp_color(Theme::bg_card(), c, 0.30),
                )
            }
        }
    }
}

/// Configuración visual de un diálogo modal unificado.
#[derive(Clone, Copy, Debug)]
pub struct ModalConfig<'a> {
    /// Identificador único de la capa y del velo en `egui`.
    pub id: &'a str,
    /// Título breve mostrado en la cabecera.
    pub title: &'a str,
    /// Icono Phosphor Regular de `crate::icons`.
    pub icon: &'a str,
    /// Tono semántico de la insignia de cabecera.
    pub tone: ModalTone,
    /// Ancho preferido en puntos lógicos (se acota al viewport si hace falta).
    pub width: f32,
}

/// Dibuja un diálogo modal centrado con velo atenuado, tarjeta elevada, cabecera
/// con insignia de icono + botón de cierre y soporte de `Escape`.
///
/// Devuelve `true` si el usuario solicitó cerrar mediante la `×` o `Escape`.
/// El velo se sitúa en `Order::Middle` para bloquear clics en la interfaz base
/// sin poder tapar nunca la tarjeta (`Order::Foreground`) ni los desplegables
/// (`ComboBox`) que se abren desde dentro del propio modal.
pub fn modal_dialog(
    ctx: &egui::Context,
    cfg: ModalConfig<'_>,
    add_contents: impl FnOnce(&mut egui::Ui),
) -> bool {
    let screen = ctx.screen_rect();
    let backdrop_resp = egui::Area::new(egui::Id::new(("modal_backdrop", cfg.id)))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
            ui.painter()
                .rect_filled(rect, egui::Rounding::ZERO, Theme::shadow_color(95, 155));
        })
        .response;
    ctx.move_to_top(backdrop_resp.layer_id);

    let max_width = (screen.width() - 32.0).max(280.0);
    let width = cfg.width.min(max_width);
    let mut close_requested = false;

    egui::Area::new(egui::Id::new(("modal_card", cfg.id)))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .constrain(true)
        .show(ctx, |ui| {
            let frame = egui::Frame::none()
                .fill(Theme::bg_card())
                .stroke(egui::Stroke::new(1.0_f32, Theme::border_card()))
                .rounding(egui::Rounding::same(RADIUS_PANEL))
                .shadow(egui::Shadow {
                    offset: egui::vec2(0.0, 14.0),
                    blur: 36.0,
                    spread: 0.0,
                    color: Theme::shadow_color(52, 160),
                })
                .inner_margin(egui::Margin::ZERO)
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.set_max_width(width);
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;

                    // Cabecera: insignia de icono + título alineado a la izquierda + ×
                    egui::Frame::none()
                        .inner_margin(egui::Margin {
                            left: 22.0,
                            right: 16.0,
                            top: 18.0,
                            bottom: 14.0,
                        })
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 12.0;
                                let (badge_bg, badge_border) = cfg.tone.badge_colors();
                                let (badge_rect, _) = ui.allocate_exact_size(
                                    egui::Vec2::splat(30.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().rect(
                                    badge_rect,
                                    egui::Rounding::same(RADIUS_CONTROL),
                                    badge_bg,
                                    egui::Stroke::new(1.0_f32, badge_border),
                                );
                                ui.painter().text(
                                    badge_rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    cfg.icon,
                                    egui::FontId::proportional(15.0),
                                    cfg.tone.color(),
                                );

                                let title_max = (ui.available_width() - 36.0).max(120.0);
                                ui.allocate_ui_with_layout(
                                    egui::vec2(title_max, 0.0),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                Theme::display_bold(cfg.title, 15.5)
                                                    .color(Theme::text_primary()),
                                            )
                                            .wrap(),
                                        );
                                    },
                                );

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if close_icon_button(
                                            ui,
                                            crate::i18n::tr("Cerrar (Esc)", "Close (Esc)"),
                                        ) {
                                            close_requested = true;
                                        }
                                    },
                                );
                            });
                        });

                    add_contents(ui);
                });

            paint_top_highlight(ui.painter(), frame.response.rect, RADIUS_PANEL);
        });

    let escape_pressed = !ctx.memory(egui::Memory::any_popup_open)
        && ctx.input(|i| i.key_pressed(egui::Key::Escape));
    close_requested || escape_pressed
}

/// Cuerpo interior con márgenes y ritmo vertical consistentes para [`modal_dialog`].
pub fn modal_body(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::none()
        .inner_margin(egui::Margin {
            left: 22.0,
            right: 22.0,
            top: 2.0,
            bottom: 18.0,
        })
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 10.0);
            add_contents(ui);
        });
}

/// Pie separado con regla superior y fondo sutil para las acciones del modal.
///
/// `add_left` aloja acciones destructivas o auxiliares (p. ej. *Descartar* o
/// *Eliminar…*). `add_right` se distribuye de derecha a izquierda: pon primero
/// la acción primaria (quedará más a la derecha) y después *Cancelar*.
pub fn modal_footer(
    ui: &mut egui::Ui,
    add_left: impl FnOnce(&mut egui::Ui),
    add_right: impl FnOnce(&mut egui::Ui),
) {
    hairline_divider_spaced(ui, 0.0);
    let inner_radius = (RADIUS_PANEL - 1.0).max(0.0);
    egui::Frame::none()
        .fill(Theme::bg_subtle())
        .rounding(egui::Rounding {
            nw: 0.0,
            ne: 0.0,
            sw: inner_radius,
            se: inner_radius,
        })
        .outer_margin(egui::Margin {
            left: 1.0,
            right: 1.0,
            top: 0.0,
            bottom: 1.0,
        })
        .inner_margin(egui::Margin::symmetric(20.0, 12.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                add_left(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    add_right(ui);
                });
            });
        });
}

/// Bloque de aviso suave (color + icono + texto) dentro de un modal.
pub fn modal_callout(ui: &mut egui::Ui, tone: ModalTone, icon: &str, text: &str) {
    let (bg, border, text_color, icon_color) = match tone {
        ModalTone::Neutral => (
            Theme::bg_subtle(),
            Theme::border_subtle(),
            Theme::text_secondary(),
            Theme::text_secondary(),
        ),
        other => {
            let c = other.color();
            (
                lerp_color(Theme::bg_card(), c, 0.09),
                lerp_color(Theme::bg_card(), c, 0.25),
                c,
                c,
            )
        }
    };
    egui::Frame::none()
        .fill(bg)
        .stroke(egui::Stroke::new(1.0_f32, border))
        .rounding(egui::Rounding::same(RADIUS_CONTROL))
        .inner_margin(egui::Margin::symmetric(12.0, 9.0))
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.label(RichText::new(icon).size(13.5).color(icon_color));
                ui.add(egui::Label::new(RichText::new(text).size(11.5).color(text_color)).wrap());
            });
        });
}

/// Botón primario sólido del pie de modal (texto blanco sobre `ACCENT_FILL`).
pub fn modal_primary_button(ui: &mut egui::Ui, label: &str) -> bool {
    modal_primary_button_enabled(ui, true, label)
}

/// Variante habilitable del botón primario de modal.
pub fn modal_primary_button_enabled(ui: &mut egui::Ui, enabled: bool, label: &str) -> bool {
    ui.scope(|ui| {
        let visuals = ui.visuals_mut();
        visuals.widgets.inactive.weak_bg_fill = Theme::accent_fill();
        visuals.widgets.inactive.bg_fill = Theme::accent_fill();
        visuals.widgets.hovered.weak_bg_fill = Theme::accent_fill_hover();
        visuals.widgets.hovered.bg_fill = Theme::accent_fill_hover();
        visuals.widgets.active.weak_bg_fill = Theme::accent_fill_hover();
        visuals.widgets.active.bg_fill = Theme::accent_fill_hover();
        let text_color = if enabled {
            Color32::WHITE
        } else {
            Theme::text_muted()
        };
        let fill = if enabled {
            Theme::accent_fill()
        } else {
            Theme::bg_hover()
        };
        let button = egui::Button::new(Theme::semibold(label, 12.5).color(text_color))
            .fill(fill)
            .stroke(egui::Stroke::NONE)
            .rounding(egui::Rounding::same(RADIUS_CONTROL))
            .min_size(egui::vec2(0.0, 34.0));
        let response = ui.add_enabled(enabled, button);
        let response = if enabled {
            response.on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            response
        };
        if response.has_focus() {
            paint_focus_ring(
                ui.painter(),
                response.rect,
                egui::Rounding::same(RADIUS_CONTROL),
            );
        }
        response.clicked()
    })
    .inner
}

/// Botón secundario con superficie de tarjeta y contorno sutil para pies de modal.
pub fn modal_secondary_button(ui: &mut egui::Ui, label: &str) -> bool {
    let button = egui::Button::new(RichText::new(label).size(12.5).color(Theme::text_primary()))
        .fill(Theme::bg_card())
        .stroke(egui::Stroke::new(1.0_f32, Theme::border_card()))
        .rounding(egui::Rounding::same(RADIUS_CONTROL))
        .min_size(egui::vec2(0.0, 34.0));
    let response = ui
        .add(button)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.has_focus() {
        paint_focus_ring(
            ui.painter(),
            response.rect,
            egui::Rounding::same(RADIUS_CONTROL),
        );
    }
    response.clicked()
}

/// Botón destructivo de modal: sólido (`filled = true`, blanco sobre `DANGER_FILL`)
/// o discreto delineado (`filled = false`, texto `DANGER` para la zona izquierda).
pub fn modal_danger_button(ui: &mut egui::Ui, label: &str, filled: bool) -> bool {
    ui.scope(|ui| {
        let danger = Theme::danger();
        let (fill, hover_fill, stroke, text_color) = if filled {
            let fill = Theme::danger_fill();
            (
                fill,
                lerp_color(fill, Color32::BLACK, 0.14),
                egui::Stroke::NONE,
                Color32::WHITE,
            )
        } else {
            (
                Color32::TRANSPARENT,
                lerp_color(Theme::bg_subtle(), danger, 0.12),
                egui::Stroke::new(1.0_f32, lerp_color(Theme::bg_subtle(), danger, 0.35)),
                danger,
            )
        };
        let visuals = ui.visuals_mut();
        visuals.widgets.inactive.weak_bg_fill = fill;
        visuals.widgets.inactive.bg_fill = fill;
        visuals.widgets.hovered.weak_bg_fill = hover_fill;
        visuals.widgets.hovered.bg_fill = hover_fill;
        visuals.widgets.active.weak_bg_fill = hover_fill;
        visuals.widgets.active.bg_fill = hover_fill;
        let text = if filled {
            Theme::semibold(label, 12.5).color(text_color)
        } else {
            RichText::new(label).size(12.5).color(text_color)
        };
        let button = egui::Button::new(text)
            .fill(fill)
            .stroke(stroke)
            .rounding(egui::Rounding::same(RADIUS_CONTROL))
            .min_size(egui::vec2(0.0, 34.0));
        let response = ui
            .add(button)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.has_focus() {
            paint_focus_ring(
                ui.painter(),
                response.rect,
                egui::Rounding::same(RADIUS_CONTROL),
            );
        }
        response.clicked()
    })
    .inner
}

/// Colores de una paleta completa.
///
/// Existe dos veces, clara y oscura, para que ninguna vista tenga que saber en
/// qué tema está: pide el token y recibe el color correcto.
pub struct Tokens {
    pub bg_canvas: Color32,
    pub bg_reader: Color32,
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
    bg_reader: Theme::BG_READER,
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

/// Paleta oscura cálida («Noche cálida»): carbón espresso calibrado para
/// sesiones prolongadas de lectura nocturna sin frialdad azulada.
pub(crate) const WARM_DARK_TOKENS: Tokens = Tokens {
    bg_reader: Color32::from_rgb(0x0d, 0x0b, 0x09),
    bg_canvas: Color32::from_rgb(0x12, 0x10, 0x0d),
    bg_surface: Color32::from_rgb(0x18, 0x15, 0x11),
    bg_card: Color32::from_rgb(0x20, 0x1c, 0x16),
    bg_subtle: Color32::from_rgb(0x28, 0x22, 0x1b),
    bg_hover: Color32::from_rgb(0x31, 0x2a, 0x21),
    bg_active: Color32::from_rgb(0x3a, 0x31, 0x27),
    border_subtle: Color32::from_rgb(0x33, 0x2b, 0x22),
    border_card: Color32::from_rgb(0x42, 0x38, 0x2c),
    border_strong: Color32::from_rgb(0x58, 0x4a, 0x3b),
    text_primary: Color32::from_rgb(0xf2, 0xec, 0xe1),
    text_secondary: Color32::from_rgb(0xc2, 0xb7, 0xa6),
    text_muted: Color32::from_rgb(0x9a, 0x8e, 0x7e),
    accent: Color32::from_rgb(0xd4, 0x8a, 0x2a),
    accent_fill: Color32::from_rgb(0x9a, 0x5a, 0x13),
    accent_fill_hover: Color32::from_rgb(0x7d, 0x47, 0x0d),
    accent_text: Color32::from_rgb(0xf0, 0xb8, 0x6e),
    accent_subtle: Color32::from_rgba_premultiplied(36, 24, 10, 44),
    focus: Color32::from_rgb(0xf6, 0xcf, 0x99),
    badge_bg: Color32::from_rgb(0x24, 0x1f, 0x19),
    success: Color32::from_rgb(0x4a, 0xd4, 0x9c),
    warning: Color32::from_rgb(0xf2, 0xbe, 0x54),
    danger: Color32::from_rgb(0xf4, 0x82, 0x78),
    danger_fill: Color32::from_rgb(0xa8, 0x24, 0x20),
};

/// Dibuja una línea de luz superior direccional de 1 px en modales y tarjetas flotantes.
///
/// Aporta relieve físico discreto sin glassmorphism ni halos de color.
pub fn paint_top_highlight(painter: &egui::Painter, rect: egui::Rect, rounding: f32) {
    let color = if Theme::is_light_mode() {
        Color32::from_rgba_unmultiplied(255, 255, 255, 110)
    } else if Theme::is_warm_dark() {
        Color32::from_rgba_unmultiplied(255, 242, 222, 16)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 14)
    };
    let inset = rounding.clamp(4.0, 20.0);
    if rect.width() > inset * 2.0 + 8.0 {
        painter.hline(
            (rect.left() + inset)..=(rect.right() - inset),
            rect.top() + 0.5,
            egui::Stroke::new(1.0_f32, color),
        );
    }
}

/// Paleta clara. Mantiene los mismos pares de contraste que la oscura.
pub(crate) const LIGHT_TOKENS: Tokens = Tokens {
    // Valores de `estudio-apariencia.md` §4.2: lienzo cálido, no blanco puro.
    bg_canvas: Color32::from_rgb(0xf6, 0xf5, 0xf2),
    bg_reader: Color32::from_rgb(0xeb, 0xe7, 0xdf),
    bg_surface: Color32::from_rgb(0xff, 0xff, 0xfe),
    bg_card: Color32::from_rgb(0xfc, 0xfb, 0xf9),
    bg_subtle: Color32::from_rgb(0xee, 0xed, 0xe9),
    bg_hover: Color32::from_rgb(0xe6, 0xe4, 0xde),
    bg_active: Color32::from_rgb(0xdd, 0xda, 0xd2),
    border_subtle: Color32::from_rgb(0xdd, 0xda, 0xd3),
    border_card: Color32::from_rgb(0xce, 0xca, 0xc1),
    border_strong: Color32::from_rgb(0xb0, 0xab, 0xa0),
    text_primary: Color32::from_rgb(0x1a, 0x1c, 0x20),
    text_secondary: Color32::from_rgb(0x4a, 0x4d, 0x55),
    text_muted: Color32::from_rgb(0x5e, 0x62, 0x6b),
    accent: Color32::from_rgb(0x25, 0x63, 0xeb),
    accent_fill: Color32::from_rgb(0x25, 0x63, 0xeb),
    accent_fill_hover: Color32::from_rgb(0x1d, 0x4e, 0xd8),
    accent_text: Color32::from_rgb(0x1d, 0x4e, 0xd8),
    accent_subtle: Color32::from_rgba_premultiplied(4, 12, 28, 30),
    focus: Color32::from_rgb(0x1d, 0x4e, 0xd8),
    badge_bg: Color32::from_rgb(0xee, 0xed, 0xe9),
    success: Color32::from_rgb(0x04, 0x78, 0x57),
    warning: Color32::from_rgb(0x92, 0x40, 0x0e),
    danger: Color32::from_rgb(0xb9, 0x1c, 0x1c),
    danger_fill: Color32::from_rgb(0xb9, 0x1c, 0x1c),
};

/// Etiqueta del tema de hoja. La presentación vive en la UI, no en el dominio.
#[must_use]
pub fn reader_theme_label(theme: ReaderTheme) -> &'static str {
    match theme {
        ReaderTheme::Light => crate::i18n::tr("Claro (original)", "Light (original)"),
        ReaderTheme::DarkSoft => crate::i18n::tr("Oscuro suave", "Soft dark"),
        ReaderTheme::DarkInverted => crate::i18n::tr("Oscuro invertido", "Inverted dark"),
        ReaderTheme::Sepia => crate::i18n::tr("Sepia cálido", "Warm sepia"),
    }
}

/// Par `(papel, borde)` representativo de cada tema de lectura para muestras y esqueletos.
#[must_use]
pub const fn paper_swatch(theme: ReaderTheme) -> (Color32, Color32) {
    match theme {
        ReaderTheme::Light => (
            Color32::from_rgb(0xf8, 0xf6, 0xf1),
            Color32::from_rgb(0xd8, 0xd3, 0xc8),
        ),
        ReaderTheme::Sepia => (
            Color32::from_rgb(0xef, 0xdf, 0xc2),
            Color32::from_rgb(0xc9, 0xb5, 0x91),
        ),
        ReaderTheme::DarkSoft => (
            Color32::from_rgb(0x22, 0x25, 0x2b),
            Color32::from_rgb(0x3a, 0x40, 0x4c),
        ),
        ReaderTheme::DarkInverted => (
            Color32::from_rgb(0x10, 0x12, 0x17),
            Color32::from_rgb(0x2e, 0x34, 0x42),
        ),
    }
}

/// Dibuja el anillo de foco accesible de 2 px cuando un control tiene el foco de teclado.
pub fn paint_focus_ring(painter: &egui::Painter, rect: egui::Rect, rounding: egui::Rounding) {
    painter.rect_stroke(
        rect.expand(1.5),
        rounding,
        egui::Stroke::new(2.0_f32, Theme::focus()),
    );
}

/// Botón estilizado sin borde ni caja pesada en reposo (*ghost button*).
///
/// Muestra superficie al pasar el cursor, estado activo con tinte de acento y
/// anillo de foco de 2 px al navegar con `Tab`.
pub fn ghost_button(ui: &mut egui::Ui, label: impl Into<String>, active: bool) -> egui::Response {
    let text_color = if active {
        Theme::accent_text()
    } else {
        Theme::text_primary()
    };
    let fill = if active {
        Theme::accent_subtle()
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if active {
        egui::Stroke::new(1.0_f32, Theme::accent())
    } else {
        egui::Stroke::NONE
    };
    let button = egui::Button::new(egui::RichText::new(label).size(12.0).color(text_color))
        .fill(fill)
        .stroke(stroke)
        .rounding(egui::Rounding::same(RADIUS_CONTROL));
    let response = ui
        .add(button)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.has_focus() {
        paint_focus_ring(
            ui.painter(),
            response.rect,
            egui::Rounding::same(RADIUS_CONTROL),
        );
    }
    response
}

/// Insignia monoespaciada discreta para atajos de teclado (`Ctrl K`, `Esc`).
pub fn kbd_pill(ui: &mut egui::Ui, shortcut: &str) {
    egui::Frame::none()
        .fill(Theme::bg_card())
        .stroke(egui::Stroke::new(1.0_f32, Theme::border_subtle()))
        .rounding(egui::Rounding::same(RADIUS_SM))
        .inner_margin(egui::Margin::symmetric(5.0, 1.5))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(shortcut)
                    .size(9.5)
                    .monospace()
                    .color(Theme::text_muted()),
            );
        });
}

/// Marco estilizado para menús contextuales flotantes.
pub fn context_menu_frame() -> egui::Frame {
    let shadow_color = Theme::shadow_color(32, 140);
    egui::Frame::none()
        .fill(Theme::bg_surface())
        .stroke(egui::Stroke::new(1.0_f32, Theme::border_card()))
        .rounding(egui::Rounding::same(RADIUS_CARD))
        .shadow(egui::Shadow {
            offset: egui::vec2(0.0, 8.0),
            blur: 22.0,
            spread: 0.0,
            color: shadow_color,
        })
        .inner_margin(egui::Margin::same(6.0))
}

/// Popover anclado bajo un widget con la misma superficie, borde, radio,
/// sombra y padding que [`context_menu_frame`], preservando el cierre limpio
/// de `egui::popup::popup_below_widget`.
pub fn styled_popup_below_widget<R>(
    ui: &mut egui::Ui,
    popup_id: egui::Id,
    widget_response: &egui::Response,
    close_behavior: egui::PopupCloseBehavior,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<R> {
    ui.scope(|ui| {
        let style = ui.style_mut();
        style.spacing.window_margin = egui::Margin::same(6.0);
        style.visuals.window_fill = Theme::bg_surface();
        style.visuals.window_stroke = egui::Stroke::new(1.0_f32, Theme::border_card());
        style.visuals.menu_rounding = egui::Rounding::same(RADIUS_CARD);
        style.visuals.popup_shadow = egui::Shadow {
            offset: egui::vec2(0.0, 8.0),
            blur: 22.0,
            spread: 0.0,
            color: Theme::shadow_color(32, 140),
        };
        egui::popup::popup_below_widget(ui, popup_id, widget_response, close_behavior, add_contents)
    })
    .inner
}

/// Fila de menú contextual con icono Phosphor, etiqueta y atajo opcional.
pub fn context_menu_item(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    shortcut: Option<&str>,
    enabled: bool,
) -> bool {
    context_menu_item_tipped(ui, icon, label, shortcut, enabled, None)
}

/// Fila de menú contextual con explicación opcional al pasar el cursor.
pub fn context_menu_item_tipped(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    shortcut: Option<&str>,
    enabled: bool,
    tooltip: Option<&str>,
) -> bool {
    let width = ui.available_width().clamp(196.0, 288.0);
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 30.0), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    let response = if let Some(text) = tooltip {
        response.on_hover_text(text)
    } else {
        response
    };

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if enabled && response.hovered() {
            painter.rect_filled(
                rect,
                egui::Rounding::same(RADIUS_CONTROL),
                Theme::bg_hover(),
            );
        }
        if enabled && response.has_focus() {
            paint_focus_ring(painter, rect, egui::Rounding::same(RADIUS_CONTROL));
        }

        let icon_color = if enabled {
            Theme::text_secondary()
        } else {
            Theme::text_muted()
        };
        let text_color = if enabled {
            Theme::text_primary()
        } else {
            Theme::text_muted()
        };

        painter.text(
            egui::pos2(rect.left() + 10.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            icon,
            egui::FontId::proportional(13.5),
            icon_color,
        );
        painter.text(
            egui::pos2(rect.left() + 32.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(12.5),
            text_color,
        );
        if let Some(keys) = shortcut {
            painter.text(
                egui::pos2(rect.right() - 10.0, rect.center().y),
                egui::Align2::RIGHT_CENTER,
                keys,
                egui::FontId::monospace(10.0),
                Theme::text_muted(),
            );
        }
    }

    enabled && response.clicked()
}

/// Mezcla lineal entre dos colores (0.0 = `a`, 1.0 = `b`).
#[must_use]
pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    Color32::from_rgba_unmultiplied(
        (f32::from(a.r()) * inv + f32::from(b.r()) * t).round() as u8,
        (f32::from(a.g()) * inv + f32::from(b.g()) * t).round() as u8,
        (f32::from(a.b()) * inv + f32::from(b.b()) * t).round() as u8,
        (f32::from(a.a()) * inv + f32::from(b.a()) * t).round() as u8,
    )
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

    fn blend_premultiplied_over(overlay: Color32, background: Color32) -> Color32 {
        let inv = 1.0 - f32::from(overlay.a()) / 255.0;
        let r = (f32::from(overlay.r()) + f32::from(background.r()) * inv).round() as u8;
        let g = (f32::from(overlay.g()) + f32::from(background.g()) * inv).round() as u8;
        let b = (f32::from(overlay.b()) + f32::from(background.b()) * inv).round() as u8;
        Color32::from_rgb(r, g, b)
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
            Theme::TEXT_PRIMARY,
            Theme::BG_READER,
            7.0,
            "primario/reader",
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
        assert_contrast(Theme::TEXT_MUTED, Theme::BG_SUBTLE, 4.5, "muted/sutil");
        assert_contrast(
            Theme::TEXT_SECONDARY,
            Theme::BG_SUBTLE,
            4.5,
            "secundario/sutil",
        );
        assert_contrast(Theme::ACCENT, Theme::BG_CANVAS, 4.5, "acento/canvas");
        assert_contrast(
            Theme::ACCENT_TEXT,
            Theme::BG_CANVAS,
            4.5,
            "acento texto/canvas",
        );
        assert_contrast(
            Theme::ACCENT_TEXT,
            Theme::BG_SUBTLE,
            4.5,
            "acento texto/sutil",
        );
        let accent_on_surface = blend_premultiplied_over(Theme::ACCENT_SUBTLE, Theme::BG_SURFACE);
        assert_contrast(
            Theme::ACCENT_TEXT,
            accent_on_surface,
            4.5,
            "acento texto/acento sutil (superficie)",
        );
        let accent_on_card = blend_premultiplied_over(Theme::ACCENT_SUBTLE, Theme::BG_CARD);
        assert_contrast(
            Theme::ACCENT_TEXT,
            accent_on_card,
            4.5,
            "acento texto/acento sutil (tarjeta)",
        );
        for (name, color) in [
            ("éxito", Theme::SUCCESS),
            ("aviso", Theme::WARNING),
            ("peligro", Theme::DANGER),
            ("muted", Theme::TEXT_MUTED),
        ] {
            let pill_bg = lerp_color(Theme::BG_SURFACE, color, 0.12);
            assert_contrast(color, pill_bg, 4.5, &format!("pastilla oscura: {name}"));
        }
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
        assert_contrast(light.text_muted, light.bg_subtle, 4.5, "claro: muted/sutil");
        assert_contrast(
            light.text_secondary,
            light.bg_subtle,
            4.5,
            "claro: secundario/sutil",
        );
        assert_contrast(
            light.accent_text,
            light.bg_card,
            4.5,
            "claro: acento texto/tarjeta",
        );
        assert_contrast(
            light.accent_text,
            light.bg_subtle,
            4.5,
            "claro: acento texto/sutil",
        );
        let accent_on_surface = blend_premultiplied_over(light.accent_subtle, light.bg_surface);
        assert_contrast(
            light.accent_text,
            accent_on_surface,
            4.5,
            "claro: acento texto/acento sutil (superficie)",
        );
        let accent_on_card = blend_premultiplied_over(light.accent_subtle, light.bg_card);
        assert_contrast(
            light.accent_text,
            accent_on_card,
            4.5,
            "claro: acento texto/acento sutil (tarjeta)",
        );
        for (name, color) in [
            ("éxito", light.success),
            ("aviso", light.warning),
            ("peligro", light.danger),
            ("muted", light.text_muted),
        ] {
            let pill_bg = lerp_color(light.bg_surface, color, 0.12);
            assert_contrast(color, pill_bg, 4.5, &format!("pastilla clara: {name}"));
        }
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
    fn dark_surfaces_stay_deep_and_ordered() {
        let luminance = |c: Color32| {
            0.2126 * f32::from(c.r()) + 0.7152 * f32::from(c.g()) + 0.0722 * f32::from(c.b())
        };
        assert!(luminance(Theme::BG_READER) < luminance(Theme::BG_CANVAS));
        assert!(luminance(Theme::BG_CANVAS) < luminance(Theme::BG_SURFACE));
        assert!(luminance(Theme::BG_SURFACE) < luminance(Theme::BG_CARD));
        assert!(luminance(Theme::BG_CARD) < luminance(Theme::BG_SUBTLE));
        assert!(luminance(Theme::BG_SUBTLE) < luminance(Theme::BG_HOVER));
        assert!(luminance(Theme::BG_HOVER) < luminance(Theme::BG_ACTIVE));
        assert!(luminance(Theme::BG_CANVAS) < 12.0);
    }

    #[test]
    fn white_is_never_used_on_the_ui_accent() {
        // El estudio lo marca explícitamente: blanco sobre #3b82f6 no cumple AA.
        let ratio = contrast_ratio(Color32::WHITE, Theme::ACCENT);
        assert!(ratio < 4.5, "blanco/acento dio {ratio:.2}:1");
    }

    #[test]
    fn all_accent_presets_meet_wcag_aa_or_aaa() {
        for preset in AccentPreset::ALL {
            let name = accent_preset_label(preset);
            let dark = accent_colors(preset, false);
            assert_contrast(
                dark.accent,
                Theme::BG_CANVAS,
                4.5,
                &format!("{name} oscuro: acento/canvas"),
            );
            assert_contrast(
                dark.accent_text,
                Theme::BG_CANVAS,
                4.5,
                &format!("{name} oscuro: texto/canvas"),
            );
            assert_contrast(
                dark.accent_text,
                Theme::BG_SUBTLE,
                4.5,
                &format!("{name} oscuro: texto/sutil"),
            );
            let dark_on_surface = blend_premultiplied_over(dark.accent_subtle, Theme::BG_SURFACE);
            assert_contrast(
                dark.accent_text,
                dark_on_surface,
                4.5,
                &format!("{name} oscuro: texto/acento sutil (superficie)"),
            );
            let dark_on_card = blend_premultiplied_over(dark.accent_subtle, Theme::BG_CARD);
            assert_contrast(
                dark.accent_text,
                dark_on_card,
                4.5,
                &format!("{name} oscuro: texto/acento sutil (tarjeta)"),
            );
            assert_contrast(
                dark.focus,
                Theme::BG_CANVAS,
                7.0,
                &format!("{name} oscuro: foco/canvas"),
            );
            assert_contrast(
                Color32::WHITE,
                dark.accent_fill,
                4.5,
                &format!("{name} oscuro: blanco/fill"),
            );
            assert_contrast(
                Color32::WHITE,
                dark.accent_fill_hover,
                4.5,
                &format!("{name} oscuro: blanco/hover"),
            );

            let light = accent_colors(preset, true);
            assert_contrast(
                light.accent_text,
                LIGHT_TOKENS.bg_card,
                4.5,
                &format!("{name} claro: texto/tarjeta"),
            );
            assert_contrast(
                light.accent_text,
                LIGHT_TOKENS.bg_subtle,
                4.5,
                &format!("{name} claro: texto/sutil"),
            );
            let light_on_surface =
                blend_premultiplied_over(light.accent_subtle, LIGHT_TOKENS.bg_surface);
            assert_contrast(
                light.accent_text,
                light_on_surface,
                4.5,
                &format!("{name} claro: texto/acento sutil (superficie)"),
            );
            let light_on_card = blend_premultiplied_over(light.accent_subtle, LIGHT_TOKENS.bg_card);
            assert_contrast(
                light.accent_text,
                light_on_card,
                4.5,
                &format!("{name} claro: texto/acento sutil (tarjeta)"),
            );
            assert_contrast(
                Color32::WHITE,
                light.accent_fill,
                4.5,
                &format!("{name} claro: blanco/fill"),
            );
            assert_contrast(
                Color32::WHITE,
                light.accent_fill_hover,
                4.5,
                &format!("{name} claro: blanco/hover"),
            );
        }
    }

    #[test]
    fn active_scroll_handle_contrasts_with_every_ui_surface() {
        let ctx = egui::Context::default();
        for (label, light, warm, bg) in [
            ("Obsidiana", false, false, DARK_TOKENS.bg_canvas),
            ("Noche cálida", false, true, WARM_DARK_TOKENS.bg_canvas),
            ("Papel claro", true, false, LIGHT_TOKENS.bg_canvas),
        ] {
            Theme::set_light_mode(light);
            Theme::set_warm_dark(warm);
            Theme::apply(&ctx);
            let style = ctx.style();
            let handle = if style.spacing.scroll.foreground_color {
                style.visuals.widgets.active.fg_stroke.color
            } else {
                style.visuals.widgets.active.bg_fill
            };
            assert_contrast(
                handle,
                bg,
                4.5,
                &format!("{label}: tirador activo de scroll sobre canvas"),
            );
            assert!(style.spacing.scroll.floating_width >= 3.5);
            assert!(style.spacing.scroll.handle_min_length >= 40.0);
        }
        Theme::set_light_mode(false);
        Theme::set_warm_dark(false);
    }

    #[test]
    fn warm_dark_pairs_meet_wcag_aa_or_aaa() {
        assert_contrast(
            WARM_DARK_TOKENS.text_primary,
            WARM_DARK_TOKENS.bg_canvas,
            7.0,
            "noche cálida: primario/canvas",
        );
        assert_contrast(
            WARM_DARK_TOKENS.text_primary,
            WARM_DARK_TOKENS.bg_reader,
            7.0,
            "noche cálida: primario/reader",
        );
        assert_contrast(
            WARM_DARK_TOKENS.text_secondary,
            WARM_DARK_TOKENS.bg_card,
            7.0,
            "noche cálida: secundario/tarjeta",
        );
        assert_contrast(
            WARM_DARK_TOKENS.text_muted,
            WARM_DARK_TOKENS.bg_surface,
            4.5,
            "noche cálida: muted/superficie",
        );
        assert_contrast(
            WARM_DARK_TOKENS.text_muted,
            WARM_DARK_TOKENS.bg_subtle,
            4.5,
            "noche cálida: muted/sutil",
        );
        assert_contrast(
            WARM_DARK_TOKENS.success,
            WARM_DARK_TOKENS.bg_surface,
            4.5,
            "noche cálida: success/superficie",
        );
        assert_contrast(
            WARM_DARK_TOKENS.warning,
            WARM_DARK_TOKENS.bg_surface,
            4.5,
            "noche cálida: warning/superficie",
        );
        assert_contrast(
            WARM_DARK_TOKENS.danger,
            WARM_DARK_TOKENS.bg_surface,
            4.5,
            "noche cálida: danger/superficie",
        );
        for preset in AccentPreset::ALL {
            let dark = accent_colors(preset, false);
            assert_contrast(
                dark.accent_text,
                WARM_DARK_TOKENS.bg_canvas,
                4.5,
                &format!("{preset:?} noche cálida: texto/canvas"),
            );
            assert_contrast(
                dark.accent_text,
                WARM_DARK_TOKENS.bg_subtle,
                4.5,
                &format!("{preset:?} noche cálida: texto/sutil"),
            );
            assert_contrast(
                Color32::WHITE,
                dark.accent_fill,
                4.5,
                &format!("{preset:?} noche cálida: blanco/fill"),
            );
        }
    }

    #[test]
    fn modal_dialog_renders_and_respects_escape_and_open_popups() {
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1280.0, 720.0));
        let make_input = |events: Vec<egui::Event>| egui::RawInput {
            screen_rect: Some(screen),
            events,
            ..egui::RawInput::default()
        };
        let draw = |ctx: &egui::Context| {
            modal_dialog(
                ctx,
                ModalConfig {
                    id: "unit_test_modal",
                    title: "Guardar antes de cerrar",
                    icon: crate::icons::WARNING,
                    tone: ModalTone::Warning,
                    width: 440.0,
                },
                |ui| {
                    modal_body(ui, |ui| {
                        ui.label("Cuerpo de prueba");
                        modal_callout(
                            ui,
                            ModalTone::Warning,
                            crate::icons::WARNING,
                            "Aviso de prueba",
                        );
                    });
                    modal_footer(
                        ui,
                        |ui| {
                            let _ = modal_danger_button(ui, "Descartar", false);
                        },
                        |ui| {
                            let _ = modal_primary_button(ui, "Guardar");
                            let _ = modal_secondary_button(ui, "Cancelar");
                        },
                    );
                },
            )
        };

        // Un fotograma de asentamiento permite que `egui::Area` mida el ancho
        // del contenido antes de centrarlo.
        let _ = ctx.run(make_input(vec![]), |ctx| {
            let _ = draw(ctx);
        });
        let mut closed = false;
        let out = ctx.run(make_input(vec![]), |ctx| {
            closed = draw(ctx);
        });
        assert!(!closed);
        assert!(out.shapes.iter().any(|c| matches!(
            &c.shape,
            egui::epaint::Shape::Text(t) if t.galley.text().contains("Guardar antes de cerrar")
        )));

        let popup_id = egui::Id::new("unit_test_popup");
        let esc_event = || {
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }]
        };

        // Con un popup abierto (p. ej. ComboBox de impresión), Esc no debe cerrar el modal.
        let mut closed_with_popup = false;
        let _ = ctx.run(make_input(esc_event()), |ctx| {
            ctx.memory_mut(|m| m.open_popup(popup_id));
            closed_with_popup = draw(ctx);
        });
        assert!(!closed_with_popup);

        // Sin popups abiertos, Esc cierra el modal.
        let mut closed_on_esc = false;
        let _ = ctx.run(make_input(esc_event()), |ctx| {
            ctx.memory_mut(|m| m.close_popup());
            closed_on_esc = draw(ctx);
        });
        assert!(closed_on_esc);

        // Contraste de los avisos suaves sobre bg_card en los tres temas.
        for (name, tokens) in [
            ("oscuro", &DARK_TOKENS),
            ("noche cálida", &WARM_DARK_TOKENS),
            ("claro", &LIGHT_TOKENS),
        ] {
            for (tone_name, color) in [
                ("warning", tokens.warning),
                ("danger", tokens.danger),
                (
                    "accent",
                    accent_colors(AccentPreset::Ink, name == "claro").accent_text,
                ),
            ] {
                let bg = lerp_color(tokens.bg_card, color, 0.09);
                assert_contrast(color, bg, 4.5, &format!("{name} callout {tone_name}"));
            }
        }
    }

    #[test]
    fn apply_disables_global_zoom_with_keyboard() {
        let ctx = egui::Context::default();
        assert!(ctx.options(|opts| opts.zoom_with_keyboard));
        Theme::apply(&ctx);
        assert!(!ctx.options(|opts| opts.zoom_with_keyboard));
    }
}
