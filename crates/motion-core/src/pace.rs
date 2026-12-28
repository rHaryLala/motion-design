//! Son ralenti ou accéléré sans changer la hauteur des voix.
//!
//! Le son est recollé en grains de 40 ms à demi superposés. Chaque grain est pris autour de l'instant voulu,
//! là où l'onde prolonge le mieux le grain précédent (méthode WSOLA). Seule la place des grains est calculée
//! d'avance : le résultat se lit ensuite à partir de n'importe où.

use crate::Within;
use crate::audio::{Audio, RATE};
use crate::ramp::Pace;
use std::sync::Arc;

/// Écart entre deux grains à l'arrivée.
const HOP: usize = RATE as usize / 50;
/// Distance maximale entre un grain et l'instant voulu : un peu plus d'une demi-période à 50 Hz.
const SEEK: i64 = RATE as i64 * 12 / 1000;
/// Réduction de la première recherche, grossière.
const COARSE: usize = 8;

pub struct Paced {
    audio: Arc<Audio>,
    pace: Pace,
    /// Milieu de chaque grain dans le son d'origine.
    spots: Vec<u32>,
    len: u64,
}

impl Paced {
    pub fn new(audio: Arc<Audio>, pace: Pace) -> Paced {
        let pcm = &audio.pcm;
        let (course, rate) = (pace.course(), RATE as f64);
        let start = course.screen(0.0);
        let len = ((course.screen(pcm.len() as f64 / rate) - start) * rate).round() as u64;
        // Les deux voix ensemble : les grains de gauche et de droite doivent rester au même endroit.
        let mono: Vec<f32> = pcm.iter().map(|s| s[0] as f32 + s[1] as f32).collect();
        let small: Vec<f32> = mono.chunks(COARSE).map(|c| c.iter().sum::<f32>() / COARSE as f32).collect();
        let mut spots = vec![0u32];
        for k in 1..=len as usize / HOP + 1 {
            let want = (course.file(start + (k * HOP) as f64 / rate) * rate).round() as i64;
            // Le grain précédent s'efface pendant que celui-ci monte : ces deux morceaux doivent se ressembler.
            let old = *spots.last().unwrap() as usize;
            let (lo, hi) = ((want - SEEK).max(HOP as i64), (want + SEEK).min(mono.len() as i64 - HOP as i64));
            let spot = if lo >= hi || old + HOP > mono.len() {
                want.within(0, mono.len() as i64)
            } else {
                let n = COARSE as i64;
                let model = &small[old / COARSE..(old + HOP) / COARSE];
                // Décalage perdu par la réduction, à rendre à la fin.
                let lost = (old % COARSE) as i64;
                let rough = best((lo - lost).div_euclid(n)..=(hi - lost).div_euclid(n), want / n, |c| {
                    let from = usize::try_from(c - (HOP / COARSE) as i64).ok()?;
                    Some((model, small.get(from..from + model.len())?))
                });
                let near = rough.map_or(want, |c| c * n + lost);
                best((near - n).max(lo)..=(near + n).min(hi), want, |c| {
                    let from = usize::try_from(c).ok()?.checked_sub(HOP)?;
                    Some((&mono[old..old + HOP], mono.get(from..from + HOP)?))
                })
                .unwrap_or(want)
            };
            spots.push(spot as u32);
        }
        Paced { audio, pace, spots, len }
    }

    pub fn pace(&self) -> Pace {
        self.pace
    }

    /// Vrai si c'est bien ce son-là, et pas le même avec d'autres améliorations.
    pub(crate) fn is_of(&self, a: &Arc<Audio>) -> bool {
        Arc::ptr_eq(&self.audio, a)
    }

    /// Nombre d'échantillons à l'arrivée.
    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn at(&self, y: u64) -> [f32; 2] {
        let (k, r) = (y as usize / HOP, y as usize % HOP);
        let (Some(a), Some(b)) = (self.spots.get(k), self.spots.get(k + 1)) else { return [0.0; 2] };
        let get = |i: usize| self.audio.pcm.get(i).map_or([0.0; 2], |s| [s[0] as f32, s[1] as f32]);
        let (a, b) = (get(*a as usize + r), (*b as usize + r).checked_sub(HOP).map_or([0.0; 2], get));
        let x = r as f32 / HOP as f32;
        let g = x * x * (3.0 - 2.0 * x);
        [a[0] + (b[0] - a[0]) * g, a[1] + (b[1] - a[1]) * g]
    }
}

