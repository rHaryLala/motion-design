//! Valeurs animées : une valeur fixe, ou une suite d'images clés.

use serde::{Deserialize, Serialize};

/// Deux images clés plus proches que cela sont considérées comme la même.
pub const KEY_EPS: f64 = 1e-3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Ease {
    Linear,
    #[default]
    Smooth,
    In,
    Out,
    Snappy,
    OutExpo,
    Back,
    Bounce,
    Elastic,
    Hold,
    Settle,
    /// Départ doux, long freinage : le mouvement des belles publicités.
    Glide,
}

impl Ease {
    pub const ALL: [Ease; 12] = [
        Ease::Glide,
        Ease::Smooth,
        Ease::Linear,
        Ease::In,
        Ease::Out,
        Ease::Snappy,
        Ease::OutExpo,
        Ease::Settle,
        Ease::Back,
        Ease::Bounce,
        Ease::Elastic,
        Ease::Hold,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Ease::Linear => "Constante",
            Ease::Smooth => "Douce",
            Ease::In => "Démarrage lent",
            Ease::Out => "Arrivée lente",
            Ease::Snappy => "Nerveuse",
            Ease::OutExpo => "Freinage fort",
            Ease::Back => "Dépassement",
            Ease::Bounce => "Rebond",
            Ease::Elastic => "Élastique",
            Ease::Hold => "Saut (sans transition)",
            Ease::Settle => "Rapide puis lente",
            Ease::Glide => "Fluide",
        }
    }

    /// Transforme une progression linéaire 0..1. Vaut toujours 0 en 0 et 1 en 1.
    pub fn apply(self, p: f32) -> f32 {
        let p = p.clamp(0.0, 1.0);
        if p <= 0.0 {
            return 0.0;
        }
        if p >= 1.0 {
            return 1.0;
        }
        match self {
            Ease::Linear => p,
            Ease::Smooth => {
                if p < 0.5 {
                    4.0 * p * p * p
                } else {
                    1.0 - (-2.0 * p + 2.0).powi(3) / 2.0
                }
            }
            Ease::In => p * p * p,
            Ease::Out => 1.0 - (1.0 - p).powi(3),
            Ease::Snappy => {
                if p < 0.5 {
                    2f32.powf(20.0 * p - 10.0) / 2.0
                } else {
                    (2.0 - 2f32.powf(-20.0 * p + 10.0)) / 2.0
                }
            }
            Ease::OutExpo => 1.0 - 2f32.powf(-10.0 * p),
            Ease::Back => {
                let (c1, c3) = (1.70158, 2.70158);
                1.0 + c3 * (p - 1.0).powi(3) + c1 * (p - 1.0).powi(2)
            }
            Ease::Bounce => {
                let (n, d) = (7.5625, 2.75);
                if p < 1.0 / d {
                    n * p * p
                } else if p < 2.0 / d {
                    let p = p - 1.5 / d;
                    n * p * p + 0.75
                } else if p < 2.5 / d {
                    let p = p - 2.25 / d;
                    n * p * p + 0.9375
                } else {
                    let p = p - 2.625 / d;
                    n * p * p + 0.984375
                }
            }
            Ease::Elastic => {
                let c = std::f32::consts::TAU / 3.0;
                2f32.powf(-10.0 * p) * ((p * 10.0 - 0.75) * c).sin() + 1.0
            }
            Ease::Hold => 0.0,
            // Presque arrivée tout de suite, elle finit en glissant doucement.
            Ease::Glide => bezier(0.34, 0.0, 0.12, 1.0, p),
            Ease::Settle => 0.8 * (1.0 - (-8.0 * p).exp()) / (1.0 - (-8f32).exp()) + 0.2 * p,
        }
    }
}

