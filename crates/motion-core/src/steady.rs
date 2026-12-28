//! Stabiliser une vidéo : la caméra qui tremble devient une caméra calme. On connaît son chemin d'une image à la
//! suivante ; on en choisit un plus doux, et chaque image est redressée de l'un à l'autre au moment où elle se dessine.

use crate::Within;
use crate::center::extent;
use crate::follow::moment;
use crate::model::*;
use crate::video::{Homo, Shot, Sim, Sweep, Video};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, Weak};

/// Pas de temps du chemin qu'on lisse, en secondes.
const STEP: f64 = 1.0 / 60.0;
/// Largeur du lissage, en secondes, à la plus grande force.
const SLOW: f64 = 2.0;
/// Ce qu'on essaie, en part de cette largeur, là où il faudrait trop agrandir.
const LADDER: [f64; 9] = [1.0, 0.72, 0.5, 0.35, 0.24, 0.16, 0.1, 0.05, 0.0];
/// Vitesse à laquelle le lissage peut changer, en secondes par seconde.
const EASE: f64 = 0.5;
/// Agrandissement permis à force nulle, ce que la force y ajoute, et celui d'un plan fixe.
const ROOM: f64 = 1.05;
const MORE: f64 = 0.3;
const STILL: f64 = 1.5;
/// Ce qu'on étudie avant et après le passage montré, en secondes.
const AROUND: f64 = 1.5;

/// Réglage d'une vidéo stabilisée.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Steady {
    /// De 0 à 1.
    #[serde(default = "half")]
    pub force: f32,
    /// Comme sur un trépied, si la caméra ne va nulle part.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub still: bool,
}

fn half() -> f32 {
    0.5
}

impl Default for Steady {
    fn default() -> Steady {
        Steady { force: half(), still: false }
    }
}

impl Steady {
    pub(crate) fn sanitize(&mut self) {
        self.force = if self.force.is_finite() { self.force.clamp(0.0, 1.0) } else { half() };
    }

    fn slow(&self) -> f64 {
        0.08 + (SLOW - 0.08) * (self.force as f64).powi(2)
    }

    fn room(&self) -> f64 {
        ROOM + MORE * self.force as f64
    }
}

/// Comment redresser chaque image d'un passage.
#[derive(Debug)]
pub struct Calm {
    first: u32,
    /// Du point montré vers le point de l'image d'origine, sans l'agrandissement.
    holds: Vec<Sim>,
    bow: f64,
    tall: f64,
    /// Agrandissement qui cache les bords, le même tout du long.
    pub zoom: f64,
    /// Faux si l'on voulait un plan fixe et que la caméra bouge trop.
    pub still: bool,
}

/// Taille (en logarithme), angle, et place d'une caméra.
type Pose = [f64; 4];

fn sim(p: &Pose) -> Sim {
    let k = p[0].exp();
    Sim { a: k * p[1].cos(), b: k * p[1].sin(), x: p[2], y: p[3] }
}

fn pose(s: &Sim) -> Pose {
    [(s.a * s.a + s.b * s.b).max(1e-12).ln() / 2.0, s.b.atan2(s.a), s.x, s.y]
}

fn blend(a: &Pose, b: &Pose, k: f64) -> Pose {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k)
}

/// Vrai si l'image montrée, agrandie de `zoom`, reste dans l'image d'origine.
fn fits(s: &Sim, bow: f64, tall: f64, zoom: f64) -> bool {
    let h = s.bent(bow);
    let (x, y) = (0.5 / zoom, 0.5 * tall / zoom);
    [(-x, -y), (x, -y), (-x, y), (x, y)].iter().all(|(x, y)| {
        let (u, v) = h.map(*x, *y);
        u.abs() <= 0.5 + 1e-9 && v.abs() <= 0.5 * tall + 1e-9
    })
}

/// Agrandissement qu'il faut pour cela.
fn need(s: &Sim, bow: f64, tall: f64) -> f64 {
    if fits(s, bow, tall, 1.0) {
        return 1.0;
    }
    let (mut low, mut high) = (1.0, 8.0);
    for _ in 0..24 {
        let m = (low + high) / 2.0;
        if fits(s, bow, tall, m) { high = m } else { low = m }
    }
    high
}

