//! La caméra d'une scène : elle avance, glisse, tourne, et fait la mise au point sur un calque ou un autre.
//!
//! Une règle tient tout : caméra au repos, l'image est celle qu'on a composée à plat, quelle que soit la profondeur
//! des calques. Un calque deux fois plus loin est deux fois plus grand ; seul le mouvement le trahit.

use crate::Within;
use crate::anim::{Anim, Ease, KEY_EPS, Key, Lerp};
use crate::cloud::{Filming, Lens};
use crate::geom::{Box2, M3, Proj};
use crate::model::*;
use crate::center::trimmed;
use crate::scene::{content_area, layer_matrix};
use serde::{Deserialize, Serialize};

/// Profondeurs possibles d'un calque : tout près de l'œil, et très loin derrière l'image.
pub const AWAY: std::ops::RangeInclusive<f32> = -0.75..=4.0;
/// Distances, en regards, où un calque commence à s'effacer, et où il est derrière la caméra.
const FADE: f32 = 0.22;
const GONE: f32 = 0.12;
/// Temps que met la mise au point pour passer d'un calque à un autre.
pub const PULL: f64 = 0.6;
/// Le plus qu'on agrandit un calque pour cacher ses bords.
const MOST: f32 = 1.5;

/// Où est la caméra, et où elle regarde. L'unité est la distance de l'œil à l'image.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pose {
    pub x: f32,
    pub y: f32,
    /// Vers l'image : 1 la toucherait.
    pub z: f32,
    /// Regard vers la droite, vers le haut, et penché, en degrés.
    pub pan: f32,
    pub tilt: f32,
    pub roll: f32,
    pub zoom: f32,
}

impl Default for Pose {
    fn default() -> Pose {
        Pose { x: 0.0, y: 0.0, z: 0.0, pan: 0.0, tilt: 0.0, roll: 0.0, zoom: 1.0 }
    }
}

impl Lerp for Pose {
    fn lerp(&self, o: &Pose, p: f32) -> Pose {
        let f = |a: f32, b: f32| a + (b - a) * p;
        let mut out = Pose {
            x: f(self.x, o.x),
            y: f(self.y, o.y),
            z: f(self.z, o.z),
            pan: f(self.pan, o.pan),
            tilt: f(self.tilt, o.tilt),
            roll: f(self.roll, o.roll),
            zoom: f(self.zoom, o.zoom),
        };
        // Deux poses qui regardent le même point : la caméra tourne autour, au lieu de couper tout droit.
        if let (Some((a, near)), Some((b, far))) = (self.target(), o.target())
            && (self.pan, self.tilt) != (o.pan, o.tilt)
        {
            let gap = (a[0] - b[0]).hypot(a[1] - b[1]);
            let k = (1.0 - gap / 0.3).max(0.0);
            let (d, far) = (out.dir(), f(near, far));
            let arc = |i: usize, v: f32| v + (f(a[i], b[i]) - d[i] * far - v) * k;
            (out.x, out.y, out.z) = (arc(0, out.x), arc(1, out.y), arc(2, out.z));
        }
        out
    }
}

impl Pose {
    fn parts(&self) -> [f32; 7] {
        [self.x, self.y, self.z, self.pan, self.tilt, self.roll, self.zoom]
    }

    fn plus(self, d: [f32; 7]) -> Pose {
        let [x, y, z, pan, tilt, roll, zoom] = d;
        let zoom = (self.zoom + zoom).max(0.3);
        Pose { x: self.x + x, y: self.y + y, z: self.z + z, pan: self.pan + pan, tilt: self.tilt + tilt, roll: self.roll + roll, zoom }
    }

    /// Direction du regard.
    fn dir(&self) -> [f32; 3] {
        let ((s, c), (v, w)) = (self.pan.to_radians().sin_cos(), self.tilt.to_radians().sin_cos());
        [s * w, -v, c * w]
    }

    /// Point de l'image qu'elle regarde, et sa distance. Rien si elle regarde ailleurs.
    fn target(&self) -> Option<([f32; 3], f32)> {
        let d = self.dir();
        let far = (1.0 - self.z) / d[2];
        (d[2] > 0.1 && far > 0.0).then(|| ([self.x + d[0] * far, self.y + d[1] * far, 1.0], far))
    }

    /// Sur un cercle autour du milieu de l'image, qu'elle regarde toujours : `side` vers la droite, `up` vers le haut.
    pub fn around(side: f32, up: f32) -> Pose {
        let ((s, c), (v, w)) = (side.to_radians().sin_cos(), up.to_radians().sin_cos());
        Pose { x: s * w, y: -v, z: 1.0 - c * w, pan: -side, tilt: -up, ..Pose::default() }
    }

    /// De la caméra vers le monde.
    fn turn(&self) -> M3 {
        M3::rotate(0.0, self.pan, 0.0).after(&M3::rotate(self.tilt, 0.0, 0.0)).after(&M3::rotate(0.0, 0.0, self.roll))
    }

    /// Glisse sans tourner : `right` et `down`, en regards, tels qu'on les voit à l'image.
    pub fn slid(self, right: f32, down: f32) -> Pose {
        let d = self.turn().apply([right, down, 0.0]);
        Pose { x: self.x + d[0], y: self.y + d[1], z: self.z + d[2], ..self }.sane()
    }

    /// Avance le long de son regard, en regards.
    pub fn pushed(self, by: f32) -> Pose {
        let d = self.dir();
        Pose { x: self.x + d[0] * by, y: self.y + d[1] * by, z: self.z + d[2] * by, ..self }.sane()
    }

    /// Tourne autour de ce qu'elle regarde, en degrés : `side` vers la droite, `up` vers le haut.
    pub fn turned(self, side: f32, up: f32) -> Pose {
        let d = self.dir();
        let (at, far) = self.target().filter(|t| t.1 < 6.0).unwrap_or(([self.x + d[0], self.y + d[1], self.z + d[2]], 1.0));
        // Au-delà, l'image se verrait par la tranche.
        let p = Pose { pan: (self.pan - side).clamp(-75.0, 75.0), tilt: (self.tilt - up).clamp(-75.0, 75.0), ..self };
        let d = p.dir();
        Pose { x: at[0] - d[0] * far, y: at[1] - d[1] * far, z: at[2] - d[2] * far, ..p }.sane()
    }

    /// Distance de ce qu'elle regarde, en regards.
    pub fn reach(&self) -> f32 {
        self.target().map_or(1.0, |t| t.1.clamp(0.1, 5.0))
    }

    /// Une pose sans valeur folle ni démesurée.
    pub fn sane(self) -> Pose {
        let f = |v: f32, m: f32| if v.is_finite() { v.within(-m, m) } else { 0.0 };
        let zoom = if self.zoom.is_finite() { self.zoom.clamp(0.3, 5.0) } else { 1.0 };
        let (pan, tilt, roll) = (f(self.pan, 80.0), f(self.tilt, 80.0), f(self.roll, 180.0));
        Pose { x: f(self.x, 5.0), y: f(self.y, 5.0), z: f(self.z, 5.0), pan, tilt, roll, zoom }
    }
}

/// Distance de l'œil à l'image, en pixels du projet : l'unité des poses et des profondeurs.
pub fn focal(w: f32, h: f32) -> f32 {
    w.max(h) * crate::scene::FOCAL
}

/// Mouvements tout prêts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Move {
    Forward,
    Back,
    Slide,
    Rise,
    Orbit,
    Dive,
    Hand,
}

impl Move {
    pub const ALL: [(Move, &'static str, &'static str); 7] = [
        (Move::Forward, "Avancer", "La caméra s'approche, puis s'arrête sur l'image"),
        (Move::Back, "Reculer", "Partie de tout près, elle découvre toute l'image"),
        (Move::Slide, "Glisser", "Elle passe de gauche à droite : le premier plan file, le fond bouge à peine"),
        (Move::Rise, "Monter", "Elle s'élève devant l'image"),
        (Move::Orbit, "Tourner", "Elle tourne autour du sujet"),
        (Move::Dive, "Plongée", "Vue d'en haut, elle redescend face à l'image"),
        (Move::Hand, "À l'épaule", "Elle tremble un peu, comme tenue à la main"),
    ];

