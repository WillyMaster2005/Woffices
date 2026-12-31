//! Pantalla de ajustes.
//!
//! Solo se muestran controles que hacen algo. La configuración se guarda en
//! `config.toml` en cuanto cambia; por eso la vista no tiene botón «Guardar» ni
//! inventa estados de índice que el motor todavía no produce.

use egui::{Align, Color32, Layout, Rect, RichText, Rounding, Sense, Stroke, Vec2};
use woffices_core::{AccentPreset, ReaderTheme};

use crate::i18n::tr;
use crate::icons;
use crate::library::{LibraryCounts, format_bytes};
use crate::overlays::{SHORTCUT_GROUPS, keycap, reader_theme_name, shortcut_row};
use crate::theme::Theme;

/// Sección visible de los ajustes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SettingsSection {
    /// Tema de hoja y zoom.
    #[default]
    Appearance,
    /// Raíces, reconciliación y frecuencia.
    Library,
    /// Preferencias del lector.
    Reader,
    /// Estado del catálogo local.
    Index,
    /// Atajos de teclado.
    Shortcuts,
    /// Asociación opt-in de archivos `.pdf`.
    Files,
    /// Versión y modelo del producto.
    About,
}

impl SettingsSection {
    const ALL: [Self; 7] = [
        Self::Appearance,
        Self::Library,
        Self::Reader,
        Self::Index,
        Self::Shortcuts,
        Self::Files,
        Self::About,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Appearance => tr("Apariencia", "Appearance"),
            Self::Library => tr("Biblioteca", "Library"),
            Self::Reader => tr("Lector", "Reader"),
            Self::Index => tr("Índice", "Index"),
            Self::Shortcuts => tr("Atajos", "Shortcuts"),
            Self::Files => tr("Archivos", "Files"),
            Self::About => tr("Acerca de", "About"),
        }
    }
}

/// Icono de cada sección en la navegación lateral.
const fn section_icon(section: SettingsSection) -> &'static str {
    match section {
        SettingsSection::Appearance => icons::SUN,
        SettingsSection::Library => icons::HOUSE,
        SettingsSection::Reader => icons::BOOK_OPEN,
        SettingsSection::Index => icons::LIST,
        SettingsSection::Shortcuts => icons::KEYBOARD,
        SettingsSection::Files => icons::FILE_PDF,
        SettingsSection::About => icons::INFO,
    }
}

/// Estado de la asociación opt-in de `.pdf` que muestra la vista.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileAssociationStatus {
    /// Woffices está en «Abrir con» y apunta a este ejecutable.
    pub registered: bool,
    /// Hay una entrada de Woffices que apunta a otra instalación.
    pub other_installation: bool,
    /// Woffices es la aplicación predeterminada para `.pdf`.
    pub is_default: bool,
}

/// Idioma de la interfaz editable en Ajustes (`RF-SIS-06`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum LanguagePreference {
    /// Sigue el idioma del sistema operativo.
    System,
    /// Español.
    #[default]
    Es,
    /// Inglés.
    En,
}

/// Preferencia de tema de la interfaz editable en Ajustes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum UiThemePreference {
    /// Sigue el tema del sistema operativo.
    #[default]
    System,
    /// Oscuro neutro calibrado («Obsidiana»).
    Dark,
    /// Oscuro cálido de lectura nocturna («Noche cálida»).
    WarmDark,
    /// Siempre claro («Papel claro»).
    Light,
}

/// Preferencia de personalidad tipográfica de la interfaz.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum UiFontPreference {
    /// Fuentes OFL embebidas (`Lora` + `Open Sans` + `JetBrains Mono`).
    Editorial,
    /// Fuentes OFL neo-grotescas embebidas (`Inter` + `JetBrains Mono`, predeterminado).
    #[default]
    Modern,
    /// Fuentes nativas del sistema (`Georgia` + `Segoe UI` + `Cascadia Mono`).
    System,
}

/// Preferencia de densidad de la biblioteca.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum DensityPreference {
    /// Espaciado cómodo (predeterminado).
    #[default]
    Comfortable,
    /// Filas y tarjetas más compactas sin reducir el texto.
    Compact,
}

/// Vista inicial de la biblioteca al arrancar.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum StartViewPreference {
    /// Documentos abiertos recientemente.
    #[default]
    Recent,
    /// Toda la biblioteca.
    All,
    /// Solo favoritos.
    Favorites,
}

/// Cómo se abre un documento por primera vez.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ZoomPreference {
    /// Ajustar al ancho disponible.
    #[default]
    FitWidth,
    /// Ajustar a la página completa.
    FitPage,
    /// Tamaño real, 100 %.
    ActualSize,
}

impl ZoomPreference {
    fn label(self) -> &'static str {
        match self {
            Self::FitWidth => tr("Al ancho", "Fit width"),
            Self::FitPage => tr("A la página", "Fit page"),
            Self::ActualSize => tr("Tamaño real", "Actual size"),
        }
    }
}

/// Motor OCR preferido editable en Ajustes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum OcrEngineUiPreference {
    /// Usa Windows OCR si está disponible y Tesseract externo como respaldo.
    #[default]
    Auto,
    /// Usa `Windows.Media.Ocr` nativo de Windows 10/11.
    Windows,
    /// Usa `tesseract.exe` externo configurado o en `PATH`.
    Tesseract,
}

/// Diagnóstico local de capacidades y cola OCR para **Ajustes → Índice**.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OcrUiStatus {
    /// `true` si `Windows.Media.Ocr` tiene al menos un paquete de idioma.
    pub windows_available: bool,
    /// Idiomas BCP-47 detectados en Windows OCR.
    pub windows_languages: Vec<String>,
    /// Ruta detectada de `tesseract.exe`, si existe.
    pub tesseract_path: Option<String>,
    /// Idiomas detectados en `tesseract --list-langs`.
    pub tesseract_languages: Vec<String>,
    /// Trabajos activos en cola.
    pub active_jobs: usize,
    /// Trabajos pausados con checkpoint guardado en disco.
    pub paused_jobs: usize,
}

/// Valores de configuración que la pantalla puede editar.
///
/// Es una proyección de `config.toml`, no el archivo: el anfitrión traduce los
/// enums de aquí a los suyos y guarda. Así la UI no conoce el formato TOML.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SettingsModel {
    pub page_theme: ReaderTheme,
    pub preserve_images_in_dark: bool,
    pub preserve_images_in_sepia: bool,
    pub ui_theme: UiThemePreference,
    pub ui_font: UiFontPreference,
    pub language: LanguagePreference,
    pub accent: AccentPreset,
    pub density: DensityPreference,
    pub start_view: StartViewPreference,
    pub zoom: ZoomPreference,
    pub scan_on_startup: bool,
    pub watch_folders: bool,
    pub ingest_paused: bool,
    pub notify_new_pdfs: bool,
    pub rescan_minutes: u32,
    pub roots: Vec<String>,
    pub exclude_patterns: Vec<String>,
    pub reduce_motion: bool,
    pub ocr_engine: OcrEngineUiPreference,
    pub ocr_language: String,
    pub ocr_tesseract_path: String,
    pub ocr_dpi: u16,
    pub ocr_auto_queue: bool,
}

impl Default for SettingsModel {
    fn default() -> Self {
        Self {
            page_theme: ReaderTheme::DarkSoft,
            preserve_images_in_dark: true,
            preserve_images_in_sepia: false,
            ui_theme: UiThemePreference::System,
            ui_font: UiFontPreference::Modern,
            language: LanguagePreference::Es,
            accent: AccentPreset::Ink,
            density: DensityPreference::Comfortable,
            start_view: StartViewPreference::Recent,
            zoom: ZoomPreference::FitWidth,
            scan_on_startup: true,
            watch_folders: true,
            ingest_paused: false,
            notify_new_pdfs: true,
            rescan_minutes: 360,
            roots: Vec::new(),
            exclude_patterns: Vec::new(),
            reduce_motion: false,
            ocr_engine: OcrEngineUiPreference::Auto,
            ocr_language: String::new(),
            ocr_tesseract_path: String::new(),
            ocr_dpi: woffices_core::OCR_DEFAULT_DPI,
            ocr_auto_queue: false,
        }
    }
}

/// Estado efímero de la pantalla.
#[derive(Clone, Debug, Default)]
pub struct SettingsState {
    pub section: SettingsSection,
    /// Aviso del anfitrión (por ejemplo, un fallo al guardar).
    pub notice: Option<String>,
    /// Pide confirmación antes de reiniciar las estadísticas locales.
    pub confirm_reset_stats: bool,
    /// Estado actual de la asociación de `.pdf` en Windows.
    pub association: FileAssociationStatus,
    /// Borrador del campo para añadir patrones `[library].exclude`.
    pub exclude_input: String,
    /// Resultado de la última exportación o importación (`(éxito, mensaje)`).
    pub backup_status: Option<(bool, String)>,
    /// Capacidades y estado de la cola OCR local.
    pub ocr_status: OcrUiStatus,
    /// Recuento y tamaño en bytes de la caché de portadas en disco (`cache/thumbs/`).
    pub thumb_cache_stats: Option<(usize, u64)>,
}

/// Acción que la pantalla delega al anfitrión.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsAction {
    /// Vuelve a la biblioteca.
    Back,
    /// Abre el selector del sistema para añadir una raíz.
    AddRoot,
    /// Lanza una reconciliación en segundo plano.
    Reconcile,
    /// Abre la carpeta de datos en el Explorador.
    OpenDataFolder,
    /// Muestra el diálogo de atajos.
    ShowShortcuts,
    /// Muestra el diálogo de licencias y avisos de terceros.
    ShowLicenses,
    /// Reinicia todas las estadísticas locales de lectura.
    ResetStats,
    /// Añade Woffices a «Abrir con» para `.pdf` sin cambiar el predeterminado.
    AssociatePdf,
    /// Quita la entrada propia de Woffices de «Abrir con» para `.pdf`.
    UnassociatePdf,
    /// Abre la configuración de aplicaciones predeterminadas de Windows.
    OpenDefaultApps,
    /// Exporta un respaldo portable JSON de metadatos y progreso (`RF-SIS-03`).
    ExportBackup,
    /// Importa y fusiona un respaldo portable JSON (`RF-SIS-03`).
    ImportBackup,
    /// Envía una notificación nativa de Windows de prueba.
    TestNotification,
    /// Re-inspecciona motores e idiomas OCR instalados localmente.
    ProbeOcr,
    /// Abre un selector de archivo para localizar `tesseract.exe`.
    BrowseTesseract,
    /// Reanuda los trabajos OCR pausados guardados en disco.
    ResumeOcrQueue,
    /// Cancela y limpia todos los trabajos OCR en cola o pausados.
    ClearOcrQueue,
    /// Elimina todas las portadas cacheadas en disco (`cache/thumbs/`).
    ClearThumbCache,
}