/// Moyenne glissante de demi-largeur `r`, qui peut être une fraction de pas.
fn slide(v: &[f64], r: f64) -> Vec<f64> {
    let mut sum = Vec::with_capacity(v.len() + 1);
    sum.push(0.0);
    v.iter().fold(0.0, |s, v| {
        sum.push(s + v);
        s + v
    });
    let last = v.len() as f64;
    // Somme de tout ce qui est à gauche de `x`. Au-delà des bouts, la dernière valeur continue.
    let up = |x: f64| {
        if x <= 0.0 {
            return x * v[0];
        }
        if x >= last {
            return sum[v.len()] + (x - last) * v[v.len() - 1];
        }
        let i = x as usize;
        sum[i] + (x - i as f64) * v[i]
    };
    (0..v.len()).map(|i| (up(i as f64 + 0.5 + r) - up(i as f64 + 0.5 - r)) / (2.0 * r)).collect()
}

/// Lisse par une courbe en cloche large de `s` pas. Avant le début et après la fin, le mouvement suit sa tendance.
fn calm(v: &[f64], s: f64) -> Vec<f64> {
    if s < 0.05 || v.len() < 3 {
        return v.to_vec();
    }
    let pad = (s * 3.0).ceil() as usize + 2;
    let near = ((s * 2.0).ceil() as usize).within(3, v.len());
    // Droite la plus proche des premières valeurs : la valeur au bout, et la pente vers l'intérieur.
    let line = |v: &mut dyn Iterator<Item = f64>| {
        let v: Vec<f64> = v.take(near).collect();
        let (n, mid) = (v.len() as f64, (v.len() - 1) as f64 / 2.0);
        let mean = v.iter().sum::<f64>() / n;
        let (up, down) = v.iter().enumerate().fold((0.0, 0.0), |t, (i, v)| (t.0 + (i as f64 - mid) * (v - mean), t.1 + (i as f64 - mid).powi(2)));
        let slope = up / down;
        (mean - slope * mid, slope)
    };
    let (a, b) = (line(&mut v.iter().copied()), line(&mut v.iter().rev().copied()));
    let mut all: Vec<f64> = (1..=pad).rev().map(|i| a.0 - a.1 * i as f64).collect();
    all.extend(v);
    all.extend((1..=pad).map(|i| b.0 - b.1 * i as f64));
    for _ in 0..3 {
        all = slide(&all, s);
    }
    all[pad..pad + v.len()].to_vec()
}

/// Empêche une suite de changer plus vite que `pace` par seconde, sans jamais l'augmenter.
fn soften(v: &mut [f64], times: &[f64], pace: f64) {
    for i in 1..v.len() {
        v[i] = v[i].min(v[i - 1] + (times[i] - times[i - 1]).max(0.0) * pace);
    }
    for i in (1..v.len()).rev() {
        v[i - 1] = v[i - 1].min(v[i] + (times[i] - times[i - 1]).max(0.0) * pace);
    }
}

/// Un passage sans coupure : le chemin de la caméra, et l'instant de chaque image.
struct Leg<'a> {
    /// De chaque image vers la première.
    path: Vec<Pose>,
    times: &'a [f64],
    bow: f64,
    tall: f64,
}