    pub fn label(self) -> &'static str {
        Move::ALL.iter().find(|m| m.0 == self).unwrap().1
    }

    /// Peut-il se faire dans l'autre sens ?
    pub fn turns(self) -> bool {
        matches!(self, Move::Slide | Move::Rise | Move::Orbit | Move::Dive)
    }
}

/// Un mouvement tout prêt et ses réglages. Son chemin se calcule : il suit la durée de la scène.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Make {
    pub kind: Move,
    pub force: f32,
    #[serde(default)]
    pub flip: bool,
    /// Rapide au début, puis presque immobile, au lieu d'une allure régulière.
    #[serde(default)]
    pub quick: bool,
}

impl Make {
    pub fn new(kind: Move) -> Make {
        Make { kind, force: 0.5, flip: false, quick: false }
    }

    fn ease(&self) -> Ease {
        if self.quick { Ease::Settle } else { Ease::Linear }
    }

    /// Pose à `u` du mouvement, de 0 à 1.
    fn pose(&self, u: f32) -> Pose {
        let u = u.clamp(0.0, 1.0);
        let p = self.ease().apply(u);
        let (f, s) = (self.force.clamp(0.0, 1.0), if self.flip { -1.0 } else { 1.0 });
        let mix = |a: f32, b: f32| a + (b - a) * p;
        let still = Pose::default();
        match self.kind {
            Move::Forward => Pose { z: mix(-0.7 * f, 0.0), ..still },
            Move::Back => Pose { z: mix(0.62 * f, 0.0), ..still },
            Move::Slide => Pose { x: s * f * mix(-0.2, 0.2), pan: s * f * mix(3.0, -3.0), ..still },
            Move::Rise => Pose { y: s * f * mix(0.2, -0.1), tilt: s * f * mix(5.0, -2.0), ..still },
            Move::Orbit => Pose::around(s * f * mix(-44.0, 16.0), 0.0),
            Move::Dive => Pose::around(0.0, s * f * mix(64.0, 0.0)),
            Move::Hand => Pose { z: mix(-0.04, 0.04) * f, ..still },
        }
    }
}

/// À partir de `t`, le calque `on` est net.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Focus {
    pub t: f64,
    pub on: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    /// Mouvement tout prêt. Rien : on suit les images clés de `path`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub make: Option<Make>,
    pub path: Anim<Pose>,
    /// Flou de ce qui n'est pas à la distance de mise au point, de 0 à 1.
    #[serde(default)]
    pub blur: f32,
    /// Calques nets, dans l'ordre. Vide : c'est l'image elle-même qui est nette.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub focus: Vec<Focus>,
    /// Tremblement, de 0 à 1.
    #[serde(default)]
    pub shake: f32,
    /// Part de l'image normale et y revient en douceur, quand son clip commence ou finit au milieu d'un plan.
    /// `Project::join_cameras` tient à jour lesquels de ses deux bouts y tombent. Rien : elle ne le fait jamais.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blend: Option<[bool; 2]>,
}

/// Temps que met la caméra à quitter l'image normale, ou à y revenir.
const JOIN: f64 = 0.8;

/// Une part de ce temps, sur un clip court.
fn joint(long: f64) -> f64 {
    JOIN.min(long * 0.3).max(0.01)
}

impl Default for Camera {
    fn default() -> Camera {
        Camera { make: None, path: Pose::default().into(), blur: 0.0, focus: Vec::new(), shake: 0.0, blend: None }
    }
}

impl From<Move> for Camera {
    fn from(kind: Move) -> Camera {
        Camera { make: Some(Make::new(kind)), ..Camera::default() }
    }
}

impl Camera {
    /// Où elle est `lt` secondes après le début d'une scène longue de `long`, tremblement compris.
    pub fn at(&self, lt: f64, long: f64) -> Pose {
        let mut p = self.steady(lt, long);
        let s = self.trembling() * self.settle(lt, long);
        if s > 0.0 {
            // Des ondes sans mesure commune : on n'y entend jamais le retour.
            let wave = |a: f64, b: f64, c: f64| {
                let w = |f: f64, o: f64| (std::f64::consts::TAU * f * lt + o).sin();
                (0.55 * w(a, c) + 0.3 * w(b, c * 2.3 + 1.0) + 0.15 * w(b * 2.7, c + 4.0)) as f32 * s
            };
            p.pan += 1.9 * wave(0.43, 1.07, 0.3);
            p.tilt += 1.5 * wave(0.51, 1.21, 1.9);
            p.roll += 1.3 * wave(0.29, 0.83, 3.1);
            p.x += 0.016 * wave(0.37, 0.97, 4.4);
            p.y += 0.014 * wave(0.47, 1.13, 5.2);
        }
        p
    }

    /// La même, sans le tremblement.
    pub fn steady(&self, lt: f64, long: f64) -> Pose {
        match &self.make {
            Some(m) => {
                let mut p = m.pose((lt / long.max(0.01)) as f32);
                if m.kind == Move::Forward && self.blend.is_some_and(|b| b != [false; 2]) {
                    // Au milieu d'un plan, elle avance depuis l'image normale au lieu de finir dessus.
                    p.z -= m.pose(0.0).z;
                }
                Pose::default().lerp(&p, self.settle(lt, long))
            }
            None => self.path.at(lt).plus(self.bend(lt)),
        }
    }

    /// 0 : à un bout de son clip qui se raccorde à l'image normale. 1 : elle filme pour de bon.
    pub(crate) fn settle(&self, lt: f64, long: f64) -> f32 {
        let Some(on) = self.blend else { return 1.0 };
        // Un chemin fait à la main part d'où on l'a mis.
        let calm = |k: Option<&Key<Pose>>| self.make.is_some() || k.map_or(self.path.v, |k| k.v) == Pose::default();
        let k = &self.path.keys;
        let part = |on: bool, t: f64| if on { Ease::Smooth.apply((t / joint(long)).clamp(0.0, 1.0) as f32) } else { 1.0 };
        part(on[0] && calm(k.first()), lt).min(part(on[1] && calm(k.last()), long - lt))
    }

    /// Écart avec le chemin en ligne brisée : à allure constante, la caméra passe ses images clés en courbe, sans à-coup.
    fn bend(&self, lt: f64) -> [f32; 7] {
        let k = &self.path.keys;
        let i = k.partition_point(|k| k.t <= lt);
        if i == 0 || i >= k.len() || k[i - 1].ease != Ease::Linear {
            return [0.0; 7];
        }
        let i = i - 1;
        let long = |i: usize| (k[i + 1].t - k[i].t).max(KEY_EPS) as f32;
        let run = |i: usize, n: usize| (k[i + 1].v.parts()[n] - k[i].v.parts()[n]) / long(i);
        // Vitesse à l'image clé `j` : entre celle d'avant et celle d'après, plus près du trajet le plus court.
        let speed = |j: usize, n: usize| {
            if j == 0 || j + 1 == k.len() || k[j - 1].ease != Ease::Linear || k[j].ease != Ease::Linear {
                return run(i, n);
            }
            let (a, b) = (long(j - 1), long(j));
            (run(j - 1, n) * b + run(j, n) * a) / (a + b)
        };
        let (d, u) = (long(i), (((lt - k[i].t) as f32) / long(i)).clamp(0.0, 1.0));
        std::array::from_fn(|n| {
            let s = run(i, n);
            d * u * (1.0 - u) * ((1.0 - u) * (speed(i, n) - s) - u * (speed(i + 1, n) - s))
        })
    }

    fn trembling(&self) -> f32 {
        let own = self.make.filter(|m| m.kind == Move::Hand).map_or(0.0, |m| m.force);
        own.max(self.shake).clamp(0.0, 1.0)
    }

    /// Images clés d'un mouvement tout prêt, telles qu'on les règlera à la main.
    pub fn keys(&self, long: f64) -> Vec<Key<Pose>> {
        let Some(m) = &self.make else { return self.path.keys.clone() };
        [0.0, 1.0].map(|u| Key { t: u * long, v: m.pose(u as f32), ease: m.ease() }).to_vec()
    }

