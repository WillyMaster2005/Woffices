#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg_attr(test, allow(clippy::expect_used, clippy::unwrap_used, clippy::panic))]

mod app;
mod cli;
mod clock;
mod config;
mod crash;
mod editor;
mod fonts;
mod ocr;
mod paths;
mod platform;
mod single_instance;
mod stats;
mod tabs;
mod thumb_cache;

use std::path::PathBuf;
use std::process::ExitCode;

use app::WofficesApp;
use cli::Command;
use eframe::egui;
use paths::Paths;
use woffices_ui::Theme;

/// Código de salida cuando la línea de comandos no se entiende.
const USAGE_EXIT: u8 = 2;

fn main() -> ExitCode {
    let command = match cli::parse(std::env::args().skip(1)) {
        Ok(command) => command,
        Err(error) => {
            eprintln!("{error}");
            eprintln!();
            eprintln!("{}", cli::USAGE);
            return ExitCode::from(USAGE_EXIT);
        }
    };

    if !matches!(command, Command::Help | Command::PdfWorker)
        && let Ok(paths) = Paths::resolve()
    {
        crash::install(paths.data_dir);
    }

    let outcome = match command {
        Command::Help => cli::print_usage(),
        Command::PdfWorker => woffices_pdf::run_pdf_worker_stdio()
            .map_err(|error| cli::CliError::Gui(error.to_string())),
        Command::OpenGui { path, page } => run_gui(path, page),
        Command::Import(folder) => cli::run_import(&folder),
        Command::Search(query) => cli::run_search(&query),
        Command::Diagnose { out } => cli::run_diagnose(out.as_deref()),
        Command::RegisterPdf => cli::run_pdf_association(true),
        Command::UnregisterPdf => cli::run_pdf_association(false),
    };

    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// Abre la interfaz con la configuración y las rutas del perfil.
fn run_gui(open: Option<PathBuf>, page: Option<usize>) -> Result<(), cli::CliError> {
    let paths = Paths::resolve()?;
    let instance_guard = match single_instance::acquire(&paths.data_dir, open.as_deref(), page) {
        Ok(single_instance::AcquireOutcome::Primary(guard)) => guard,
        Ok(single_instance::AcquireOutcome::Forwarded) => return Ok(()),
        Err(error) => {
            return Err(cli::CliError::Gui(format!(
                "no se pudo comprobar la instancia única: {error}"
            )));
        }
    };
    let loaded = config::load(&paths.config_file);

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Woffices Docs")
        .with_decorations(false)
        .with_inner_size([1100.0, 850.0])
        .with_min_inner_size([640.0, 480.0])
        .with_active(true);
    // El logotipo también es el icono de la ventana y de la barra de tareas.
    if let Some(icon) = woffices_ui::logo::window_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Woffices Docs",
        options,
        Box::new(move |creation_context| {
            // El tema se instala una sola vez; no se reasigna en cada frame.
            let (light, warm_dark) = match loaded.config.ui.theme {
                config::UiTheme::Light => (true, false),
                config::UiTheme::WarmDark => (false, true),
                config::UiTheme::Dark => (false, false),
                config::UiTheme::System => (platform::system_prefers_light_theme(), false),
            };
            Theme::set_light_mode(light);
            Theme::set_warm_dark(warm_dark);
            Theme::set_accent_preset(loaded.config.ui.accent.accent_preset());
            Theme::set_compact_density(matches!(
                loaded.config.ui.density,
                config::Density::Compact
            ));
            Theme::apply(&creation_context.egui_ctx);
            // Fuentes OFL embebidas (modo Editorial) o nativas de Windows (modo Sistema).
            // La fuente de iconos se añade siempre: las vistas la usan para todo icono.
            let mut definitions = fonts::load_for(loaded.config.ui.font).unwrap_or_default();
            woffices_ui::icons::install(&mut definitions);
            Theme::install_fonts(&creation_context.egui_ctx, definitions);

            let mut app = WofficesApp::new(&paths, loaded);
            let instance_rx = instance_guard
                .spawn_watcher(creation_context.egui_ctx.clone())
                .ok();
            app.attach_instance(instance_guard, instance_rx);
            if let Some(path) = open {
                app.open_file_at(path, page);
            }
            Ok(Box::new(app))
        }),
    )
    .map_err(|error| cli::CliError::Gui(format!("no se pudo abrir la interfaz: {error}")))
}