/// Dibuja los ajustes y devuelve la acción elegida.
pub fn render_settings(
    ctx: &egui::Context,
    state: &mut SettingsState,
    model: &mut SettingsModel,
    counts: &LibraryCounts,
) -> Option<SettingsAction> {
    let mut action = None;

    egui::TopBottomPanel::top("settings_top")
        .show_separator_line(false)
        .frame(
            egui::Frame::none()
                .fill(Theme::bg_canvas())
                .inner_margin(egui::Margin {
                    left: 24.0,
                    right: 24.0,
                    top: 12.0,
                    bottom: 4.0,
                }),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let compact = ui.available_width() < 660.0;
                let back_label = if compact {
                    icons::ARROW_LEFT.to_owned()
                } else {
                    format!("{}  {}", icons::ARROW_LEFT, tr("Biblioteca", "Library"))
                };
                if crate::theme::ghost_button(ui, back_label, false)
                    .on_hover_text(tr("Volver a la biblioteca (Esc)", "Back to library (Esc)"))
                    .clicked()
                {
                    action = Some(SettingsAction::Back);
                }
                let (sep_rect, _) = ui.allocate_exact_size(Vec2::new(1.0, 26.0), Sense::hover());
                ui.painter().vline(
                    sep_rect.center().x,
                    sep_rect.y_range(),
                    Stroke::new(1.0_f32, Theme::border_subtle()),
                );
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(
                        Theme::semibold(tr("CONFIGURACIÓN", "CONFIGURATION"), 9.5)
                            .color(Theme::text_muted()),
                    );
                    ui.label(
                        Theme::display_bold(tr("Ajustes", "Settings"), 22.0)
                            .color(Theme::text_primary()),
                    );
                    ui.label(
                        RichText::new(tr(
                            "Todo se guarda en tu equipo. Los cambios se aplican al instante.",
                            "Everything stays on your device. Changes apply instantly.",
                        ))
                        .size(11.0)
                        .color(Theme::text_secondary()),
                    );
                });
            });
        });

    render_nav(ctx, state);

    egui::CentralPanel::default()
        .frame(
            egui::Frame::none()
                .fill(Theme::bg_canvas())
                .inner_margin(egui::Margin::symmetric(28.0, 22.0)),
        )
        .show(ctx, |ui| {
            crate::scroll::smooth_scroll_show(
                ui,
                "settings_body_scroll",
                egui::ScrollArea::vertical().auto_shrink([false, false]),
                |ui| {
                    ui.set_max_width(ui.available_width().min(780.0));
                    if let Some(notice) = state.notice.as_deref() {
                        ui.label(RichText::new(notice).size(11.0).color(Theme::danger()));
                        ui.add_space(8.0);
                    }
                    match state.section {
                        SettingsSection::Appearance => appearance(ui, model),
                        SettingsSection::Library => {
                            library(
                                ui,
                                model,
                                &mut state.exclude_input,
                                state.thumb_cache_stats,
                                &mut action,
                            );
                        }
                        SettingsSection::Reader => reader(ui, model),
                        SettingsSection::Index => index(ui, state, model, counts, &mut action),
                        SettingsSection::Shortcuts => shortcuts(ui),
                        SettingsSection::Files => file_association(ui, state, &mut action),
                        SettingsSection::About => about(ui, &mut action),
                    }
                },
            );
        });

    action
}

fn render_nav(ctx: &egui::Context, state: &mut SettingsState) {
    let card_frame = crate::theme::floating_panel_frame(egui::Margin::symmetric(12.0, 16.0));
    egui::SidePanel::left("settings_nav")
        .resizable(false)
        .show_separator_line(false)
        .exact_width(228.0)
        .frame(
            egui::Frame::none()
                .fill(Theme::bg_canvas())
                .inner_margin(egui::Margin {
                    left: 12.0,
                    right: 8.0,
                    top: 12.0,
                    bottom: 12.0,
                }),
        )
        .show(ctx, |ui| {
            let panel = card_frame.show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                ui.label(
                    Theme::semibold(tr("SECCIONES", "SECTIONS"), 9.5).color(Theme::text_muted()),
                );
                ui.add_space(8.0);
                for section in SettingsSection::ALL {
                    let selected = state.section == section;
                    if settings_nav_row(ui, section_icon(section), section.label(), selected) {
                        state.section = section;
                    }
                    ui.add_space(2.0);
                }
            });
            crate::theme::paint_top_highlight(
                ui.painter(),
                panel.response.rect,
                crate::theme::RADIUS_PANEL,
            );
        });
}

/// Fila de navegación alineada a la izquierda con transición suave en hover y foco.
fn settings_nav_row(ui: &mut egui::Ui, icon: &str, label: &str, selected: bool) -> bool {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hover_t = crate::theme::animate_bool_smooth(
        ui.ctx(),
        response.id.with("hover"),
        response.hovered(),
        Theme::anim_time(0.12),
    );
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let rounding = Rounding::same(crate::theme::RADIUS_CONTROL);
        let fill = if selected {
            Theme::accent_subtle()
        } else {
            crate::theme::lerp_color(Color32::TRANSPARENT, Theme::bg_hover(), hover_t)
        };
        if fill != Color32::TRANSPARENT {
            painter.rect_filled(rect, rounding, fill);
        }
        if selected {
            let border = crate::theme::lerp_color(Theme::bg_surface(), Theme::accent(), 0.45);
            painter.rect_stroke(rect, rounding, Stroke::new(1.0_f32, border));
        }
        if response.has_focus() {
            crate::theme::paint_focus_ring(painter, rect, rounding);
        }
        let icon_color = if selected {
            Theme::accent_text()
        } else {
            crate::theme::lerp_color(Theme::text_muted(), Theme::text_primary(), hover_t)
        };
        let text_color = if selected {
            Theme::text_primary()
        } else {
            crate::theme::lerp_color(Theme::text_secondary(), Theme::text_primary(), hover_t)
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
    }
    response.clicked()
}

fn section_head(ui: &mut egui::Ui, title: &str, description: &str) {
    ui.label(Theme::display_bold(title, 22.0).color(Theme::text_primary()));
    ui.add_space(2.0);
    ui.add(
        egui::Label::new(
            RichText::new(description)
                .size(11.5)
                .color(Theme::text_secondary()),
        )
        .wrap(),
    );
    ui.add_space(12.0);
}

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::none()
        .fill(Theme::bg_card())
        .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
        .rounding(Rounding::same(crate::theme::RADIUS_CARD))
        .inner_margin(egui::Margin::symmetric(16.0, 12.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
    ui.add_space(10.0);
}

fn setting_row(
    ui: &mut egui::Ui,
    title: &str,
    description: &str,
    control: impl FnOnce(&mut egui::Ui),
) {
    let stacked = ui.available_width() < 560.0;
    if stacked {
        ui.vertical(|ui| {
            ui.label(Theme::semibold(title, 11.5).color(Theme::text_primary()));
            ui.add(
                egui::Label::new(
                    RichText::new(description)
                        .size(10.5)
                        .color(Theme::text_secondary()),
                )
                .wrap(),
            );
            ui.add_space(6.0);
            control(ui);
        });
    } else {
        ui.horizontal(|ui| {
            let total = ui.available_width();
            // 46 % y no 56 %: en ventanas medianas deja aire suficiente para cuatro
            // opciones sin desbordar el borde derecho.
            let label_width = (total * 0.46).max(160.0);
            ui.allocate_ui_with_layout(
                Vec2::new(label_width, 0.0),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.label(Theme::semibold(title, 11.5).color(Theme::text_primary()));
                    ui.add(
                        egui::Label::new(
                            RichText::new(description)
                                .size(10.5)
                                .color(Theme::text_secondary()),
                        )
                        .wrap(),
                    );
                },
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                control(ui);
            });
        });
    }
    ui.add_space(4.0);
}

/// Selector segmentado en cápsula (`32 px` exactos) con ancho medido.
///
/// Evita anidar `left_to_right` dentro de `right_to_left`, que en `egui`
/// puede estirar el control a todo el ancho disponible.
fn segmented<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    current: T,
    options: &[(T, &str)],
) -> Option<T> {
    let mut chosen = None;
    let label_font = egui::FontId::proportional(11.5);
    let pad = 3.0_f32;
    let gap = 2.0_f32;
    let seg_pad_x = 10.0_f32;
    let height = 32.0_f32;
    let inner_h = height - pad * 2.0;

    let widths: Vec<f32> = options
        .iter()
        .map(|(_, label)| {
            let label_w = ui
                .fonts(|f| {
                    f.layout_no_wrap((*label).to_owned(), label_font.clone(), Color32::WHITE)
                })
                .size()
                .x;
            seg_pad_x + label_w + seg_pad_x
        })
        .collect();

    let total_w =
        pad * 2.0 + widths.iter().sum::<f32>() + gap * (widths.len().saturating_sub(1) as f32);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total_w, height), Sense::hover());

    if ui.is_rect_visible(rect) {
        ui.painter().rect(
            rect,
            Rounding::same(crate::theme::RADIUS_CONTROL),
            Theme::bg_subtle(),
            Stroke::new(1.0_f32, Theme::border_subtle()),
        );
    }

    let mut x = rect.left() + pad;
    let type_key = std::any::type_name::<T>();
    for (idx, ((value, label), seg_w)) in options.iter().zip(widths).enumerate() {
        let seg_rect =
            Rect::from_min_size(egui::pos2(x, rect.top() + pad), Vec2::new(seg_w, inner_h));
        x += seg_w + gap;

        let click = ui
            .interact(
                seg_rect,
                ui.id().with(("settings_seg", type_key, idx)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);

        if ui.is_rect_visible(seg_rect) {
            let active = current == *value;
            let painter = ui.painter();
            let rounding = Rounding::same(crate::theme::RADIUS_SM);
            if active {
                painter.rect(
                    seg_rect,
                    rounding,
                    Theme::bg_card(),
                    Stroke::new(1.0_f32, Theme::border_subtle()),
                );
            } else if click.hovered() {
                painter.rect_filled(seg_rect, rounding, Theme::bg_hover());
            }
            if click.has_focus() {
                crate::theme::paint_focus_ring(painter, seg_rect, rounding);
            }
            let color = if active {
                Theme::text_primary()
            } else if click.hovered() {
                Theme::text_secondary()
            } else {
                Theme::text_muted()
            };
            painter.text(
                seg_rect.center(),
                egui::Align2::CENTER_CENTER,
                *label,
                label_font.clone(),
                color,
            );
        }

        if click.clicked() {
            chosen = Some(*value);
        }
    }

    chosen
}