impl Leg<'_> {
    fn new<'a>(steps: &[Option<Sim>], times: &'a [f64], bow: f64, tall: f64) -> Leg<'a> {
        let mut at = Sim::SAME;
        let mut turn = 0.0;
        let path = steps.iter().enumerate().map(|(i, s)| {
            if let Some(s) = s.filter(|_| i > 0) {
                let back = s.back();
                at = at.after(&back);
                // L'angle s'accumule : une caméra peut faire plus d'un tour.
                turn += back.b.atan2(back.a);
            }
            let p = pose(&at);
            [p[0], turn, p[2], p[3]]
        });
        Leg { path: path.collect(), times, bow, tall }
    }

    /// Ce qui va de la caméra voulue à celle de l'image `i`.
    fn hold(&self, i: usize, want: &Pose) -> Sim {
        sim(&self.path[i]).back().after(&sim(want))
    }

    /// Le chemin adouci, image par image.
    fn soft(&self, slow: f64) -> Vec<Pose> {
        let (from, last) = (self.times[0], self.times[self.times.len() - 1]);
        let n = ((last - from) / STEP - 1e-6).ceil().max(1.0) as usize;
        let step = (last - from).max(1e-6) / n as f64;
        // Le même chemin, à intervalles réguliers.
        let mut j = 0;
        let even: Vec<Pose> = (0..=n).map(|k| {
            let t = from + k as f64 * step;
            while j + 2 < self.times.len() && self.times[j + 1] < t {
                j += 1;
            }
            let next = (j + 1).min(self.path.len() - 1);
            let gap = self.times[next] - self.times[j];
            blend(&self.path[j], &self.path[next], if gap > 1e-9 { ((t - self.times[j]) / gap).clamp(0.0, 1.0) } else { 0.0 })
        }).collect();
        let each: [Vec<f64>; 4] = std::array::from_fn(|i| calm(&even.iter().map(|p| p[i]).collect::<Vec<_>>(), slow / step));
        self.times.iter().map(|t| {
            let x = ((t - from) / step).within(0.0, n as f64);
            let (i, f) = ((x as usize).min(n - 1), x);
            let f = f - i as f64;
            std::array::from_fn(|c| each[c][i] + (each[c][i + 1] - each[c][i]) * f)
        }).collect()
    }

    /// Une caméra qui avance comme la vraie, sans trembler, et sans agrandir plus que `room`.
    fn glide(&self, slow: f64, room: f64) -> Vec<Sim> {
        let ways: Vec<Vec<Pose>> = LADDER.iter().map(|k| if *k > 0.0 { self.soft(slow * k) } else { self.path.clone() }).collect();
        let good = |i: usize| (0..LADDER.len() - 1).find(|l| fits(&self.hold(i, &ways[*l][i]), self.bow, self.tall, room)).unwrap_or(LADDER.len() - 1);
        let mut wide: Vec<f64> = (0..self.path.len()).map(|i| LADDER[good(i)] * slow).collect();
        soften(&mut wide, self.times, EASE);
        let want = |i: usize| {
            let k = wide[i] / slow;
            let l = LADDER.iter().position(|s| *s <= k).unwrap_or(LADDER.len() - 1);
            match l.checked_sub(1) {
                Some(up) => blend(&ways[l][i], &ways[up][i], (k - LADDER[l]) / (LADDER[up] - LADDER[l])),
                None => ways[l][i],
            }
        };
        (0..self.path.len()).map(|i| self.hold(i, &want(i))).collect()
    }

    /// Une caméra posée une fois pour toutes, si les images montrées le permettent.
    fn fixed(&self, shown: std::ops::Range<usize>) -> Option<Vec<Sim>> {
        let mid = sim(&self.path[(shown.start + shown.end) / 2]).back();
        let near: Vec<Sim> = self.path.iter().map(|p| mid.after(&sim(p))).collect();
        let mut low = [f64::MAX; 4];
        let mut high = [f64::MIN; 4];
        for p in near[shown.clone()].iter().map(pose) {
            (0..4).for_each(|i| (low[i], high[i]) = (low[i].min(p[i]), high[i].max(p[i])));
        }
        let want = sim(&blend(&low, &high, 0.5));
        let all: Vec<Sim> = near.iter().map(|s| s.back().after(&want)).collect();
        all[shown].iter().all(|s| fits(s, self.bow, self.tall, STILL)).then_some(all)
    }
}

impl Calm {
    /// `times` : instant de chaque image du passage étudié. `shown` : celles qui se montrent. `tall` : hauteur de l'image
    /// pour une largeur de 1.
    fn new(first: u32, sweep: &Sweep, times: &[f64], shown: std::ops::Range<usize>, tall: f64, s: &Steady) -> Calm {
        let (steps, bow) = (&sweep.steps, sweep.bow);
        let mut holds = Vec::with_capacity(steps.len());
        let mut still = true;
        let mut from = 0;
        while from < steps.len() {
            let to = (from + 1..steps.len()).find(|i| steps[*i].is_none()).unwrap_or(steps.len());
            let leg = Leg::new(&steps[from..to], &times[from..to], bow, tall);
            let own = shown.start.within(from, to) - from..shown.end.within(from, to) - from;
            let fixed = if s.still && !own.is_empty() { leg.fixed(own.clone()) } else { None };
            still &= fixed.is_some() || own.is_empty();
            let s = if s.still { Steady { force: 1.0, ..*s } } else { *s };
            holds.extend(match fixed {
                Some(f) => f,
                None if to - from < 3 => vec![Sim::SAME; to - from],
                None => leg.glide(s.slow(), s.room()),
            });
            from = to;
        }
        let most = if s.still { STILL } else { s.room() };
        let zoom = holds[shown].iter().map(|h| need(h, bow, tall)).fold(1.0, f64::max).min(most);
        // Une secousse que même un petit lissage n'aurait pas pu cacher : on s'approche de l'image telle qu'elle est.
        let mut part: Vec<f64> = holds.iter().map(|h| {
            if fits(h, bow, tall, zoom) {
                return 1.0;
            }
            let p = pose(h);
            let (mut low, mut high) = (0.0, 1.0);
            for _ in 0..16 {
                let m = (low + high) / 2.0;
                if fits(&sim(&p.map(|v| v * m)), bow, tall, zoom) { low = m } else { high = m }
            }
            low
        }).collect();
        soften(&mut part, times, 2.0);
        for (h, k) in holds.iter_mut().zip(&part).filter(|h| *h.1 < 1.0) {
            *h = sim(&pose(h).map(|v| v * k));
        }
        Calm { first, holds, bow, tall, zoom, still: s.still && still }
    }

