//! Un personnage dessiné, qu'on change et qu'on anime comme on veut.
//!
//! Son allure tient à des variables : peau, yeux, coiffure, vêtements, proportions. Son corps est un squelette : des mains,
//! des pieds, une tête et un bassin qu'on déplace, le reste suit. Une action est une suite de poses dans le temps ; celles
//! qui sont prêtes se calculent, les autres se font à la main et servent à n'importe quel personnage. Entre deux actions, la
//! pose glisse de l'une à l'autre. Clignements, respiration et cheveux qui suivent se font tout seuls.

mod acts;
mod draw;
mod folk;
pub mod place;
mod pose;

use crate::Within;
use crate::geom::Box2;
use crate::model::Color;
use serde::{Deserialize, Serialize};
use tiny_skia::Path;

pub(crate) use draw::figure;
pub use acts::mirrored;
pub use draw::{Joints, Part};
pub use folk::{HAIRS, SKINS, people, random};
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
    /// Tirés en arrière, en queue de cheval.
    Tail,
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
    /// Veste, chemise et cravate.
    Suit,
}

/// Ce qu'il tient à la main.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Held {
    #[default]
    Nothing,
    Mic,
    Book,
    Phone,
    Diploma,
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
    #[serde(default)]
    pub held: Held,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Act {
    /// Debout, il respire.
    Rest,
    Walk,
    Wave,
    Jump,
    Point,
    Run,
    Clap,
    Cheer,
    Dance,
    Explain,
    Think,
    Shrug,
    Yes,
    No,
    Pray,
    Bow,
    Sit,
    Fall,
    /// Faite à la main : ses poses sont dans `Beat::poses`.
    Own,
}

/// Une pose enregistrée, `at` secondes après le début de son action.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stance {
    pub at: f32,
    pub pose: Pose,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Mood {
    Calm,
    Happy,
    Surprised,
    Angry,
    Shy,
    Sad,
    Laugh,
    Proud,
    Tired,
    Scared,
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
    /// Durée du passage depuis l'action d'avant.
    #[serde(default = "ease")]
    pub ease: f32,
}

fn ease() -> f32 {
    pose::BLEND
}

impl Beat {
    pub fn new(at: f32, act: Act, left: bool) -> Beat {
        Beat { at, act, left, poses: Vec::new(), again: false, ease: ease() }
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
    /// Le son dont sa bouche suit la voix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<u64>,
    /// Ce qui a été rogné au début du calque : ses actions restent où elles étaient dans la vidéo.
    #[serde(default)]
    pub skip: f32,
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
        ToonProps { looks, acts: vec![Beat::new(0.0, Act::Rest, false)], moods: vec![Feel { at: 0.0, mood: Mood::Calm }], talks: Vec::new(), voice: None, skip: 0.0, seed }
    }

    /// La place qu'il prend. Elle le suit quand il marche.
    pub fn area(&self, t: f32) -> Box2 {
        let q = Pose::body(self, t + self.skip);
        let (x, l) = (pose::travel(self, t + self.skip) + q.x, &self.looks);
        let top = draw::GROUND + pose::HIP * l.legs + pose::SHOULDER - pose::HIP - 420.0 * l.head + (q.y * l.legs + 160.0).min(0.0);
        let b = Box2::new(x - 270.0, top, x + 270.0, draw::GROUND + 26.0);
        if q.roll.abs() < 1.0 {
            return b;
        }
        // Couché, sa place tourne avec lui.
        let (s, c) = q.roll.to_radians().sin_cos();
        let g = draw::GROUND + q.y * l.legs;
        let turn = |px: f32, py: f32| [x + (px - x) * c - (py - g) * s, g + (px - x) * s + (py - g) * c];
        let all = [turn(x - 200.0, top), turn(x + 200.0, top), turn(x + 200.0, b.y1), turn(x - 200.0, b.y1)];
        let (lo, hi) = (|k: usize| all.iter().fold(f32::MAX, |m, p| m.min(p[k])), |k: usize| all.iter().fold(f32::MIN, |m, p| m.max(p[k])));
        Box2::new(lo(0), lo(1), hi(0), hi(1))
    }

