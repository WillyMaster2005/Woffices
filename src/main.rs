#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod color_filter;
mod engine;
mod theme;
mod ui;

use app::PdfViewerApp;
use eframe::egui;
use theme::ImpeccableTheme;

fn main() -> Result<(), eframe::Error> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Visor PDF • Modo Oscuro")
            .with_inner_size([1100.0, 850.0])
            .with_min_inner_size([640.0, 480.0])
            .with_active(true),
        ..Default::default()
    };

    eframe::run_native(
        "Visor PDF • Modo Oscuro",
        options,
        Box::new(|cc| {
            // El tema se instala una sola vez; no se reasigna en cada frame.
            ImpeccableTheme::apply(&cc.egui_ctx);

            let mut app = PdfViewerApp::default();
            if let Some(arg_path) = std::env::args().nth(1) {
                app.open_file(arg_path);
            }
            Ok(Box::new(app))
        }),
    )
}
