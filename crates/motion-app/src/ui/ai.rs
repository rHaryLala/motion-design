//! Demander de l'aide à une IA en ligne sans rien lui envoyer soi-même : on copie la demande, on colle la réponse.

use crate::theme::*;
use eframe::egui::*;

/// Où on en est de l'aller-retour.
#[derive(Default)]
pub struct Trip {
    pub copied: bool,
    /// Ce qui n'allait pas dans la réponse.
    pub wrong: Option<String>,
}

pub enum Go {
    Copy,
    Paste(String),
}

const SITES: [(&str, &str); 3] = [("Claude", "https://claude.ai/new"), ("ChatGPT", "https://chatgpt.com/"), ("Gemini", "https://gemini.google.com/app")];

/// Ouvre une page dans le navigateur.
fn browse(url: &str) -> bool {
    #[cfg(target_os = "windows")]
    let r = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg(url).spawn();
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let r = std::process::Command::new("xdg-open").arg(url).spawn();
    r.is_ok()
}

/// Les trois gestes. `first` et `last` disent ce qu'on copie et ce que la réponse donnera.
pub fn steps(ui: &mut Ui, trip: &mut Trip, first: &str, last: &str) -> Option<Go> {
    let mut go = None;
    let line = |ui: &mut Ui, n: usize, what: &str, add: &mut dyn FnMut(&mut Ui)| {
        Frame::new().fill(CARD).corner_radius(10).inner_margin(12).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(strong(n.to_string(), 18.0).color(LIME));
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.add(Label::new(what).wrap());
                    ui.add_space(4.0);
                    ui.horizontal(add);
                });
            });
        });
    };
    let button = |ui: &mut Ui, s: &str| ui.add(Button::new(s).fill(HOVER).min_size(vec2(90.0, 30.0))).clicked();
    line(ui, 1, first, &mut |ui| {
        if primary(ui, if trip.copied { "Copier de nouveau" } else { "Copier le texte" }, 30.0).clicked() {
            go = Some(Go::Copy);
        }
        if trip.copied {
            ui.label(RichText::new("Copié").color(LIME));
        }
    });
    line(ui, 2, "Ouvre l'IA de ton choix, colle le texte et envoie. Puis copie sa réponse.", &mut |ui| {
        for (name, url) in SITES {
            if button(ui, name) && !browse(url) {
                trip.wrong = Some(format!("Le navigateur ne s'ouvre pas. Va toi-même sur {url}"));
            }
        }
    });
    line(ui, 3, last, &mut |ui| {
        if button(ui, "Coller la réponse") {
            ui.ctx().send_viewport_cmd(ViewportCommand::RequestPaste);
        }
    });
    if let Some(e) = &trip.wrong {
        ui.add(Label::new(RichText::new(e.as_str()).color(REC)).wrap());
    }
    ui.add(Label::new(weak("Il faut Internet et un compte chez cette IA. Elle reçoit seulement le texte que tu colles, jamais ta vidéo ni ton son.").size(12.0)).wrap());
    if let Some(t) = ui.input(|i| i.events.iter().find_map(|e| if let Event::Paste(t) = e { Some(t.clone()) } else { None })) {
        trip.wrong = None;
        go = Some(Go::Paste(t));
    }
    go
}
