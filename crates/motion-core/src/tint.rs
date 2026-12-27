//! La couleur d'un modèle entier : sa couleur principale change, et les teintes voisines (photos en deux tons,
//! ombres, reflets) tournent avec elle.

use crate::model::{Color, Project};
use serde::{Deserialize, Serialize};

/// Couleur donnée à tout un modèle. On garde celles d'origine : chaque essai repart d'elles, même après être passé
/// par du gris.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tint {
    pub from: Color,
    pub to: Color,
    /// Couleurs d'origine, et ce qu'elles sont devenues.
    pub swaps: Vec<(Color, Color)>,
}

/// Teinte en degrés, saturation et clarté entre 0 et 1.
fn hsl(c: Color) -> [f32; 3] {
    let [r, g, b] = [c.r, c.g, c.b].map(|v| v as f32 / 255.0);
    let (top, low) = (r.max(g).max(b), r.min(g).min(b));
    let (d, l) = (top - low, (top + low) / 2.0);
    if d <= 0.0 {
        return [0.0, 0.0, l];
    }
    let h = if top == r {
        (g - b) / d
    } else if top == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [(h * 60.0).rem_euclid(360.0), d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-3), l]
}

fn color([h, s, l]: [f32; 3]) -> Color {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    // Chaque composante est pleine sur un tiers de la roue, nulle sur un tiers, et varie entre les deux.
    let part = |at: f32| {
        let far = (h / 60.0 - at + 3.0).rem_euclid(6.0) - 3.0;
        let v = l - c / 2.0 + c * (2.0 - far.abs()).clamp(0.0, 1.0);
        (v.clamp(0.0, 1.0) * 255.0).round() as u8
    };
    Color { r: part(0.0), g: part(2.0), b: part(4.0), a: 255 }
}

/// Écart entre la composante la plus forte et la plus faible.
fn chroma(c: Color) -> i32 {
    c.r.max(c.g).max(c.b) as i32 - c.r.min(c.g).min(c.b) as i32
}

/// Force de la couleur : 0 pour un gris, 1 pour une couleur pure, même très sombre.
fn force(c: Color) -> f32 {
    chroma(c) as f32 / c.r.max(c.g).max(c.b).max(1) as f32
}

/// Vrai si `c` est une nuance de `of`. Les noirs, les gris et les papiers ne sont la nuance de rien.
fn kin(c: Color, of: Color) -> bool {
    let turn = (hsl(c)[0] - hsl(of)[0]).rem_euclid(360.0);
    chroma(c) >= 14 && force(c) >= 0.25 && turn.min(360.0 - turn) <= 25.0
}

/// La nuance `c` de `from`, devenue une nuance de `to` : aussi sombre ou aussi claire par rapport à elle.
fn turn(c: Color, from: Color, to: Color) -> Color {
    let ([ch, cs, cl], [fh, fs, fl], [th, ts, tl]) = (hsl(c), hsl(from), hsl(to));
    let l = if cl <= fl { tl * cl / fl.max(1e-3) } else { tl + (1.0 - tl) * (cl - fl) / (1.0 - fl).max(1e-3) };
    color([th + ch - fh, (cs * ts / fs.max(1e-3)).min(1.0), l])
}

impl Project {
    /// Couleur principale : la plus franche de la famille de couleurs la plus présente, ou celle qu'on a choisie.
    pub fn accent(&self) -> Option<Color> {
        let mut all: Vec<(Color, usize)> = Vec::new();
        for (_, s) in self.parts() {
            s.clone().for_each_color(&mut |c| {
                let c = c.alpha(255);
                match all.iter_mut().find(|(o, _)| *o == c) {
                    Some(e) => e.1 += 1,
                    None => all.push((c, 1)),
                }
            });
        }
        if let Some(t) = self.tint.as_ref().filter(|t| all.iter().any(|(c, _)| *c == t.to)) {
            return Some(t.to);
        }
        let loud: Vec<Color> = all.iter().map(|(c, _)| *c).filter(|c| chroma(*c) >= 45 && force(*c) >= 0.35).collect();
        // Ses nuances sombres comptent aussi : un grand fond bleu nuit fait un modèle bleu.
        let family = |of: Color| all.iter().filter(|(c, _)| kin(*c, of)).map(|(_, n)| n).sum::<usize>();
        // À égalité, la première rencontrée.
        let top = *loud.iter().rev().max_by_key(|c| family(**c))?;
        let frank = |c: Color| (chroma(c) as f32 * force(c)) as i32;
        loud.into_iter().rev().filter(|c| kin(*c, top)).max_by_key(|c| frank(*c))
    }

