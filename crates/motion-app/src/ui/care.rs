//! Améliorer une voix : un bouton, cinq réglages, et de quoi comparer avec l'original.

use super::inspector::num;
use crate::app::App;
use crate::theme::*;
use eframe::egui::*;
use motion_core::{Care, ImageProps, Kind};

/// Outils pour la voix du fichier son ou vidéo `id`.
pub fn tools(app: &mut App, ui: &mut Ui, id: u64) {
    let wide = vec2(ui.available_width(), 30.0);
    let Some(was) = app.doc.project.care.get(&id).copied() else {
        let b = primary(ui, "Améliorer la voix", 32.0);
        if b.on_hover_text("Fait pour une voix. Une musique y perdrait.").clicked() {
            app.doc.project.care.insert(id, Care::default());
            app.raw = None;
        }
        ui.label(weak("Retire le bruit et l'écho, rend la voix claire et d'un volume égal."));
        return;
    };
    let mut c = was;
    let mut raw = app.raw == Some(id);
    ui.label("Voix améliorée");
    if segmented(ui, &mut raw, &[(true, "Avant"), (false, "Après")]) {
        app.raw = raw.then_some(id);
    }
    let sound = app.doc.project.sound_of(id).cloned();
    if let Some(x) = sound.and_then(|a| a.tending()) {
        let text = format!("Je nettoie la voix… {:.0} %", x * 100.0);
        ui.add(ProgressBar::new(x).desired_height(18.0).fill(LIME.gamma_multiply(0.45)).text(weak(text).color(TEXT)));
    } else {
        ui.label(weak(if raw { "Tu entends l'original, pour comparer." } else { "Lance la lecture, et passe d'Avant à Après." }));
    }
    let row = |ui: &mut Ui, name: &str, v: &mut f32, tip: &str| {
        ui.scope(|ui| num(ui, name, v, 0.0..=100.0, 100.0, " %")).response.on_hover_text(tip);
        *v = v.clamp(0.0, 1.0);
    };
    row(ui, "Bruit de fond", &mut c.noise, "Souffle, ventilateur, circulation, grondement");
    row(ui, "Écho", &mut c.echo, "La pièce qui résonne autour de la voix");
    row(ui, "Clarté", &mut c.clear, "Une voix étouffée ou qui bourdonne redevient nette");
    row(ui, "Sifflantes", &mut c.hiss, "Adoucit les « s » et les « ch » qui percent");
    row(ui, "Volume égal", &mut c.level, "Remonte les passages faibles, retient les plus forts");
    if c != was {
        app.doc.project.care.insert(id, c);
        // On règle ce qu'on entend.
        app.raw = None;
    }
    if uses(app, id) > 1 {
        ui.label(weak("Vaut pour tous les morceaux coupés dans ce son."));
    }
    let b = Button::new("Retirer l'amélioration").min_size(wide);
    if ui.add(b).on_hover_text("Le son d'origine n'a jamais été modifié").clicked() {
        app.doc.project.care.remove(&id);
        app.raw = None;
    }
}

/// Ce que propose le menu du clic droit.
pub fn offer(app: &App, id: u64) -> &'static str {
    if app.doc.project.care.contains_key(&id) { "Retirer l'amélioration de la voix" } else { "Améliorer la voix" }
}

pub fn toggle(app: &mut App, id: u64) {
    if app.doc.project.care.remove(&id).is_none() {
        app.doc.project.care.insert(id, Care::default());
    }
    app.raw = None;
}

/// Nombre de morceaux de ce fichier qu'on entend dans la vidéo.
fn uses(app: &App, id: u64) -> usize {
    let p = &app.doc.project;
    let film = |k: &Kind| matches!(k, Kind::Image(ImageProps { asset, video: Some(_), .. }) if *asset == id);
    p.sounds.iter().filter(|s| s.audio == id).count() + p.every().iter().filter(|l| film(&l.kind)).count()
}