    pub(crate) fn sanitize(&mut self) {
        let ok = |v: &mut f32| *v = if v.is_finite() { v.within(-36000.0, 36000.0) } else { 0.0 };
        ok(&mut self.skip);
        self.acts.retain(|b| b.act != Act::Own || !b.poses.is_empty());
        if self.acts.is_empty() {
            self.acts.push(Beat::new(0.0, Act::Rest, false));
        }
        self.acts.iter_mut().for_each(|b| ok(&mut b.at));
        self.moods.iter_mut().for_each(|b| ok(&mut b.at));
        self.talks.iter_mut().flatten().for_each(ok);
        let size = |v: &mut f32, a, b| *v = if v.is_finite() { v.within(a, b) } else { 1.0 };
        let l = &mut self.looks;
        size(&mut l.head, 0.5, 1.6);
        size(&mut l.legs, 0.4, 1.8);
        size(&mut l.build, 0.6, 1.9);
        for b in &mut self.acts {
            b.ease = if b.ease.is_finite() { b.ease.within(0.0, 5.0) } else { ease() };
            b.poses.retain(|s| s.at.is_finite() && s.pose.values().iter().all(|v| v.is_finite() && v.abs() < 1e5));
            b.poses.sort_by(|a, b| a.at.total_cmp(&b.at));
        }
        self.acts.sort_by(|a, b| a.at.total_cmp(&b.at));
        self.moods.sort_by(|a, b| a.at.total_cmp(&b.at));
    }
}

impl Act {
    pub const ALL: [(Act, &'static str); 18] = [
        (Act::Rest, "Debout"),
        (Act::Walk, "Marcher"),
        (Act::Run, "Courir"),
        (Act::Wave, "Saluer"),
        (Act::Explain, "Expliquer"),
        (Act::Point, "Montrer"),
        (Act::Clap, "Applaudir"),
        (Act::Cheer, "Se réjouir"),
        (Act::Jump, "Sauter"),
        (Act::Dance, "Danser"),
        (Act::Think, "Réfléchir"),
        (Act::Shrug, "Ne pas savoir"),
        (Act::Yes, "Dire oui"),
        (Act::No, "Dire non"),
        (Act::Pray, "Prier"),
        (Act::Bow, "S'incliner"),
        (Act::Sit, "S'asseoir"),
        (Act::Fall, "Tomber"),
    ];

    pub fn label(self) -> &'static str {
        match self {
            Act::Own => "Mes poses",
            a => Act::ALL.iter().find(|x| x.0 == a).unwrap().1,
        }
    }

    /// Vrai si la direction se voit.
    pub fn sided(self) -> bool {
        matches!(self, Act::Walk | Act::Run | Act::Wave | Act::Point | Act::Think | Act::Explain | Act::Sit | Act::Fall)
    }
}

impl Mood {
    pub const ALL: [(Mood, &'static str); 10] = [
        (Mood::Calm, "Calme"),
        (Mood::Happy, "Content"),
        (Mood::Laugh, "Mort de rire"),
        (Mood::Proud, "Fier"),
        (Mood::Surprised, "Surpris"),
        (Mood::Shy, "Gêné"),
        (Mood::Sad, "Triste"),
        (Mood::Angry, "Fâché"),
        (Mood::Scared, "Apeuré"),
        (Mood::Tired, "Fatigué"),
    ];

    pub fn label(self) -> &'static str {
        Mood::ALL.iter().find(|x| x.0 == self).unwrap().1
    }
}

/// Deux instants plus proches n'en font qu'un.
const SAME: f32 = 0.045;

/// Ses actions et ses poses, vues du calque : `t` compte depuis le début du calque.
impl ToonProps {
    /// L'action en cours.
    pub fn beat_at(&self, t: f32) -> usize {
        let t = t + self.skip + 1e-3;
        self.acts.partition_point(|b| b.at <= t).max(1) - 1
    }

    pub fn mood_at(&self, t: f32) -> Mood {
        let t = t + self.skip + 1e-3;
        self.moods.iter().rev().find(|m| m.at <= t).or(self.moods.first()).map_or(Mood::Calm, |m| m.mood)
    }

