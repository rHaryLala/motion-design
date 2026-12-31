//! Où est chaque partie du corps, à un instant donné.
//!
//! Tout se compte depuis le sol : `x` avance vers la droite, `y` descend. Les distances sont celles d'un adulte ; chaque
//! personnage les prend à ses proportions, ce qui rend une action valable pour tous.

use super::{Act, Beat, Mood, Stance, ToonProps, acts};
use crate::Within;
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};

/// Longueurs du bras et de la jambe.
pub const ARM: f32 = 265.0;
pub const LEG: f32 = 201.0;
/// Hauteurs, depuis le sol.
pub const HIP: f32 = -215.0;
pub const SHOULDER: f32 = -425.0;

/// Une façon d'avancer : durée de deux pas, longueur d'un pas, part du tour où le pied touche le sol, et part de course.
#[derive(Clone, Copy)]
pub(super) struct Pace {
    cycle: f32,
    stride: f32,
    plant: f32,
    run: f32,
}

impl Pace {
    fn speed(self) -> f32 {
        // Posé, un pied recule de `2 · stride · plant` en `plant` tours.
        2.0 * self.stride / self.cycle
    }
}

impl Act {
    pub(super) fn pace(self) -> Option<Pace> {
        match self {
            Act::Walk => Some(Pace { cycle: 0.86, stride: 165.0, plant: 0.58, run: 0.0 }),
            Act::Run => Some(Pace { cycle: 0.56, stride: 235.0, plant: 0.36, run: 1.0 }),
            _ => None,
        }
    }
}

