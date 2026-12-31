//! Un personnage dessiné, qu'on change et qu'on anime comme on veut.
//!
//! Son allure tient à des variables : peau, yeux, coiffure, vêtements, proportions. Son corps est un squelette : des mains,
//! des pieds, une tête et un bassin qu'on déplace, le reste suit. Une action est une suite de poses dans le temps ; celles
//! qui sont prêtes se calculent, les autres se font à la main et servent à n'importe quel personnage. Entre deux actions, la
//! pose glisse de l'une à l'autre. Clignements, respiration et cheveux qui suivent se font tout seuls.

mod draw;
pub mod place;
mod pose;

use crate::Within;
use crate::geom::Box2;
use crate::model::Color;
use serde::{Deserialize, Serialize};
use tiny_skia::Path;

pub(crate) use draw::figure;
pub use pose::{Face, Pose};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hair {
    Short,
    Afro,
    Braids,
    Bun,
    /// Longs et lisses.
    Long,
    /// Au carré, avec une frange.
    Bob,
    Curly,
    Bald,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Eyes {
    #[default]
    Round,
    Almond,
    Small,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outfit {
    /// Haut et pantalon.
    Shirt,
    Dress,
    /// Toge de diplômé.
    Gown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Looks {
    pub skin: Color,
    #[serde(default)]
    pub eyes: Eyes,
    pub iris: Color,
    pub hair: Hair,
    pub hair_color: Color,
    pub outfit: Outfit,
    /// Pantalon, ou bas de la robe. Le haut a la couleur du calque.
    pub low: Color,
    pub shoes: Color,
    #[serde(default)]
    pub glasses: bool,
    /// Toque de diplômé.
    #[serde(default)]
    pub cap: bool,
    #[serde(default)]
    pub lashes: bool,
    #[serde(default)]
    pub earrings: bool,
    #[serde(default)]
    pub beard: bool,
    /// Proportions : 1 pour un adulte. Un enfant a la tête plus grosse et les jambes plus courtes.
    #[serde(default = "one")]
    pub head: f32,
    #[serde(default = "one")]
    pub legs: f32,
    #[serde(default = "one")]
    pub build: f32,
}

fn one() -> f32 {
    1.0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Act {
    /// Debout, il respire.
    Rest,
    Walk,
    Wave,
    Jump,
    Point,
    /// Faite à la main : ses poses sont dans `Beat::poses`.
    Own,
}

/// Une pose enregistrée, `at` secondes après le début de son action.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stance {
    pub at: f32,
    pub pose: Pose,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mood {
    Calm,
    Happy,
    Surprised,
    Angry,
    Shy,
    Sad,
    Laugh,
}

/// Une action, à partir de l'instant `at` du calque et jusqu'à la suivante.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Beat {
    pub at: f32,
    pub act: Act,
    /// Vers la gauche de l'image.
    #[serde(default)]
    pub left: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub poses: Vec<Stance>,
    /// Recommence à la fin de ses poses.
    #[serde(default)]
    pub again: bool,
}

impl Beat {
    pub fn new(at: f32, act: Act, left: bool) -> Beat {
        Beat { at, act, left, poses: Vec::new(), again: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Feel {
    pub at: f32,
    pub mood: Mood,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToonProps {
    pub looks: Looks,
    /// Dans l'ordre du temps.
    pub acts: Vec<Beat>,
    pub moods: Vec<Feel>,
    /// Passages où il parle.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub talks: Vec<[f32; 2]>,
    /// Pour que deux personnages ne clignent pas ensemble.
    #[serde(default)]
    pub seed: u32,
}

/// Une tache de couleur, dans le plan du calque.
pub(crate) struct Dab {
    pub path: Path,
    pub color: Color,
}

impl ToonProps {
    pub fn new(looks: Looks, seed: u32) -> ToonProps {
        ToonProps { looks, acts: vec![Beat::new(0.0, Act::Rest, false)], moods: vec![Feel { at: 0.0, mood: Mood::Calm }], talks: Vec::new(), seed }
    }

    /// La place qu'il prend. Elle le suit quand il marche.
    pub fn area(&self, t: f32) -> Box2 {
        let x = pose::travel(self, t);
        let top = draw::GROUND + (pose::HIP * self.looks.legs) + pose::SHOULDER - pose::HIP - 420.0 * self.looks.head;
        Box2::new(x - 270.0, top, x + 270.0, draw::GROUND + 26.0)
    }

    pub(crate) fn sanitize(&mut self) {
        let ok = |v: &mut f32| *v = if v.is_finite() { v.within(0.0, 36000.0) } else { 0.0 };
        self.acts.iter_mut().for_each(|b| ok(&mut b.at));
        self.moods.iter_mut().for_each(|b| ok(&mut b.at));
        self.talks.iter_mut().flatten().for_each(ok);
        let size = |v: &mut f32, a, b| *v = if v.is_finite() { v.within(a, b) } else { 1.0 };
        let l = &mut self.looks;
        size(&mut l.head, 0.5, 1.6);
        size(&mut l.legs, 0.4, 1.8);
        size(&mut l.build, 0.6, 1.9);
        for b in &mut self.acts {
            b.poses.retain(|s| s.at.is_finite() && s.pose.values().iter().all(|v| v.is_finite() && v.abs() < 1e5));
            b.poses.sort_by(|a, b| a.at.total_cmp(&b.at));
        }
        self.acts.sort_by(|a, b| a.at.total_cmp(&b.at));
        self.moods.sort_by(|a, b| a.at.total_cmp(&b.at));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn looks(outfit: Outfit, hair: Hair) -> Looks {
        Looks { skin: Color::hex(0x9A5B34), eyes: Eyes::Almond, iris: Color::hex(0x3A2417), beard: outfit == Outfit::Shirt, head: 1.0, legs: 1.0, build: 1.0, hair, hair_color: Color::hex(0x1E1512), outfit, low: Color::hex(0x23314F), shoes: Color::WHITE, glasses: true, cap: outfit == Outfit::Gown, lashes: true, earrings: true }
    }

    #[test]
    fn it_never_jumps_from_one_gesture_to_the_next() {
        let mut p = ToonProps::new(looks(Outfit::Shirt, Hair::Short), 3);
        let all = [Act::Walk, Act::Wave, Act::Jump, Act::Point, Act::Rest, Act::Jump, Act::Walk];
        p.acts = all.iter().enumerate().map(|(i, a)| Beat::new(i as f32 * 1.1, *a, i % 2 == 1)).collect();
        let mut old = Pose::at(&p, 0.0);
        for i in 1..1100 {
            let now = Pose::at(&p, i as f32 * 0.008);
            for (a, b) in old.values().iter().zip(now.values()) {
                assert!(b.is_finite() && (a - b).abs() < 34.0, "à {} : {a} puis {b}", i as f32 * 0.008);
            }
            old = now;
        }
    }

    #[test]
    fn a_planted_foot_does_not_slide() {
        let mut p = ToonProps::new(looks(Outfit::Shirt, Hair::Short), 3);
        p.acts = vec![Beat::new(0.0, Act::Walk, false)];
        let foot = |t: f32| {
            let q = Pose::at(&p, t);
            (q.x + q.feet[0][0], q.feet[0][1])
        };
        let mut planted = 0;
        for i in 100..400 {
            let (a, b) = (foot(i as f32 * 0.01), foot((i + 1) as f32 * 0.01));
            if a.1 > -0.1 && b.1 > -0.1 {
                planted += 1;
                assert!((a.0 - b.0).abs() < 0.6, "{} : {a:?} {b:?}", i as f32 * 0.01);
            }
        }
        assert!(planted > 100);
        assert!(pose::travel(&p, 4.0) > 900.0);
    }

    #[test]
    fn a_hand_made_action_goes_through_its_poses() {
        let mut p = ToonProps::new(looks(Outfit::Shirt, Hair::Curly), 3);
        let rest = Pose::at(&p, 0.0);
        let up = Pose { hands: [[-60.0, 220.0], [150.0, -190.0]], ..rest };
        let mut b = Beat::new(1.0, Act::Own, false);
        b.poses = vec![Stance { at: 0.0, pose: rest }, Stance { at: 0.5, pose: up }, Stance { at: 1.0, pose: rest }];
        b.again = true;
        p.acts.push(b);
        for t in [1.5, 2.5, 3.5] {
            let h = Pose::at(&p, t).hands[1];
            assert!((h[0] - 150.0).abs() < 1.0 && (h[1] + 190.0).abs() < 1.0, "{h:?}");
        }
        let said = serde_json::to_string(&p).unwrap();
        assert!(serde_json::from_str::<ToonProps>(&said).unwrap() == p);
    }

    #[test]
    fn every_look_is_drawn_inside_its_place() {
        for outfit in [Outfit::Shirt, Outfit::Dress, Outfit::Gown] {
            for hair in [Hair::Short, Hair::Afro, Hair::Braids, Hair::Bun, Hair::Long, Hair::Bob, Hair::Curly, Hair::Bald] {
                for mood in [Mood::Calm, Mood::Happy, Mood::Surprised, Mood::Angry, Mood::Shy, Mood::Sad, Mood::Laugh] {
                    let mut p = ToonProps::new(looks(outfit, hair), 1);
                    p.moods[0].mood = mood;
                    p.talks = vec![[0.0, 2.0]];
                    for t in [0.0, 0.31, 1.7] {
                        let all = figure(&p, Color::hex(0x1F5FBF), t);
                        assert!(all.len() > 25);
                        let ink = all.iter().fold(Box2::EMPTY, |b, d| b.union(&Box2::of_path(&d.path)));
                        let a = p.area(t).grow(25.0);
                        assert!(a.contains(ink.x0, ink.y0) && a.contains(ink.x1, ink.y1), "{outfit:?} {hair:?} {mood:?} : {ink:?}");
                    }
                }
            }
        }
    }
}
