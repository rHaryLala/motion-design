//! Ce que l'aperçu attend encore : une image dessinée sans cela sera à refaire quand ce sera prêt.

use crate::cut::Touch;
use crate::model::Asset;
use crate::video::{Light, Mark, Matte, Paths, Sway, Trail, Wiper};
use crate::wipe::Wipe;
use std::cell::RefCell;
use std::sync::Arc;

#[derive(Clone)]
pub enum Want {
    /// Image d'une copie légère.
    Light(Arc<Light>, usize),
    /// Découpe d'une photo.
    Mask(Arc<Asset>),
    /// Découpe d'une image de vidéo.
    Matte(Arc<Matte>, usize),
    /// Place d'un coup de pinceau sur une image de vidéo.
    Trail(Arc<Trail>, Box<Touch>, usize),
    /// Place d'un objet suivi, sur une image de vidéo.
    Path(Arc<Paths>, Box<[Mark]>, usize),
    /// Ce qu'on efface d'une image de vidéo.
    Wiped(Arc<Wiper>, usize),
    /// Mouvement de la caméra, de telle à telle image d'une vidéo.
    Sway(Arc<Sway>, (u32, u32)),
    /// Ce qu'on efface d'une photo.
    Clean(Arc<Asset>, Box<Wipe>),
}

impl Want {
    pub fn ready(&self) -> bool {
        match self {
            Want::Light(l, n) => l.has(*n),
            Want::Mask(a) => a.mask_done(),
            Want::Matte(m, n) => m.settled(*n),
            Want::Trail(l, t, n) => l.settled(t, *n),
            Want::Path(p, m, n) => p.settled(m, *n),
            Want::Wiped(w, n) => w.settled(*n),
            Want::Sway(s, span) => s.settled(*span),
            Want::Clean(a, w) => a.wipe_done(w),
        }
    }
}

thread_local! {
    static WANTED: RefCell<Vec<Want>> = const { RefCell::new(Vec::new()) };
}

pub fn wish(w: Want) {
    WANTED.with(|l| l.borrow_mut().push(w));
}

/// Ce qui a été remplacé faute de mieux depuis le dernier appel, dans ce fil d'exécution.
pub fn wanted() -> Vec<Want> {
    WANTED.with(|w| std::mem::take(&mut *w.borrow_mut()))
}