fn toggle(ui: &mut egui::Ui, value: &mut bool) {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(40.0, 22.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let on = *value;
    let t = crate::theme::animate_bool_smooth(ui.ctx(), response.id, on, Theme::anim_time(0.14));
    let rounding = Rounding::same(crate::theme::RADIUS_PILL);
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let track_fill = crate::theme::lerp_color(Theme::bg_subtle(), Theme::accent_fill(), t);
        let track_border = crate::theme::lerp_color(Theme::border_strong(), Theme::accent(), t);
        painter.rect(
            rect,
            rounding,
            track_fill,
            Stroke::new(1.0_f32, track_border),
        );
        if response.has_focus() {
            crate::theme::paint_focus_ring(painter, rect, rounding);
        }
        let knob_x = egui::lerp((rect.left() + 11.0)..=(rect.right() - 11.0), t);
        let knob = egui::pos2(knob_x, rect.center().y);
        painter.circle_filled(knob, 7.5, Color32::WHITE);
        if Theme::is_light_mode() {
            painter.circle_stroke(
                knob,
                7.5,
                Stroke::new(0.75_f32, Color32::from_black_alpha(30)),
            );
        }
    }
    if response.clicked() {
        *value = !on;
    }
    let state_label = if on {
        tr("Activado", "Enabled")
    } else {
        tr("Desactivado", "Disabled")
    };
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, state_label)
    });
    response.on_hover_text(state_label);
}

fn accent_picker(ui: &mut egui::Ui, current: &mut AccentPreset) {
    let presets = AccentPreset::ALL;
    let label_font = egui::FontId::proportional(11.5);
    let check_font = egui::FontId::proportional(8.5);
    let height = 30.0_f32;
    let swatch_d = 14.0_f32;
    let pad_x = 9.0_f32;
    let inner_gap = 6.0_f32;
    let gap = 6.0_f32;
    let is_light = Theme::is_light_mode();

    let metrics = presets.map(|preset| {
        let label = crate::theme::accent_preset_label(preset);
        let label_w = ui
            .fonts(|f| f.layout_no_wrap(label.to_owned(), label_font.clone(), Color32::WHITE))
            .size()
            .x;
        let chip_w = pad_x + swatch_d + inner_gap + label_w + pad_x;
        (preset, label, chip_w)
    });

    let total_w = metrics.iter().map(|(_, _, w)| *w).sum::<f32>()
        + gap * (metrics.len().saturating_sub(1) as f32);
    let (row_rect, _) = ui.allocate_exact_size(Vec2::new(total_w, height), Sense::hover());

    let mut x = row_rect.left();
    for (preset, label, chip_w) in metrics {
        let rect = Rect::from_min_size(egui::pos2(x, row_rect.top()), Vec2::new(chip_w, height));
        x += chip_w + gap;

        let active = *current == preset;
        let response = ui
            .interact(
                rect,
                ui.id().with(("accent_preset_chip", label)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(crate::theme::accent_preset_description(preset));
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, active, label)
        });

        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            let rounding = Rounding::same(crate::theme::RADIUS_PILL);
            let colors = crate::theme::accent_colors(preset, is_light);
            let fill = if active {
                colors.accent_subtle
            } else if response.hovered() {
                Theme::bg_hover()
            } else {
                Theme::bg_subtle()
            };
            let border = if active {
                colors.accent
            } else if response.hovered() {
                Theme::border_card()
            } else {
                Theme::border_subtle()
            };
            painter.rect(rect, rounding, fill, Stroke::new(1.0_f32, border));
            if response.has_focus() {
                crate::theme::paint_focus_ring(painter, rect, rounding);
            }

            let swatch_center = egui::pos2(rect.left() + pad_x + swatch_d * 0.5, rect.center().y);
            let swatch_fill = if is_light {
                colors.accent_fill
            } else {
                colors.accent
            };
            painter.circle_filled(swatch_center, swatch_d * 0.5, swatch_fill);
            painter.circle_stroke(
                swatch_center,
                swatch_d * 0.5,
                Stroke::new(0.75_f32, Color32::from_black_alpha(40)),
            );
            if active {
                let check_color = if !is_light && preset == AccentPreset::Ink {
                    Theme::bg_canvas()
                } else {
                    Color32::WHITE
                };
                painter.text(
                    swatch_center,
                    egui::Align2::CENTER_CENTER,
                    icons::CHECK,
                    check_font.clone(),
                    check_color,
                );
            }

            let text_color = if active {
                Theme::text_primary()
            } else if response.hovered() {
                Theme::text_secondary()
            } else {
                Theme::text_muted()
            };
            painter.text(
                egui::pos2(rect.left() + pad_x + swatch_d + inner_gap, rect.center().y),
                egui::Align2::LEFT_CENTER,
                label,
                label_font.clone(),
                text_color,
            );
        }

        if response.clicked() {
            *current = preset;
        }
    }
}

fn theme_palette_picker(
    ui: &mut egui::Ui,
    current: &mut UiThemePreference,
    active_accent: AccentPreset,
) {
    let options = [
        (
            UiThemePreference::System,
            tr("Sistema", "System"),
            tr("Sigue a Windows", "Follows Windows"),
        ),
        (
            UiThemePreference::Dark,
            tr("Obsidiana", "Obsidian"),
            tr("Oscuro neutro", "Neutral dark"),
        ),
        (
            UiThemePreference::WarmDark,
            tr("Noche cálida", "Warm night"),
            tr("Espresso nocturno", "Night espresso"),
        ),
        (
            UiThemePreference::Light,
            tr("Papel claro", "Warm paper"),
            tr("Marfil diurno", "Daylight ivory"),
        ),
    ];

    let available = ui.available_width();
    let cols: usize = if available < 520.0 { 2 } else { 4 };
    let gap = 8.0_f32;
    let tile_w = ((available - gap * (cols.saturating_sub(1) as f32)) / cols as f32).max(116.0);
    let tile_h = 92.0_f32;
    let preview_h = 46.0_f32;
    let pad = 6.0_f32;

    for row in options.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for &(value, label, subtitle) in row {
                let active = *current == value;
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::new(tile_w, tile_h), Sense::click());
                let response = crate::theme::non_interactive_hover_text(
                    response.on_hover_cursor(egui::CursorIcon::PointingHand),
                    subtitle,
                );
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, active, label)
                });
                let hover_t = crate::theme::animate_bool_smooth(
                    ui.ctx(),
                    response.id.with("hover"),
                    response.hovered(),
                    Theme::anim_time(0.12),
                );
                if ui.is_rect_visible(rect) {
                    let painter = ui.painter();
                    let rounding = Rounding::same(crate::theme::RADIUS_CONTROL);
                    let fill = if active {
                        Theme::accent_subtle()
                    } else {
                        crate::theme::lerp_color(Theme::bg_subtle(), Theme::bg_hover(), hover_t)
                    };
                    let border = if active {
                        Theme::accent()
                    } else {
                        crate::theme::lerp_color(
                            Theme::border_subtle(),
                            Theme::border_card(),
                            hover_t,
                        )
                    };
                    painter.rect(rect, rounding, fill, Stroke::new(1.0_f32, border));
                    if response.has_focus() {
                        crate::theme::paint_focus_ring(painter, rect, rounding);
                    }

                    let preview = Rect::from_min_size(
                        egui::pos2(rect.left() + pad, rect.top() + pad),
                        Vec2::new(tile_w - pad * 2.0, preview_h),
                    );
                    paint_theme_preview(painter, preview, value, active_accent);

                    let label_pos = egui::pos2(rect.left() + 8.0, preview.bottom() + 13.0);
                    painter.text(
                        label_pos,
                        egui::Align2::LEFT_CENTER,
                        label,
                        egui::FontId::proportional(11.0),
                        if active {
                            Theme::text_primary()
                        } else {
                            Theme::text_secondary()
                        },
                    );
                    painter.text(
                        egui::pos2(rect.left() + 8.0, preview.bottom() + 26.0),
                        egui::Align2::LEFT_CENTER,
                        subtitle,
                        egui::FontId::proportional(9.5),
                        Theme::text_muted(),
                    );
                    if active {
                        let check_center = egui::pos2(rect.right() - 13.0, preview.bottom() + 13.0);
                        painter.circle_filled(check_center, 6.5, Theme::accent_fill());
                        painter.text(
                            check_center,
                            egui::Align2::CENTER_CENTER,
                            icons::CHECK,
                            egui::FontId::proportional(8.0),
                            Color32::WHITE,
                        );
                    }
                }
                if response.clicked() {
                    *current = value;
                }
            }
        });
        if row.len() == cols && cols == 2 {
            ui.add_space(gap);
        }
    }
}

fn paint_theme_preview(
    painter: &egui::Painter,
    rect: Rect,
    pref: UiThemePreference,
    active_accent: AccentPreset,
) {
    let rounding = Rounding::same(crate::theme::RADIUS_XS);
    let paint_half = |sub: Rect, tokens: &crate::theme::Tokens, light: bool| {
        let preview_accent = crate::theme::accent_colors(active_accent, light).accent;
        painter.rect_filled(sub, Rounding::ZERO, tokens.bg_canvas);
        let top_bar = Rect::from_min_size(sub.min, Vec2::new(sub.width(), 9.0));
        painter.rect_filled(top_bar, Rounding::ZERO, tokens.bg_surface);
        painter.hline(
            sub.x_range(),
            top_bar.bottom(),
            Stroke::new(1.0_f32, tokens.border_subtle),
        );
        let side_w = (sub.width() * 0.24).clamp(10.0, 22.0);
        let side = Rect::from_min_max(
            egui::pos2(sub.left(), top_bar.bottom()),
            egui::pos2(sub.left() + side_w, sub.bottom()),
        );
        painter.rect_filled(side, Rounding::ZERO, tokens.bg_surface);
        let card_x = side.right() + 5.0;
        let card_y = top_bar.bottom() + 6.0;
        let avail_w = (sub.right() - card_x - 5.0).max(8.0);
        let card_w = (avail_w * 0.44).max(6.0);
        let card_h = (sub.bottom() - card_y - 6.0).max(12.0);
        let first = Rect::from_min_size(egui::pos2(card_x, card_y), Vec2::new(card_w, card_h));
        painter.rect(
            first,
            Rounding::same(2.0),
            tokens.bg_card,
            Stroke::new(0.75_f32, tokens.border_card),
        );
        painter.rect_filled(
            Rect::from_min_size(
                egui::pos2(first.left() + 3.0, first.top() + 4.0),
                Vec2::new((first.width() - 6.0).max(2.0), 3.0),
            ),
            Rounding::same(1.0),
            preview_accent,
        );
        let second_x = first.right() + 4.0;
        if second_x + card_w <= sub.right() - 2.0 {
            let second =
                Rect::from_min_size(egui::pos2(second_x, card_y), Vec2::new(card_w, card_h));
            painter.rect(
                second,
                Rounding::same(2.0),
                tokens.bg_card,
                Stroke::new(0.75_f32, tokens.border_card),
            );
            painter.rect_filled(
                Rect::from_min_size(
                    egui::pos2(second.left() + 3.0, second.top() + 4.0),
                    Vec2::new((second.width() - 6.0).max(2.0), 2.5),
                ),
                Rounding::same(1.0),
                tokens.text_muted,
            );
        }
    };

    let clipped = painter.with_clip_rect(rect);
    match pref {
        UiThemePreference::System => {
            let mid = rect.center().x;
            paint_half(
                Rect::from_min_max(rect.min, egui::pos2(mid, rect.bottom())),
                &crate::theme::DARK_TOKENS,
                false,
            );
            paint_half(
                Rect::from_min_max(egui::pos2(mid, rect.top()), rect.max),
                &crate::theme::LIGHT_TOKENS,
                true,
            );
            clipped.vline(
                mid,
                rect.y_range(),
                Stroke::new(1.0_f32, Theme::border_strong()),
            );
        }
        UiThemePreference::Dark => paint_half(rect, &crate::theme::DARK_TOKENS, false),
        UiThemePreference::WarmDark => paint_half(rect, &crate::theme::WARM_DARK_TOKENS, false),
        UiThemePreference::Light => paint_half(rect, &crate::theme::LIGHT_TOKENS, true),
    }
    painter.rect_stroke(rect, rounding, Stroke::new(1.0_f32, Theme::border_subtle()));
}