    fn own(&self, n: usize) -> Sim {
        self.holds[n.saturating_sub(self.first as usize).min(self.holds.len() - 1)]
    }

    fn bent(&self, s: &Sim) -> Homo {
        let k = 1.0 / self.zoom;
        s.bent(self.bow).after(&Homo([k, 0.0, 0.0, 0.0, k, 0.0, 0.0, 0.0, 1.0]))
    }

    /// Où prendre, dans l'image de rang `n`, chaque point montré.
    pub fn at(&self, n: usize) -> Homo {
        self.bent(&self.own(n))
    }

    /// Où se montre un point de l'image de rang `n`, les deux de 0 à 1.
    pub(crate) fn shown(&self, n: usize, at: (f32, f32)) -> (f32, f32) {
        shown(&self.at(n), at, self.tall)
    }

    /// La même chose que `at` entre deux images qui se fondent.
    fn between(&self, a: usize, b: usize, k: f64) -> Homo {
        self.bent(&sim(&blend(&pose(&self.own(a)), &pose(&self.own(b)), k)))
    }
}

/// Un passage de vidéo à stabiliser : de telle à telle image, et ce qu'il faut en étudier.
#[derive(Clone, Copy, PartialEq)]
struct Span {
    shown: (u32, u32),
    wide: (u32, u32),
}

fn span(p: &Project, l: &Layer, take: &Take, v: &Video) -> Span {
    let (mut from, mut to) = take.passage(extent(p, l), v.duration);
    // Une vidéo coupée en morceaux qui se suivent garde le même chemin et le même agrandissement : rien ne saute à la
    // coupure.
    let own_of = |l: &Layer| own(p, l).map(|(s, _, _, id)| (*s, id));
    let mine = own_of(l);
    let mut rest: Vec<(f64, f64)> = p.layers().filter(|o| o.id != l.id && own_of(o) == mine)
        .filter_map(|o| Some(o.take()?.passage(extent(p, o), v.duration))).collect();
    let near = 1.5 / v.rate();
    while let Some(k) = rest.iter().position(|(a, b)| *a <= to + near && *b >= from - near) {
        let (a, b) = rest.swap_remove(k);
        (from, to) = (from.min(a), to.max(b));
    }
    // Un ralenti, ou le flou de mouvement, peut aussi montrer l'image d'après.
    let ranks = |a: f64, b: f64| (v.rank(a.max(0.0)), v.rank((b + 1.1 / v.rate()).min(v.duration)));
    Span { shown: ranks(from, to), wide: ranks(from - AROUND, to + AROUND) }
}

/// Vidéo stabilisée d'un calque.
fn own<'a>(p: &'a Project, l: &'a Layer) -> Option<(&'a Steady, &'a Take, &'a Arc<Video>, u64)> {
    let Kind::Image(i) = &l.kind else { return None };
    let v = p.videos.get(&i.asset).filter(|v| !v.is_lost())?;
    Some((i.steady.as_ref()?, i.video.as_ref()?, v, i.asset))
}

type Known = (Weak<Video>, Steady, Span, Arc<Calm>);

static KNOWN: Mutex<Vec<Known>> = Mutex::new(Vec::new());

