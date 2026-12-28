//! Vitesse variable d'une vidéo : des mouvements tout prêts, et la courbe qui en découle.
//!
//! Un mouvement est attaché aux instants du fichier, pas à la barre du calque : rogner ou couper ne déplace
//! donc aucune image.

use crate::Within;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RampKind {
    /// Rapide, très lent sur l'action, puis rapide.
    Action,
    SlowStart,
    SlowEnd,
    /// Alternance de rapide et de lent.
    Pulses,
}

impl RampKind {
    pub const ALL: [(RampKind, &'static str); 4] = [
        (RampKind::Action, "Ralenti sur l'action"),
        (RampKind::SlowStart, "Départ lent"),
        (RampKind::SlowEnd, "Arrivée lente"),
        (RampKind::Pulses, "À-coups"),
    ];

    pub fn label(self) -> &'static str {
        Self::ALL.iter().find(|k| k.0 == self).unwrap().1
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ramp {
    pub kind: RampKind,
    /// Instant du fichier où l'action se passe : milieu du ralenti, ou changement de vitesse.
    pub at: f64,
    /// 0 : léger freinage ; 1 : arrêt presque complet.
    pub force: f64,
    /// Étendue du mouvement dans le fichier ; pour les à-coups, durée de chacun. En secondes.
    pub size: f64,
}

impl Ramp {
    /// Mouvement adapté au passage `from..to`. `seen` : image affichée, si elle est de cette vidéo.
    pub fn new(kind: RampKind, from: f64, to: f64, seen: Option<f64>) -> Ramp {
        let long = (to - from).max(0.05);
        let size = (long / 3.0).clamp(0.05, 1.0);
        let (at, size) = match kind {
            RampKind::Action => {
                let edge = long * 0.1;
                let seen = seen.filter(|u| (from + edge..=to - edge).contains(u));
                (seen.unwrap_or((from + to) / 2.0), size)
            }
            RampKind::SlowStart => (from + 0.9 * size, size),
            RampKind::SlowEnd => (to - 0.9 * size, size),
            RampKind::Pulses => {
                let each = long / (long / 1.2).round().max(2.0);
                (from + each * 0.6, each)
            }
        };
        Ramp { kind, at, force: 0.5, size }
    }

    /// Vitesses extrêmes, par rapport à celle du clip.
    pub fn limits(&self) -> (f64, f64) {
        let mix = |a: f64, b: f64| a * (b / a).powf(self.force);
        (mix(0.7, 0.1), mix(1.3, 3.0))
    }

    /// Le ralenti à montrer dans le passage `from..to` : les à-coups en ont plusieurs.
    pub fn shown_at(&self, from: f64, to: f64) -> f64 {
        let first = self.at + ((from - self.at) / self.size).ceil() * self.size;
        let near = self.kind != RampKind::Pulses || (from..=to).contains(&self.at) || first > to;
        if near { self.at } else { first }
    }

    pub(crate) fn sanitize(&mut self) {
        let ok = |v: f64, or: f64, lo: f64, hi: f64| if v.is_finite() { v.within(lo, hi) } else { or };
        self.at = ok(self.at, 0.0, -36_000.0, 36_000.0);
        self.force = ok(self.force, 0.5, 0.0, 1.0);
        self.size = ok(self.size, 1.0, 0.05, 10.0);
    }
}

/// Vitesse d'une vidéo, constante ou en mouvement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pace {
    pub speed: f64,
    pub ramp: Option<Ramp>,
}

impl From<f64> for Pace {
    fn from(speed: f64) -> Pace {
        Pace { speed, ramp: None }
    }
}

impl Pace {
    pub fn is_plain(&self) -> bool {
        self.speed == 1.0 && self.ramp.is_none()
    }