fn appearance(ui: &mut egui::Ui, model: &mut SettingsModel) {
    section_head(
        ui,
        tr("Apariencia", "Appearance"),
        tr(
            "Configura idioma, papel del lector, superficie, tipografía y acento de la interfaz.",
            "Configure language, reader paper, surface theme, typography, and interface accent.",
        ),
    );

    card(ui, |ui| {
        setting_row(
            ui,
            tr("Idioma", "Language"),
            tr(
                "Cambia el idioma principal de la interfaz al instante. Sistema usa la configuración regional del equipo.",
                "Switches primary interface language instantly. System follows your OS locale.",
            ),
            |ui| {
                if let Some(lang) = segmented(
                    ui,
                    model.language,
                    &[
                        (LanguagePreference::System, tr("Sistema", "System")),
                        (LanguagePreference::Es, "Español"),
                        (LanguagePreference::En, "English"),
                    ],
                ) {
                    model.language = lang;
                }
            },
        );
    });

    card(ui, |ui| {
        setting_row(
            ui,
            tr("Tema de la hoja", "Page theme"),
            tr(
                "Color del papel del documento en el lector.",
                "Paper color used inside the reader.",
            ),
            |ui| {
                if let Some(theme) = segmented(
                    ui,
                    model.page_theme,
                    &[
                        (ReaderTheme::Light, tr("Original", "Light")),
                        (ReaderTheme::DarkSoft, tr("Suave", "Soft dark")),
                        (ReaderTheme::DarkInverted, tr("Invertido", "Inverted")),
                        (ReaderTheme::Sepia, "Sepia"),
                    ],
                ) {
                    model.page_theme = theme;
                }
            },
        );
        ui.label(
            RichText::new(if crate::i18n::is_english() {
                format!("Reader will use: {}.", reader_theme_name(model.page_theme))
            } else {
                format!(
                    "Se aplicará al lector: {}.",
                    reader_theme_name(model.page_theme)
                )
            })
            .size(10.0)
            .color(Theme::text_muted()),
        );
    });

    card(ui, |ui| {
        ui.label(
            Theme::semibold(tr("Tema de la interfaz", "Interface theme"), 11.5)
                .color(Theme::text_primary()),
        );
        ui.add(
            egui::Label::new(
                RichText::new(tr(
                    "Sigue la preferencia de Windows o elige una superficie editorial calibrada. También puedes cambiarlo desde el menú de la barra superior o con Ctrl K.",
                    "Follow Windows preference or choose a calibrated editorial surface. You can also switch it from the top bar menu or with Ctrl K.",
                ))
                .size(10.5)
                .color(Theme::text_secondary()),
            )
            .wrap(),
        );
        ui.add_space(8.0);
        theme_palette_picker(ui, &mut model.ui_theme, model.accent);
    });

    card(ui, |ui| {
        setting_row(
            ui,
            tr("Tipografía de interfaz", "Interface typography"),
            tr(
                "Moderna unifica la interfaz en Inter; Editorial combina serif y sans; Sistema usa las nativas de Windows.",
                "Modern unifies the UI in Inter; Editorial pairs serif and sans; System uses native Windows fonts.",
            ),
            |ui| {
                if let Some(font) = segmented(
                    ui,
                    model.ui_font,
                    &[
                        (UiFontPreference::Modern, tr("Moderna", "Modern")),
                        (UiFontPreference::Editorial, "Editorial"),
                        (UiFontPreference::System, tr("Sistema", "System")),
                    ],
                ) {
                    model.ui_font = font;
                }
            },
        );
        let sample_meta = match model.ui_font {
            UiFontPreference::Editorial => "Lora · Open Sans · JetBrains Mono",
            UiFontPreference::Modern => "Inter · JetBrains Mono",
            UiFontPreference::System => "Georgia · Segoe UI · Cascadia Mono",
        };
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                Theme::display_bold(tr("Biblioteca y lectura", "Library and reading"), 15.0)
                    .color(Theme::text_primary()),
            );
            ui.label(Theme::semibold(tr("Título", "Heading"), 11.5).color(Theme::text_secondary()));
            ui.label(
                RichText::new(sample_meta)
                    .monospace()
                    .size(10.0)
                    .color(Theme::text_muted()),
            );
        });
    });

    card(ui, |ui| {
        setting_row(
            ui,
            tr("Color de acento", "Accent color"),
            tr(
                "Un solo acento activo para foco, selección y acciones. Los tonos editoriales están calibrados en claro y oscuro.",
                "A single active accent for focus, selection, and actions. Editorial tones are calibrated for light and dark.",
            ),
            |ui| {
                accent_picker(ui, &mut model.accent);
            },
        );
        ui.label(
            RichText::new(if crate::i18n::is_english() {
                format!(
                    "Active accent: {} — {}",
                    crate::theme::accent_preset_label(model.accent),
                    crate::theme::accent_preset_description(model.accent),
                )
            } else {
                format!(
                    "Acento activo: {} — {}",
                    crate::theme::accent_preset_label(model.accent),
                    crate::theme::accent_preset_description(model.accent),
                )
            })
            .size(10.0)
            .color(Theme::text_muted()),
        );
    });

    card(ui, |ui| {
        setting_row(
            ui,
            tr("Densidad", "Density"),
            tr(
                "Compacta reduce el alto de filas y los huecos en la biblioteca sin achicar el texto.",
                "Compact tightens row height and gaps in the library without shrinking text.",
            ),
            |ui| {
                if let Some(density) = segmented(
                    ui,
                    model.density,
                    &[
                        (DensityPreference::Comfortable, tr("Cómoda", "Comfortable")),
                        (DensityPreference::Compact, tr("Compacta", "Compact")),
                    ],
                ) {
                    model.density = density;
                }
            },
        );
    });

    card(ui, |ui| {
        setting_row(
            ui,
            tr("Reducir animaciones", "Reduce motion"),
            tr(
                "Desactiva las transiciones suaves de la interfaz.",
                "Disables smooth UI transitions.",
            ),
            |ui| {
                toggle(ui, &mut model.reduce_motion);
            },
        );
    });
}

