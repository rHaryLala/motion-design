//! « Enlever le grain » : les réglages. Le travail est dans `video/neat.rs`.

use crate::Within;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Neat {
    /// 0,5 : juste le grain mesuré dans la vidéo.
    pub force: f32,
    /// Netteté rendue aux vrais détails.
    pub detail: f32,
}

impl Default for Neat {
    fn default() -> Neat {
        Neat { force: 0.5, detail: 0.5 }
    }
}

impl Neat {
    pub fn is_idle(&self) -> bool {
        self.force <= 0.0 && self.detail <= 0.0
    }

    pub fn sanitize(&mut self) {
        let one = |v: f32, d: f32| if v.is_finite() { v.within(0.0, 1.0) } else { d };
        let d = Neat::default();
        *self = Neat { force: one(self.force, d.force), detail: one(self.detail, d.detail) };
    }
}