    /// Le mouvement devient libre : mêmes images, mais ses images clés se modifient.
    pub fn free(&mut self, long: f64) {
        if self.make.is_some() {
            self.shake = self.trembling();
            let mut keys = self.keys(long);
            if let Some([a, b]) = self.blend.filter(|b| *b != [false; 2]) {
                let (from, to) = (if a { joint(long) } else { 0.0 }, if b { long - joint(long) } else { long });
                let ends = [(0.0, a), (from, true), (to, true), (long, b)];
                let used = |(i, (_, on)): &(usize, (f64, bool))| *on || matches!(i, 1 | 2);
                let slow = |i: usize| if i == 1 { keys[0].ease } else { Ease::Smooth };
                keys = ends.into_iter().enumerate().filter(used).map(|(i, (t, _))| Key { t, v: self.steady(t, long), ease: slow(i) }).collect();
            }
            self.path = Anim { v: self.steady(0.0, long), keys };
            self.make = None;
        }
    }

    /// Rien ne bouge, rien n'est flou.
    fn idle(&self, p: &Pose) -> bool {
        *p == Pose::default() && self.blur <= 0.0
    }

    pub(crate) fn sanitize(&mut self) {
        let unit = |v: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
        (self.blur, self.shake) = (unit(self.blur), unit(self.shake));
        self.path.map(|p| *p = p.sane());
        self.path.keys.retain(|k| k.t.is_finite());
        self.path.keys.sort_by(|a, b| a.t.total_cmp(&b.t));
        self.focus.retain(|f| f.t.is_finite());
        self.focus.sort_by(|a, b| a.t.total_cmp(&b.t));
        self.make.iter_mut().for_each(|m| m.force = unit(m.force));
    }

    /// La scène passe de `old` à `new` secondes : ce qui tombait à la fin y reste.
    pub(crate) fn stretch(&mut self, old: f64, new: f64) {
        for k in &mut self.path.keys {
            if (k.t - old).abs() < KEY_EPS {
                k.t = new;
            }
        }
        self.focus.iter_mut().for_each(|f| f.t = f.t.min((new - 0.1).max(0.0)));
    }
}

/// Ce que la caméra voit d'un calque, prêt pour les projections.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eye {
    /// Du monde vers la caméra, en pixels du projet.
    to: M3,
    focal: f32,
    pub zoom: f32,
    /// Distance du calque, en regards, et son agrandissement.
    far: f32,
    size: f32,
    /// Glissement dû à l'agrandissement qui cache ses bords.
    slip: (f32, f32),
    /// Un décor qui remplit l'image fait toujours face à la caméra : où est son milieu, et comment elle est penchée.
    face: Option<([f32; 3], f32)>,
    /// Grossissement au milieu du calque.
    pub mag: f32,
    /// Partie de son plan que la caméra montrera au fil de la scène, comptée depuis le milieu de l'image.
    need: Box2,
}

impl Eye {
    fn new(p: &Pose, far: f32, focal: f32) -> Eye {
        let back = M3::rotate(0.0, 0.0, -p.roll).after(&M3::rotate(-p.tilt, 0.0, 0.0)).after(&M3::rotate(0.0, -p.pan, 0.0));
        let to = back.after(&M3::translate(-p.x * focal, -p.y * focal, -p.z * focal));
        Eye { to, focal, zoom: p.zoom, far, size: far, slip: (0.0, 0.0), face: None, mag: 1.0, need: Box2::EMPTY }
    }

    /// Plan d'un calque placé par `m` autour d'un point à (`ox`, `oy`) du milieu de l'image, vu par la caméra.
    /// Le recul de l'œil est déjà retiré, comme l'attend `Proj::new`.
    pub(crate) fn look(&self, m: &M3, ox: f32, oy: f32) -> M3 {
        let f = self.focal;
        // Un point qui s'enfonce suit le rayon qui le montre : au repos, un calque penché garde son aspect.
        let lean = |v: [f32; 3]| [(v[0] + ox * v[2] / f) * self.size, (v[1] + oy * v[2] / f) * self.size, v[2] * self.size];
        let t = lean(m.t);
        let t = [t[0] + ox * self.size + self.slip.0, t[1] + oy * self.size + self.slip.1, t[2]];
        let own = M3 { x: lean(m.x), y: lean(m.y), z: lean(m.z), t };
        let mut a = match self.face {
            Some((q, roll)) => M3::translate(q[0], q[1], q[2]).after(&M3::rotate(0.0, 0.0, -roll)).after(&own),
            None => self.to.after(&M3::translate(0.0, 0.0, self.far * f)).after(&own),
        };
        a.t[2] -= f;
        a
    }

    /// Distance du point à (`ox`, `oy`) du milieu, en regards.
    fn distance(&self, ox: f32, oy: f32) -> f32 {
        1.0 + self.look(&M3::ID, ox, oy).t[2] / self.focal
    }

    /// Des points du projet à ceux de l'image, sur le plan du calque. `c` : milieu de l'image.
    pub fn plane(&self, c: (f32, f32)) -> Proj {
        Proj::new(&self.look(&M3::translate(-c.0, -c.1, 0.0), 0.0, 0.0), 0.0, self.focal, self.zoom, c.0, c.1)
    }

    /// Un rectangle uni posé contre un bord de l'image est prolongé de ce côté, plutôt qu'agrandi.
    pub(crate) fn spill(&self, l: &Layer, t: f64, w: f32, h: f32) -> Option<Layer> {
        if self.need.is_empty() || !plain(l) {
            return None;
        }
        let Kind::Shape(s) = &l.kind else { return None };
        let (pos, k, size) = (l.pos.at(t), l.scale.at(t), s.size.at(t));
        let b = around(l, t, w, h)?;
        let new = grown(b, touching(l, w, h)?, self.need);
        if new == b {
            return None;
        }
        let mut out = l.clone();
        let mid = |a: f32, b: f32| (a + b) / 2.0;
        out.pos = vec2(pos.x + mid(new.x0, new.x1) - mid(b.x0, b.x1), pos.y + mid(new.y0, new.y1) - mid(b.y0, b.y1)).into();
        let Kind::Shape(s) = &mut out.kind else { unreachable!() };
        s.size = vec2(size.x + (new.w() - b.w()) / k.x.abs().max(1e-3), size.y + (new.h() - b.h()) / k.y.abs().max(1e-3)).into();
        Some(out)
    }
}

/// Rectangle uni, droit, sans rien qui trahirait qu'on l'allonge.
fn plain(l: &Layer) -> bool {
    let Kind::Shape(s) = &l.kind else { return false };
    let flat = s.shape == ShapeKind::Rect && s.radius == 0.0 && s.slant == 0.0;
    flat && l.fill.mode == FillMode::Solid && l.stroke.is_none() && l.follow.is_none()
}

/// Boîte d'un calque droit, comptée depuis le milieu de l'image. Rien s'il est penché.
fn around(l: &Layer, t: f64, w: f32, h: f32) -> Option<Box2> {
    if l.rot.at(t) != 0.0 || l.tilt_x.at(t) != 0.0 || l.tilt_y.at(t) != 0.0 {
        return None;
    }
    let (a, k, p) = (content_area(l, t), l.scale.at(t), l.pos.at(t));
    let (x, y) = (p.x - w / 2.0, p.y - h / 2.0);
    let (u, v) = ((x + a.x0 * k.x, x + a.x1 * k.x), (y + a.y0 * k.y, y + a.y1 * k.y));
    Some(Box2::new(u.0.min(u.1), v.0.min(v.1), u.0.max(u.1), v.0.max(v.1)))
}

/// Bords de l'image que touche un calque une fois en place : gauche, haut, droite, bas.
fn touching(l: &Layer, w: f32, h: f32) -> Option<[bool; 4]> {
    let t = l.rest_time() - l.start;
    let b = around(l, t, w, h)?;
    let (x, y) = (w / 2.0 - 1.0, h / 2.0 - 1.0);
    let inside = b.x0 < x && b.x1 > -x && b.y0 < y && b.y1 > -y;
    let all = [b.x0 <= -x, b.y0 <= -y, b.x1 >= x, b.y1 >= y];
    (inside && all.contains(&true)).then_some(all)
}