fn library(
    ui: &mut egui::Ui,
    model: &mut SettingsModel,
    exclude_input: &mut String,
    thumb_cache_stats: Option<(usize, u64)>,
    action: &mut Option<SettingsAction>,
) {
    section_head(
        ui,
        tr("Biblioteca", "Library"),
        tr(
            "Woffices guarda referencias a tus PDF, no copias. Si un archivo cambia de sitio, se marca como faltante hasta que la reconciliación lo encuentre.",
            "Woffices stores references to your PDFs, not copies. Moved files are marked missing until reconciliation finds them.",
        ),
    );

    card(ui, |ui| {
        setting_row(
            ui,
            tr("Vista inicial", "Initial view"),
            tr(
                "Filtro con el que se abre la biblioteca al iniciar. Si «Recientes» está vacío, se muestra «Todas».",
                "Filter shown when opening the library. Falls back to All if Recent is empty.",
            ),
            |ui| {
                if let Some(start_view) = segmented(
                    ui,
                    model.start_view,
                    &[
                        (StartViewPreference::Recent, tr("Recientes", "Recent")),
                        (StartViewPreference::All, tr("Todas", "All")),
                        (StartViewPreference::Favorites, tr("Favoritos", "Favorites")),
                    ],
                ) {
                    model.start_view = start_view;
                }
            },
        );
    });

    card(ui, |ui| {
        ui.label(
            Theme::semibold(tr("CARPETAS VIGILADAS", "WATCHED FOLDERS"), 9.5)
                .color(Theme::text_muted()),
        );
        ui.add_space(6.0);
        if model.roots.is_empty() {
            ui.label(
                RichText::new(tr(
                    "Todavía no hay carpetas. Añade una para importar sus PDF.",
                    "No folders yet. Add one to import its PDFs.",
                ))
                .size(10.5)
                .color(Theme::text_secondary()),
            );
            ui.add_space(6.0);
        }
        let mut remove = None;
        for (index, root) in model.roots.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(root)
                            .size(10.0)
                            .monospace()
                            .color(Theme::text_primary()),
                    )
                    .truncate(),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(tr("Quitar", "Remove"))
                                    .size(10.0)
                                    .color(Theme::danger()),
                            )
                            .frame(false),
                        )
                        .on_hover_text(tr(
                            "Dejar de vigilar esta carpeta; los PDF siguen en el disco",
                            "Stop watching this folder; PDFs remain on disk",
                        ))
                        .clicked()
                    {
                        remove = Some(index);
                    }
                });
            });
            ui.add_space(3.0);
        }
        if let Some(index) = remove {
            model.roots.remove(index);
        }

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let add = egui::Button::new(
                RichText::new(tr("+  Añadir carpeta", "+  Add folder"))
                    .size(11.0)
                    .color(Theme::text_primary()),
            )
            .fill(Theme::bg_subtle())
            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
            .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
            if ui.add(add).clicked() {
                *action = Some(SettingsAction::AddRoot);
            }
            let reconcile = egui::Button::new(
                RichText::new(tr("Reconciliar ahora", "Reconcile now"))
                    .size(11.0)
                    .color(Theme::text_primary()),
            )
            .fill(Theme::bg_subtle())
            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
            .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
            if ui.add(reconcile).clicked() {
                *action = Some(SettingsAction::Reconcile);
            }
        });
    });

    card(ui, |ui| {
        setting_row(
            ui,
            tr("Reconciliar al arrancar", "Reconcile on startup"),
            tr(
                "Cruza las carpetas con el catálogo al abrir la aplicación.",
                "Checks watched folders against the catalog when opening the app.",
            ),
            |ui| toggle(ui, &mut model.scan_on_startup),
        );
        crate::theme::hairline_divider(ui);
        setting_row(
            ui,
            tr(
                "Vigilar carpetas en tiempo real",
                "Watch folders in real time",
            ),
            tr(
                "Detecta PDFs nuevos, modificados o movidos automáticamente con retardo de 2 s (ignora rutas de red).",
                "Automatically detects new, modified, or moved PDFs with a 2 s debounce (ignores network paths).",
            ),
            |ui| toggle(ui, &mut model.watch_folders),
        );
        crate::theme::hairline_divider(ui);
        setting_row(
            ui,
            tr(
                "Pausar ingesta en segundo plano",
                "Pause background ingestion",
            ),
            tr(
                "Detiene reconciliaciones, vigilancia, sondas de metadatos y extracción de texto. Se conserva entre sesiones.",
                "Pauses reconciliation, folder watching, metadata probes, and text extraction. Persists across sessions.",
            ),
            |ui| toggle(ui, &mut model.ingest_paused),
        );
        crate::theme::hairline_divider(ui);
        setting_row(
            ui,
            tr(
                "Notificaciones de Windows para PDFs nuevos",
                "Windows notifications for new PDFs",
            ),
            tr(
                "Muestra un aviso nativo de Windows al detectar un PDF nuevo en tus carpetas vigiladas.",
                "Shows a native Windows toast when a new PDF is detected in your watched folders.",
            ),
            |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if crate::theme::ghost_button(ui, tr("Probar", "Test"), false).clicked() {
                        *action = Some(SettingsAction::TestNotification);
                    }
                    toggle(ui, &mut model.notify_new_pdfs);
                });
            },
        );
        crate::theme::hairline_divider(ui);
        setting_row(
            ui,
            tr("Cada cuántos minutos", "Interval in minutes"),
            tr(
                "0 desactiva el barrido periódico. Se aplica sin reiniciar.",
                "0 disables periodic scans. Applies without restarting.",
            ),
            |ui| {
                ui.scope(|ui| {
                    ui.spacing_mut().slider_width = 160.0;
                    ui.spacing_mut().slider_rail_height = 6.0;
                    let visuals = ui.visuals_mut();
                    visuals.selection.bg_fill = Theme::accent_fill();
                    visuals.widgets.inactive.bg_fill = Theme::bg_subtle();
                    visuals.widgets.hovered.bg_fill = Theme::bg_hover();
                    visuals.widgets.active.bg_fill = Theme::accent_fill();
                    ui.add(
                        egui::Slider::new(&mut model.rescan_minutes, 0..=1440)
                            .suffix(" min")
                            .show_value(true),
                    );
                });
            },
        );
    });

    card(ui, |ui| {
        ui.label(
            Theme::semibold(tr("PATRONES EXCLUIDOS", "EXCLUDED PATTERNS"), 9.5)
                .color(Theme::text_muted()),
        );
        ui.add_space(4.0);
        ui.add(
            egui::Label::new(
                RichText::new(tr(
                    "Rutas glob que se ignoran al escanear y vigilar carpetas (soporta **, * y ?).",
                    "Glob paths ignored while scanning and watching folders (supports **, *, and ?).",
                ))
                .size(10.5)
                .color(Theme::text_secondary()),
            )
            .wrap(),
        );
        ui.add_space(8.0);
        if model.exclude_patterns.is_empty() {
            ui.label(
                RichText::new(tr(
                    "Sin exclusiones configuradas.",
                    "No exclusions configured.",
                ))
                .size(10.5)
                .color(Theme::text_muted()),
            );
        } else {
            let mut remove_idx = None;
            for (idx, pattern) in model.exclude_patterns.iter().enumerate() {
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), 22.0),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(tr("Quitar", "Remove"))
                                        .size(10.0)
                                        .color(Theme::danger()),
                                )
                                .frame(false),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            remove_idx = Some(idx);
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(pattern)
                                        .size(10.5)
                                        .monospace()
                                        .color(Theme::text_primary()),
                                )
                                .truncate(),
                            );
                        });
                    },
                );
                ui.add_space(2.0);
            }
            if let Some(idx) = remove_idx {
                model.exclude_patterns.remove(idx);
            }
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let input_w = (ui.available_width() - 96.0).max(120.0);
            let resp = ui.add(
                egui::TextEdit::singleline(exclude_input)
                    .hint_text(tr("p. ej. **/borradores/**", "e.g. **/drafts/**"))
                    .desired_width(input_w),
            );
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let add_clicked = ui
                .add(
                    egui::Button::new(
                        RichText::new(tr("+  Añadir", "+  Add"))
                            .size(11.0)
                            .color(Theme::text_primary()),
                    )
                    .fill(Theme::bg_subtle())
                    .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                    .rounding(Rounding::same(crate::theme::RADIUS_CONTROL)),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked();
            if enter || add_clicked {
                let candidate = exclude_input.trim();
                if !candidate.is_empty()
                    && !model
                        .exclude_patterns
                        .iter()
                        .any(|p| p.eq_ignore_ascii_case(candidate))
                {
                    model.exclude_patterns.push(candidate.to_owned());
                }
                exclude_input.clear();
            }
        });
    });

    card(ui, |ui| {
        let size_text: std::borrow::Cow<'static, str> = match thumb_cache_stats {
            Some((files, bytes)) => {
                let formatted = crate::library::format_bytes(bytes);
                std::borrow::Cow::Owned(if crate::i18n::is_english() {
                    format!("{files} cached cover(s) · {formatted}")
                } else {
                    format!("{files} portada(s) en caché · {formatted}")
                })
            }
            None => std::borrow::Cow::Borrowed(tr("Calculando tamaño…", "Calculating size…")),
        };
        setting_row(
            ui,
            tr("Caché de portadas", "Cover cache"),
            &size_text,
            |ui| {
                let has_files =
                    thumb_cache_stats.is_some_and(|(files, bytes)| files > 0 || bytes > 0);
                let button = egui::Button::new(
                    RichText::new(tr("Vaciar caché de portadas", "Clear cover cache"))
                        .size(11.0)
                        .color(if has_files {
                            Theme::text_primary()
                        } else {
                            Theme::text_muted()
                        }),
                )
                .fill(Theme::bg_subtle())
                .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
                if ui
                    .add_enabled(has_files, button)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(tr(
                        "Borra las miniaturas guardadas en disco; se regeneran al mostrar cada PDF",
                        "Deletes cached thumbnails on disk; they regenerate when viewing each PDF",
                    ))
                    .clicked()
                {
                    *action = Some(SettingsAction::ClearThumbCache);
                }
            },
        );
    });
}

fn reader(ui: &mut egui::Ui, model: &mut SettingsModel) {
    section_head(
        ui,
        tr("Lector", "Reader"),
        tr(
            "El lector muestra las páginas reales del PDF con render progresivo. El desplazamiento continuo y el zoom se controlan desde la barra del documento.",
            "The reader renders actual PDF pages progressively. Continuous scrolling and zoom are controlled from the document bar.",
        ),
    );

    card(ui, |ui| {
        setting_row(
            ui,
            tr("Zoom inicial", "Initial zoom"),
            tr(
                "Cómo se abre un documento por primera vez.",
                "How a document opens the first time.",
            ),
            |ui| {
                if let Some(zoom) = segmented(
                    ui,
                    model.zoom,
                    &[
                        (ZoomPreference::FitWidth, tr("Al ancho", "Fit width")),
                        (ZoomPreference::FitPage, tr("A la página", "Fit page")),
                        (ZoomPreference::ActualSize, tr("Tamaño real", "Actual size")),
                    ],
                ) {
                    model.zoom = zoom;
                }
            },
        );
        ui.label(
            RichText::new(if crate::i18n::is_english() {
                format!("Will open as: {}.", model.zoom.label())
            } else {
                format!("Se abrirá: {}.", model.zoom.label())
            })
            .size(10.0)
            .color(Theme::text_muted()),
        );
        crate::theme::hairline_divider(ui);
        setting_row(
            ui,
            tr(
                "Conservar imágenes en modo oscuro",
                "Preserve images in dark mode",
            ),
            tr(
                "Mantiene los colores originales de fotos, capturas y gráficos en Oscuro suave y Oscuro invertido. Las páginas escaneadas y diagramas monocromos se siguen invirtiendo para evitar deslumbrar.",
                "Keeps original colors for photos, screenshots, and charts in Dark Soft and Dark Inverted. Scanned pages and monochrome diagrams remain inverted to prevent glare.",
            ),
            |ui| {
                toggle(ui, &mut model.preserve_images_in_dark);
            },
        );
        crate::theme::hairline_divider(ui);
        setting_row(
            ui,
            tr("Conservar imágenes en sepia", "Preserve images in sepia"),
            tr(
                "Evita tintar de sepia fotos, capturas y gráficos en color. Los escaneos completos y diagramas monocromos conservan el tono cálido del papel.",
                "Skips the sepia tint on color photos, screenshots, and charts. Full-page scans and monochrome diagrams keep the warm paper tone.",
            ),
            |ui| {
                toggle(ui, &mut model.preserve_images_in_sepia);
            },
        );
    });

    card(ui, |ui| {
        ui.label(
            RichText::new(
                "Atajos del lector: Ctrl + / − / 0 para el zoom, Espacio para desplazar, \
                 I para el índice y Esc para volver.",
            )
            .size(10.5)
            .color(Theme::text_secondary()),
        );
    });
}

