//! Effacer ce qui est peint au pinceau sur une photo ou une vidéo : ce réglage, gardé dans le projet, et la photo
//! une fois nettoyée. Pour les vidéos, voir `video::wipe`.

use crate::cut::{Mask, Touch, erase, stroke};
use serde::{Deserialize, Serialize};
use tiny_skia::Pixmap;

/// Ce que le pinceau a couvert.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WipeKind {
    /// On le devine.
    #[default]
    Auto,
    /// Une ombre : la lumière est rendue à ce qu'elle assombrissait.
    Shade,
    /// Un objet : ce qu'il cache est repris ailleurs.
    Thing,
}

/// Ce qu'on efface d'une photo ou d'une vidéo.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wipe {
    /// Coups de pinceau, dans l'ordre. `keep` : à protéger au lieu d'effacer.
    pub touches: Vec<Touch>,
    /// Dans une vidéo, la tache reste où elle a été peinte : un logo, une poussière sur l'objectif.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub still: bool,
    pub kind: WipeKind,
}

impl Wipe {
    /// Vrai si rien n'est à effacer.
    pub fn is_idle(&self) -> bool {
        self.touches.iter().all(|t| t.keep || t.points.is_empty())
    }

    pub(crate) fn sanitize(&mut self) {
        for t in &mut self.touches {
            t.size = if t.size.is_finite() { t.size.clamp(0.001, 1.0) } else { 0.05 };
            t.points.retain(|p| p.x.is_finite() && p.y.is_finite());
            t.points.iter_mut().for_each(|p| (p.x, p.y) = (p.x.clamp(-1.0, 2.0), p.y.clamp(-1.0, 2.0)));
            t.when = t.when.filter(|w| w.at.is_finite() && w.from.is_none_or(f64::is_finite) && w.to.is_none_or(f64::is_finite));
        }
        self.touches.retain(|t| !t.points.is_empty());
    }
}

/// La photo sans ce qui est peint. `None` s'il n'en resterait presque rien.
pub fn clean(img: &Pixmap, touches: &[Touch]) -> Option<Pixmap> {
    /// Le bord d'un trait n'a pas besoin de plus.
    const SIDE: f32 = 1600.0;
    let k = (SIDE / img.width().max(img.height()) as f32).min(1.0);
    let of = |v: u32| ((v as f32 * k).round() as usize).max(1);
    let mut m = Mask { w: of(img.width()), h: of(img.height()), data: Vec::new() };
    m.data = vec![0; m.w * m.h];
    for t in touches {
        stroke(t, m.w, m.h, |i, c| {
            let (d, to) = (&mut m.data[i], if t.keep { 0.0 } else { 255.0 });
            *d = (*d as f32 + (to - *d as f32) * c).round() as u8;
        });
    }
    if m.data.iter().all(|v| *v < 128) {
        return Some(img.clone());
    }
    erase(img, &m)
}