/// La boîte, prolongée jusqu'à `need` des côtés qui touchent l'image.
fn grown(b: Box2, sides: [bool; 4], need: Box2) -> Box2 {
    let on = |i: usize, a: f32, b: f32| if sides[i] { b } else { a };
    Box2::new(on(0, b.x0, b.x0.min(need.x0)), on(1, b.y0, b.y0.min(need.y0)), on(2, b.x1, b.x1.max(need.x1)), on(3, b.y1, b.y1.max(need.y1)))
}

impl Scene {
    /// Calque avec lequel un autre se place dans la profondeur : celui qui porte l'objet qu'il suit, ou lui-même.
    fn ground<'a>(&'a self, l: &'a Layer) -> &'a Layer {
        l.follow.as_ref().and_then(|f| self.layer(f.on)).unwrap_or(l)
    }

    /// Profondeur d'un calque sous la caméra. Rien : il ne bouge pas avec elle.
    pub fn away_of(&self, l: &Layer, by: &Filming) -> Option<f32> {
        let on = self.ground(l);
        (by.eye().is_some() && !on.still).then_some(on.away)
    }

    /// Distance à laquelle on fait la mise au point.
    fn sharp(&self, by: &Filming, c: &Camera, p: &Pose, lt: f64, w: f32, h: f32) -> f32 {
        let focal = w.max(h) * crate::scene::FOCAL;
        let known = |f: &&Focus| self.layer(f.on).is_some_and(|l| !self.ground(l).still);
        let far = |f: &Focus| {
            let l = self.ground(self.layer(f.on).unwrap());
            let q = l.pos.at((lt - l.start).within(0.0, l.len()));
            Eye::new(p, 1.0 + l.away, focal).distance(q.x - w / 2.0, q.y - h / 2.0)
        };
        let all: Vec<&Focus> = c.focus.iter().filter(known).collect();
        let Some(first) = all.first() else { return Eye::new(p, 1.0, focal).distance(0.0, 0.0) };
        let own = lt - by.start;
        let i = all.iter().rposition(|f| f.t <= own).unwrap_or(0);
        let u = Ease::Smooth.apply(((own - all[i].t) / PULL) as f32);
        if i == 0 || u >= 1.0 { far(all.get(i).unwrap_or(first)) } else { far(all[i - 1]) + (far(all[i]) - far(all[i - 1])) * u }
    }

    /// Poses par où passe la caméra au fil de la scène.
    fn stops(c: &Camera, long: f64) -> impl Iterator<Item = Pose> + use<> {
        const N: usize = 32;
        let mut all: Vec<f64> = (0..=N).map(|i| long * i as f64 / N as f64).collect();
        all.extend(c.path.keys.iter().filter(|_| c.make.is_none()).map(|k| k.t));
        let all: Vec<Pose> = all.into_iter().map(|t| c.steady(t, long)).collect();
        all.into_iter()
    }

    /// Ce que la caméra montrera, au fil de la scène, du plan placé à la distance `far`.
    fn need(c: &Camera, long: f64, far: f32, w: f32, h: f32) -> Box2 {
        /// Au-delà, on ne distingue plus rien.
        const WIDE: f32 = 40.0;
        let focal = w.max(h) * crate::scene::FOCAL;
        let mut b = Box2::centered(w, h);
        let wide = Box2::centered(w * WIDE, h * WIDE);
        for p in Self::stops(c, long) {
            let Some(inv) = Eye::new(&p, far, focal).plane((0.0, 0.0)).inverse() else { return wide };
            for (x, y) in Box2::centered(w, h).corners() {
                // Un coin qui regarde au-dessus de l'horizon ne tombe nulle part sur ce plan.
                match inv.ahead(x, y) {
                    Some(q) => b.add(q.0.within(wide.x0, wide.x1), q.1.within(wide.y0, wide.y1)),
                    None => return wide,
                }
            }
        }
        // De la place pour le tremblement, et pour un bord qui se trouble.
        b.grow(focal * 0.055 * c.trembling() + w.min(h) * (0.004 + 0.05 * c.blur))
    }

    /// Comment la caméra montre un calque. Rien : il est derrière elle.
    pub(crate) fn seen(&self, by: &Filming, l: &Layer, lt: f64, w: f32, h: f32) -> Option<Lens> {
        let on = &*trimmed(self.ground(l), (lt - l.start).max(0.0), w, h);
        let Some(c) = by.eye() else { return Some(Lens::FLAT) };
        let p = c.at(lt - by.start, by.long);
        if on.still || c.idle(&p) && c.trembling() == 0.0 && c.keys(by.long).iter().all(|k| k.v == Pose::default()) {
            return Some(Lens::FLAT);
        }
        let far = 1.0 + on.away.within(*AWAY.start(), *AWAY.end());
        let focal = w.max(h) * crate::scene::FOCAL;
        let mut e = Eye::new(&p, far, focal);
        if e.to.apply([0.0, 0.0, far * focal])[2] > GONE * focal {
            self.hide_edges(c, by.long, (&p, c.settle(lt - by.start, by.long)), &mut e, on, w, h);
        }
        let q = on.pos.at((lt - on.start).within(0.0, on.len()));
        let d = e.distance(q.x - w / 2.0, q.y - h / 2.0);
        if d <= GONE {
            return None;
        }
        e.mag = e.zoom * e.size / d;
        let blur = if c.blur > 0.0 {
            let sharp = self.sharp(by, c, &p, lt, w, h);
            (0.034 * c.blur * c.settle(lt - by.start, by.long) * (d - sharp).abs() / d).min(0.06) * w.min(h) * e.zoom
        } else {
            0.0
        };
        let alpha = ((d - GONE) / (FADE - GONE)).min(1.0);
        Some(Lens { zoom: e.mag, blur, alpha, eye: Some(e) })
    }

    /// Un calque qui touche les bords de l'image ne doit pas les montrer quand la caméra bouge.
    fn hide_edges(&self, c: &Camera, long: f64, (p, part): (&Pose, f32), e: &mut Eye, l: &Layer, w: f32, h: f32) {
        if matches!(l.kind, Kind::Text(_) | Kind::Label(_) | Kind::Banner(_) | Kind::Globe(_) | Kind::Toon(_)) {
            return;
        }
        if let Some(b) = backdrop(l, w, h) {
            self.face(c, long, (p, part), e, b, w, h);
            return;
        }
        let Some((b, on)) = around(l, l.rest_time() - l.start, w, h).zip(touching(l, w, h)) else { return };
        let need = Self::need(c, long, e.far, w, h);
        if plain(l) {
            e.need = need;
            return;
        }
        // Il grandit depuis le côté libre : un portrait posé en bas garde sa tête où elle est.
        let anchor = |lo: bool, hi: bool, a: f32, b: f32| match (lo, hi) {
            (true, false) => b,
            (false, true) => a,
            (true, true) => 0f32.within(a, b),
            _ => (a + b) / 2.0,
        };
        let (ax, ay) = (anchor(on[0], on[2], b.x0, b.x1), anchor(on[1], on[3], b.y0, b.y1));
        let more = |on: bool, want: f32, have: f32| if on { want / have.max(1.0) } else { 1.0 };
        let k = more(on[0], ax - need.x0, ax - b.x0)
            .max(more(on[2], need.x1 - ax, b.x1 - ax))
            .max(more(on[1], ay - need.y0, ay - b.y0))
            .max(more(on[3], need.y1 - ay, b.y1 - ay))
            .within(1.0, MOST);
        // Il reprend sa taille là où la caméra rejoint l'image normale.
        let k = 1.0 + (k - 1.0) * part;
        e.size *= k;
        e.slip = ((1.0 - k) * ax * e.far, (1.0 - k) * ay * e.far);
    }

