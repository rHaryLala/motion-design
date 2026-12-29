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
const GREEN: [f32; 3] = [0.2, 1.0, 0.5];
const PINK: [f32; 3] = [1.0, 0.3, 0.6];
const PURPLE: [f32; 3] = [0.6, 0.2, 1.0];

/// Les premiers servent tous les jours, les autres sont des ambiances de cinéma.
pub const EVERYDAY: usize = 12;

pub const LOOKS: [Look; 32] = [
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
    Look { name: "Grand spectacle", about: "ombres bleu canard et peau orangée, très marqué", make: |s, _| {
        s.recipe.tone = Tone { contrast: 0.32, highs: -0.25, vibrance: 0.15, ..Tone::default() };
        s.recipe.wheels.lows = wheel(TEAL, 0.5, -0.02);
        s.recipe.wheels.highs = wheel(ORANGE, 0.34, 0.0);
    } },
    Look { name: "Bleu et or", about: "le même contraste de couleurs, plus discret", make: |s, _| {
        s.recipe.tone = Tone { contrast: 0.18, highs: -0.25, lows: 0.08, ..Tone::default() };
        s.recipe.wheels.lows = wheel(BLUE, 0.2, 0.0);
        s.recipe.wheels.highs = wheel(GOLD, 0.24, 0.0);
    } },
    Look { name: "Drame", about: "sombre, dense, couleurs retenues", make: |s, f| {
        s.recipe.tone = Tone { exposure: -0.3, contrast: 0.3, highs: -0.35, sat: -0.3, ..Tone::default() };
        s.recipe.wheels.lows = wheel(TEAL, 0.14, 0.0);
        f.vignette = 0.3;
    } },
    Look { name: "Suspense", about: "vert et froid, sous une lumière de néon", make: |s, f| {
        s.recipe.tone = Tone { exposure: -0.15, contrast: 0.25, sat: -0.25, warmth: -0.08, ..Tone::default() };
        s.recipe.wheels.lows = wheel(GREEN, 0.26, -0.01);
        s.recipe.wheels.mids = wheel(GREEN, 0.12, 0.0);
        f.vignette = 0.25;
    } },
    Look { name: "Romance", about: "rosé, clair et doux", make: |s, f| {
        s.recipe.tone = Tone { exposure: 0.12, contrast: -0.06, highs: -0.2, warmth: 0.12, tint: 0.1, vibrance: 0.15, ..Tone::default() };
        s.recipe.wheels.highs = wheel(PINK, 0.1, 0.0);
        (f.halo, f.sharp) = (0.32, -0.08);
    } },
    Look { name: "Argentique dur", about: "contraste fort et couleurs presque effacées", make: |s, f| {
        s.recipe.tone = Tone { contrast: 0.5, highs: -0.2, lows: 0.1, sat: -0.55, ..Tone::default() };
        (f.grain, f.sharp) = (0.28, 0.15);
    } },
    Look { name: "Désert", about: "jaune, sec, écrasé de soleil", make: |s, _| {
        s.recipe.tone = Tone { exposure: 0.08, contrast: 0.24, warmth: 0.3, sat: -0.12, ..Tone::default() };
        s.recipe.wheels.highs = wheel(GOLD, 0.28, 0.0);
        s.recipe.curves.hue_sat = vec![vec2(0.08, 0.55), vec2(0.33, 0.36), vec2(0.6, 0.36), vec2(0.9, 0.48)];
    } },
    Look { name: "Terre rouge", about: "la latérite et les ciels de Madagascar", make: |s, _| {
        s.recipe.tone = Tone { contrast: 0.2, highs: -0.3, lows: 0.12, warmth: 0.08, ..Tone::default() };
        s.recipe.curves.hue = vec![vec2(0.03, 0.485), vec2(0.1, 0.48), vec2(0.33, 0.49), vec2(0.6, 0.5)];
        s.recipe.curves.hue_sat = vec![vec2(0.04, 0.6), vec2(0.1, 0.56), vec2(0.33, 0.46), vec2(0.6, 0.57), vec2(0.8, 0.5)];
        s.recipe.curves.hue_light = vec![vec2(0.05, 0.48), vec2(0.33, 0.45), vec2(0.6, 0.43), vec2(0.85, 0.5)];
    } },
    Look { name: "Futuriste", about: "bleu acier, propre et froid", make: |s, f| {
        s.recipe.tone = Tone { contrast: 0.24, highs: -0.15, warmth: -0.22, sat: -0.2, ..Tone::default() };
        s.recipe.wheels.lows = wheel(BLUE, 0.24, 0.0);
        s.recipe.wheels.highs = wheel(TEAL, 0.16, 0.0);
        f.sharp = 0.15;
    } },
    Look { name: "Néons", about: "nuit en ville, magenta et cyan", make: |s, f| {
        s.recipe.tone = Tone { exposure: -0.12, contrast: 0.28, vibrance: 0.35, ..Tone::default() };
        s.recipe.wheels.lows = wheel(PURPLE, 0.42, -0.01);
        s.recipe.wheels.highs = wheel(TEAL, 0.2, 0.0);
        s.recipe.curves.hue_sat = vec![vec2(0.0, 0.58), vec2(0.15, 0.42), vec2(0.5, 0.6), vec2(0.83, 0.62)];
        f.halo = 0.35;
    } },
    Look { name: "Film indépendant", about: "mat, doux, un peu passé", make: |s, f| {
        s.recipe.tone = Tone { contrast: 0.04, highs: -0.25, sat: -0.2, warmth: 0.05, ..Tone::default() };
        s.recipe.curves.light = vec![vec2(0.0, 0.09), vec2(0.25, 0.27), vec2(0.6, 0.62), vec2(1.0, 0.93)];
        s.recipe.wheels.lows = wheel(TEAL, 0.1, 0.0);
        f.grain = 0.2;
    } },
    Look { name: "Épopée", about: "ocre et brun, pour un récit historique", make: |s, f| {
        s.recipe.tone = Tone { exposure: -0.1, contrast: 0.3, highs: -0.35, warmth: 0.16, sat: -0.28, ..Tone::default() };
        s.recipe.wheels.mids = wheel(GOLD, 0.16, 0.0);
        s.recipe.wheels.lows = wheel(ORANGE, 0.08, 0.0);
        (f.grain, f.vignette) = (0.16, 0.28);
    } },
    Look { name: "Automne", about: "les verts deviennent dorés", make: |s, _| {
        s.recipe.tone = Tone { contrast: 0.14, highs: -0.2, warmth: 0.12, ..Tone::default() };
        s.recipe.curves.hue = vec![vec2(0.05, 0.5), vec2(0.17, 0.42), vec2(0.3, 0.22), vec2(0.42, 0.38), vec2(0.6, 0.5), vec2(0.9, 0.5)];
        s.recipe.curves.hue_sat = vec![vec2(0.08, 0.55), vec2(0.3, 0.52), vec2(0.6, 0.42), vec2(0.9, 0.5)];
    } },
    Look { name: "Forêt profonde", about: "verts sombres et bleutés", make: |s, _| {
        s.recipe.tone = Tone { exposure: -0.12, contrast: 0.2, highs: -0.25, sat: -0.08, ..Tone::default() };
        s.recipe.curves.hue = vec![vec2(0.08, 0.5), vec2(0.2, 0.54), vec2(0.33, 0.57), vec2(0.55, 0.5)];
        s.recipe.curves.hue_light = vec![vec2(0.08, 0.52), vec2(0.3, 0.36), vec2(0.6, 0.45), vec2(0.85, 0.5)];
        s.recipe.wheels.lows = wheel(TEAL, 0.16, 0.0);
    } },
    Look { name: "Grand classique", about: "couleurs pleines, comme dans les vieux films en couleurs", make: |s, f| {
        s.recipe.tone = Tone { contrast: 0.26, highs: -0.15, vibrance: 0.25, ..Tone::default() };
        s.recipe.curves.hue_sat = vec![vec2(0.0, 0.66), vec2(0.1, 0.56), vec2(0.33, 0.58), vec2(0.6, 0.64), vec2(0.85, 0.52)];
        s.recipe.wheels.lows = wheel(ORANGE, 0.06, 0.0);
        (f.grain, f.halo) = (0.12, 0.15);
    } },
    Look { name: "Hiver", about: "pâle, bleu, silencieux", make: |s, _| {
        s.recipe.tone = Tone { exposure: 0.1, contrast: 0.08, warmth: -0.32, sat: -0.35, ..Tone::default() };
        s.recipe.wheels.highs = wheel(BLUE, 0.08, 0.0);
    } },
    Look { name: "Publicité", about: "blancs propres, couleurs nettes", make: |s, f| {
        s.recipe.tone = Tone { exposure: 0.2, contrast: 0.18, highs: -0.2, lows: 0.15, whites: 0.1, vibrance: 0.3, ..Tone::default() };
        f.sharp = 0.18;
    } },
    Look { name: "Heure bleue", about: "juste après le coucher du soleil", make: |s, f| {
        s.recipe.tone = Tone { exposure: -0.35, contrast: 0.15, highs: -0.15, warmth: -0.28, vibrance: 0.15, ..Tone::default() };
        s.recipe.wheels.lows = wheel(BLUE, 0.22, 0.0);
        s.recipe.wheels.highs = wheel(ORANGE, 0.24, 0.0);
        f.halo = 0.2;
    } },
    Look { name: "Clair-obscur", about: "un visage dans l'ombre, comme un tableau", make: |s, f| {
        s.recipe.tone = Tone { exposure: -0.2, contrast: 0.42, lows: -0.3, warmth: 0.14, sat: -0.12, ..Tone::default() };
        s.recipe.wheels.highs = wheel(GOLD, 0.16, 0.0);
        f.vignette = 0.5;
    } },
    Look { name: "Noir et blanc dur", about: "noirs profonds, ciel sombre", make: |s, f| {
        s.recipe.tone = Tone { contrast: 0.55, highs: -0.15, sat: -1.0, ..Tone::default() };
        s.recipe.curves.hue_light = vec![vec2(0.055, 0.58), vec2(0.33, 0.42), vec2(0.6, 0.26), vec2(0.85, 0.5)];
        f.grain = 0.25;
    } },
];

/// Des retouches d'un clic : chacune ajoute une correction déjà réglée sur sa zone.
pub const FIXES: [(&str, fn(&mut Step)); 4] = [
    ("Peau plus lumineuse", |s| (s.recipe.pick, s.recipe.tone) = (Some(Pick::skin()), Tone { exposure: 0.25, lows: 0.2, warmth: 0.04, ..Tone::default() })),
    ("Ciel plus bleu", |s| (s.recipe.pick, s.recipe.tone) = (Some(Pick::sky()), Tone { exposure: -0.35, sat: 0.35, warmth: -0.12, ..Tone::default() })),
    ("Verdure plus dense", |s| (s.recipe.pick, s.recipe.tone) = (Some(Pick::leaves()), Tone { exposure: -0.2, sat: 0.12, warmth: -0.05, ..Tone::default() })),
    ("Décor plus sombre", |s| (s.zone.who, s.zone.behind, s.recipe.tone) = (Some(super::subject()), true, Tone { exposure: -0.7, sat: -0.15, ..Tone::default() })),
];