fn index(
    ui: &mut egui::Ui,
    state: &mut SettingsState,
    model: &mut SettingsModel,
    counts: &LibraryCounts,
    action: &mut Option<SettingsAction>,
) {
    section_head(
        ui,
        tr("Índice", "Index"),
        tr(
            "El catálogo local guarda las rutas, los metadatos y el estado de cada documento. Vive en tu disco y no sale del equipo.",
            "The local catalog stores paths, metadata, and status for every document. It stays on your disk.",
        ),
    );

    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    Theme::bold(
                        if crate::i18n::is_english() {
                            format!("{} documents", counts.all)
                        } else {
                            format!("{} documentos", counts.all)
                        },
                        15.0,
                    )
                    .color(Theme::text_primary()),
                );
                ui.label(
                    RichText::new(if crate::i18n::is_english() {
                        format!(
                            "{} pages · {} referenced",
                            counts.pages,
                            format_bytes(counts.size)
                        )
                    } else {
                        format!(
                            "{} páginas · {} referenciados",
                            counts.pages,
                            format_bytes(counts.size)
                        )
                    })
                    .size(10.5)
                    .color(Theme::text_secondary()),
                );
                if counts.broken() > 0 {
                    ui.label(
                        RichText::new(if crate::i18n::is_english() {
                            format!("{} need attention", counts.broken())
                        } else {
                            format!("{} necesitan atención", counts.broken())
                        })
                        .size(10.5)
                        .color(Theme::danger()),
                    );
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let reconcile = egui::Button::new(
                    RichText::new(tr("Reconciliar", "Reconcile"))
                        .size(11.0)
                        .color(Theme::text_primary()),
                )
                .fill(Theme::bg_subtle())
                .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
                if ui.add(reconcile).clicked() {
                    *action = Some(SettingsAction::Reconcile);
                }
            });
        });

        crate::theme::hairline_divider(ui);
        ui.horizontal(|ui| {
            let open = egui::Button::new(
                RichText::new(tr("Abrir carpeta de datos", "Open data folder"))
                    .size(11.0)
                    .color(Theme::text_primary()),
            )
            .fill(Theme::bg_subtle())
            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
            .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
            if ui.add(open).clicked() {
                *action = Some(SettingsAction::OpenDataFolder);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(tr(
                        "El texto no sale del equipo",
                        "Text never leaves this device",
                    ))
                    .size(10.0)
                    .color(Theme::text_muted()),
                );
            });
        });
    });

    card(ui, |ui| {
        ui.label(
            Theme::semibold(tr("BÚSQUEDA POR CONTENIDO", "FULL-TEXT SEARCH"), 9.5)
                .color(Theme::text_muted()),
        );
        ui.add(
            egui::Label::new(
                RichText::new(if crate::i18n::is_english() {
                    format!(
                        "Per-page Tantivy index active on disk alongside the compressed text store. \
                         Documents detected without a text layer (scanned): {}.",
                        counts.scanned
                    )
                } else {
                    format!(
                        "Índice Tantivy por página activo en disco junto con el almacén comprimido de \
                         texto. Documentos detectados sin capa de texto (escaneados): {}.",
                        counts.scanned
                    )
                })
                .size(10.5)
                .color(Theme::text_secondary()),
            )
            .wrap(),
        );
    });

    ui.add_space(12.0);
    card(ui, |ui| {
        ui.label(Theme::semibold(tr("OCR LOCAL", "LOCAL OCR"), 9.5).color(Theme::text_muted()));
        ui.add(
            egui::Label::new(
                RichText::new(tr(
                    "Convierte PDFs escaneados («Sin texto») en buscables sin salir del equipo ni modificar el archivo original.",
                    "Makes scanned («No text») PDFs searchable locally without modifying the original file.",
                ))
                .size(10.5)
                .color(Theme::text_secondary()),
            )
            .wrap(),
        );
        ui.add_space(8.0);
        let win_summary: std::borrow::Cow<'static, str> = if state.ocr_status.windows_available {
            std::borrow::Cow::Owned(format!(
                "Windows OCR: {}",
                state.ocr_status.windows_languages.join(", ")
            ))
        } else {
            std::borrow::Cow::Borrowed(tr(
                "Windows OCR: sin paquetes de idioma detectados",
                "Windows OCR: no language packs detected",
            ))
        };
        let tess_summary: std::borrow::Cow<'_, str> =
            match state.ocr_status.tesseract_path.as_deref() {
                Some(path) if !state.ocr_status.tesseract_languages.is_empty() => {
                    std::borrow::Cow::Owned(format!(
                        "Tesseract: {} ({})",
                        path,
                        state.ocr_status.tesseract_languages.join(", ")
                    ))
                }
                Some(path) => std::borrow::Cow::Owned(format!("Tesseract: {path}")),
                None => std::borrow::Cow::Borrowed(tr(
                    "Tesseract externo: no detectado (opcional)",
                    "External Tesseract: not detected (optional)",
                )),
            };
        ui.label(RichText::new(win_summary.as_ref()).size(10.5).color(
            if state.ocr_status.windows_available {
                Theme::success()
            } else {
                Theme::text_muted()
            },
        ));
        ui.add(
            egui::Label::new(
                RichText::new(tess_summary.as_ref())
                    .size(10.5)
                    .color(Theme::text_secondary()),
            )
            .wrap(),
        );
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            ui.label(
                RichText::new(tr("Motor:", "Engine:"))
                    .size(11.0)
                    .color(Theme::text_secondary()),
            );
            for (kind, label) in [
                (OcrEngineUiPreference::Auto, tr("Automático", "Automatic")),
                (OcrEngineUiPreference::Windows, "Windows OCR"),
                (OcrEngineUiPreference::Tesseract, "Tesseract"),
            ] {
                if ui
                    .selectable_label(model.ocr_engine == kind, label)
                    .clicked()
                {
                    model.ocr_engine = kind;
                }
            }
            if crate::theme::ghost_button(
                ui,
                format!("{} {}", icons::ARROWS_CLOCKWISE, tr("Detectar", "Detect")),
                false,
            )
            .clicked()
            {
                *action = Some(SettingsAction::ProbeOcr);
            }
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            ui.label(
                RichText::new(tr("Calidad:", "Quality:"))
                    .size(11.0)
                    .color(Theme::text_secondary()),
            );
            for (dpi, label) in [
                (
                    woffices_core::OCR_MIN_DPI,
                    tr("150 DPI (rápido)", "150 DPI (fast)"),
                ),
                (
                    woffices_core::OCR_DEFAULT_DPI,
                    tr("200 DPI (equilibrado)", "200 DPI (balanced)"),
                ),
                (
                    woffices_core::OCR_MAX_DPI,
                    tr("300 DPI (alta)", "300 DPI (high)"),
                ),
            ] {
                if ui.selectable_label(model.ocr_dpi == dpi, label).clicked() {
                    model.ocr_dpi = dpi;
                }
            }
        });
        ui.add_space(6.0);
        let mut lang_options: Vec<&str> = Vec::new();
        if matches!(
            model.ocr_engine,
            OcrEngineUiPreference::Auto | OcrEngineUiPreference::Windows
        ) {
            for lang in &state.ocr_status.windows_languages {
                if !lang_options.contains(&lang.as_str()) {
                    lang_options.push(lang.as_str());
                }
            }
        }
        if matches!(
            model.ocr_engine,
            OcrEngineUiPreference::Auto | OcrEngineUiPreference::Tesseract
        ) {
            for lang in &state.ocr_status.tesseract_languages {
                if !lang_options.contains(&lang.as_str()) {
                    lang_options.push(lang.as_str());
                }
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            ui.label(
                RichText::new(tr("Idioma:", "Language:"))
                    .size(11.0)
                    .color(Theme::text_secondary()),
            );
            let current_label = if model.ocr_language.trim().is_empty() {
                tr("Automático", "Automatic")
            } else {
                model.ocr_language.as_str()
            };
            egui::ComboBox::from_id_salt("ocr_language_combo")
                .selected_text(current_label)
                .width(140.0)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(
                            model.ocr_language.is_empty(),
                            tr("Automático", "Automatic"),
                        )
                        .clicked()
                    {
                        model.ocr_language.clear();
                    }
                    for lang in &lang_options {
                        if ui
                            .selectable_label(model.ocr_language == *lang, *lang)
                            .clicked()
                        {
                            model.ocr_language = (*lang).to_owned();
                        }
                    }
                });
            ui.add(
                egui::TextEdit::singleline(&mut model.ocr_language)
                    .desired_width(130.0)
                    .hint_text(tr("o código (spa+eng)", "or code (spa+eng)")),
            );
        });
        if matches!(
            model.ocr_engine,
            OcrEngineUiPreference::Auto | OcrEngineUiPreference::Tesseract
        ) {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("tesseract.exe:")
                        .size(11.0)
                        .color(Theme::text_secondary()),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut model.ocr_tesseract_path)
                        .desired_width(240.0)
                        .hint_text(tr("Detectar en PATH", "Auto-detect in PATH")),
                );
                if crate::theme::ghost_button(ui, tr("Examinar…", "Browse…"), false).clicked() {
                    *action = Some(SettingsAction::BrowseTesseract);
                }
            });
        }
        ui.add_space(6.0);
        ui.checkbox(
            &mut model.ocr_auto_queue,
            tr(
                "Ejecutar OCR automáticamente en nuevos PDFs escaneados",
                "Automatically run OCR on newly detected scanned PDFs",
            ),
        );
        if state.ocr_status.active_jobs > 0 || state.ocr_status.paused_jobs > 0 {
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(if crate::i18n::is_english() {
                        format!(
                            "Queue: {} active · {} paused",
                            state.ocr_status.active_jobs, state.ocr_status.paused_jobs
                        )
                    } else {
                        format!(
                            "Cola: {} activos · {} pausados",
                            state.ocr_status.active_jobs, state.ocr_status.paused_jobs
                        )
                    })
                    .size(10.5)
                    .color(Theme::text_secondary()),
                );
                if state.ocr_status.paused_jobs > 0
                    && crate::theme::ghost_button(
                        ui,
                        format!("{} {}", icons::PLAY, tr("Reanudar cola", "Resume queue")),
                        false,
                    )
                    .clicked()
                {
                    *action = Some(SettingsAction::ResumeOcrQueue);
                }
                if crate::theme::ghost_button(
                    ui,
                    format!("{} {}", icons::X, tr("Limpiar cola", "Clear queue")),
                    false,
                )
                .clicked()
                {
                    *action = Some(SettingsAction::ClearOcrQueue);
                }
            });
        }
    });

    ui.add_space(12.0);
    card(ui, |ui| {
        ui.label(
            Theme::semibold(
                tr("ESTADÍSTICAS LOCALES DE LECTURA", "LOCAL READING STATS"),
                9.5,
            )
            .color(Theme::text_muted()),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 24.0;
            stat_metric(
                ui,
                tr("Páginas leídas", "Pages read"),
                &counts.reading_pages_total.to_string(),
            );
            stat_metric(
                ui,
                tr("Tiempo aproximado", "Approx. time"),
                &format_approx_duration(counts.reading_seconds_total),
            );
            stat_metric(ui, tr("Sin leer", "Unread"), &counts.unread.to_string());
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if state.confirm_reset_stats {
                ui.label(
                    RichText::new(tr(
                        "¿Reiniciar las estadísticas guardadas?",
                        "Reset saved statistics?",
                    ))
                    .size(11.5)
                    .color(Theme::warning()),
                );
                let confirm = egui::Button::new(
                    Theme::semibold(tr("Sí, reiniciar", "Yes, reset"), 11.5).color(Color32::WHITE),
                )
                .fill(Theme::danger_fill())
                .stroke(Stroke::NONE)
                .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
                let confirm_resp = ui
                    .add(confirm.min_size(Vec2::new(0.0, 30.0)))
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if confirm_resp.has_focus() {
                    crate::theme::paint_focus_ring(
                        ui.painter(),
                        confirm_resp.rect,
                        Rounding::same(crate::theme::RADIUS_CONTROL),
                    );
                }
                if confirm_resp.clicked() {
                    state.confirm_reset_stats = false;
                    *action = Some(SettingsAction::ResetStats);
                }
                let cancel = egui::Button::new(
                    RichText::new(tr("Cancelar", "Cancel"))
                        .size(11.5)
                        .color(Theme::text_primary()),
                )
                .fill(Theme::bg_subtle())
                .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
                let cancel_resp = ui
                    .add(cancel.min_size(Vec2::new(0.0, 30.0)))
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if cancel_resp.has_focus() {
                    crate::theme::paint_focus_ring(
                        ui.painter(),
                        cancel_resp.rect,
                        Rounding::same(crate::theme::RADIUS_CONTROL),
                    );
                }
                if cancel_resp.clicked() {
                    state.confirm_reset_stats = false;
                }
            } else {
                let reset = egui::Button::new(
                    RichText::new(tr("Reiniciar estadísticas", "Reset stats"))
                        .size(11.5)
                        .color(Theme::text_primary()),
                )
                .fill(Theme::bg_subtle())
                .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
                let reset_resp = ui
                    .add(reset.min_size(Vec2::new(0.0, 30.0)))
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if reset_resp.has_focus() {
                    crate::theme::paint_focus_ring(
                        ui.painter(),
                        reset_resp.rect,
                        Rounding::same(crate::theme::RADIUS_CONTROL),
                    );
                }
                if reset_resp.clicked() {
                    state.confirm_reset_stats = true;
                }
            }
        });
    });

    ui.add_space(12.0);
    card(ui, |ui| {
        ui.label(
            Theme::semibold(tr("RESPALDO PORTABLE", "PORTABLE BACKUP"), 9.5)
                .color(Theme::text_muted()),
        );
        ui.add_space(4.0);
        ui.add(
            egui::Label::new(
                RichText::new(tr(
                    "Exporta o importa metadatos manuales, etiquetas, favoritos, estado leído, progreso y búsquedas guardadas en un JSON versionado. No copia ni modifica tus PDF.",
                    "Export or import manual metadata, tags, favorites, read state, progress, and saved searches as versioned JSON. Never copies or modifies your PDFs.",
                ))
                .size(10.5)
                .color(Theme::text_secondary()),
            )
            .wrap(),
        );
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
            let export = egui::Button::new(
                RichText::new(tr("Exportar respaldo…", "Export backup…"))
                    .size(11.5)
                    .color(Theme::text_primary()),
            )
            .fill(Theme::bg_subtle())
            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
            .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
            if ui
                .add(export.min_size(Vec2::new(0.0, 30.0)))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                *action = Some(SettingsAction::ExportBackup);
            }
            let import = egui::Button::new(
                RichText::new(tr("Importar respaldo…", "Import backup…"))
                    .size(11.5)
                    .color(Theme::text_primary()),
            )
            .fill(Theme::bg_subtle())
            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
            .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
            if ui
                .add(import.min_size(Vec2::new(0.0, 30.0)))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                *action = Some(SettingsAction::ImportBackup);
            }
        });
        if let Some((ok, message)) = state.backup_status.as_ref() {
            ui.add_space(10.0);
            let (icon, color) = if *ok {
                (icons::CHECK, Theme::success())
            } else {
                (icons::WARNING, Theme::danger())
            };
            let bg = crate::theme::lerp_color(Theme::bg_surface(), color, 0.12);
            let border = crate::theme::lerp_color(Theme::bg_surface(), color, 0.30);
            egui::Frame::none()
                .fill(bg)
                .stroke(Stroke::new(1.0_f32, border))
                .rounding(Rounding::same(crate::theme::RADIUS_CONTROL))
                .inner_margin(egui::Margin::symmetric(10.0, 7.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(RichText::new(icon).size(12.0).color(color));
                        ui.add(
                            egui::Label::new(RichText::new(message).size(11.0).color(color)).wrap(),
                        );
                    });
                });
        }
    });
}