    pub fn course(&self) -> Course {
        let Some(r) = self.ramp else { return Course::through(&[(0.0, self.speed)], None) };
        let (lo, hi) = r.limits();
        let calm = 0.8 * lo * r.size;
        let [lo, hi] = [lo, hi].map(|v| (v * self.speed).clamp(0.05, 20.0));
        let (at, size) = (r.at, r.size);
        match r.kind {
            RampKind::Action => {
                let far = calm + 0.5 * size;
                Course::through(&[(at - far, hi), (at - calm, lo), (at + calm, lo), (at + far, hi)], None)
            }
            RampKind::SlowStart => Course::through(&[(at - 0.35 * size, lo), (at + 0.35 * size, hi)], None),
            RampKind::SlowEnd => Course::through(&[(at - 0.35 * size, hi), (at + 0.35 * size, lo)], None),
            RampKind::Pulses => {
                let k = [(-0.5, hi), (-0.22, hi), (-0.04, lo), (0.04, lo), (0.22, hi), (0.5, hi)];
                Course::through(&k.map(|(x, v)| (at + x * size, v)), Some(size))
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Knot {
    /// Instant du fichier.
    u: f64,
    /// Secondes d'écran par seconde de fichier.
    slow: f64,
    /// Instant d'écran, à une constante près.
    x: f64,
}

/// Correspondance entre le temps du fichier et celui de l'écran. Entre deux nœuds, la lenteur varie en ligne
/// droite : le calcul est exact dans les deux sens.
pub struct Course {
    knots: Vec<Knot>,
    period: Option<f64>,
}

/// Morceaux d'une transition entre deux vitesses.
const STEPS: usize = 16;

impl Course {
    /// Passe par ces vitesses, avec des transitions douces.
    fn through(points: &[(f64, f64)], period: Option<f64>) -> Course {
        let mut knots = vec![Knot { u: points[0].0, slow: 1.0 / points[0].1, x: 0.0 }];
        for w in points.windows(2) {
            let ((u0, v0), (u1, v1)) = (w[0], w[1]);
            let n = if v0 == v1 { 1 } else { STEPS };
            for i in 1..=n {
                let p = i as f64 / n as f64;
                let (u, slow) = (u0 + (u1 - u0) * p, 1.0 / (v0 * (v1 / v0).powf(p * p * (3.0 - 2.0 * p))));
                let k = *knots.last().unwrap();
                knots.push(Knot { u, slow, x: k.x + (u - k.u) * (k.slow + slow) / 2.0 });
            }
        }
        Course { knots, period }
    }

    /// Ramène un instant dans la première période : son reste, puis les décalages dans le fichier et à l'écran.
    fn fold(&self, v: f64, of: impl Fn(&Knot) -> f64) -> (f64, f64, f64) {
        let (first, last) = (&self.knots[0], &self.knots[self.knots.len() - 1]);
        match self.period {
            None => (v, 0.0, 0.0),
            Some(_) => {
                let n = ((v - of(first)) / (of(last) - of(first))).floor();
                (v - n * (of(last) - of(first)), n * (last.u - first.u), n * (last.x - first.x))
            }
        }
    }

    /// Nœud d'où partir et le suivant, s'il y en a un.
    fn around(&self, v: f64, of: impl Fn(&Knot) -> f64) -> (Knot, Option<Knot>) {
        let i = self.knots.partition_point(|k| of(k) <= v);
        if i == 0 { (self.knots[0], None) } else { (self.knots[i - 1], self.knots.get(i).copied()) }
    }

    /// Lenteur à l'instant `u`, à l'intérieur d'une période.
    fn slowness(&self, u: f64) -> f64 {
        match self.around(u, |k| k.u) {
            (a, Some(b)) if b.u > a.u => a.slow + (b.slow - a.slow) * (u - a.u) / (b.u - a.u),
            (a, _) => a.slow,
        }
    }

    /// Instant d'écran où passe l'instant `u` du fichier. Seules les différences ont un sens.
    pub fn screen(&self, u: f64) -> f64 {
        let (u, _, dx) = self.fold(u, |k| k.u);
        let a = self.around(u, |k| k.u).0;
        dx + a.x + (u - a.u) * (a.slow + self.slowness(u)) / 2.0
    }

    /// Instant du fichier montré à l'instant d'écran `x`.
    pub fn file(&self, x: f64) -> f64 {
        let (x, du, _) = self.fold(x, |k| k.x);
        let (a, b) = self.around(x, |k| k.x);
        let bend = b.filter(|b| b.u > a.u).map_or(0.0, |b| (b.slow - a.slow) / (b.u - a.u));
        let dx = x - a.x;
        du + a.u + 2.0 * dx / (a.slow + (a.slow * a.slow + 2.0 * bend * dx).max(0.0).sqrt())
    }

    /// Vitesse au moment où passe l'instant `u` du fichier.
    pub fn speed(&self, u: f64) -> f64 {
        1.0 / self.slowness(self.fold(u, |k| k.u).0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> impl Iterator<Item = (Pace, f64, f64)> {
        let spans = [(0.0, 0.3), (0.5, 2.0), (3.0, 9.0), (0.0, 60.0)];
        spans.into_iter().flat_map(|(a, b)| {
            RampKind::ALL.into_iter().flat_map(move |(kind, _)| {
                [0.0, 0.5, 1.0].into_iter().flat_map(move |force| {
                    [0.1, 1.0, 4.0].map(|speed| (Pace { speed, ramp: Some(Ramp { force, ..Ramp::new(kind, a, b, None) }) }, a, b))
                })
            })
        })
    }

    #[test]
    fn file_and_screen_times_answer_each_other() {
        for (p, a, b) in all().chain([(Pace::from(0.5), 0.0, 4.0)]) {
            let c = p.course();
            let (mut last, mut speed) = (f64::MIN, None);
            for i in -200..=1200 {
                let u = a + (b - a) * i as f64 / 1000.0;
                let x = c.screen(u);
                assert!((c.file(x) - u).abs() < 1e-7, "{p:?} : {u} devient {}", c.file(x));
                assert!(x > last, "{p:?} recule à {u}");
                last = x;
                // La vitesse annoncée est celle qu'on mesure, et elle ne saute jamais.
                let v = c.speed(u);
                let d = 1e-6;
                let seen = 2.0 * d / (c.screen(u + d) - c.screen(u - d));
                assert!((seen / v - 1.0).abs() < 1e-3, "{p:?} à {u} : {v} annoncé, {seen} mesuré");
                let most = 0.01 + 30.0 * (b - a) / 1000.0 / p.ramp.map_or(1.0, |r| r.size);
                assert!(speed.is_none_or(|s: f64| (v / s).ln().abs() < most), "{p:?} saute à {u}");
                speed = Some(v);
            }
        }
    }

    #[test]
    fn each_movement_is_slow_where_its_name_says() {
        let of = |kind| {
            let r = Ramp::new(kind, 2.0, 8.0, None);
            let c = Pace { speed: 1.0, ramp: Some(r) }.course();
            (r, [2.0, 5.0, 8.0].map(|u| c.speed(u)), c)
        };
        let (r, v, _) = of(RampKind::Action);
        assert!(r.at == 5.0 && v[0] > 1.8 && v[1] < 0.3 && v[2] > 1.8, "{v:?}");
        let (_, v, _) = of(RampKind::SlowStart);
        assert!(v[0] < 0.3 && v[1] > 1.8 && v[2] > 1.8, "{v:?}");
        let (_, v, _) = of(RampKind::SlowEnd);
        assert!(v[0] > 1.8 && v[1] > 1.8 && v[2] < 0.3, "{v:?}");
        let (r, v, c) = of(RampKind::Pulses);
        assert!(v[0] > 1.5 && v[2] > 1.5, "{v:?}");
        let slow = (0..600).map(|i| c.speed(2.0 + i as f64 * 0.01) < 0.5).collect::<Vec<_>>();
        assert_eq!(slow.windows(2).filter(|w| !w[0] && w[1]).count(), 5);
        assert!(c.speed(r.at) < 0.3);
        // Dans un autre morceau, le repère se pose sur un ralenti de ce morceau.
        let at = r.shown_at(5.0, 7.0);
        assert!((5.0..=7.0).contains(&at) && c.speed(at) < 0.3 && r.shown_at(2.0, 8.0) == r.at);
        // L'image affichée devient l'action, sauf tout au bord.
        assert_eq!(Ramp::new(RampKind::Action, 2.0, 8.0, Some(3.5)).at, 3.5);
        assert_eq!(Ramp::new(RampKind::Action, 2.0, 8.0, Some(2.1)).at, 5.0);
        // Un ralenti qui se regarde : entre une et quatre secondes de plus, pas une minute.
        for (kind, _) in RampKind::ALL {
            let (_, _, c) = of(kind);
            let long = c.screen(8.0) - c.screen(2.0);
            assert!((3.5..8.0).contains(&long), "{kind:?} : {long}");
        }
    }
}
