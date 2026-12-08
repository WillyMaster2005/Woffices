#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg_attr(test, allow(clippy::expect_used, clippy::unwrap_used, clippy::panic))]

mod app;
mod clock;

use app::WofficesApp;
use eframe::egui;
use woffices_ui::Theme;

fn main() -> Result<(), eframe::Error> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Woffices Docs")
            .with_inner_size([1100.0, 850.0])
            .with_min_inner_size([640.0, 480.0])
            .with_active(true),
        ..Default::default()
    };

    eframe::run_native(
        "Woffices Docs",
        options,
        Box::new(|creation_context| {
            // El tema se instala una sola vez; no se reasigna en cada frame.
            Theme::apply(&creation_context.egui_ctx);

            let mut app = WofficesApp::default();
            if let Some(path) = std::env::args().nth(1) {
                app.open_file(path);
            }
            Ok(Box::new(app))
        }),
    )
}