fn stat_metric(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.vertical(|ui| {
        ui.label(
            RichText::new(value)
                .size(16.0)
                .strong()
                .monospace()
                .color(Theme::text_primary()),
        );
        ui.label(RichText::new(label).size(10.5).color(Theme::text_muted()));
    });
}

fn format_approx_duration(seconds: u64) -> String {
    let mins = seconds / 60;
    let hours = mins / 60;
    let rem_mins = mins % 60;
    if hours > 0 {
        format!("≈ {hours} h {rem_mins} min")
    } else {
        format!("≈ {mins} min")
    }
}

fn shortcuts(ui: &mut egui::Ui) {
    section_head(
        ui,
        tr("Atajos", "Shortcuts"),
        tr(
            "Los atajos son los que la aplicación atiende hoy. La paleta de comandos permite descubrirlos sin memorizarlos.",
            "These are the shortcuts currently handled by the app. The command palette helps you discover them.",
        ),
    );
    card(ui, |ui| {
        for group in SHORTCUT_GROUPS {
            ui.label(
                Theme::semibold(
                    crate::overlays::shortcut_group_title(group.title).to_uppercase(),
                    9.5,
                )
                .color(Theme::text_muted()),
            );
            ui.add_space(4.0);
            for (label, keys) in group.rows {
                shortcut_row(ui, crate::overlays::shortcut_row_label(label), keys);
            }
            ui.add_space(8.0);
        }
    });
}

fn file_association(ui: &mut egui::Ui, state: &SettingsState, action: &mut Option<SettingsAction>) {
    section_head(
        ui,
        tr("Archivos", "Files"),
        tr(
            "Añade Woffices a «Abrir con» para los archivos .pdf sin cambiar la aplicación predeterminada de Windows.",
            "Add Woffices to Open with for .pdf files without changing your Windows default app.",
        ),
    );

    let status = state.association;
    let (badge_icon, badge_text, badge_color) = if status.is_default && status.registered {
        (
            icons::CHECK,
            tr("Predeterminada", "Default"),
            Theme::success(),
        )
    } else if status.registered {
        (
            icons::CHECK,
            tr("Disponible en «Abrir con»", "Available in Open with"),
            Theme::success(),
        )
    } else if status.other_installation {
        (
            icons::WARNING,
            tr(
                "Otra instalación registrada",
                "Another installation registered",
            ),
            Theme::warning(),
        )
    } else {
        (
            icons::X_CIRCLE,
            tr("No registrada", "Not registered"),
            Theme::text_muted(),
        )
    };

    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    Theme::semibold(format!("{badge_icon}  {badge_text}"), 12.0)
                        .color(badge_color),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(tr(
                            "Al registrarlo, clic derecho sobre un PDF > Abrir con > Documento PDF (Woffices Docs).",
                            "Once registered, right-click a PDF > Open with > Woffices Docs.",
                        ))
                        .size(10.5)
                        .color(Theme::text_secondary()),
                    )
                    .wrap(),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let button = if status.registered {
                    egui::Button::new(
                        RichText::new(tr("Quitar de «Abrir con»", "Remove from Open with"))
                            .size(11.0)
                            .color(Theme::text_primary()),
                    )
                    .fill(Theme::bg_subtle())
                    .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
                    .rounding(Rounding::same(crate::theme::RADIUS_CONTROL))
                } else {
                    let label = if status.other_installation {
                        tr("Apuntar a esta copia", "Point to this copy")
                    } else {
                        tr("Añadir a «Abrir con»", "Add to Open with")
                    };
                    egui::Button::new(RichText::new(label).size(11.0).color(Color32::WHITE))
                        .fill(Theme::accent_fill())
                        .stroke(Stroke::NONE)
                        .rounding(Rounding::same(crate::theme::RADIUS_CONTROL))
                };
                if ui.add(button).clicked() {
                    *action = Some(if status.registered {
                        SettingsAction::UnassociatePdf
                    } else {
                        SettingsAction::AssociatePdf
                    });
                }
            });
        });

        crate::theme::hairline_divider(ui);
        ui.horizontal(|ui| {
            let open = egui::Button::new(
                RichText::new(tr(
                    "Elegir como predeterminada en Windows",
                    "Set as default in Windows",
                ))
                .size(11.0)
                .color(Theme::text_primary()),
            )
            .fill(Theme::bg_subtle())
            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
            .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
            if ui.add(open).clicked() {
                *action = Some(SettingsAction::OpenDefaultApps);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(tr(
                        "Decisión de Windows, nunca forzada por la app",
                        "Controlled by Windows, never forced by the app",
                    ))
                    .size(10.0)
                    .color(Theme::text_muted()),
                );
            });
        });
    });

    card(ui, |ui| {
        ui.add(
            egui::Label::new(
                RichText::new(tr(
                    "La asociación se guarda solo en tu perfil de Windows (HKCU), sin administrador y sin tocar la elección de otro lector. Al abrir un PDF desde el Explorador, Woffices abre ese archivo en su ruta original sin copiarlo.",
                    "The association is saved only in your Windows profile (HKCU), without admin rights or overriding another reader. Opening a PDF from Explorer opens the original file in place.",
                ))
                .size(10.5)
                .color(Theme::text_secondary()),
            )
            .wrap(),
        );
    });
}