    /// Met `to` à la place de la couleur principale, partout. Noirs, gris, blancs et autres couleurs ne bougent pas.
    pub fn tint(&mut self, to: Color) {
        let Some(now) = self.accent() else { return };
        let old = self.tint.take().filter(|t| t.to == now);
        let from = old.as_ref().map_or(now, |t| t.from);
        let first = |c: Color| old.as_ref().and_then(|t| t.swaps.iter().find(|s| s.1 == c)).map_or(c, |s| s.0);
        let mut all: Vec<Color> = self.palette().into_iter().map(|c| c.alpha(255)).collect();
        all.sort_by_key(|c| (*c != now, c.r, c.g, c.b));
        all.dedup();
        let (ours, mut taken): (Vec<_>, Vec<_>) = all.into_iter().partition(|c| first(*c) == from || kin(first(*c), from));
        let to = to.alpha(255);
        let mut swaps = Vec::new();
        let mut moves = Vec::new();
        for c in ours {
            let base = first(c);
            let mut new = match () {
                _ if to == from => base,
                _ if base == from => to,
                _ => turn(base, from, to),
            };
            // Le noir choisi reste distinct des noirs du modèle, d'un écart invisible : on saura le reprendre.
            while to != from && taken.contains(&new) {
                new.b = if new.b > 127 { new.b - 1 } else { new.b + 1 };
            }
            taken.push(new);
            swaps.push((base, new));
            moves.push((c, new));
        }
        for s in self.parts_mut() {
            s.for_each_color(&mut |c| {
                if let Some(m) = moves.iter().find(|m| m.0 == c.alpha(255)) {
                    *c = m.1.alpha(c.a);
                }
            });
        }
        let shown = swaps.iter().find(|s| s.0 == from).map_or(to, |s| s.1);
        self.tint = (to != from).then_some(Tint { from, to: shown, swaps });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;

    const RED: Color = Color::hex(0xD2222F);
    const GOLD: Color = Color::hex(0xC59A45);

    fn model(name: &str) -> Project {
        (templates::ALL.iter().find(|t| t.name == name).unwrap().build)(Aspect::Wide)
    }

    fn colours(p: &Project) -> Vec<Color> {
        let mut all: Vec<Color> = p.palette().into_iter().collect();
        all.sort_by_key(|c| (c.r, c.g, c.b, c.a));
        all
    }

    #[test]
    fn colours_survive_a_trip_around_the_wheel() {
        for c in [0x2246D2, 0x060B22, 0xC59A45, 0xD2222F, 0x0A7F56, 0xFFFFFF, 0x808080, 0x000000, 0xFF00FF, 0x4A7BFF] {
            let (a, b) = (Color::hex(c), color(hsl(Color::hex(c))));
            let far = a.r.abs_diff(b.r).max(a.g.abs_diff(b.g)).max(a.b.abs_diff(b.b));
            assert!(far <= 1, "{a:?} {b:?}");
        }
    }

    #[test]
    fn one_colour_changes_the_whole_model_and_leaves_the_rest() {
        for name in ["Inscriptions", "Événement", "Journal du campus", "Diplômés", "Pensée de la semaine"] {
            let mut p = model(name);
            let before = p.clone();
            let main = p.accent().unwrap();
            assert_eq!(main, Color::hex(0x2246D2), "{name}");
            p.tint(RED);
            let now = p.palette();
            assert!(now.contains(&RED), "{name}");
            assert!(!now.iter().any(|c| kin(*c, main)), "{name} : il reste du bleu, {now:?}");
            let calm = |p: &Project| p.palette().into_iter().filter(|c| force(*c) < 0.2).count();
            assert_eq!(calm(&p), calm(&before), "{name}");
            // Revenir à la couleur d'origine rend le modèle tel quel.
            p.tint(main);
            assert_eq!(p, before, "{name}");
        }
    }

    #[test]
    fn the_main_colour_is_the_one_that_fills_the_image() {
        for (name, c) in [("Affiches Zurcher", 0x232E65), ("Breaking news", 0xE1061B), ("Affiches animées", 0x0A7F56), ("Écho", 0xFF7A1A)] {
            assert_eq!(model(name).accent(), Some(Color::hex(c)), "{name}");
        }
    }

    #[test]
    fn a_duotone_keeps_its_dark_and_its_light() {
        for to in [RED, GOLD, Color::hex(0x0A7F56), Color::BLACK, Color::WHITE] {
            let (dark, light) = (Color::hex(0x060B22), Color::hex(0x4A7BFF));
            let from = Color::hex(0x2246D2);
            let l = |c| hsl(turn(c, from, to))[2];
            assert!(l(light) - l(dark) > 0.25, "{to:?} : {} {}", l(dark), l(light));
        }
    }

    #[test]
    fn grey_then_red_is_the_same_as_red() {
        let mut direct = model("Diplômés");
        direct.tint(RED);
        for grey in [Color::BLACK, Color::WHITE, Color::hex(0x141416), Color::hex(0x808080), Color::hex(0xECE7E2)] {
            let mut p = model("Diplômés");
            p.tint(grey);
            // Même après avoir enregistré, rouvert et retouché le projet.
            let mut p = Project::from_json(&p.to_json().unwrap()).unwrap();
            let id = p.new_id();
            p.scenes[0].layers.push(Layer::new(id, "Forme", Kind::Shape(ShapeProps::new(ShapeKind::Rect, 10.0, 10.0)), 0.0, 1.0));
            p.scenes[0].layers.pop();
            p.tint(RED);
            assert_eq!(colours(&p), colours(&direct), "{grey:?}");
        }
    }

    #[test]
    fn a_project_without_colour_has_nothing_to_change() {
        let mut p = Project::empty("gris", 100, 100);
        p.scenes.push(Scene::new(1, "s", 1.0, Fill::solid(Color::hex(0x808080))));
        assert_eq!(p.accent(), None);
        let before = p.clone();
        p.tint(RED);
        assert_eq!(p, before);
    }
}
