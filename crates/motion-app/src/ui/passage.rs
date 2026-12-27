//! Réglages d'une transition, les mêmes entre deux scènes et en calque sur une coupe.

use super::inspector::color_row;
use crate::app::App;
use crate::theme::*;
use eframe::egui::*;
use motion_core::{Dir, Hook, PASSAGE, Transition, TransitionKind};

/// Le choix du style, par famille. `layer` : seulement ceux qui vont en calque.
fn styles(ui: &mut Ui, kind: &mut TransitionKind, layer: bool) -> bool {
    let mut changed = false;
    if !layer {
        changed |= segmented(ui, kind, &[(TransitionKind::Cut, "Aucune : coupe franche")]);
    }
    for (name, list) in TransitionKind::GROUPS {
        if layer && !list[0].is_pass() {
            continue;
        }
        ui.label(weak(name).size(11.5));
        for row in list.chunks(if list.len() > 5 { 4 } else { 5 }) {
            let row: Vec<(TransitionKind, &str)> = row.iter().map(|k| (*k, k.label())).collect();
            changed |= segmented(ui, kind, &row);
        }
    }
    changed
}

/// Tous les réglages. Renvoie vrai après un changement net, qu'il vaut la peine de rejouer.
pub fn controls(app: &mut App, ui: &mut Ui, t: &mut Transition, on: Hook) -> bool {
    let layer = matches!(on, Hook::Enter(_));
    let was = t.kind;
    let mut changed = styles(ui, &mut t.kind, layer);
    if t.kind != was {
        // Chaque style a sa durée et son sens ; la couleur choisie reste.
        *t = Transition { color: t.color, ..Transition::of(t.kind) };
        app.doc.dress(on, Some(was), t.kind, was == TransitionKind::Cut && app.library.noisy);
    }
    if t.kind == TransitionKind::Cut {
        return changed;
    }
    ui.add_space(2.0);
    if t.kind.has_dir() {
        changed |= segmented(ui, &mut t.dir, &Dir::ALL);
    }
    if t.kind.has_color() {
        let mut auto = t.color.is_none();
        if switch(ui, "Couleur de l'image", &mut auto) {
            t.color = (!auto).then(|| app.doc.accent());
            changed = true;
        }
        if let Some(c) = &mut t.color {
            color_row(ui, "Couleur", c, &app.doc.project.palette());
        }
    }
    ui.horizontal(|ui| {
        ui.label("Durée");
        let most = t.dur.max(if t.kind.is_pass() { *PASSAGE.end() } else { 1.5 });
        let r = ui.add(Slider::new(&mut t.dur, *PASSAGE.start()..=most).suffix(" s").max_decimals(2));
        changed |= r.drag_stopped();
    });
    if t.kind.sound().is_some() || app.doc.sound_on(on).is_some() {
        let mut heard = app.doc.sound_on(on).is_some();
        let name = app.doc.sound_on(on).map(|s| s.name.clone()).or(t.kind.sound().map(|s| s.label().to_string()));
        if switch(ui, &format!("Bruitage « {} »", name.unwrap_or_default()), &mut heard) {
            app.doc.hush(on, t.kind, heard);
            changed = true;
        }
    }
    changed
}

/// Ce que fait une transition, quand son nom ne suffit pas.
pub fn tip(kind: TransitionKind) -> &'static str {
    match kind {
        TransitionKind::Popup => "Le sujet du plan suivant surgit, découpé, puis son décor arrive. Le découpage se fait tout seul.",
        TransitionKind::Photo => "L'image se fige en photo, puis tombe et laisse voir la suite",
        TransitionKind::Fire => "Le plan brûle et laisse voir le suivant",
        TransitionKind::Burn => "Une lumière de vieille pellicule envahit l'image",
        TransitionKind::Tear => "Le plan se déchire comme une feuille",
        TransitionKind::Unfold => "Le plan suivant se déplie comme une lettre",
        TransitionKind::Sheets => "Des papiers déchirés couvrent l'image, puis s'en vont",
        TransitionKind::Sketch => "L'image devient un dessin au crayon, puis reprend vie",
        _ => "",
    }
}