/// Place dont le morceau ressemble le plus au modèle ; à égalité, la plus proche de `want`.
fn best<'a>(
    places: std::ops::RangeInclusive<i64>,
    want: i64,
    pair: impl Fn(i64) -> Option<(&'a [f32], &'a [f32])>,
) -> Option<i64> {
    let mut top: Option<(f32, i64)> = None;
    let reach = (places.end() - places.start()).max(1) as f32;
    for c in places {
        let Some((a, b)) = pair(c) else { continue };
        let (dot, power) = products(a, b);
        let far = (c - want).unsigned_abs() as f32 / reach;
        let score = dot / (power + 1.0).sqrt() * (1.0 - 0.05 * far) - far * 1e-3;
        if top.is_none_or(|t| score > t.0) {
            top = Some((score, c));
        }
    }
    top.map(|t| t.1)
}

/// Ressemblance de deux morceaux, et puissance du second. Par paquets, pour que le processeur aille vite.
fn products(a: &[f32], b: &[f32]) -> (f32, f32) {
    let (mut dot, mut power) = ([0.0f32; 16], [0.0f32; 16]);
    for (a, b) in a.chunks_exact(16).zip(b.chunks_exact(16)) {
        for i in 0..16 {
            dot[i] += a[i] * b[i];
            power[i] += b[i] * b[i];
        }
    }
    (dot.iter().sum(), power.iter().sum())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ramp::{Ramp, RampKind};

    fn sound(seconds: f64, f: impl Fn(f64) -> f64) -> Arc<Audio> {
        let n = (seconds * RATE as f64) as usize;
        let v = |i: usize| (f(i as f64 / RATE as f64) * 32767.0) as i16;
        Arc::new(Audio::made((0..n).map(|i| [v(i), v(i) / 2]).collect()))
    }

    fn all(p: &Paced) -> Vec<[f32; 2]> {
        (0..p.len()).map(|y| p.at(y)).collect()
    }

    /// Fréquence et niveau d'une note, loin des bords.
    fn note(s: &[[f32; 2]]) -> (f64, f64) {
        let s = &s[s.len() / 10..s.len() * 9 / 10];
        let ups: Vec<usize> = (1..s.len()).filter(|i| s[i - 1][0] < 0.0 && s[*i][0] >= 0.0).collect();
        let hz = (ups.len() - 1) as f64 * RATE as f64 / (ups[ups.len() - 1] - ups[0]) as f64;
        let level = (s.iter().map(|v| (v[0] as f64).powi(2)).sum::<f64>() / s.len() as f64).sqrt();
        (hz, level / 32767.0)
    }

    #[test]
    fn a_note_keeps_its_pitch_and_level_at_any_speed() {
        let tau = std::f64::consts::TAU;
        for hz in [70.0, 220.0, 1000.0, 3300.0] {
            let a = sound(4.0, |t| (t * hz * tau).sin() * 0.5);
            for speed in [0.1, 0.25, 0.5, 0.8, 1.5, 2.0, 4.0] {
                let out = all(&Paced::new(a.clone(), speed.into()));
                assert!((out.len() as f64 * speed / RATE as f64 - 4.0).abs() < 1e-3, "{speed}");
                let (h, l) = note(&out);
                assert!((h / hz - 1.0).abs() < 0.01, "{hz} Hz à {speed}× : {h}");
                assert!((l / 0.35355 - 1.0).abs() < 0.1, "{hz} Hz à {speed}× : niveau {l}");
                // Aucun trou ni claquement : la pente ne dépasse pas celle de la note.
                let step = out.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max) as f64;
                let most = 0.5 * 32767.0 * tau * hz / RATE as f64;
                assert!(step < most * 1.25 + 40.0, "{hz} Hz à {speed}× : saut de {step} au lieu de {most}");
                // La droite suit la gauche.
                assert!(out.iter().all(|v| (v[1] - v[0] / 2.0).abs() < 2.0));
            }
        }
    }

    #[test]
    fn what_is_heard_stays_with_what_is_seen() {
        // Un top toutes les secondes, sur un léger souffle.
        let hiss = |t: f64| ((t * 12_345.678).sin() * 43_758.545_3).fract() * 0.01;
        let a = sound(6.0, |t| if t.fract() < 0.03 && t >= 1.0 { (t * 5000.0).sin() * 0.8 } else { hiss(t) });
        for speed in [0.25, 0.5, 2.0] {
            let out = all(&Paced::new(a.clone(), speed.into()));
            for k in 1..6 {
                let at = k as f64 / speed;
                let near = ((at - 0.2) * RATE as f64) as usize..((at + 0.2) * RATE as f64) as usize;
                let first = near.clone().find(|i| out[*i][0].abs() > 9000.0).unwrap_or_else(|| panic!("{k} à {speed}×"));
                let late = first as f64 / RATE as f64 - at;
                // Un son étiré l'est aussi en son début : on compte en temps de vidéo, moins d'une image.
                assert!(late.abs() < 0.03f64.max(0.02 / speed), "top {k} à {speed}× : {late:.3} s d'écart");
            }
        }
    }

    #[test]
    fn a_changing_speed_keeps_the_pitch_and_the_moments() {
        let tau = std::f64::consts::TAU;
        let bell = |t: f64| if t.fract() < 0.03 && t >= 1.0 { (t * 5000.0).sin() * 0.8 } else { 0.0 };
        let bells = sound(6.0, bell);
        for (kind, name) in RampKind::ALL {
            for (speed, force) in [(1.0, 0.5), (1.0, 1.0), (0.5, 0.5), (2.0, 0.0)] {
                let pace = Pace { speed, ramp: Some(Ramp { force, ..Ramp::new(kind, 0.0, 6.0, None) }) };
                let c = pace.course();
                for hz in [110.0, 440.0, 2000.0] {
                    let out = all(&Paced::new(sound(6.0, |t| (t * hz * tau).sin() * 0.5), pace));
                    assert!((out.len() as f64 / RATE as f64 - (c.screen(6.0) - c.screen(0.0))).abs() < 1e-3);
                    let (h, l) = note(&out);
                    assert!((h / hz - 1.0).abs() < 0.01, "{name}, {hz} Hz : {h}");
                    assert!((l / 0.35355 - 1.0).abs() < 0.1, "{name}, {hz} Hz : niveau {l}");
                    let step = out.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max) as f64;
                    let most = 0.5 * 32767.0 * tau * hz / RATE as f64;
                    assert!(step < most * 1.25 + 40.0, "{name}, {hz} Hz : saut de {step} au lieu de {most}");
                }
                let out = all(&Paced::new(bells.clone(), pace));
                for k in 1..6 {
                    let at = c.screen(k as f64) - c.screen(0.0);
                    let near = ((at - 0.15) * RATE as f64) as usize..((at + 0.15) * RATE as f64) as usize;
                    let first = near.clone().find(|i| out[*i][0].abs() > 9000.0).unwrap_or_else(|| panic!("{name} : top {k}"));
                    let late = first as f64 / RATE as f64 - at;
                    assert!(late.abs() < 0.03f64.max(0.02 / c.speed(k as f64)), "{name} : top {k}, {late:.3} s d'écart");
                }
            }
        }
    }

    #[test]
    fn short_or_empty_sounds_do_no_harm() {
        for n in [0, 1, 7, 100, 959, 960, 961, 2000, 5000] {
            for speed in [0.1, 0.7, 3.0, 10.0] {
                let p = Paced::new(Arc::new(Audio::made(vec![[1000; 2]; n])), speed.into());
                let out = all(&p);
                assert!(out.iter().flatten().all(|v| (0.0..=1000.5).contains(v)), "{n} à {speed}×");
                assert_eq!(p.at(p.len() + 100_000), [0.0; 2]);
            }
        }
    }
}