/// Comment redresser la vidéo d'un calque. Rien s'il n'est pas stabilisé, ou tant que l'étude n'est pas finie.
pub fn plan(p: &Project, l: &Layer) -> Option<Arc<Calm>> {
    let (s, take, v, _) = own(p, l)?;
    let span = span(p, l, take, v);
    let known = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(k) = known().iter().find(|k| k.0.as_ptr() == Arc::as_ptr(v) && (k.1, k.2) == (*s, span)) {
        return Some(k.3.clone());
    }
    let sweep = v.sweep(span.wide)?;
    let times: Vec<f64> = (span.wide.0..=span.wide.1).map(|n| v.moment(n)).collect();
    let shown = (span.shown.0 - span.wide.0) as usize..(span.shown.1 - span.wide.0) as usize + 1;
    let calm = Arc::new(Calm::new(span.wide.0, &sweep, &times, shown, v.height as f64 / v.width as f64, s));
    let mut all = known();
    all.retain(|k| k.0.strong_count() > 0);
    if all.len() >= 64 {
        all.remove(0);
    }
    all.push((Arc::downgrade(v), *s, span, calm.clone()));
    Some(calm)
}

/// Où prendre, dans l'image d'origine d'un calque, chaque point qu'il montre `t` secondes après son début.
pub(crate) fn hold(p: &Project, l: &Layer, t: f64) -> Option<Homo> {
    let c = plan(p, l)?;
    let (_, _, v, _) = own(p, l)?;
    let shot: Shot = moment(p, l, t);
    Some(match v.pair(shot)? {
        (a, None) => c.at(a),
        (a, Some((b, k))) => c.between(a, b, k as f64),
    })
}

/// Point de l'image d'origine montré en `at`, les deux de 0 à 1.
pub(crate) fn source(h: &Homo, at: (f32, f32), tall: f64) -> (f32, f32) {
    let (x, y) = h.map(at.0 as f64 - 0.5, (at.1 as f64 - 0.5) * tall);
    ((x + 0.5) as f32, (y / tall + 0.5) as f32)
}

/// L'inverse : où se montre un point de l'image d'origine.
fn shown(h: &Homo, at: (f32, f32), tall: f64) -> (f32, f32) {
    source(&h.back(), at, tall)
}

