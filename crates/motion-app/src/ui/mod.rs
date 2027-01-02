pub mod camera;
pub mod captions;
pub mod words;
mod care;
pub mod check;
pub mod color;
pub mod export;
pub mod field;
pub mod film;
pub mod folk;
pub mod group;
pub mod help;
pub mod home;
pub mod inspector;
pub mod library;
pub mod listing;
pub mod montage;
pub mod screens;
pub mod service;
pub mod shorts;
mod ai;
pub mod dress;
pub mod mend;
pub mod passage;
pub mod power;
pub mod reel;
pub mod retouch;
pub mod rub;
pub mod sounds;
pub mod spell;
pub mod stage;
pub mod timeline;
pub mod update;
pub mod voice;

use crate::doc::Drag;
use eframe::egui::{DragAndDrop, Pos2, Rect, Ui};

/// Objet glissé au-dessus de cette zone, avec la position de la souris.
pub fn hovering(ui: &Ui, r: Rect) -> Option<(Drag, Pos2)> {
    let d = *DragAndDrop::payload::<Drag>(ui.ctx())?;
    let p = ui.ctx().pointer_latest_pos()?;
    (r.contains(p) && ui.clip_rect().contains(p)).then_some((d, p))
}

/// Objet lâché dans cette zone à l'instant. `None` s'il ne convient pas à `accept`.
pub fn dropped(ui: &Ui, r: Rect, accept: impl Fn(&Drag) -> bool) -> Option<(Drag, Pos2)> {
    let (d, p) = hovering(ui, r).filter(|(d, _)| accept(d))?;
    if !ui.input(|i| i.pointer.any_released()) {
        return None;
    }
    DragAndDrop::clear_payload(ui.ctx());
    Some((d, p))
}