    /// Fait cette action à partir de `t`, à la place de celle qui commençait là.
    pub fn put_act(&mut self, t: f32, mut b: Beat) {
        let at = t + self.skip;
        b.at = at;
        self.acts.retain(|b| (b.at - at).abs() > SAME);
        let i = self.acts.partition_point(|b| b.at < at);
        self.acts.insert(i, b);
    }

    pub fn put_mood(&mut self, t: f32, mood: Mood) {
        let at = t + self.skip;
        self.moods.retain(|m| (m.at - at).abs() > SAME);
        let i = self.moods.partition_point(|m| m.at < at);
        self.moods.insert(i, Feel { at, mood });
    }

    /// Instants de toutes ses poses faites à la main : action, pose, instant dans le calque.
    pub fn stances(&self) -> Vec<(usize, usize, f32)> {
        let own = self.acts.iter().enumerate().filter(|(_, b)| b.act == Act::Own);
        own.flat_map(|(i, b)| b.poses.iter().enumerate().map(move |(k, s)| (i, k, b.at + s.at - self.skip))).collect()
    }

    /// La pose faite à la main qui est à cet instant.
    pub fn stance_at(&self, t: f32) -> Option<(usize, usize)> {
        self.stances().into_iter().find(|s| (s.2 - t).abs() < SAME).map(|s| (s.0, s.1))
    }

    /// La pose de cet instant, à modifier. S'il n'y en a pas encore, elle se crée : une action à lui commence là, s'il en
    /// faisait une autre.
    pub fn seize(&mut self, t: f32) -> &mut Pose {
        let (i, now) = (self.beat_at(t), t + self.skip);
        let body = Pose::body(self, now);
        if self.acts[i].act != Act::Own {
            let start = self.acts[i].at;
            // Le passage depuis l'action d'avant se termine sur cette pose.
            let from = (now - ease()).max(start);
            let mut own = Beat::new(from, Act::Own, false);
            own.ease = now - from;
            own.poses.push(Stance { at: now - from, pose: body });
            if from - start < SAME {
                self.acts[i] = own;
                return &mut self.acts[i].poses[0].pose;
            }
            self.acts.insert(i + 1, own);
            return &mut self.acts[i + 1].poses[0].pose;
        }
        let b = &mut self.acts[i];
        let mut at = (now - b.at).max(0.0);
        let ends = (b.poses.first().map_or(0.0, |s| s.at), b.poses.last().map_or(0.0, |s| s.at));
        if b.again && at > ends.1 && ends.1 - ends.0 > 0.05 {
            at = ends.0 + (at - ends.0).rem_euclid(ends.1 - ends.0);
        }
        b.ease = b.ease.min(at);
        let k = match b.poses.iter().position(|s| (s.at - at).abs() < SAME) {
            Some(k) => k,
            None => {
                let k = b.poses.partition_point(|s| s.at < at);
                b.poses.insert(k, Stance { at, pose: body });
                k
            }
        };
        &mut b.poses[k].pose
    }

    /// Retire une pose. Sans aucune pose, l'action s'en va.
    pub fn drop_stance(&mut self, i: usize, k: usize) {
        if let Some(b) = self.acts.get_mut(i).filter(|b| k < b.poses.len()) {
            b.poses.remove(k);
            if b.poses.is_empty() {
                self.drop_act(i);
            }
        }
    }

    pub fn drop_act(&mut self, i: usize) {
        if i < self.acts.len() {
            self.acts.remove(i);
        }
        if self.acts.is_empty() {
            self.acts.push(Beat::new(self.skip, Act::Rest, false));
        }
    }

    /// Où sont ses mains, ses pieds et le reste, dans le plan du calque.
    pub fn joints(&self, t: f32) -> Joints {
        draw::Rig::of(&self.looks, &Pose::at(self, t + self.skip, 0.0)).joints()
    }

    /// Tire une partie du corps de `d`, dans le plan du calque, depuis la pose `from`.
    pub fn pull(&self, from: &Pose, part: Part, d: [f32; 2]) -> Pose {
        draw::pull(&self.looks, from, part, d)
    }