impl Project {
    /// Passages de chaque vidéo où il faut étudier la caméra pour montrer ces instants.
    pub fn shaken(&self, times: impl Iterator<Item = f64>) -> BTreeMap<u64, Vec<(u32, u32)>> {
        let mut out: BTreeMap<u64, Vec<(u32, u32)>> = self.videos.keys().map(|id| (*id, Vec::new())).collect();
        if !self.layers().any(|l| own(self, l).is_some()) {
            return out;
        }
        let mut seen: BTreeSet<u64> = BTreeSet::new();
        for t in times {
            let Some((k, lt)) = self.locate(t) else { break };
            for (s, lt) in self.shown_at(k, lt) {
                for l in s.layers.iter().filter(|l| l.active_at(lt)) {
                    if let Some((_, take, v, id)) = own(self, l)
                        && seen.insert(l.id)
                    {
                        out.entry(id).or_default().push(span(self, l, take, v).wide);
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TALL: f64 = 0.5625;

    /// Une caméra qui part vers la droite de `pace` par image, et tremble d'autant de `shake`.
    fn film(count: usize, pace: f64, shake: f64) -> Sweep {
        let at = |k: usize| {
            let k = k as f64;
            let p = [shake * (0.9 * k).sin() * 0.3, shake * (1.7 * k + 1.0).sin(), pace * k + shake * (1.3 * k).sin(), shake * (2.1 * k + 2.0).cos()];
            sim(&p)
        };
        let step = |k: usize| if k == 0 { Sim::SAME } else { at(k).after(&at(k - 1).back()) };
        Sweep { steps: (0..count).map(|k| Some(step(k))).collect(), bow: 1.3 }
    }

    fn times(count: usize) -> Vec<f64> {
        (0..count).map(|k| k as f64 / 30.0).collect()
    }

    fn calmed(s: &Sweep, set: &Steady) -> Calm {
        let n = s.steps.len();
        Calm::new(0, s, &times(n), 0..n, TALL, set)
    }

    /// Ce que montre chaque image d'un point fixe du décor : d'une image à l'autre, à quel point cela change de vitesse.
    fn jolt(s: &Sweep, c: &Calm) -> f64 {
        let mut to = Sim::SAME;
        let seen: Vec<(f64, f64)> = s.steps.iter().enumerate().map(|(k, step)| {
            to = step.unwrap().after(&to);
            let q = c.own(k).back().after(&to).map(0.1, 0.05);
            (q.0, q.1)
        }).collect();
        seen.windows(3).map(|w| (w[0].0 + w[2].0 - 2.0 * w[1].0).hypot(w[0].1 + w[2].1 - 2.0 * w[1].1)).fold(0.0, f64::max)
    }

    fn inside(c: &Calm) -> bool {
        c.holds.iter().all(|h| fits(h, c.bow, TALL, c.zoom + 1e-6))
    }

    #[test]
    fn a_shaky_walk_goes_straight() {
        let s = film(150, 0.002, 0.004);
        for force in [0.3, 0.5, 1.0] {
            let c = calmed(&s, &Steady { force, still: false });
            assert!(jolt(&s, &c) < 0.0008, "{force} {}", jolt(&s, &c));
            assert!(inside(&c) && c.zoom > 1.005 && c.zoom < 1.05, "{force} {}", c.zoom);
        }
        // À force nulle, il reste un peu de vie, et moins d'agrandissement.
        let c = calmed(&s, &Steady { force: 0.0, still: false });
        assert!(c.zoom < 1.04 && inside(&c));
    }

    #[test]
    fn a_wild_camera_never_shows_an_edge_nor_grows_beyond_the_limit() {
        // Des coups brusques, dans tous les sens.
        let mut r = 12345u64;
        let mut roll = || {
            r = r.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (r >> 40) as f64 / (1u64 << 24) as f64 - 0.5
        };
        let steps = (0..200).map(|k| (k != 90).then(|| sim(&[roll() * 0.08, roll() * 0.2, roll() * 0.3, roll() * 0.3]))).collect();
        let s = Sweep { steps, bow: 1.8 };
        for set in [Steady { force: 0.0, still: false }, Steady::default(), Steady { force: 1.0, still: false }, Steady { still: true, ..Steady::default() }] {
            let c = calmed(&s, &set);
            assert!(inside(&c) && c.zoom <= STILL && !c.still, "{set:?} {}", c.zoom);
            assert!(set.still || c.zoom <= set.room() + 1e-9);
        }
    }

    #[test]
    fn a_quiet_film_is_left_alone() {
        let c = calmed(&Sweep { steps: vec![Some(Sim::SAME); 40], bow: 1.4 }, &Steady { force: 1.0, still: false });
        assert!(c.zoom == 1.0 && c.at(12).far(&Homo::SAME, TALL) < 1e-9);
        // Une caméra qui avance sans trembler non plus.
        let c = calmed(&film(90, 0.004, 0.0), &Steady { force: 1.0, still: false });
        assert!(c.zoom < 1.002, "{}", c.zoom);
    }

    #[test]
    fn a_fixed_shot_only_when_the_camera_stays_around() {
        let set = Steady { still: true, ..Steady::default() };
        let s = film(120, 0.0005, 0.004);
        let c = calmed(&s, &set);
        assert!(c.still && inside(&c) && c.zoom < 1.25, "{}", c.zoom);
        assert!(jolt(&s, &c) < 1e-9);
        // Elle s'en va : on l'adoucit seulement.
        let s = film(120, 0.02, 0.004);
        let c = calmed(&s, &set);
        assert!(!c.still && inside(&c) && jolt(&s, &c) < 0.002, "{}", jolt(&s, &c));
    }

    #[test]
    fn a_cut_starts_afresh() {
        let mut s = film(120, 0.003, 0.004);
        s.steps[60] = None;
        let c = calmed(&s, &Steady::default());
        let alone = Sweep { steps: s.steps[60..].to_vec(), bow: s.bow };
        let own = calmed(&alone, &Steady::default());
        for k in [60, 70, 119] {
            assert!((c.own(k).x - own.own(k - 60).x).abs() < 1e-6, "{k}");
        }
        assert!(inside(&c));
    }

    #[test]
    fn very_short_films_hold() {
        for n in 1..6 {
            for still in [false, true] {
                let c = calmed(&film(n, 0.01, 0.01), &Steady { force: 1.0, still });
                assert!(c.holds.len() == n && inside(&c));
            }
        }
    }

    #[test]
    fn a_strange_setting_is_put_right() {
        let mut s = Steady { force: f32::NAN, still: true };
        s.sanitize();
        assert_eq!(s, Steady { force: 0.5, still: true });
        assert_eq!(serde_json::from_str::<Steady>("{}").unwrap(), Steady::default());
        assert_eq!(serde_json::to_string(&Steady::default()).unwrap(), r#"{"force":0.5}"#);
    }
}