/// Courbe de Bézier de (0, 0) à (1, 1), comme dans l'éditeur de vitesse d'After Effects.
fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, p: f32) -> f32 {
    let at = |a: f32, b: f32, u: f32| ((1.0 - 3.0 * b + 3.0 * a) * u + (3.0 * b - 6.0 * a)) * u * u + 3.0 * a * u;
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..22 {
        let u = (lo + hi) / 2.0;
        if at(x1, x2, u) < p { lo = u } else { hi = u }
    }
    at(y1, y2, (lo + hi) / 2.0)
}

pub trait Lerp: Clone + PartialEq {
    fn lerp(&self, other: &Self, p: f32) -> Self;
}

impl Lerp for f32 {
    fn lerp(&self, o: &f32, p: f32) -> f32 {
        self + (o - self) * p
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Key<T> {
    /// Secondes depuis le début du calque.
    pub t: f64,
    pub v: T,
    /// Accélération vers l'image clé suivante.
    #[serde(default)]
    pub ease: Ease,
}

/// Une propriété qui peut être fixe (`keys` vide) ou animée.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Anim<T> {
    pub v: T,
    #[serde(default = "Vec::new", skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<Key<T>>,
}

impl<T> From<T> for Anim<T> {
    fn from(v: T) -> Self {
        Anim { v, keys: Vec::new() }
    }
}

impl<T: Lerp> Anim<T> {
    pub fn animated(&self) -> bool {
        !self.keys.is_empty()
    }

    pub fn at(&self, t: f64) -> T {
        let Some(first) = self.keys.first() else {
            return self.v.clone();
        };
        if t <= first.t {
            return first.v.clone();
        }
        for w in self.keys.windows(2) {
            let (a, b) = (&w[0], &w[1]);
            if t < b.t {
                let p = ((t - a.t) / (b.t - a.t).max(1e-9)) as f32;
                return a.v.lerp(&b.v, a.ease.apply(p));
            }
        }
        self.keys.last().unwrap().v.clone()
    }

    pub fn key_index(&self, t: f64) -> Option<usize> {
        self.keys.iter().position(|k| (k.t - t).abs() < KEY_EPS)
    }

    /// Pose ou remplace une image clé, en gardant l'ordre chronologique.
    pub fn put_key(&mut self, t: f64, v: T) {
        if let Some(i) = self.key_index(t) {
            self.keys[i].v = v;
        } else {
            let i = self.keys.partition_point(|k| k.t < t);
            // Une clé insérée entre deux autres reprend l'accélération du segment coupé.
            let ease = if i > 0 { self.keys[i - 1].ease } else { Ease::default() };
            self.keys.insert(i, Key { t, v, ease });
        }
    }

    /// Modification depuis l'interface : change la valeur fixe, ou pose une image clé
    /// si la propriété est déjà animée ou si l'enregistrement est actif.
    pub fn set(&mut self, t: f64, v: T, record: bool) {
        if self.animated() || record {
            if !self.animated() && t > KEY_EPS {
                // Première modification enregistrée : on garde l'état de départ.
                self.keys.push(Key { t: 0.0, v: self.v.clone(), ease: Ease::default() });
            }
            self.put_key(t, v);
        } else {
            self.v = v;
        }
    }

    /// Ajoute une image clé à cet instant, ou retire celle qui s'y trouve.
    pub fn toggle_key(&mut self, t: f64) {
        let now = self.at(t);
        if let Some(i) = self.key_index(t) {
            self.remove_key(i);
        } else {
            self.put_key(t, now);
        }
    }

    pub fn remove_key(&mut self, i: usize) {
        let k = self.keys.remove(i);
        if self.keys.is_empty() {
            self.v = k.v;
        }
    }

    pub fn shift_keys(&mut self, dt: f64) {
        for k in &mut self.keys {
            k.t += dt;
        }
    }

    /// Change l'instant de chaque image clé. De celles qui tombent au même endroit, il reste la dernière.
    pub(crate) fn time_keys(&mut self, f: &dyn Fn(f64) -> f64) {
        let old: Vec<f64> = self.keys.iter().map(|k| k.t).collect();
        self.keys.iter_mut().for_each(|k| k.t = f(k.t));
        for i in (1..old.len()).rev() {
            if old[i] > old[i - 1] && self.keys[i].t - self.keys[i - 1].t < 1e-6 {
                self.keys.remove(i - 1);
            }
        }
    }

