//! Moteur de Motion Design : modèle du projet, animation, rendu, export et templates.
//! Aucune dépendance à l'interface, tout est testable sans fenêtre.

pub mod anim;
pub mod audio;
pub mod captions;
pub mod cloud;
pub mod cue;
pub mod cut;
mod detail;
pub mod export;
pub mod follow;
pub mod geom;
pub mod globe;
pub mod label;
pub mod listen;
pub mod model;
pub mod paper;
pub mod presets;
pub mod ramp;
pub mod pace;
pub mod render;
pub mod rhythm;
pub mod scene;
pub mod sfx;
pub mod sync;
pub mod templates;
pub mod text;
mod texture;
pub mod video;
pub mod voice;
pub mod want;

pub use anim::{Anim, Ease, Key, Lerp};
pub use audio::{Audio, Sound};
pub use captions::{Caption, Look, Shown, Source, Style};
pub use cue::{Cue, Hook};
pub use cut::{Cut, CutMode, Touch};
pub use follow::Follow;
pub use label::LabelProps;
pub use model::*;
pub use paper::{Mount, MountStyle};
pub use tiny_skia;
pub use ramp::{Pace, Ramp, RampKind};
pub use rhythm::Beat;
pub use sfx::Sfx;
pub use video::{Shot, Video};