fn about(ui: &mut egui::Ui, action: &mut Option<SettingsAction>) {
    section_head(
        ui,
        tr("Acerca de Woffices Docs", "About Woffices Docs"),
        tr(
            "Biblioteca documental local-first para Windows 10 y 11 de 64 bits.",
            "Local-first document library for 64-bit Windows 10 and 11.",
        ),
    );

    card(ui, |ui| {
        ui.horizontal(|ui| {
            if let Some(logo) = crate::logo::logo_texture(ui.ctx()) {
                ui.add(egui::Image::new(&logo).fit_to_exact_size(Vec2::splat(44.0)));
                ui.add_space(4.0);
            }
            ui.vertical(|ui| {
                ui.label(Theme::bold("Woffices Docs", 16.0).color(Theme::text_primary()));
                ui.label(
                    RichText::new(if crate::i18n::is_english() {
                        format!("Version {} · native app", env!("CARGO_PKG_VERSION"))
                    } else {
                        format!("Versión {} · aplicación nativa", env!("CARGO_PKG_VERSION"))
                    })
                    .size(10.5)
                    .color(Theme::text_secondary()),
                );
            });
        });
        crate::theme::hairline_divider(ui);
        setting_row(
            ui,
            tr("Modelo", "Model"),
            tr(
                "Gratuito, sin cuenta y sin suscripción. Sin nube ni telemetría.",
                "Free, no account, no subscription. No cloud or telemetry.",
            ),
            |ui| {
                ui.label(Theme::semibold("Local-first", 10.0).color(Theme::success()));
            },
        );
        crate::theme::hairline_divider(ui);
        setting_row(
            ui,
            tr("Plataforma", "Platform"),
            tr(
                "Windows 10 y 11, 64 bits. El MVP no distribuye otras arquitecturas.",
                "Windows 10 and 11, 64-bit. Other architectures are not included in the MVP.",
            ),
            |ui| {
                keycap(ui, "win-x64");
            },
        );
        crate::theme::hairline_divider(ui);
        setting_row(
            ui,
            tr("Tecnología", "Technology"),
            tr(
                "Rust, egui y PDFium. Sin Electron ni servicios externos.",
                "Rust, egui, and PDFium. No Electron or external services.",
            ),
            |ui| {
                keycap(ui, "Rust");
            },
        );
        crate::theme::hairline_divider(ui);
        setting_row(
            ui,
            tr("Licencia", "License"),
            tr(
                "Copyright (c) 2026 Woffices. Incluye avisos de terceros y fuentes OFL 1.1.",
                "Copyright (c) 2026 Woffices. Includes third-party and OFL 1.1 font notices.",
            ),
            |ui| {
                keycap(ui, "MIT");
            },
        );
    });

    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let shortcuts = egui::Button::new(
                RichText::new(tr("Ver atajos", "View shortcuts"))
                    .size(11.0)
                    .color(Theme::text_primary()),
            )
            .fill(Theme::bg_subtle())
            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
            .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
            if ui.add(shortcuts).clicked() {
                *action = Some(SettingsAction::ShowShortcuts);
            }
            let licenses = egui::Button::new(
                RichText::new(tr("Ver licencias de terceros", "View third-party licenses"))
                    .size(11.0)
                    .color(Theme::text_primary()),
            )
            .fill(Theme::bg_subtle())
            .stroke(Stroke::new(1.0_f32, Theme::border_subtle()))
            .rounding(Rounding::same(crate::theme::RADIUS_CONTROL));
            if ui.add(licenses).clicked() {
                *action = Some(SettingsAction::ShowLicenses);
            }
        });
        ui.add_space(8.0);
        ui.add(
            egui::Label::new(
                RichText::new(tr(
                    "Los PDF se referencian en su ruta original: no se copian ni se suben a ningún servidor.",
                    "PDFs are referenced at their original path: they are never copied or uploaded.",
                ))
                .size(10.5)
                .color(Theme::text_muted()),
            )
            .wrap(),
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appearance_settings_show_all_accent_presets() {
        let mut state = SettingsState::default();
        let mut model = SettingsModel::default();
        let counts = LibraryCounts::default();
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let size = Vec2::new(1200.0, 800.0);
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), size)),
            ..egui::RawInput::default()
        };
        let mut draw = |ctx: &egui::Context| {
            let _ = render_settings(ctx, &mut state, &mut model, &counts);
        };
        let _ = ctx.run(input(), &mut draw);
        let output = ctx.run(input(), &mut draw);

        let mut prev_right = 0.0_f32;
        for preset in AccentPreset::ALL {
            let label = crate::theme::accent_preset_label(preset);
            let rect = output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.job.text == label => {
                        Some(text.visual_bounding_rect())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("faltó el preset «{label}»"));
            assert!(
                rect.left() > prev_right,
                "el preset «{label}» se solapó o invirtió: {rect:?} vs {prev_right}"
            );
            assert!(
                rect.right() <= size.x,
                "el preset «{label}» se salió de la ventana: {rect:?}"
            );
            prev_right = rect.right();
        }
    }

    #[test]
    fn appearance_settings_fit_minimum_window() {
        let mut state = SettingsState::default();
        let mut model = SettingsModel::default();
        let counts = LibraryCounts::default();
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let size = Vec2::new(640.0, 1400.0);
        let input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), size)),
            ..egui::RawInput::default()
        };
        let mut draw = |ctx: &egui::Context| {
            let _ = render_settings(ctx, &mut state, &mut model, &counts);
        };
        let _ = ctx.run(input(), &mut draw);
        let output = ctx.run(input(), &mut draw);

        let theme_rects: Vec<(&str, Rect)> = [
            "Sigue a Windows",
            "Oscuro neutro",
            "Espresso nocturno",
            "Marfil diurno",
            "Editorial",
        ]
        .into_iter()
        .map(|label| {
            let rect = output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.job.text == label => {
                        Some(text.visual_bounding_rect())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("faltó «{label}» en Ajustes → Apariencia a 640 px"));
            assert!(
                rect.right() <= size.x,
                "«{label}» se salió a 640 px: {rect:?}"
            );
            (label, rect)
        })
        .collect();
        for (i, (label_a, rect_a)) in theme_rects.iter().enumerate() {
            for (label_b, rect_b) in theme_rects.iter().skip(i + 1) {
                assert!(
                    !rect_a.intersects(*rect_b),
                    "las tarjetas de tema «{label_a}» y «{label_b}» se solaparon a 640 px: {rect_a:?} vs {rect_b:?}"
                );
            }
        }

        for group in [
            vec!["Cómoda", "Compacta"],
            AccentPreset::ALL
                .into_iter()
                .map(crate::theme::accent_preset_label)
                .collect(),
        ] {
            let mut prev_right = 0.0_f32;
            for label in group {
                let rect = output
                    .shapes
                    .iter()
                    .find_map(|clipped| match &clipped.shape {
                        egui::Shape::Text(text) if text.galley.job.text == label => {
                            Some(text.visual_bounding_rect())
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| {
                        let texts: Vec<&str> = output
                            .shapes
                            .iter()
                            .filter_map(|c| match &c.shape {
                                egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                                _ => None,
                            })
                            .collect();
                        panic!("faltó «{label}» a 640 px de ancho. textos={texts:?}")
                    });
                assert!(
                    rect.left() > prev_right,
                    "«{label}» se solapó o invirtió a 640 px: {rect:?} vs {prev_right}"
                );
                assert!(
                    rect.right() <= size.x,
                    "«{label}» se salió a 640 px: {rect:?}"
                );
                prev_right = rect.right();
            }
        }
    }

    #[test]
    fn library_settings_show_exclude_patterns_editor() {
        let mut state = SettingsState {
            section: SettingsSection::Library,
            ..SettingsState::default()
        };
        let mut model = SettingsModel {
            exclude_patterns: vec!["**/borradores/**".to_owned()],
            ..SettingsModel::default()
        };
        let counts = LibraryCounts::default();
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let size = Vec2::new(640.0, 1200.0);
        let input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), size)),
            ..egui::RawInput::default()
        };
        let mut draw = |ctx: &egui::Context| {
            let _ = render_settings(ctx, &mut state, &mut model, &counts);
        };
        let _ = ctx.run(input(), &mut draw);
        let output = ctx.run(input(), &mut draw);

        let find_rect = |needle: &str| {
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.job.text.contains(needle) => {
                        Some(text.visual_bounding_rect())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| {
                    let texts: Vec<&str> = output
                        .shapes
                        .iter()
                        .filter_map(|c| match &c.shape {
                            egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                            _ => None,
                        })
                        .collect();
                    panic!("faltó «{needle}» en Ajustes → Biblioteca. textos={texts:?}")
                })
        };
        for needle in ["PATRONES EXCLUIDOS", "**/borradores/**", "Quitar", "Añadir"] {
            let rect = find_rect(needle);
            assert!(
                rect.right() <= size.x,
                "«{needle}» se salió a 640 px: {rect:?}"
            );
        }
        assert!(
            find_rect("**/borradores/**").right() < find_rect("Quitar").left(),
            "el patrón se solapó con «Quitar»"
        );
    }

    #[test]
    fn settings_render_in_english_when_locale_is_en() {
        crate::i18n::set_locale(crate::i18n::Locale::En);
        let mut state = SettingsState::default();
        let mut model = SettingsModel {
            language: LanguagePreference::En,
            ..SettingsModel::default()
        };
        let counts = LibraryCounts::default();
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let size = Vec2::new(960.0, 900.0);
        let input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), size)),
            ..egui::RawInput::default()
        };
        let output = ctx.run(input(), |ctx| {
            let _ = render_settings(ctx, &mut state, &mut model, &counts);
        });
        crate::i18n::set_locale(crate::i18n::Locale::Es);

        let texts: Vec<&str> = output
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                _ => None,
            })
            .collect();
        for expected in [
            "Settings",
            "Appearance",
            "Language",
            "Interface theme",
            "Density",
        ] {
            assert!(
                texts.contains(&expected),
                "faltó «{expected}» en inglés: {texts:?}"
            );
        }
    }

    #[test]
    fn index_settings_show_backup_controls() {
        let mut state = SettingsState {
            section: SettingsSection::Index,
            backup_status: Some((true, "Respaldo exportado (12 documentos).".to_owned())),
            ..SettingsState::default()
        };
        let mut model = SettingsModel::default();
        let counts = LibraryCounts::default();
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let size = Vec2::new(640.0, 1200.0);
        let input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), size)),
            ..egui::RawInput::default()
        };
        let mut draw = |ctx: &egui::Context| {
            let _ = render_settings(ctx, &mut state, &mut model, &counts);
        };
        let _ = ctx.run(input(), &mut draw);
        let output = ctx.run(input(), &mut draw);

        for needle in [
            "RESPALDO PORTABLE",
            "Exportar respaldo…",
            "Importar respaldo…",
            "Respaldo exportado (12 documentos).",
        ] {
            let rect = output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.job.text.contains(needle) => {
                        Some(text.visual_bounding_rect())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("faltó «{needle}» en Ajustes → Índice"));
            assert!(
                rect.right() <= size.x,
                "«{needle}» se salió a 640 px: {rect:?}"
            );
        }
    }
}