pub(super) const BLEND: f32 = 0.34;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Face {
    /// 0 fermé, 1 ouvert, plus : écarquillé.
    pub eyes: f32,
    /// Paupière du haut : positif, froncée vers le nez ; négatif, triste.
    pub lid: f32,
    /// Paupière du bas, qui remonte quand on rit.
    pub cheek: f32,
    pub look: [f32; 2],
    pub iris: f32,
    pub brow: f32,
    pub frown: f32,
    /// De -1, coins vers le bas, à 1.
    pub smile: f32,
    pub open: f32,
    pub wide: f32,
    pub teeth: f32,
    pub blush: f32,
    pub tear: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pose {
    pub x: f32,
    /// Au-dessus du sol : négatif.
    pub y: f32,
    /// Hanches plus basses, genoux pliés.
    pub crouch: f32,
    /// Écrasé, moins de 1, ou étiré.
    pub stretch: f32,
    pub lean: f32,
    /// Penchée, en degrés.
    pub head: f32,
    /// De -1, tourné vers la gauche, à 1.
    pub turn: f32,
    pub nod: f32,
    /// Mains, depuis l'épaule. Gauche de l'image, puis droite.
    pub hands: [[f32; 2]; 2],
    /// Sens et force du coude, de -1 à 1.
    pub elbows: [f32; 2],
    /// Rotation de la main autour du poignet, en degrés.
    pub wrists: [f32; 2],
    /// 0 détendue, 1 doigts écartés, 2 index tendu.
    pub fingers: [f32; 2],
    /// Pieds, depuis le milieu du corps au sol.
    pub feet: [[f32; 2]; 2],
    /// Pointe relevée, en degrés.
    pub toes: [f32; 2],
    /// Bascule du corps entier autour de ses pieds, en degrés.
    #[serde(default)]
    pub roll: f32,
    #[serde(skip)]
    pub face: Face,
}

fn smooth(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    v * v * v * (v * (v * 6.0 - 15.0) + 10.0)
}

/// Monte de 0 à 1 entre `a` et `b`.
fn ramp(t: f32, a: f32, b: f32) -> f32 {
    smooth((t - a) / (b - a).max(1e-3))
}

fn mix(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

fn blend<const N: usize>(a: [f32; N], b: [f32; N], k: f32) -> [f32; N] {
    std::array::from_fn(|i| mix(a[i], b[i], k))
}

/// Hasard toujours le même.
fn dice(a: u32, b: u32) -> f32 {
    let mut h = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    ((h ^ (h >> 13)) % 10_000) as f32 / 10_000.0
}

const FACE: usize = 14;
const BODY: usize = 25;

impl Face {
    fn list(&self) -> [f32; FACE] {
        let f = self;
        [f.eyes, f.lid, f.cheek, f.look[0], f.look[1], f.iris, f.brow, f.frown, f.smile, f.open, f.wide, f.teeth, f.blush, f.tear]
    }

    fn of(v: [f32; FACE]) -> Face {
        let [eyes, lid, cheek, lx, ly, iris, brow, frown, smile, open, wide, teeth, blush, tear] = v;
        Face { eyes, lid, cheek, look: [lx, ly], iris, brow, frown, smile, open, wide, teeth, blush, tear }
    }

    fn mood(m: Mood) -> Face {
        let calm = Face { eyes: 0.92, iris: 1.0, smile: 0.45, wide: 0.75, ..Face::default() };
        match m {
            Mood::Calm => calm,
            Mood::Happy => Face { eyes: 1.0, cheek: 0.18, brow: 0.5, smile: 1.0, open: 0.62, wide: 1.1, teeth: 1.0, blush: 0.25, ..calm },
            Mood::Surprised => Face { eyes: 1.25, iris: 0.62, brow: 1.3, smile: 0.0, open: 0.72, wide: 0.62, teeth: 0.0, ..calm },
            Mood::Angry => Face { eyes: 0.86, lid: 0.9, iris: 0.8, brow: -0.35, frown: 1.0, smile: -0.75, open: 0.3, wide: 0.95, teeth: 1.0, ..calm },
            Mood::Shy => Face { eyes: 0.72, lid: -0.35, look: [0.75, 0.45], brow: 0.35, frown: -0.6, smile: 0.35, wide: 0.42, blush: 1.0, ..calm },
            Mood::Sad => Face { eyes: 0.78, lid: -0.8, look: [0.0, 0.35], iris: 1.12, brow: 0.25, frown: -1.1, smile: -0.85, wide: 0.62, tear: 1.0, ..calm },
            Mood::Proud => Face { eyes: 0.62, lid: 0.1, cheek: 0.25, brow: 0.7, smile: 0.95, wide: 0.95, look: [0.2, 0.0], blush: 0.2, ..calm },
            Mood::Tired => Face { eyes: 0.42, lid: -0.25, look: [0.0, 0.3], brow: -0.1, frown: -0.35, smile: -0.25, wide: 0.6, ..calm },
            Mood::Scared => Face { eyes: 1.2, iris: 0.55, lid: -0.1, brow: 0.9, frown: -0.9, smile: -0.7, open: 0.34, wide: 0.95, teeth: 1.0, ..calm },
            Mood::Laugh => Face { eyes: 0.0, cheek: 1.0, brow: 0.9, smile: 1.0, open: 1.1, wide: 1.15, teeth: 1.0, blush: 0.55, tear: 0.5, ..calm },
        }
    }
}

/// Chemin parcouru en marchant, `t` secondes après le premier pas. Le départ est doux.
fn walked(pace: Pace, t: f32) -> f32 {
    let speed = pace.speed();
    let t = t.max(0.0);
    speed * if t < BLEND { t * t / (2.0 * BLEND) } else { t - BLEND / 2.0 }
}

/// Où l'ont mené ses marches, à l'instant `t`.
pub fn travel(p: &ToonProps, t: f32) -> f32 {
    let mut x = 0.0;
    for (i, b) in p.acts.iter().enumerate().filter(|(_, b)| b.act.pace().is_some() && b.at < t) {
        let end = p.acts.get(i + 1).map_or(f32::MAX, |n| n.at);
        let way = if b.left { -1.0 } else { 1.0 };
        let pace = b.act.pace().unwrap();
        x += way * walked(pace, t.min(end) - b.at);
        // Il finit son élan au lieu de s'arrêter net.
        if t > end {
            let speed = pace.speed() * ((end - b.at) / BLEND).min(1.0);
            let k = ((t - end) / BLEND).min(1.0);
            x += way * speed * BLEND * (k - k * k / 2.0);
        }
    }
    x * p.looks.legs
}

impl Pose {
    pub(crate) fn values(&self) -> [f32; BODY] {
        let p = self;
        let [[a, b], [c, d]] = p.hands;
        let [[e, f], [g, h]] = p.feet;
        [p.x, p.y, p.crouch, p.stretch * 100.0, p.lean, p.head, p.turn * 100.0, p.nod, a, b, c, d, p.elbows[0] * 100.0, p.elbows[1] * 100.0, p.wrists[0], p.wrists[1], p.fingers[0], p.fingers[1], e, f, g, h, p.toes[0], p.toes[1], p.roll]
    }

    fn of(v: [f32; BODY], face: Face) -> Pose {
        Pose {
            x: v[0],
            y: v[1],
            crouch: v[2],
            stretch: v[3] / 100.0,
            lean: v[4],
            head: v[5],
            turn: v[6] / 100.0,
            nod: v[7],
            hands: [[v[8], v[9]], [v[10], v[11]]],
            elbows: [v[12] / 100.0, v[13] / 100.0],
            wrists: [v[14], v[15]],
            fingers: [v[16], v[17]],
            feet: [[v[18], v[19]], [v[20], v[21]]],
            toes: [v[22], v[23]],
            roll: v[24],
            face,
        }
    }

    /// Debout, les bras le long du corps.
    fn rest(t: f32) -> Pose {
        let air = (t * TAU / 3.4).sin();
        Pose {
            crouch: 3.0 + air * 3.0,
            stretch: 1.0 + air * 0.006,
            head: (t * TAU / 5.3).sin() * 1.6,
            nod: air * 2.0,
            hands: [[-58.0, 226.0 + air * 3.0], [58.0, 226.0 + air * 3.0]],
            elbows: [-0.55, 0.55],
            feet: [[-42.0, 0.0], [42.0, 0.0]],
            ..Pose::default()
        }
    }

    fn walk(pace: Pace, t: f32, way: f32) -> Pose {
        let Pace { cycle, stride, plant, run } = pace;
        let turn = t / cycle;
        let mut p = Pose { turn: 0.9 * way, stretch: 1.0, lean: mix(4.0, 13.0, run) * way, ..Pose::default() };
        for i in 0..2 {
            let f = (turn + i as f32 * 0.5).rem_euclid(1.0);
            // Posé, le pied recule d'autant que le corps avance.
            let reach = 2.0 * stride * plant;
            if f < plant {
                p.feet[i] = [reach * (0.5 - f / plant) * way, 0.0];
                p.toes[i] = 16.0 * (1.0 - f / 0.08).max(0.0) - 26.0 * ramp(f, plant * 0.72, plant);
            } else {
                let k = (f - plant) / (1.0 - plant);
                p.feet[i] = [reach * (-0.5 + smooth(k)) * way, -mix(58.0, 118.0, run) * (k * PI).sin().powf(0.9)];
                p.toes[i] = mix(-26.0, 16.0, smooth(k));
            }
            // Chaque bras part à l'opposé de la jambe du même côté.
            let swing = (TAU * (f + 0.02)).cos() * way;
            let ran = [-swing * 96.0 + 48.0 * way, 116.0 + swing * way * 52.0];
            p.hands[i] = blend([-swing * 105.0 + 10.0 * way, 218.0 - swing.abs() * 38.0], ran, run);
            p.elbows[i] = -mix(0.55, 1.0, run) * way;
            p.wrists[i] = -swing * 12.0;
        }
        let bob = (2.0 * TAU * (turn - 0.06)).cos();
        p.crouch = 17.0 + bob * 9.0;
        p.head = (2.0 * TAU * (turn - 0.16)).sin() * 2.2;
        p.nod = bob * 4.0;
        // En courant, il y a un instant où aucun pied ne touche le sol.
        p.y = -run * 22.0 * (0.5 - 0.5 * bob);
        p
    }

    /// Fait signe. `side` : 1, le bras à droite de l'image.
    fn wave(t: f32, left: bool) -> Pose {
        let mut p = Pose::rest(t);
        let (i, s) = if left { (0, -1.0) } else { (1, 1.0) };
        let on = ramp(t, 0.1, 0.45);
        let beat = (t * TAU * 1.75).sin() * on;
        p.hands[i] = [s * (202.0 + beat * 28.0), -112.0 - beat.abs() * 6.0];
        p.elbows[i] = -s * 0.75;
        p.wrists[i] = s * (6.0 + beat * 24.0);
        p.fingers[i] = 1.0;
        p.head = s * 6.0 + beat * 1.5;
        p.lean = -s * 2.0;
        p.turn = s * 0.12;
        p
    }

    /// Se ramasse, saute, retombe. Puis recommence.
    fn jump(t: f32) -> Pose {
        const LONG: f32 = 1.3;
        let (n, t) = ((t / LONG).floor(), t.rem_euclid(LONG));
        let mut p = Pose::rest(n * LONG + t);
        // Accroupi à 0,28 ; en l'air de 0,36 à 0,92 ; amorti ensuite.
        let down = ramp(t, 0.0, 0.26) * (1.0 - ramp(t, 0.27, 0.38));
        let fly = ((t - 0.36) / 0.56).clamp(0.0, 1.0);
        let air = 4.0 * fly * (1.0 - fly);
        let hit = ramp(t, 0.9, 0.97) * (1.0 - ramp(t, 0.98, 1.26));
        let up = ramp(t, 0.27, 0.5) * (1.0 - ramp(t, 0.78, 1.02));
        p.y = -150.0 * air;
        p.crouch = 62.0 * down + 50.0 * hit;
        p.stretch = 1.0 - 0.07 * down - 0.08 * hit + 0.07 * ramp(t, 0.28, 0.4) * (1.0 - ramp(t, 0.42, 0.62));
        p.nod = 14.0 * down + 12.0 * hit - 10.0 * up;
        for (i, s) in [(0, -1.0), (1, 1.0)] {
            let rest = p.hands[i];
            let back = [s * 140.0, 165.0];
            let high = [s * 178.0, -176.0];
            p.hands[i] = blend(blend(rest, back, down.max(hit * 0.7)), high, up);
            p.elbows[i] = mix(s * 0.55, -s * 0.45, up);
            p.wrists[i] = s * 14.0 * up;
            p.fingers[i] = up;
            p.feet[i] = [s * mix(42.0, 62.0, up), -34.0 * air];
            p.toes[i] = -30.0 * air;
        }
        p
    }

    fn point(t: f32, left: bool) -> Pose {
        let mut p = Pose::rest(t);
        let (i, s) = if left { (0, -1.0) } else { (1, 1.0) };
        let shot = ramp(t, 0.05, 0.3);
        // Il arme le bras, le tend un peu trop, puis se pose.
        let over = (-(t - 0.3).max(0.0) * 7.0).exp() * ((t - 0.3).max(0.0) * 20.0).sin() * 0.06;
        p.hands[i] = [s * 246.0 * (0.4 + 0.6 * shot + over), mix(20.0, -34.0, shot)];
        p.elbows[i] = -s * mix(0.8, 0.15, shot);
        p.fingers[i] = 2.0;
        p.turn = s * 0.55;
        p.lean = s * 4.0;
        p.head = s * 3.0;
        p
    }

    /// Passe par chaque pose enregistrée, sans à-coup et sans la dépasser.
    fn own(all: &[Stance], t: f32, again: Option<f32>) -> Pose {
        let (Some(first), Some(last)) = (all.first(), all.last()) else { return Pose::rest(t) };
        // Sur une boucle, l'instant où l'on revient.
        let back = again.map_or(first.at, |a| a.max(first.at));
        let long = last.at - back;
        let t = if again.is_some() && long > 0.05 && t > last.at { back + (t - back).rem_euclid(long) } else { t };
        let i = all.partition_point(|s| s.at <= t);
        if i == 0 || i == all.len() {
            return if i == 0 { first.pose } else { last.pose };
        }
        let at = |i: usize| (all[i].at, all[i].pose.values());
        let ((ta, a), (tb, b)) = (at(i - 1), at(i));
        let step = (tb - ta).max(1e-3);
        let k = ((t - ta) / step).clamp(0.0, 1.0);
        // Sur une boucle, la dernière pose est aussi la première.
        let ring = again.is_some() && back == first.at && all.len() > 2;
        let before = if i >= 2 { Some(at(i - 2)) } else { ring.then(|| at(all.len() - 2)).map(|(t, v)| (t - long, v)) };
        let after = if i + 1 < all.len() { Some(at(i + 1)) } else { ring.then(|| at(1)).map(|(t, v)| (t + long, v)) };
        let v = std::array::from_fn(|c| {
            let now = (b[c] - a[c]) / step;
            // Pente au passage d'une pose : nulle à un sommet, sinon entre les deux élans.
            let slope = |other: Option<f32>| other.filter(|o| o * now > 0.0).map_or(0.0, |o| 2.0 * o * now / (o + now));
            let m0 = slope(before.map(|(t, v)| (a[c] - v[c]) / (ta - t).max(1e-3))) * step;
            let m1 = slope(after.map(|(t, v)| (v[c] - b[c]) / (t - tb).max(1e-3))) * step;
            let (k2, k3) = (k * k, k * k * k);
            a[c] * (2.0 * k3 - 3.0 * k2 + 1.0) + m0 * (k3 - 2.0 * k2 + k) + b[c] * (3.0 * k2 - 2.0 * k3) + m1 * (k3 - k2)
        });
        Pose::of(v, Face::default())
    }

    fn act(b: &Beat, t: f32) -> Pose {
        let way = if b.left { -1.0 } else { 1.0 };
        match b.act {
            Act::Rest => Pose::rest(t),
            Act::Walk | Act::Run => Pose::walk(b.act.pace().unwrap(), t, way),
            Act::Wave => Pose::wave(t, b.left),
            Act::Jump => Pose::jump(t),
            Act::Point => Pose::point(t, b.left),
            Act::Own => Pose::own(&b.poses, t, b.again.then_some(0.0)),
            a => {
                let (all, again) = acts::ready(a).unwrap();
                let p = Pose::own(all, t, *again);
                if b.left { acts::mirrored(&p) } else { p }
            }
        }
    }

    /// Les gestes seuls, chacun fondu dans le suivant : ni humeur, ni trajet.
    pub(super) fn body(p: &ToonProps, t: f32) -> Pose {
        let mut body = Pose::rest(t).values();
        for (n, b) in p.acts.iter().enumerate().filter(|(n, b)| *n == 0 || b.at <= t) {
            let k = if n == 0 || b.ease < 1e-3 { 1.0 } else { ramp(t, b.at, b.at + b.ease) };
            body = blend(body, Pose::act(b, (t - b.at).max(0.0)).values(), k);
        }
        Pose::of(body, Face::default())
    }

    /// La pose à l'instant `t` du personnage. `loud` : le niveau de sa voix, de 0 à 1.
    pub(super) fn at(p: &ToonProps, t: f32, loud: f32) -> Pose {
        let body = Pose::body(p, t).values();
        let mut face = Face::mood(Mood::Calm).list();
        for (n, m) in p.moods.iter().enumerate().filter(|(_, m)| m.at <= t) {
            let k = if n == 0 { 1.0 } else { ramp(t, m.at, m.at + 0.2) };
            face = blend(face, Face::mood(m.mood).list(), k);
        }
        let mut f = Face::of(face);
        let mood = p.moods.iter().rev().find(|m| m.at <= t).map_or(Mood::Calm, |m| m.mood);
        let since = p.moods.iter().rev().find(|m| m.at <= t).map_or(t, |m| t - m.at);
        // Le regard change de place de temps en temps, d'un coup.
        let step = |n: u32| [dice(n, p.seed) * 2.0 - 1.0, dice(n, p.seed + 77) * 2.0 - 1.0];
        let n = (t / 1.7).floor().max(0.0);
        let k = ramp(t - n * 1.7, 0.0, 0.09);
        let dart = blend(if n > 0.0 { step(n as u32 - 1) } else { [0.0; 2] }, step(n as u32), k);
        f.look = [f.look[0] + dart[0] * 0.22, f.look[1] + dart[1] * 0.12];
        // Clignements, plus ou moins espacés. En changeant d'humeur aussi, ce qui cache le passage.
        let every = 3.1;
        let n = (t / every).floor().max(0.0);
        let when = n * every + 0.5 + dice(n as u32, p.seed + 5) * (every - 1.0);
        let wink = |c: f32| (1.0 - ((t - c).abs() / 0.085)).clamp(0.0, 1.0);
        let shut = wink(when).max(p.moods.iter().skip(1).map(|m| wink(m.at + 0.05)).fold(0.0, f32::max));
        f.eyes *= 1.0 - smooth(shut);
        // Il parle : la bouche s'ouvre et se referme sans rythme régulier.
        let speak = p.talks.iter().map(|s| ramp(t, s[0], s[0] + 0.1) * (1.0 - ramp(t, s[1] - 0.1, s[1]))).fold(0.0, f32::max);
        if speak > 0.0 {
            let v = 0.5 + 0.5 * ((t * 19.0).sin() * 0.55 + (t * 31.0 + 1.0).sin() * 0.45);
            let quiet = ((t * 5.3).sin() * 0.5 + 0.5).powf(0.4);
            f.open = mix(f.open, 0.08 + 0.7 * v * quiet, speak);
            f.wide = mix(f.wide, f.wide * (0.72 + 0.3 * (t * 11.0).sin().abs()), speak);
            f.teeth = mix(f.teeth, 0.7, speak);
        }
        if loud > 0.0 {
            // Une vraie voix : la bouche suit son niveau, et s'arrondit de temps en temps.
            let k = (loud * 7.0).min(1.0);
            f.open = mix(f.open, 0.1 + 0.95 * loud.powf(0.8), k);
            f.wide = mix(f.wide, f.wide * (0.74 + 0.3 * (t * 8.0).sin().abs()), k);
            f.teeth = mix(f.teeth, 0.75, k);
        }
        let mut q = Pose::of(body, f);
        q.nod += loud * 5.0;
        q.nod += speak * (t * 9.0).sin() * 3.0;
        // Ce que le visage fait au reste du corps.
        match mood {
            Mood::Laugh => {
                let k = ramp(since, 0.0, 0.2);
                let shake = (t * TAU * 5.2).sin() * k;
                (q.crouch, q.nod, q.stretch) = (q.crouch + shake * 5.0, q.nod - 12.0 * k + shake * 5.0, q.stretch + shake * 0.008);
                q.head += (t * TAU * 1.1).sin() * 4.0 * k;
            }
            Mood::Surprised => {
                // Un sursaut.
                let k = (since * 9.0).min(1.0) * (-(since - 0.11).max(0.0) * 6.0).exp();
                (q.stretch, q.nod) = (q.stretch + 0.07 * k, q.nod - 16.0 * k);
            }
            Mood::Sad => q.nod += 15.0 * ramp(since, 0.0, 0.5),
            Mood::Angry => (q.nod, q.lean) = (q.nod + 7.0 * ramp(since, 0.0, 0.2), q.lean * 1.2),
            Mood::Shy => q.head += 7.0 * ramp(since, 0.0, 0.4),
            Mood::Tired => (q.nod, q.crouch) = (q.nod + 9.0 * ramp(since, 0.0, 0.6), q.crouch + 5.0 * ramp(since, 0.0, 0.6)),
            Mood::Scared => q.x += (t * TAU * 9.0).sin() * 2.5,
            _ => {}
        }
        q.x += travel(p, t);
        q.stretch = q.stretch.within(0.7, 1.3);
        q
    }
}