    /// Tourne vers la caméra un décor qui couvre `b`, l'agrandit juste assez pour toute la scène, et le retient s'il
    /// le faut : quoi qu'elle fasse, il remplit l'image.
    fn face(&self, c: &Camera, long: f64, (p, on): (&Pose, f32), e: &mut Eye, b: Box2, w: f32, h: f32) {
        let focal = e.focal;
        // Ce que montrent les quatre coins si le décor ne glissait pas, et de combien il glisse, dans son plan.
        let shown = |p: &Pose| {
            let q = Eye::new(p, e.far, focal).to.apply([0.0, 0.0, e.far * focal]);
            let z = q[2].max(GONE * focal);
            let turn = M3::rotate(0.0, 0.0, p.roll);
            let own = |x: f32, y: f32| turn.apply([x / e.far, y / e.far, 0.0]);
            let mut n = Box2::EMPTY;
            for (x, y) in Box2::centered(w, h).corners() {
                let v = own(x * z / (focal * p.zoom), y * z / (focal * p.zoom));
                n.add(v[0], v[1]);
            }
            let d = own(-q[0], -q[1]);
            (n, (d[0], d[1]), [q[0], q[1], z])
        };
        // De combien grandir pour couvrir `n`, décalé de `d`.
        let fit = |n: &Box2, d: (f32, f32)| {
            [(n.x0 + d.0) / b.x0, (n.x1 + d.0) / b.x1, (n.y0 + d.1) / b.y0, (n.y1 + d.1) / b.y1].into_iter().fold(1.0, f32::max)
        };
        let soft = w.min(h) * (0.002 + 0.05 * c.blur) / e.far.min(1.0) + focal * 0.055 * c.trembling();
        let all: Vec<_> = Self::stops(c, long).map(|p| shown(&p)).map(|(n, d, _)| (n.grow(soft), d)).collect();
        let still = all.iter().map(|(n, _)| fit(n, (0.0, 0.0))).fold(1.0, f32::max);
        let k = all.iter().map(|(n, d)| fit(n, *d)).fold(1.0, f32::max).min(still.max(MOST));
        // S'il fallait trop l'agrandir, il glisse un peu moins que ne le voudrait la perspective.
        let side = |room: f32, d: f32| if d > 1e-3 { (room / d).max(0.0) } else { 1.0 };
        let part = all.iter().fold(1f32, |a, (n, d)| {
            let x = side(k * b.x1 - n.x1, d.0).min(side(n.x0 - k * b.x0, -d.0));
            a.min(x).min(side(k * b.y1 - n.y1, d.1)).min(side(n.y0 - k * b.y0, -d.1))
        });
        let (n, d, q) = shown(p);
        let (n, d) = (n.grow(w.min(h) * 0.002 * on), (d.0 * part, d.1 * part));
        // Entre deux poses mesurées, ou sous le tremblement, on le recale à l'instant même.
        let k = (1.0 + (k - 1.0) * on).max(n.w() / b.w()).max(n.h() / b.h());
        let hold = |d: f32, lo: f32, hi: f32| d.min(hi.max(lo)).max(lo.min(hi));
        let d = (hold(d.0, k * b.x0 - n.x0, k * b.x1 - n.x1), hold(d.1, k * b.y0 - n.y0, k * b.y1 - n.y1));
        // `d` est où regarde la caméra dans le décor : le décor part de l'autre côté.
        e.size *= k;
        e.slip = (-d.0 * e.far, -d.1 * e.far);
        e.face = Some(([0.0, 0.0, q[2]], p.roll));
    }
}

/// Un simple voile de couleur sur toute l'image : la mise au point n'y change rien.
pub(crate) fn veils(l: &Layer, w: f32, h: f32) -> bool {
    let bare = l.stroke.is_none() && l.extrude.is_none() && l.cutout.is_none();
    bare && matches!(&l.kind, Kind::Shape(s) if s.shape == ShapeKind::Rect) && backdrop(l, w, h).is_some()
}

/// Rectangle, compté depuis le milieu de l'image, que couvre toujours un calque qui la remplit. Rien s'il ne la
/// remplit pas.
fn backdrop(l: &Layer, w: f32, h: f32) -> Option<Box2> {
    let screen = Box2::centered(w - 2.0, h - 2.0);
    let at = |t: f64| -> Option<Box2> {
        if let Some(b) = around(l, t, w, h) {
            return (b.x0 <= screen.x0 && b.y0 <= screen.y0 && b.x1 >= screen.x1 && b.y1 >= screen.y1).then_some(b);
        }
        // Penché : le plus grand rectangle aux proportions de l'image qui tient dedans.
        let (o, a) = (l.pos.at(t), content_area(l, t));
        let flat = Proj::new(&layer_matrix(l, t), 0.0, w.max(h) * crate::scene::FOCAL, 1.0, o.x - w / 2.0, o.y - h / 2.0);
        let k = reach(&a.corners().map(|q| flat.map(q.0, q.1)), &screen).filter(|k| *k <= 1.0)?;
        Some(Box2::centered(w / k, h / k))
    };
    let from = l.rest_time() - l.start;
    let to = (l.len() - l.exit.map_or(0.0, |m| m.dur as f64)).max(from);
    // Un fond qui grossit lentement compte pour son plus petit moment.
    let inner = |a: Box2, b: Box2| Box2::new(a.x0.max(b.x0), a.y0.max(b.y0), a.x1.min(b.x1), a.y1.min(b.y1));
    let first = at(from)?;
    Some([0.33, 0.66, 1.0].into_iter().filter_map(|u| at(from + (to - from) * u)).fold(first, inner))
}