    pub fn map(&mut self, mut f: impl FnMut(&mut T)) {
        f(&mut self.v);
        for k in &mut self.keys {
            f(&mut k.v);
        }
    }
}

/// Un volume s'écrit comme un simple nombre tant qu'il n'a pas d'image clé, comme dans les anciens projets.
pub(crate) mod level {
    use super::Anim;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Any {
        Flat(f32),
        Keyed(Anim<f32>),
    }

    pub fn serialize<S: Serializer>(a: &Anim<f32>, s: S) -> Result<S::Ok, S::Error> {
        if a.animated() { a.serialize(s) } else { a.v.serialize(s) }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Anim<f32>, D::Error> {
        Ok(match Any::deserialize(d)? {
            Any::Flat(v) => v.into(),
            Any::Keyed(a) => a,
        })
    }
}

impl Anim<f32> {
    /// Plus grande valeur atteinte.
    pub fn most(&self) -> f32 {
        if self.keys.is_empty() { self.v } else { self.keys.iter().map(|k| k.v).fold(f32::MIN, f32::max) }
    }

    /// Un volume que rien ne peut faire hurler ni s'inverser.
    pub(crate) fn sane_level(&mut self) {
        self.map(|v| *v = if v.is_finite() { v.clamp(0.0, 4.0) } else { 1.0 });
        self.keys.retain(|k| k.t.is_finite() && k.t.abs() < 1e6);
        self.keys.sort_by(|a, b| a.t.total_cmp(&b.t));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easing_starts_at_zero_and_ends_at_one() {
        for e in Ease::ALL {
            assert_eq!(e.apply(0.0), 0.0, "{e:?}");
            assert_eq!(e.apply(1.0), 1.0, "{e:?}");
            // Pas de saut juste avant l'arrivée, sauf pour « Hold » dont c'est le rôle.
            if e != Ease::Hold {
                assert!((e.apply(0.999) - 1.0).abs() < 0.02, "{e:?}");
            }
        }
    }

    #[test]
    fn interpolates_between_keys_and_holds_outside() {
        let mut a: Anim<f32> = 0.0.into();
        a.put_key(1.0, 10.0);
        a.put_key(3.0, 20.0);
        a.keys[0].ease = Ease::Linear;
        assert_eq!(a.at(0.0), 10.0);
        assert_eq!(a.at(2.0), 15.0);
        assert_eq!(a.at(9.0), 20.0);
    }

    #[test]
    fn keys_stay_sorted_whatever_the_insertion_order() {
        let mut a: Anim<f32> = 0.0.into();
        for t in [3.0, 1.0, 2.0] {
            a.put_key(t, t as f32);
        }
        assert_eq!(a.keys.iter().map(|k| k.t).collect::<Vec<_>>(), [1.0, 2.0, 3.0]);
    }

    #[test]
    fn recording_a_change_keeps_the_starting_value() {
        let mut a: Anim<f32> = 5.0.into();
        a.set(2.0, 9.0, true);
        assert_eq!(a.at(0.0), 5.0);
        assert_eq!(a.at(2.0), 9.0);
    }

    #[test]
    fn without_recording_a_change_is_global() {
        let mut a: Anim<f32> = 5.0.into();
        a.set(2.0, 9.0, false);
        assert!(!a.animated());
        assert_eq!(a.at(0.0), 9.0);
    }

    #[test]
    fn removing_the_last_key_keeps_its_value() {
        let mut a: Anim<f32> = 5.0.into();
        a.toggle_key(1.0);
        a.set(1.0, 7.0, false);
        a.toggle_key(1.0);
        assert!(!a.animated());
        assert_eq!(a.at(0.0), 7.0);
    }
}
