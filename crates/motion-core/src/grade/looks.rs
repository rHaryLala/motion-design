//! Des styles prêts à poser, faits des mêmes réglages que les autres : tout s'y retouche.

use super::color::spot;
use super::{Finish, Grade, Pick, Step, Tone, Wheel};
use crate::model::vec2;

pub struct Look {
    pub name: &'static str,
    pub about: &'static str,
    make: fn(&mut Step, &mut Finish),
}

impl Look {
    pub fn grade(&self) -> Grade {
        let (mut s, mut finish) = (Step::new(self.name), Finish::default());
        (self.make)(&mut s, &mut finish);
        Grade { on: true, steps: vec![s], finish }
    }
}

fn wheel(c: [f32; 3], r: f32, light: f32) -> Wheel {
    let (x, y) = spot(c, r);
    Wheel { x, y, light }
}

const ORANGE: [f32; 3] = [1.0, 0.55, 0.1];
const TEAL: [f32; 3] = [0.0, 0.75, 1.0];
const BLUE: [f32; 3] = [0.1, 0.3, 1.0];
const GOLD: [f32; 3] = [1.0, 0.75, 0.2];

pub const LOOKS: [Look; 12] = [
    Look { name: "Naturel", about: "un peu plus de vie, sans que cela se voie", make: |s, _| s.recipe.tone = Tone { contrast: 0.14, highs: -0.25, lows: 0.2, vibrance: 0.3, ..Tone::default() } },
    Look { name: "Cérémonie", about: "clair et doré, pour une remise de diplômes", make: |s, _| {
        s.recipe.tone = Tone { exposure: 0.15, contrast: 0.12, highs: -0.3, lows: 0.25, warmth: 0.12, vibrance: 0.2, ..Tone::default() };
        s.recipe.wheels.highs = wheel(GOLD, 0.12, 0.0);
    } },
    Look { name: "Cinéma", about: "ombres bleutées, peau chaude", make: |s, _| {
        s.recipe.tone = Tone { contrast: 0.22, highs: -0.2, sat: -0.06, ..Tone::default() };
        (s.recipe.wheels.lows, s.recipe.wheels.highs) = (wheel(TEAL, 0.28, -0.01), wheel(ORANGE, 0.2, 0.0));
    } },
    Look { name: "Coucher de soleil", about: "une lumière de fin de journée", make: |s, _| {
        s.recipe.tone = Tone { contrast: 0.1, highs: -0.25, warmth: 0.38, tint: 0.08, vibrance: 0.25, ..Tone::default() };
        s.recipe.wheels.lows = wheel([0.6, 0.2, 1.0], 0.1, 0.0);
    } },
    Look { name: "Matin frais", about: "froid et léger", make: |s, _| {
        s.recipe.tone = Tone { exposure: 0.12, contrast: 0.05, lows: 0.2, warmth: -0.25, vibrance: 0.1, ..Tone::default() };
        s.recipe.wheels.highs = wheel(TEAL, 0.08, 0.0);
    } },
    Look { name: "Documentaire", about: "sobre, couleurs retenues", make: |s, _| s.recipe.tone = Tone { contrast: 0.2, highs: -0.3, blacks: -0.12, sat: -0.22, ..Tone::default() } },
    Look { name: "Pellicule", about: "noirs adoucis et grain fin", make: |s, f| {
        s.recipe.tone = Tone { contrast: 0.1, sat: -0.08, warmth: 0.06, ..Tone::default() };
        s.recipe.curves.light = vec![vec2(0.0, 0.055), vec2(0.25, 0.235), vec2(0.7, 0.735), vec2(1.0, 0.965)];
        s.recipe.wheels.lows = wheel([0.0, 1.0, 0.7], 0.08, 0.0);
        (f.grain, f.halo) = (0.22, 0.12);
    } },
    Look { name: "Années 70", about: "jauni, passé, comme une vieille photo", make: |s, f| {
        s.recipe.tone = Tone { sat: -0.18, warmth: 0.22, ..Tone::default() };
        s.recipe.curves.light = vec![vec2(0.0, 0.1), vec2(0.5, 0.52), vec2(1.0, 0.92)];
        s.recipe.wheels.lows = wheel([1.0, 0.3, 0.3], 0.12, 0.0);
        (f.grain, f.vignette) = (0.3, 0.3);
    } },
    Look { name: "Nuit", about: "un plan de jour qui semble tourné la nuit", make: |s, f| {
        s.recipe.tone = Tone { exposure: -1.5, contrast: 0.12, highs: -0.4, warmth: -0.45, sat: -0.35, ..Tone::default() };
        s.recipe.wheels.lows = wheel(BLUE, 0.2, 0.0);
        f.vignette = 0.45;
    } },
    Look { name: "Éclatant", about: "couleurs vives, pour les réseaux", make: |s, f| {
        s.recipe.tone = Tone { exposure: 0.08, contrast: 0.26, vibrance: 0.55, sat: 0.05, ..Tone::default() };
        f.sharp = 0.2;
    } },
    Look { name: "Noir et blanc", about: "contrasté, avec une peau claire", make: |s, _| {
        s.recipe.curves.hue_light = vec![vec2(0.055, 0.6), vec2(0.35, 0.47), vec2(0.6, 0.4)];
        s.recipe.tone = Tone { contrast: 0.28, sat: -1.0, ..Tone::default() };
    } },
    Look { name: "Rêve", about: "doux, lumineux, avec un halo", make: |s, f| {
        s.recipe.tone = Tone { exposure: 0.15, contrast: -0.15, blacks: 0.2, vibrance: 0.15, tint: 0.05, ..Tone::default() };
        (f.halo, f.sharp) = (0.5, -0.12);
    } },
];

/// Des retouches d'un clic : chacune ajoute une correction déjà réglée sur sa zone.
pub const FIXES: [(&str, fn(&mut Step)); 4] = [
    ("Peau plus lumineuse", |s| (s.recipe.pick, s.recipe.tone) = (Some(Pick::skin()), Tone { exposure: 0.25, lows: 0.2, warmth: 0.04, ..Tone::default() })),
    ("Ciel plus bleu", |s| (s.recipe.pick, s.recipe.tone) = (Some(Pick::sky()), Tone { exposure: -0.35, sat: 0.35, warmth: -0.12, ..Tone::default() })),
    ("Verdure plus dense", |s| (s.recipe.pick, s.recipe.tone) = (Some(Pick::leaves()), Tone { exposure: -0.2, sat: 0.12, warmth: -0.05, ..Tone::default() })),
    ("Décor plus sombre", |s| (s.zone.who, s.zone.behind, s.recipe.tone) = (Some(super::subject()), true, Tone { exposure: -0.7, sat: -0.15, ..Tone::default() })),
];