/// Combien grandir, depuis le milieu de l'image, pour qu'un quadrilatère couvre `b`. Rien s'il n'entoure pas ce milieu.
fn reach(quad: &[(f32, f32); 4], b: &Box2) -> Option<f32> {
    let turn: f32 = (0..4).map(|i| quad[i].0 * quad[(i + 1) % 4].1 - quad[(i + 1) % 4].0 * quad[i].1).sum();
    let mut most = 0f32;
    for i in 0..4 {
        let (p, q) = (quad[i], quad[(i + 1) % 4]);
        let n = ((q.1 - p.1) * turn.signum(), (p.0 - q.0) * turn.signum());
        let have = n.0 * p.0 + n.1 * p.1;
        if have <= 1e-3 {
            return None;
        }
        most = b.corners().iter().map(|c| (n.0 * c.0 + n.1 * c.1) / have).fold(most, f32::max);
    }
    Some(most)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Options, render};
    use std::sync::Arc;
    use tiny_skia::Pixmap;

    #[test]
    fn a_hand_moves_the_camera_as_it_sees() {
        let near = |a: Pose, b: Pose| {
            let v = |p: Pose| [p.x, p.y, p.z, p.pan / 60.0, p.tilt / 60.0, p.roll / 60.0, p.zoom];
            assert!(v(a).into_iter().zip(v(b)).all(|(x, y)| (x - y).abs() < 1e-3), "{a:?} {b:?}");
        };
        let still = Pose::default();
        near(still.slid(0.2, -0.1), Pose { x: 0.2, y: -0.1, ..still });
        near(still.pushed(0.3), Pose { z: 0.3, ..still });
        near(still.turned(20.0, 0.0), Pose::around(20.0, 0.0));
        near(still.turned(20.0, 0.0).turned(-20.0, 15.0), Pose::around(0.0, 15.0));
        // Tournée d'un quart vers la gauche, « à droite » s'enfonce dans l'image.
        let side = Pose { pan: -60.0, ..still }.slid(1.0, 0.0);
        assert!(side.x > 0.4 && side.z > 0.8, "{side:?}");
        // Elle ne passe pas derrière l'image, et ne perd pas ce qu'elle regarde.
        let far = Pose::around(70.0, 0.0).turned(40.0, 0.0);
        assert!(far.pan >= -75.0 && far.z < 1.0, "{far:?}");
    }

    #[test]
    fn a_veil_is_never_blurred() {
        // Mis au point sur le premier plan, le voile garde exactement sa couleur jusqu'au bord.
        let veil = at(shape(1, 1950.0, 1100.0, 0x3050C0), 960.0, 540.0, 2.0);
        assert!(veils(&veil, 1920.0, 1080.0) && !veils(&shape(1, 900.0, 1100.0, 0), 1920.0, 1080.0));
        let near = at(shape(2, 300.0, 300.0, 0xFFFFFF), 960.0, 540.0, 0.0);
        let mut c = Camera { blur: 1.0, focus: vec![Focus { t: 0.0, on: 2 }], ..free(Pose { x: 0.1, ..Pose::default() }) };
        let soft = shot(&project(Some(c.clone()), vec![veil.clone(), near.clone()]), 1.0);
        c.blur = 0.0;
        assert!(gap(&soft, &shot(&project(Some(c), vec![veil, near]), 1.0)) < 0.2);
    }

    #[test]
    fn an_even_flight_goes_through_its_keys_without_a_jolt() {
        let pose = |x: f32, z: f32| Pose { x, z, pan: -20.0 * x, ..Pose::default() };
        let keys = |ease: Ease| [(0.0, 0.3, 0.0), (1.0, -0.2, 0.8), (2.5, 0.1, 1.9), (4.0, 0.0, 3.0)].map(|(t, x, z)| Key { t, v: pose(x, z), ease }).to_vec();
        let c = Camera { path: Anim { v: Pose::default(), keys: keys(Ease::Linear) }, ..Camera::default() };
        let speed = |c: &Camera, t: f64| {
            let (a, b) = (c.steady(t - 0.005, 4.0), c.steady(t + 0.005, 4.0));
            [(b.x - a.x) * 100.0, (b.z - a.z) * 100.0, (b.pan - a.pan) * 5.0]
        };
        for k in &c.path.keys {
            let p = c.steady(k.t, 4.0);
            assert!((p.x - k.v.x).abs() < 1e-4 && (p.z - k.v.z).abs() < 1e-4 && (p.pan - k.v.pan).abs() < 1e-3, "{p:?}");
        }
        // De part et d'autre d'une image clé, la vitesse est la même.
        for t in [1.0, 2.5] {
            let (a, b) = (speed(&c, t - 0.02), speed(&c, t + 0.02));
            assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.12), "{t} : {a:?} {b:?}");
        }
        // Avec une autre allure, ou seulement deux images clés, rien ne change.
        let d = Camera { path: Anim { v: Pose::default(), keys: keys(Ease::Smooth) }, ..Camera::default() };
        assert_eq!(d.steady(0.7, 4.0), d.path.at(0.7));
        let two = Camera { path: Anim { v: Pose::default(), keys: keys(Ease::Linear)[..2].to_vec() }, ..Camera::default() };
        assert_eq!(two.steady(0.7, 4.0), two.path.at(0.7));
    }

    fn shape(id: u64, w: f32, h: f32, c: u32) -> Layer {
        let mut l = Layer::new(id, "", Kind::Shape(ShapeProps::new(ShapeKind::Rect, w, h)), 0.0, 4.0);
        (l.fill, l.pos) = (Fill::solid(Color::hex(c)), vec2(960.0, 540.0).into());
        l
    }

    fn at(mut l: Layer, x: f32, y: f32, away: f32) -> Layer {
        (l.pos, l.away) = (vec2(x, y).into(), away);
        l
    }

    fn project(c: Option<Camera>, layers: Vec<Layer>) -> Project {
        let mut p = Project::blank(Aspect::Wide);
        let s = &mut p.scenes[0];
        (s.duration, s.layers, s.camera, s.background) = (4.0, layers, c, Fill::solid(Color::hex(0x102030)));
        p.next_id = 100;
        p
    }

    fn free(p: Pose) -> Camera {
        Camera { path: p.into(), ..Camera::default() }
    }

    fn shot(p: &Project, t: f64) -> Pixmap {
        render(p, t, &Options::fit(p, 480))
    }

    fn px(pm: &Pixmap, x: f32, y: f32) -> [u8; 3] {
        let c = pm.pixel((x / 4.0) as u32, (y / 4.0) as u32).unwrap();
        [c.red(), c.green(), c.blue()]
    }

    /// Différence moyenne entre deux images, de 0 à 255.
    fn gap(a: &Pixmap, b: &Pixmap) -> f64 {
        let d: u64 = a.data().iter().zip(b.data()).map(|(a, b)| a.abs_diff(*b) as u64).sum();
        d as f64 / a.data().len() as f64
    }

    /// Où se montre un point du projet sur un calque.
    fn seen(p: &Project, i: usize, t: f64, x: f32, y: f32) -> (f32, f32) {
        let s = &p.scenes[0];
        p.lens(s, &s.layers[i], t).unwrap().over((x, y), p.center())
    }

    fn near(a: (f32, f32), b: (f32, f32), tol: f32) -> bool {
        (a.0 - b.0).hypot(a.1 - b.1) < tol
    }

    #[test]
    fn a_camera_at_rest_shows_exactly_the_flat_picture() {
        let layers = || {
            let mut tilted = at(shape(3, 500.0, 300.0, 0xE0A030), 1300.0, 700.0, 0.0);
            (tilted.tilt_y, tilted.rot) = (35f32.into(), 12f32.into());
            vec![shape(1, 1920.0, 1080.0, 0x335577), at(shape(2, 400.0, 400.0, 0xCC2211), 500.0, 400.0, 0.0), tilted]
        };
        let flat = shot(&project(None, layers()), 1.0);
        let mut deep = layers();
        for (l, a) in deep.iter_mut().zip([2.5, 0.6, -0.4]) {
            l.away = a;
        }
        assert_eq!(shot(&project(Some(Camera::default()), deep.clone()), 1.0).data(), flat.data());
        // Même calculée en trois dimensions : la caméra bouge ailleurs dans la scène, mais passe par le repos.
        let mut c = Camera::default();
        c.path.keys = [(0.0, 0.0), (1.0, 0.0), (4.0, 0.3)].map(|(t, x)| Key { t, v: Pose { x, ..Pose::default() }, ease: Ease::Linear }).to_vec();
        let moving = shot(&project(Some(c), deep), 1.0);
        assert!(gap(&moving, &flat) < 0.2, "{}", gap(&moving, &flat));
    }

    #[test]
    fn far_layers_slide_less_than_near_ones() {
        let p = |x: f32| {
            let l = [-0.5, 0.0, 2.0].iter().enumerate().map(|(i, a)| at(shape(i as u64 + 1, 100.0, 100.0, 0), 960.0, 540.0, *a));
            project(Some(free(Pose { x, ..Pose::default() })), l.collect())
        };
        let q = p(0.1);
        let dx: Vec<f32> = (0..3).map(|i| 960.0 - seen(&q, i, 1.0, 960.0, 540.0).0).collect();
        // La caméra va à droite : tout part à gauche, d'autant plus que c'est proche.
        let step = 0.1 * 1920.0 * 1.1;
        for (d, k) in dx.iter().zip([2.0, 1.0, 1.0 / 3.0]) {
            assert!((d - step * k).abs() < 0.5, "{dx:?}");
        }
    }

    #[test]
    fn coming_closer_grows_what_is_near_and_a_layer_behind_the_camera_is_gone() {
        let p = project(
            Some(free(Pose { z: 0.5, ..Pose::default() })),
            vec![at(shape(1, 100.0, 100.0, 0), 1200.0, 540.0, 0.0), at(shape(2, 100.0, 100.0, 0), 1200.0, 540.0, 1.0), at(shape(3, 100.0, 100.0, 0), 960.0, 540.0, -0.5)],
        );
        // Deux fois plus près de l'image : deux fois plus grande.
        assert!(near(seen(&p, 0, 1.0, 1200.0, 540.0), (1440.0, 540.0), 0.5));
        let s = &p.scenes[0];
        assert!((p.lens(s, &s.layers[0], 1.0).unwrap().zoom - 2.0).abs() < 1e-3);
        assert!((p.lens(s, &s.layers[1], 1.0).unwrap().zoom - 2.0 / 1.5).abs() < 1e-3);
        assert!(p.lens(s, &s.layers[2], 1.0).is_none());
        shot(&p, 1.0);
    }

    #[test]
    fn turning_around_keeps_the_middle_of_the_picture_in_place() {
        for (side, up) in [(40.0, 0.0), (-25.0, 0.0), (0.0, 50.0), (20.0, 15.0)] {
            let p = project(Some(free(Pose::around(side, up))), vec![at(shape(1, 100.0, 100.0, 0), 960.0, 540.0, 0.0)]);
            assert!(near(seen(&p, 0, 1.0, 960.0, 540.0), (960.0, 540.0), 0.5), "{side} {up}");
            // Partie à droite, elle voit le côté droit de plus près.
            let (l, r) = (seen(&p, 0, 1.0, 560.0, 540.0).0, seen(&p, 0, 1.0, 1360.0, 540.0).0);
            if side != 0.0 && up == 0.0 {
                assert!((960.0 - l > r - 960.0) == (side < 0.0), "{side}: {l} {r}");
            }
        }
    }

    #[test]
    fn what_the_mouse_points_at_is_what_the_camera_shows() {
        let p = project(Some(Move::Orbit.into()), vec![at(shape(1, 600.0, 400.0, 0), 800.0, 400.0, 0.8)]);
        let s = &p.scenes[0];
        for t in [0.0, 1.3, 4.0] {
            let z = p.lens(s, &s.layers[0], t).unwrap();
            let q = z.over((700.0, 300.0), p.center());
            assert!(near(z.under(q, p.center()), (700.0, 300.0), 0.05));
        }
    }

    #[test]
    fn a_background_never_shows_its_edges_whatever_the_move() {
        // Un décor blanc plein cadre, en photo et en aplat, sur un fond noir : aucun pixel noir ne doit se voir.
        let mut white = Pixmap::new(64, 36).unwrap();
        white.fill(tiny_skia::Color::WHITE);
        for (kind, _, _) in Move::ALL {
            for flip in [false, true] {
                for away in [0.0, 1.0, 3.0, -0.3] {
                    for photo in [false, true] {
                        let make = Make { force: 1.0, flip, ..Make::new(kind) };
                        let mut p = project(Some(Camera { make: Some(make), ..Camera::default() }), vec![]);
                        p.scenes[0].background = Fill::solid(Color::BLACK);
                        let id = p.keep_asset(Arc::new(Asset::plain(white.clone())));
                        let mut l = at(shape(1, 1920.0, 1080.0, 0xFFFFFF), 960.0, 540.0, away);
                        if photo {
                            l.kind = Kind::Image(ImageProps::new(id, vec2(1920.0, 1080.0)));
                        }
                        p.scenes[0].layers.push(l);
                        for t in [0.0, 0.9, 2.0, 3.1, 3.99] {
                            // Dépassé par la caméra, il s'efface : c'est normal.
                            if p.lens(&p.scenes[0], &p.scenes[0].layers[0], t).is_none_or(|z| z.alpha < 1.0) {
                                continue;
                            }
                            let pm = shot(&p, t);
                            let dark = pm.pixels().iter().filter(|c| c.red() < 250).count();
                            assert_eq!(dark, 0, "{kind:?} {flip} {away} {photo} {t}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_far_background_slides_less_and_the_same_way_as_what_stands_before_it() {
        // Un décor plein cadre avec un trait noir au milieu, loin derrière un carré.
        let mut pm = Pixmap::new(480, 270).unwrap();
        for (i, c) in pm.data_mut().chunks_exact_mut(4).enumerate() {
            c.copy_from_slice(&if (236..244).contains(&(i % 480)) { [0, 0, 0, 255] } else { [255, 255, 255, 255] });
        }
        let mut p = project(Some(Camera { make: Some(Make { force: 1.0, ..Make::new(Move::Slide) }), ..Camera::default() }), vec![]);
        let id = p.keep_asset(Arc::new(Asset::plain(pm)));
        let mut far = at(shape(1, 0.0, 0.0, 0), 960.0, 540.0, 1.0);
        far.kind = Kind::Image(ImageProps::new(id, vec2(1920.0, 1080.0)));
        p.scenes[0].layers = vec![far, at(shape(2, 60.0, 60.0, 0xFF0000), 960.0, 540.0, 0.0)];
        let line = |t: f64| {
            let pm = shot(&p, t);
            (0..480).filter(|x| pm.pixel(*x, 20).unwrap().red() < 90).map(|x| x as f32 * 4.0).sum::<f32>()
                / (0..480).filter(|x| pm.pixel(*x, 20).unwrap().red() < 90).count() as f32
        };
        let (a, b) = (line(0.0), line(4.0));
        let (c, d) = (seen(&p, 1, 0.0, 960.0, 540.0).0, seen(&p, 1, 4.0, 960.0, 540.0).0);
        assert!(a > b + 60.0 && c > d + 60.0, "{a} {b} {c} {d}");
        assert!((a - b) < (c - d) * 0.85, "{a} {b} {c} {d}");
    }

    #[test]
    fn the_chosen_layer_is_sharp_and_focus_goes_from_one_to_the_other() {
        let mut c = Camera { blur: 0.6, ..Camera::default() };
        c.focus = vec![Focus { t: 0.0, on: 1 }, Focus { t: 2.0, on: 2 }, Focus { t: 3.0, on: 99 }];
        let mut p = project(Some(c), vec![at(shape(1, 200.0, 200.0, 0), 500.0, 540.0, 1.5), at(shape(2, 200.0, 200.0, 0), 1400.0, 540.0, -0.4)]);
        let blur = |p: &Project, i: usize, t: f64| p.lens(&p.scenes[0], &p.scenes[0].layers[i], t).unwrap().blur;
        assert!(blur(&p, 0, 1.0) < 0.01 && blur(&p, 1, 1.0) > 8.0);
        assert!(blur(&p, 0, 2.3) > 1.0 && blur(&p, 1, 2.3) > 1.0);
        // Un calque supprimé ne compte plus : la mise au point reste sur le précédent.
        assert!(blur(&p, 0, 3.8) > 8.0 && blur(&p, 1, 3.8) < 0.01);
        // Sans choix, l'image elle-même est nette.
        p.scenes[0].camera.as_mut().unwrap().focus.clear();
        p.scenes[0].layers[0].away = 0.0;
        assert!(blur(&p, 0, 1.0) < 0.01 && blur(&p, 1, 1.0) > 8.0);
        // Et le flou se voit : le bord du carré devant n'est plus franc.
        let pm = shot(&p, 1.0);
        let edge = (0..480).filter(|x| (0x14..0xE0).contains(&pm.pixel(*x, 135).unwrap().blue()) && *x > 300).count();
        assert!(edge > 3 || edge == 0, "{edge}");
        assert!(px(&pm, 1400.0, 540.0)[2] < 0x20);
    }

    #[test]
    fn a_moving_camera_smears_only_layers_with_motion_blur() {
        let mut c = Camera::default();
        c.path.keys = [(0.0, 0.0), (0.5, 1.0)].map(|(t, x)| Key { t, v: Pose { x, ..Pose::default() }, ease: Ease::Linear }).to_vec();
        let mut p = project(Some(c), vec![at(shape(1, 200.0, 400.0, 0xFFFFFF), 1100.0, 540.0, 0.0)]);
        let soft = |p: &Project| {
            let pm = shot(p, 0.1);
            (0..480).filter(|x| (0x40..0xF0).contains(&pm.pixel(*x, 135).unwrap().red())).count()
        };
        assert!(soft(&p) <= 2);
        p.scenes[0].layers[0].motion_blur = true;
        assert!(soft(&p) > 8);
    }

    #[test]
    fn a_floor_is_extended_only_on_the_sides_it_touches() {
        // Le tiers du bas : le haut de la bande reste à sa place au repos, les côtés s'allongent.
        let c = Camera { make: Some(Make { force: 1.0, ..Make::new(Move::Slide) }), ..Camera::default() };
        let mut p = project(Some(c), vec![at(shape(1, 1920.0, 360.0, 0xFFFFFF), 960.0, 900.0, 0.0)]);
        p.scenes[0].background = Fill::solid(Color::BLACK);
        for t in [0.0, 2.0, 3.99] {
            let pm = shot(&p, t);
            for x in [2.0, 960.0, 1916.0] {
                assert_eq!(px(&pm, x, 1070.0), [255; 3], "{t} {x}");
                assert_eq!(px(&pm, x, 600.0), [0; 3], "{t} {x}");
            }
        }
    }

    #[test]
    fn a_plane_that_crosses_the_camera_is_cut_clean() {
        // Un sol couché sous l'œil passe derrière lui : le ciel reste vide.
        let mut l = at(shape(1, 1500.0, 9000.0, 0xFFFFFF), 960.0, 1000.0, 0.0);
        l.tilt_x = 88f32.into();
        l.fill = Fill::linear(Color::hex(0xFFFFFF), Color::hex(0xDDDDDD), 90.0);
        let p = project(Some(free(Pose { z: 0.1, ..Pose::default() })), vec![l]);
        let pm = shot(&p, 1.0);
        assert!(px(&pm, 960.0, 1060.0)[0] > 200);
        for x in [20.0, 960.0, 1900.0] {
            assert_eq!(px(&pm, x, 200.0), [0x10, 0x20, 0x30], "{x}");
        }
    }

    #[test]
    fn layers_are_drawn_from_the_farthest_to_the_nearest() {
        let mut s = project(Some(Camera::default()), vec![]).scenes.remove(0);
        s.layers = [(1, 0.0), (2, 2.0), (3, -0.5), (4, 0.0), (5, 0.0)].map(|(id, a)| at(shape(id, 10.0, 10.0, 0), 0.0, 0.0, a)).to_vec();
        s.layers[4].still = true;
        assert_eq!(s.order(0.0), [1, 0, 3, 2, 4]);
        // Un calque fixe garde sa place, même au milieu.
        s.layers.swap(4, 1);
        assert_eq!(s.order(0.0), [4, 1, 0, 3, 2]);
        s.camera = None;
        assert_eq!(s.order(0.0), [0, 1, 2, 3, 4]);
    }

    #[test]
    fn a_still_layer_does_not_move() {
        let mut p = project(Some(Move::Orbit.into()), vec![at(shape(1, 300.0, 80.0, 0xFFFFFF), 300.0, 900.0, 1.0)]);
        p.scenes[0].layers[0].still = true;
        let flat = project(None, vec![at(shape(1, 300.0, 80.0, 0xFFFFFF), 300.0, 900.0, 1.0)]);
        assert_eq!(shot(&p, 0.0).data(), shot(&flat, 0.0).data());
    }

    #[test]
    fn a_camera_in_the_middle_of_a_shot_leaves_and_comes_back_without_a_jump() {
        use crate::{Aspect, Kind, Rig, ShapeKind, ShapeProps};
        for (kind, _, _) in Move::ALL {
            for free in [false, true] {
                let mut p = Project::fresh(Aspect::Wide);
                let (w, h) = (p.width as f32, p.height as f32);
                p.scenes[0].layers.clear();
                let mut shot = Layer::new(1, "", Kind::Shape(ShapeProps::new(ShapeKind::Rect, w, h)), 0.0, 10.0);
                shot.pos = crate::vec2(w / 2.0, h / 2.0).into();
                shot.away = 0.6;
                let cam = Camera { blend: Some([false; 2]), ..Camera::from(kind) };
                let clip = Layer::new(2, "", Kind::Camera(Rig { camera: Some(cam), ..Rig::default() }), 3.0, 8.0);
                p.scenes[0].layers.extend([shot, clip]);
                p.join_cameras();
                if free && let Kind::Camera(r) = &mut p.scenes[0].layers[1].kind {
                    r.camera.as_mut().unwrap().free(5.0);
                }
                let at = |t: f64| seen(&p, 0, t, w * 0.9, h * 0.8);
                let same = (w * 0.9, h * 0.8);
                assert!(near(at(3.0), same, 1.0) && near(at(7.999), same, 1.0), "{kind:?} {free} {:?} {:?}", at(3.0), at(7.999));
                assert!((1..18).any(|i| !near(at(3.0 + i as f64 / 4.0), same, 8.0)), "{kind:?} ne bouge plus");
                // Jamais un saut en route, ni un bord qui se montre.
                for i in 0..150 {
                    let t = 2.9 + i as f64 / 28.0;
                    assert!(near(at(t), at(t + 1.0 / 60.0), 40.0), "{kind:?} {free} {t}");
                    let (a, b) = (seen(&p, 0, t, 0.0, 0.0), seen(&p, 0, t, w, h));
                    assert!(a.0 < 6.0 && a.1 < 6.0 && b.0 > w - 6.0 && b.1 > h - 6.0, "{kind:?} {free} {t} {a:?} {b:?}");
                }
            }
        }
    }

    #[test]
    fn freeing_a_move_does_not_change_the_picture() {
        for (kind, _, _) in Move::ALL {
            for quick in [false, true] {
                let c = Camera { make: Some(Make { quick, ..Make::new(kind) }), ..Camera::default() };
                let mut f = c.clone();
                f.free(4.0);
                assert!(f.make.is_none() && f.path.keys.len() >= 2);
                for i in 0..=40 {
                    let t = i as f64 / 10.0;
                    let (a, b) = (c.at(t, 4.0), f.at(t, 4.0));
                    let far = (a.x - b.x).abs().max((a.y - b.y).abs()).max((a.z - b.z).abs());
                    let turn = (a.pan - b.pan).abs().max((a.tilt - b.tilt).abs());
                    assert!(far < 1e-3 && turn < 1e-2, "{kind:?} {quick} {t} {far} {turn}");
                }
            }
        }
    }

    #[test]
    fn the_camera_is_saved_and_old_projects_have_none() {
        let mut c: Camera = Move::Orbit.into();
        (c.blur, c.shake) = (0.4, 0.2);
        c.focus = vec![Focus { t: 0.0, on: 1 }, Focus { t: 2.0, on: 2 }];
        let mut p = project(Some(c), vec![at(shape(1, 10.0, 10.0, 0), 0.0, 0.0, 1.5), shape(2, 10.0, 10.0, 0)]);
        p.scenes[0].layers[1].still = true;
        let back = Project::from_json(&p.to_json().unwrap()).unwrap();
        assert_eq!(p, back);
        let plain = project(None, vec![shape(1, 10.0, 10.0, 0)]).to_json().unwrap();
        assert!(!plain.contains("camera") && !plain.contains("away") && !plain.contains("still"));
    }

    #[test]
    fn a_spoiled_camera_is_made_sane() {
        let mut c = free(Pose { x: f32::NAN, z: 1e9, pan: 1e9, zoom: 0.0, ..Pose::default() });
        (c.blur, c.shake) = (f32::NAN, 7.0);
        c.path.keys = vec![Key { t: 2.0, v: Pose::default(), ease: Ease::Linear }, Key { t: 1.0, v: Pose::default(), ease: Ease::Linear }];
        c.sanitize();
        assert_eq!((c.path.v.x, c.path.v.z, c.path.v.pan, c.path.v.zoom, c.blur, c.shake), (0.0, 5.0, 80.0, 0.3, 0.0, 1.0));
        assert!(c.path.keys[0].t < c.path.keys[1].t);
    }

    #[test]
    fn a_copied_scene_focuses_on_its_own_layers() {
        let mut c: Camera = Move::Slide.into();
        c.focus = vec![Focus { t: 0.0, on: 2 }];
        let mut p = project(Some(c), vec![shape(1, 10.0, 10.0, 0), shape(2, 10.0, 10.0, 0)]);
        let s = p.clone_scene(0);
        assert_eq!(s.camera.as_ref().unwrap().focus[0].on, s.layers[1].id);
        assert_ne!(s.layers[1].id, 2);
        let mut q = Project::fresh(Aspect::Wide);
        q.next_id = 50;
        let ids = q.lay(p, 1.0, false);
        let c = q.layers().find_map(|l| l.filming()?.camera).unwrap();
        assert!(ids.contains(&c.focus[0].on) && q.layer(c.focus[0].on).unwrap().is_whole() == false);
    }

    #[test]
    fn a_longer_scene_takes_its_camera_along() {
        let mut c = Camera::default();
        c.path.keys = [0.0, 1.0, 4.0].map(|t| Key { t, v: Pose::default(), ease: Ease::Linear }).to_vec();
        c.focus = vec![Focus { t: 3.0, on: 1 }];
        let mut p = project(Some(c), vec![shape(1, 10.0, 10.0, 0)]);
        p.scenes[0].set_duration(7.0);
        let c = p.scenes[0].camera.as_ref().unwrap();
        assert_eq!(c.path.keys.iter().map(|k| k.t).collect::<Vec<_>>(), [0.0, 1.0, 7.0]);
        p.scenes[0].set_duration(2.0);
        assert!(p.scenes[0].camera.as_ref().unwrap().focus[0].t < 2.0);
    }
}
