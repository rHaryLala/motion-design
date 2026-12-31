// Sous Windows, pas de console noire derrière la fenêtre.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod alone;
mod app;
mod camera;
mod doc;
mod engine;
mod folk;
mod grade;
mod hear;
mod journey;
mod join;
mod keep;
mod keys;
mod log;
mod many;
mod mine;
#[cfg(test)]
mod monkey;
mod nest;
mod own;
mod sound;
mod split;
mod subject;
mod swap;
mod theme;
mod tie;
mod track;
mod ui;
mod words;

use eframe::egui::ViewportBuilder;

fn main() {
    log::listen();
    ui::spell::start();
    // Un projet ouvert par double-clic arrive en argument.
    let file = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    let knock = || match app::data_dir().map(|d| alone::knock(&d, file.as_deref())) {
        Some(alone::Door::Told) => std::process::exit(0),
        Some(alone::Door::Free(place)) => Some(place),
        _ => None,
    };
    // La place se rend le temps de laisser une version plus récente, déjà prête, prendre celle de ce programme.
    drop(knock());
    if let Some(d) = ui::update::versions() {
        motion_update::hand_over(&d);
    }
    let place = knock();
    let calls = place.as_ref();
    // Dans le Dock, une icône a une marge autour d'elle.
    #[cfg(target_os = "macos")]
    let icon = include_bytes!("../assets/icone-mac.png");
    #[cfg(not(target_os = "macos"))]
    let icon = include_bytes!("../assets/icone.png");
    let icon = eframe::icon_data::from_png_bytes(icon).expect("icône");
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("Hetsika")
            .with_app_id("hetsika")
            .with_icon(icon)
            .with_inner_size([1440.0, 860.0])
            .with_min_inner_size([1080.0, 640.0]),
        centered: true,
        ..Default::default()
    };
    let run = eframe::run_native("Hetsika", options, Box::new(|cc| Ok(Box::new(app::App::new(cc, file.clone(), calls)))));
    let opened = run.is_ok();
    if let Err(e) = run {
        // Sans console, une erreur au démarrage passerait inaperçue.
        eprintln!("{e}");
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("Hetsika")
            .set_description(format!(
                "La fenêtre n'a pas pu s'ouvrir. Mets à jour le pilote de ta carte graphique, puis relance.\n\nDétail : {e}"
            ))
            .show();
    }
    // Rendue avant de repartir : la nouvelle fenêtre ne doit pas appeler celle-ci.
    drop(place);
    ui::update::go();
    // Une version neuve qui n'a pas pu s'ouvrir laisse ainsi revenir l'ancienne.
    if !opened {
        std::process::exit(1);
    }
}