    /// La pose de ses gestes à cet instant, sans son humeur ni son trajet.
    pub fn stance(&self, t: f32) -> Pose {
        Pose::body(self, t + self.skip)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn looks(outfit: Outfit, hair: Hair) -> Looks {
        Looks { skin: Color::hex(0x9A5B34), eyes: Eyes::Almond, iris: Color::hex(0x3A2417), beard: outfit == Outfit::Shirt, held: Held::Book, head: 1.0, legs: 1.0, build: 1.0, hair, hair_color: Color::hex(0x1E1512), outfit, low: Color::hex(0x23314F), shoes: Color::WHITE, glasses: true, cap: outfit == Outfit::Gown, lashes: true, earrings: true }
    }

    #[test]
    fn it_never_jumps_from_one_gesture_to_the_next() {
        let mut p = ToonProps::new(looks(Outfit::Shirt, Hair::Short), 3);
        let all = [Act::Walk, Act::Wave, Act::Jump, Act::Point, Act::Rest, Act::Jump, Act::Walk];
        p.acts = all.iter().enumerate().map(|(i, a)| Beat::new(i as f32 * 1.1, *a, i % 2 == 1)).collect();
        let mut old = Pose::at(&p, 0.0, 0.0);
        for i in 1..1100 {
            let now = Pose::at(&p, i as f32 * 0.008, 0.0);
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
            let q = Pose::at(&p, t, 0.0);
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
        let rest = p.stance(0.0);
        let up = Pose { hands: [[-60.0, 220.0], [150.0, -190.0]], ..rest };
        let mut b = Beat::new(1.0, Act::Own, false);
        b.poses = vec![Stance { at: 0.0, pose: rest }, Stance { at: 0.5, pose: up }, Stance { at: 1.0, pose: rest }];
        b.again = true;
        p.acts.push(b);
        for t in [1.5, 2.5, 3.5] {
            let h = Pose::at(&p, t, 0.0).hands[1];
            assert!((h[0] - 150.0).abs() < 1.0 && (h[1] + 190.0).abs() < 1.0, "{h:?}");
        }
        let said = serde_json::to_string(&p).unwrap();
        assert!(serde_json::from_str::<ToonProps>(&said).unwrap() == p);
    }

    #[test]
    fn a_pulled_hand_or_foot_goes_where_the_mouse_is() {
        let mut p = ToonProps::new(folk::people()[9].1.clone(), 3);
        p.put_act(0.6, Beat::new(0.0, Act::Wave, false));
        let place = |p: &ToonProps, part| p.joints(1.6).into_iter().find(|j| j.0 == part).unwrap().1;
        for (part, d) in [(Part::Hand(0), [-40.0, -70.0]), (Part::Hand(1), [-50.0, 30.0]), (Part::Foot(1), [30.0, -40.0]), (Part::Whole, [80.0, -60.0])] {
            let (old, from) = (place(&p, part), p.stance(1.6));
            let new = p.pull(&from, part, d);
            *p.seize(1.6) = new;
            let now = place(&p, part);
            assert!((now[0] - old[0] - d[0]).abs() < 3.0 && (now[1] - old[1] - d[1]).abs() < 3.0, "{part:?} {old:?} {now:?}");
        }
        // Un coude ne va que d'un côté ou de l'autre du bras.
        let (old, from) = (place(&p, Part::Elbow(0)), p.stance(1.6));
        *p.seize(1.6) = p.pull(&from, Part::Elbow(0), [-12.0, 0.0]);
        let now = place(&p, Part::Elbow(0));
        assert!((now[0] - old[0]) < -4.0 && (now[0] - old[0]).hypot(now[1] - old[1]) < 12.5, "{old:?} {now:?}");
        // Tout tient dans une seule pose, et l'action d'avant n'a pas bougé.
        assert_eq!((p.stances().len(), p.acts.len(), p.acts[1].act), (1, 3, Act::Wave));
        // Une deuxième pose plus tard : la première reste.
        let first = p.stance(1.6);
        p.seize(2.4).lean = 30.0;
        assert!((p.stance(1.6).hands[0][0] - first.hands[0][0]).abs() < 0.5);
        assert!((p.stance(2.4).lean - 30.0).abs() < 0.01 && p.stance(2.0).lean > 1.0);
        p.drop_stance(2, 0);
        p.drop_stance(2, 0);
        assert_eq!(p.acts.len(), 2);
    }

    #[test]
    fn rising_the_hips_or_bending_keeps_the_feet_down() {
        let p = ToonProps::new(folk::people()[0].1.clone(), 3);
        let from = p.stance(0.0);
        let q = p.pull(&from, Part::Hips, [40.0, 60.0]);
        let feet = |q: &Pose| draw::Rig::of(&p.looks, q).joints()[6].1;
        let (a, b) = (feet(&from), feet(&q));
        assert!((a[0] - b[0]).abs() < 1.0 && (a[1] - b[1]).abs() < 1.0, "{a:?} {b:?}");
        assert!(q.crouch > from.crouch + 50.0);
    }

    #[test]
    fn a_mirrored_pose_twice_is_the_same() {
        let mut p = ToonProps::new(folk::people()[0].1.clone(), 3);
        p.acts[0].act = Act::Point;
        let q = p.stance(0.5);
        assert!(mirrored(&mirrored(&q)) == q && mirrored(&q) != q);
    }

    #[test]
    fn every_ready_action_is_smooth_and_stays_near_its_place() {
        for (act, name) in Act::ALL {
            for left in [false, true] {
                let mut p = ToonProps::new(folk::people()[0].1.clone(), 3);
                p.put_act(0.7, Beat::new(0.0, act, left));
                let mut old = Pose::at(&p, 0.0, 0.0);
                for i in 1..700 {
                    let t = i as f32 * 0.008;
                    let now = Pose::at(&p, t, 0.0);
                    for (a, b) in old.values().iter().zip(now.values()) {
                        assert!(b.is_finite() && (a - b).abs() < 34.0, "{name} à {t} : {a} puis {b}");
                    }
                    old = now;
                    if i % 9 == 0 {
                        let ink = figure(&p, Color::WHITE, t, 0.4).iter().fold(Box2::EMPTY, |b, d| b.union(&Box2::of_path(&d.path)));
                        let a = p.area(t).grow(160.0);
                        assert!(a.contains(ink.x0, ink.y0) && a.contains(ink.x1, ink.y1), "{name} à {t} : {ink:?} hors de {a:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn cutting_the_start_of_the_layer_changes_nothing_after() {
        let mut p = ToonProps::new(folk::people()[0].1.clone(), 3);
        p.put_act(0.5, Beat::new(0.0, Act::Walk, false));
        let mut l = crate::Layer::new(1, "a", crate::Kind::Toon(Box::new(p.clone())), 1.0, 9.0);
        let b = l.split(3.0, 2).unwrap();
        let crate::Kind::Toon(q) = &b.kind else { panic!() };
        assert_eq!(p.joints(2.7), q.joints(0.7));
        assert_eq!((p.beat_at(2.7), p.area(2.7)), (q.beat_at(0.7), q.area(0.7)));
    }

    #[test]
    fn every_look_is_drawn_inside_its_place() {
        for outfit in [Outfit::Shirt, Outfit::Dress, Outfit::Gown, Outfit::Suit] {
            for hair in [Hair::Tail, Hair::Short, Hair::Afro, Hair::Braids, Hair::Bun, Hair::Long, Hair::Bob, Hair::Curly, Hair::Bald] {
                for mood in [Mood::Calm, Mood::Happy, Mood::Surprised, Mood::Angry, Mood::Shy, Mood::Sad, Mood::Laugh] {
                    let mut p = ToonProps::new(looks(outfit, hair), 1);
                    p.moods[0].mood = mood;
                    p.talks = vec![[0.0, 2.0]];
                    for t in [0.0, 0.31, 1.7] {
                        let all = figure(&p, Color::hex(0x1F5FBF), t, 0.0);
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
