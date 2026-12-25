// Sous Windows, pas de console noire derrière la fenêtre.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod doc;
mod engine;
mod theme;
mod ui;

use eframe::egui::ViewportBuilder;

fn main() -> eframe::Result {
    // Un projet ouvert par double-clic arrive en argument.
    let file = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("Motion Design")
            .with_app_id("motion-design")
            .with_inner_size([1440.0, 860.0])
            .with_min_inner_size([1080.0, 640.0]),
        centered: true,
        ..Default::default()
    };
    eframe::run_native("Motion Design", options, Box::new(|cc| Ok(Box::new(app::App::new(cc, file)))))
}
