//! Moteur de Motion Design : modèle du projet, animation, rendu, export et templates.
//! Aucune dépendance à l'interface, tout est testable sans fenêtre.

pub mod anim;
pub mod audio;
pub mod export;
pub mod geom;
pub mod globe;
pub mod model;
pub mod presets;
pub mod ramp;
pub mod pace;
pub mod render;
pub mod rhythm;
pub mod scene;
pub mod sync;
pub mod templates;
pub mod text;
pub mod video;

pub use anim::{Anim, Ease, Key, Lerp};
pub use audio::{Audio, Sound};
pub use model::*;
pub use ramp::{Pace, Ramp, RampKind};
pub use rhythm::Beat;
pub use video::{Shot, Video};
