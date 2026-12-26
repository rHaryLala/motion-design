//! Écoute d'une musique : son tempo et la place de ses temps.
//!
//! On mesure à chaque instant combien le son vient de grossir (les attaques), puis on cherche
//! la grille régulière sur laquelle ces attaques tombent le mieux.

use crate::audio::RATE;
use serde::{Deserialize, Serialize};

/// Analyse à 24 kHz : au-delà, il n'y a rien d'utile au rythme.
const HALF: usize = 2;
pub(crate) const WINDOW: usize = 512;
/// 5 ms.
const HOP: usize = 120;
/// Mesures d'attaque par seconde.
const FPS: f64 = (RATE as usize / HALF / HOP) as f64;
const BANDS: usize = 20;
/// Tempos cherchés, en temps par minute.
const SLOWEST: f64 = 55.0;
const FASTEST: f64 = 210.0;
/// Finesse d'un temps replié sur lui-même.
const BINS: usize = 64;

/// Grille régulière : un temps à `first`, puis un tous les `period()`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Beat {
    /// Temps par minute.
    pub bpm: f64,
    /// Un des temps, en secondes depuis le début du fichier.
    pub first: f64,
}

impl Beat {
    pub fn period(&self) -> f64 {
        60.0 / self.bpm
    }

    /// Tempo tapé à la main : il faut au moins quatre coups. `first` est alors au milieu des coups.
    pub fn tapped(at: &[f64]) -> Option<Beat> {
        if at.len() < 4 {
            return None;
        }
        let mut gaps: Vec<f64> = at.windows(2).map(|w| w[1] - w[0]).collect();
        gaps.sort_by(f64::total_cmp);
        let gap = gaps[gaps.len() / 2];
        if !(0.15..=2.5).contains(&gap) {
            return None;
        }
        // Droite qui passe au mieux par les coups ; un coup manqué compte quand même.
        let mut k = 0.0;
        let pts: Vec<(f64, f64)> = at
            .iter()
            .enumerate()
            .map(|(i, t)| {
                k += if i > 0 { ((t - at[i - 1]) / gap).round().max(1.0) } else { 0.0 };
                (k, *t)
            })
            .collect();
        let n = pts.len() as f64;
        let (mk, mt) = (pts.iter().map(|p| p.0).sum::<f64>() / n, pts.iter().map(|p| p.1).sum::<f64>() / n);
        let period = pts.iter().map(|p| (p.0 - mk) * (p.1 - mt)).sum::<f64>() / pts.iter().map(|p| (p.0 - mk).powi(2)).sum::<f64>();
        Some(Beat { bpm: 60.0 / period, first: mt + (mk.round() - mk) * period })
    }

    /// Ramène le premier temps au début du fichier.
    fn tidy(self) -> Beat {
        Beat { first: self.first.rem_euclid(self.period()), ..self }
    }
}

/// Ce que l'écoute d'un fichier a donné.
#[derive(Default)]
pub struct Rhythm {
    /// Force des attaques, `FPS` fois par seconde.
    attacks: Vec<f32>,
    /// Absent quand rien ne bat assez nettement.
    pub beat: Option<Beat>,
}

impl Rhythm {
    pub fn listen(pcm: &[[i16; 2]]) -> Rhythm {
        let attacks = attacks(pcm);
        let mut r = Rhythm { attacks, ..Default::default() };
        r.find();
        r
    }

    /// Ajuste une grille approximative, tapée à la main autour de `b.first`, sur les attaques voisines.
    pub fn near(&self, b: Beat) -> Beat {
        let fit = |most: usize| self.fit(b.period() * FPS, 0.05, Some(b.first * FPS), most).filter(|f| f.contrast > 1.3);
        let Some(here) = fit((20.0 * FPS) as usize) else { return b.tidy() };
        // Quand le tempo change en route, ce qu'on entend là où on a tapé l'emporte.
        let same = |f: &Fit| {
            let at = |x: &Fit| b.first * FPS / x.period - x.phase;
            turn(at(f) - at(&here)).abs() < 0.1 && (f.period / here.period - 1.0).abs() < 0.01
        };
        fit(usize::MAX).filter(same).unwrap_or(here).beat()
    }

    /// Un temps sur deux, en gardant les plus marqués.
    pub fn halve(&self, b: Beat) -> Beat {
        let p = b.period();
        let force = |first: f64| -> f32 {
            let n = self.attacks.len() as f64 / FPS;
            let mut t = first.rem_euclid(p * 2.0);
            let mut sum = 0.0;
            while t < n {
                let i = (t * FPS).round() as usize;
                sum += self.attacks[i.saturating_sub(3).min(self.attacks.len())..(i + 4).min(self.attacks.len())]
                    .iter()
                    .fold(0.0, |a: f32, v| a.max(*v));
                t += p * 2.0;
            }
            sum
        };
        let first = if force(b.first + p) > force(b.first) { b.first + p } else { b.first };
        Beat { bpm: b.bpm / 2.0, first }.tidy()
    }

    fn find(&mut self) {
        // En dessous de quelques secondes, n'importe quoi a l'air régulier.
        if self.attacks.len() < (4.0 * FPS) as usize {
            return;
        }
        let (lo, hi) = ((60.0 / FASTEST * FPS) as usize, (60.0 / SLOWEST * FPS) as usize + 1);
        let echo = echoes(&self.attacks, hi * 4 + 2);
        let at = |x: f64| {
            let (i, f) = (x as usize, x.fract() as f32);
            echo.get(i).zip(echo.get(i + 1)).map_or(0.0, |(a, b)| a + (b - a) * f)
        };
        // Un vrai temps revient aussi deux, trois et quatre fois plus tard.
        let score = |p: f64| -> f64 {
            let comb = at(p) + 0.8 * at(p * 2.0) + 0.4 * at(p * 3.0) + 0.6 * at(p * 4.0);
            comb as f64 * taste(p)
        };
        let s: Vec<f64> = (lo..=hi).map(|p| score(p as f64)).collect();
        let mut tops: Vec<usize> = (1..s.len() - 1).filter(|i| s[*i] > s[i - 1] && s[*i] >= s[i + 1] && s[*i] > 0.0).collect();
        tops.sort_by(|a, b| s[*b].total_cmp(&s[*a]));
        let mut best: Option<(f64, Fit)> = None;
        for i in tops.into_iter().take(5) {
            let Some(f) = self.fit((lo + i) as f64, 0.02, None, usize::MAX) else { continue };
            // Un tempo que toute la musique confirme passe devant un autre qui ne tient que par moments.
            let v = s[i] * (f.agree as f64).sqrt();
            if f.sure() && best.as_ref().is_none_or(|b| v > b.0) {
                best = Some((v, f));
            }
        }
        self.beat = best.map(|b| b.1.beat());
    }

    /// Meilleure grille autour de la période `p` (en mesures), à `slack` près.
    /// `near` : un instant où tombe à peu près un temps ; on ne cherche alors que dans les environs.
    /// `most` : longueur écoutée, au plus.
    fn fit(&self, p: f64, slack: f64, near: Option<f64>, most: usize) -> Option<Fit> {
        let n = self.attacks.len();
        // On commence par le passage le plus rythmé, puis on élargit en affinant.
        let mut len = ((20.0 * FPS) as usize).min(n);
        let step = len / 4;
        let sum = |a: usize| self.attacks[a..a + len].iter().sum::<f32>();
        let mut from = match near {
            Some(t) => (t as usize).saturating_sub(len / 2).min(n - len),
            None => (0..=(n - len) / step.max(1)).map(|i| i * step).max_by(|a, b| sum(*a).total_cmp(&sum(*b)))?,
        };
        let (mut p, mut range, mut near) = (p, p * slack, near);
        loop {
            let part = &self.attacks[from..from + len];
            // Le dernier temps du passage bouge au plus d'une mesure d'un essai à l'autre.
            let step = (p / len as f64).min(range.max(1e-9) / 2.0);
            let tries = (range / step).ceil() as i32;
            let mut best: Option<(f32, f64, f64)> = None;
            for k in -tries..=tries {
                let q = p + k as f64 * step;
                let bins = fold(part, from, q);
                let mean = bins.iter().sum::<f32>() / BINS as f32;
                if mean <= 0.0 {
                    return None;
                }
                let far = |i: usize| near.is_some_and(|t| turn(i as f64 / BINS as f64 - t / q).abs() > 0.2);
                let Some(i) = (0..BINS).filter(|i| !far(*i)).max_by(|a, b| bins[*a].total_cmp(&bins[*b])) else { continue };
                let c = bins[i] / mean;
                if best.is_none_or(|b| c > b.0) {
                    let (l, m, r) = (bins[(i + BINS - 1) % BINS], bins[i], bins[(i + 1) % BINS]);
                    let d = l - 2.0 * m + r;
                    let top = if d < 0.0 { ((l - r) / (2.0 * d)).clamp(-0.5, 0.5) } else { 0.0 };
                    best = Some((c, q, (i as f64 + top as f64) / BINS as f64));
                }
            }
            let (contrast, q, x) = best?;
            p = q;
            if len == n.min(most) {
                let force = contrast * part.iter().sum::<f32>() / len as f32;
                return Some(Fit { period: p, phase: x, contrast, agree: self.agree(p, x), force, count: len as f64 / p });
            }
            near = None;
            range = step * 2.0;
            let wider = (len * 4).min(n).min(most);
            from = from.saturating_sub((wider - len) / 2).min(n - wider);
            len = wider;
        }
    }

    /// Part de la musique où les attaques, écoutées par petits passages, confirment la grille.
    fn agree(&self, p: f64, phase: f64) -> f32 {
        let len = ((p * 8.0) as usize).min(self.attacks.len()).max(1);
        let (mut yes, mut all) = (0.0, 0.0);
        for (k, part) in self.attacks.chunks_exact(len).enumerate() {
            let bins = fold(part, k * len, p);
            let force = bins.iter().sum::<f32>();
            let i = (0..BINS).max_by(|a, b| bins[*a].total_cmp(&bins[*b])).unwrap();
            all += force;
            if turn(i as f64 / BINS as f64 - phase).abs() < 0.08 {
                yes += force;
            }
        }
        if all > 0.0 { yes / all } else { 0.0 }
    }
}

struct Fit {
    /// En mesures d'attaque.
    period: f64,
    /// Place du temps dans la période, de 0 à 1.
    phase: f64,
    /// Force des attaques sur les temps, comparée à la moyenne.
    contrast: f32,
    /// Part de la musique qui confirme la grille.
    agree: f32,
    /// Force moyenne d'une attaque sur un temps.
    force: f32,
    /// Nombre de temps écoutés.
    count: f64,
}

impl Fit {
    fn beat(&self) -> Beat {
        Beat { bpm: 60.0 * FPS / self.period, first: self.phase * self.period / FPS }.tidy()
    }

    fn sure(&self) -> bool {
        let clear = (self.contrast - 1.0) * self.agree;
        // Sur peu de temps, une voix ou de la pluie tombent parfois en rythme par hasard.
        clear > 0.35 && clear as f64 * self.count.sqrt() > 8.0 && self.force > 1.1
    }
}

/// Écart entre deux phases, de -0,5 à 0,5.
fn turn(x: f64) -> f64 {
    x - x.round()
}

/// Entre deux lectures possibles d'un même rythme, on préfère celle qu'on taperait du pied.
fn taste(p: f64) -> f64 {
    let octaves = (60.0 * FPS / p / 120.0).log2();
    (-0.5 * (octaves / 0.7).powi(2)).exp()
}

/// Ressemblance des attaques avec elles-mêmes, `lag` mesures plus tard.
fn echoes(a: &[f32], lags: usize) -> Vec<f32> {
    let mean = a.iter().sum::<f32>() / a.len().max(1) as f32;
    let a: Vec<f32> = a.iter().map(|v| v - mean).collect();
    let zero = a.iter().map(|v| v * v).sum::<f32>().max(1e-9);
    let one = |lag: usize| if lag < a.len() { a[lag..].iter().zip(&a).map(|(x, y)| x * y).sum::<f32>() / zero } else { 0.0 };
    share(lags, one)
}

/// Superpose tous les temps les uns sur les autres : les attaques régulières forment un pic.
fn fold(a: &[f32], from: usize, p: f64) -> [f32; BINS] {
    let mut raw = [0f32; BINS + 1];
    let step = BINS as f64 / p;
    let mut x = (from as f64 / p).fract() * BINS as f64;
    for v in a {
        let i = x as usize;
        let f = (x - i as f64) as f32;
        raw[i] += v * (1.0 - f);
        raw[i + 1] += v * f;
        x += step;
        if x >= BINS as f64 {
            x -= BINS as f64;
        }
    }
    raw[0] += raw[BINS];
    std::array::from_fn(|i| {
        let at = |d: usize| raw[(i + BINS + d - 2) % BINS];
        (at(0) + 2.0 * at(1) + 3.0 * at(2) + 2.0 * at(3) + at(4)) / 9.0
    })
}

/// Répartit `n` calculs indépendants sur les cœurs du processeur.
fn share<T: Send + Default + Clone>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let cores = std::thread::available_parallelism().map_or(1, |c| c.get());
    let mut out = vec![T::default(); n];
    let size = n.div_ceil(cores).max(1);
    std::thread::scope(|sc| {
        for (k, part) in out.chunks_mut(size).enumerate() {
            let f = &f;
            sc.spawn(move || part.iter_mut().enumerate().for_each(|(i, d)| *d = f(k * size + i)));
        }
    });
    out
}

/// Force des attaques au fil du fichier.
fn attacks(pcm: &[[i16; 2]]) -> Vec<f32> {
    let n = pcm.len() / HALF / HOP;
    if n < 4 {
        return Vec::new();
    }
    let edges: Vec<usize> = {
        // Bandes de plus en plus larges, comme l'oreille.
        let (a, b) = (1.0f64, WINDOW as f64 / 2.0);
        let mut e: Vec<usize> = (0..=BANDS).map(|i| (a * (b / a).powf(i as f64 / BANDS as f64)).round() as usize).collect();
        for i in 1..e.len() {
            e[i] = e[i].max(e[i - 1] + 1);
        }
        e
    };
    let hann: Vec<f32> = (0..WINDOW)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * (i as f32 + 0.5) / WINDOW as f32).cos())
        .collect();
    let wheel: Vec<(f32, f32)> =
        (0..WINDOW / 2).map(|i| (std::f32::consts::TAU * i as f32 / WINDOW as f32).sin_cos()).map(|(s, c)| (c, -s)).collect();
    let sample = |i: isize| -> f32 {
        let i = i * HALF as isize;
        if i < 0 || i as usize + 1 >= pcm.len() {
            return 0.0;
        }
        let i = i as usize;
        pcm[i..i + HALF].iter().flatten().map(|v| *v as f32).sum::<f32>() / (HALF * 2) as f32 / 32768.0
    };
    let bands: Vec<[f32; BANDS]> = share(n, |k| {
        let from = (k * HOP) as isize - WINDOW as isize / 2;
        let mut z: [(f32, f32); WINDOW] = std::array::from_fn(|i| (sample(from + i as isize) * hann[i], 0.0));
        fft(&mut z, &wheel);
        std::array::from_fn(|b| {
            let e: f32 = z[edges[b]..edges[b + 1].min(WINDOW / 2 + 1)].iter().map(|c| c.0 * c.0 + c.1 * c.1).sum();
            e.sqrt()
        })
    });
    // Le niveau de chaque musique sert d'échelle : une musique douce compte autant qu'une forte.
    let mean = bands.iter().flatten().sum::<f32>() / (n * BANDS) as f32;
    if mean <= 1e-6 {
        return Vec::new();
    }
    let level = |k: usize, b: usize| (1.0 + 10.0 * bands[k][b] / mean).ln();
    let raw: Vec<f32> = share(n, |k| {
        if k < 2 || k + 1 >= n {
            return 0.0;
        }
        (0..BANDS)
            // Les graves portent le temps, les aigus le remplissage.
            .map(|b| (level(k + 1, b) - level(k - 2, b)).max(0.0) * if b < BANDS / 3 { 2.0 } else { 1.0 })
            .sum()
    });
    // On retire le fond pour ne garder que ce qui dépasse.
    let r = (0.1 * FPS) as usize;
    share(n, |k| {
        let w = &raw[k.saturating_sub(r)..(k + r + 1).min(n)];
        (raw[k] - w.iter().sum::<f32>() / w.len() as f32).max(0.0)
    })
}

/// Transformée de Fourier rapide, sur place.
pub(crate) fn fft(z: &mut [(f32, f32); WINDOW], wheel: &[(f32, f32)]) {
    let bits = WINDOW.trailing_zeros();
    for i in 0..WINDOW {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if i < j {
            z.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= WINDOW {
        let step = WINDOW / len;
        for block in z.chunks_exact_mut(len) {
            let (lo, hi) = block.split_at_mut(len / 2);
            for (i, (a, b)) in lo.iter_mut().zip(hi).enumerate() {
                let (c, s) = wheel[i * step];
                let v = (b.0 * c - b.1 * s, b.0 * s + b.1 * c);
                *b = (a.0 - v.0, a.1 - v.1);
                *a = (a.0 + v.0, a.1 + v.1);
            }
        }
        len *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hasard reproductible, entre -1 et 1.
    struct Dice(u32);
    impl Dice {
        fn roll(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            self.0 as f64 / u32::MAX as f64 * 2.0 - 1.0
        }
    }

    struct Band(Vec<f64>, Dice);
    impl Band {
        fn new(secs: f64) -> Band {
            Band(vec![0.0; (secs * RATE as f64) as usize], Dice(0x2545_F491))
        }
        fn hit(&mut self, t: f64, len: f64, f: impl Fn(f64, f64) -> f64) {
            let a = (t * RATE as f64).round() as usize;
            for i in 0..(len * RATE as f64) as usize {
                let r = self.1.roll();
                if let Some(v) = self.0.get_mut(a + i) {
                    *v += f(i as f64 / RATE as f64, r);
                }
            }
        }
        fn kick(&mut self, t: f64) {
            self.hit(t, 0.2, |x, _| (x * 60.0 * std::f64::consts::TAU).sin() * (-x * 18.0).exp() * 0.7);
        }
        fn snare(&mut self, t: f64) {
            self.hit(t, 0.12, |x, r| r * (-x * 35.0).exp() * 0.4);
        }
        fn hat(&mut self, t: f64, v: f64) {
            self.hit(t, 0.04, |x, r| r * (-x * 120.0).exp() * v);
        }
        /// Accord tenu : il occupe le spectre sans donner de rythme.
        fn pad(&mut self) {
            for (i, v) in self.0.iter_mut().enumerate() {
                let t = i as f64 / RATE as f64;
                *v += [220.0, 277.2, 329.6].iter().map(|f| (t * f * std::f64::consts::TAU).sin() * 0.05).sum::<f64>();
            }
        }
        fn pcm(&self) -> Vec<[i16; 2]> {
            self.0.iter().map(|v| [(v.clamp(-1.0, 1.0) * 32000.0) as i16; 2]).collect()
        }
    }

    /// Batterie courante : grosse caisse, caisse claire, charleston sur les contretemps.
    fn drums(bpm: f64, first: f64, secs: f64) -> Vec<[i16; 2]> {
        let (mut b, p) = (Band::new(secs), 60.0 / bpm);
        b.pad();
        let mut k = 0;
        while first + k as f64 * p < secs {
            let t = first + k as f64 * p;
            if k % 2 == 0 { b.kick(t) } else { b.snare(t) }
            b.hat(t, 0.15);
            b.hat(t + p / 2.0, 0.2);
            k += 1;
        }
        b.pcm()
    }

    /// Plus grand écart entre la grille trouvée et la vraie, sur toute la durée.
    fn worst(b: Beat, bpm: f64, first: f64, secs: f64) -> f64 {
        let (p, q) = (60.0 / bpm, b.period());
        let mut t = first;
        let mut w: f64 = 0.0;
        while t < secs {
            let x = (t - b.first) / q;
            w = w.max((x - x.round()).abs() * q);
            t += p;
        }
        w
    }

    #[test]
    fn common_tempos_are_found_with_beats_in_place() {
        for (bpm, first) in [(70.0, 0.31), (90.0, 0.0), (100.0, 0.52), (120.0, 0.23), (128.0, 0.1), (140.0, 0.4), (174.0, 0.05)] {
            let r = Rhythm::listen(&drums(bpm, first, 40.0));
            let b = r.beat.unwrap_or_else(|| panic!("{bpm} : rien trouvé"));
            // Aux extrêmes, on tape aussi bien du pied deux fois plus vite, ou deux fois moins.
            let read = match bpm {
                ..80.0 if b.bpm > 100.0 => b.bpm / 2.0,
                160.0.. if b.bpm < 100.0 => b.bpm * 2.0,
                _ => b.bpm,
            };
            assert!((read - bpm).abs() < 0.05, "{bpm} : {b:?}");
            let w = worst(Beat { bpm: read, ..b }, bpm, first, 40.0).min(worst(Beat { bpm: read, first: b.first + 60.0 / bpm }, bpm, first, 40.0));
            assert!(w < 0.010, "{bpm} : repères à {:.1} ms, {b:?}", w * 1000.0);
        }
    }

    #[test]
    fn a_calm_passage_keeps_the_same_grid() {
        let mut pcm = drums(120.0, 0.2, 48.0);
        for f in &mut pcm[12 * RATE as usize..24 * RATE as usize] {
            *f = [0; 2];
        }
        let b = Rhythm::listen(&pcm).beat.unwrap();
        assert!((b.bpm - 120.0).abs() < 0.05 && worst(b, 120.0, 0.2, 48.0) < 0.010, "{b:?}");
    }

    #[test]
    fn sounds_without_a_beat_say_so() {
        let mut noise = Band::new(20.0);
        noise.hit(0.0, 20.0, |_, r| r * 0.3);
        let mut tone = Band::new(20.0);
        tone.pad();
        // Des syllabes à intervalles irréguliers, comme une voix.
        let mut voice = Band::new(30.0);
        let mut t = 0.2;
        while t < 29.0 {
            let f = 140.0 + 60.0 * voice.1.roll();
            voice.hit(t, 0.16, move |x, _| (x * f * std::f64::consts::TAU).sin().signum() * (x * 19.0).sin().max(0.0) * 0.3);
            t += 0.29 + 0.13 * voice.1.roll() + if voice.1.roll() > 0.8 { 0.5 } else { 0.0 };
        }
        for (what, b) in [("bruit", noise), ("accord", tone), ("voix", voice)] {
            let r = Rhythm::listen(&b.pcm());
            assert!(r.beat.is_none(), "{what} : {:?}", r.beat);
        }
        assert!(Rhythm::listen(&vec![[0; 2]; RATE as usize * 20]).beat.is_none());
        for n in [0, 1, 100, 48_000] {
            assert!(Rhythm::listen(&vec![[900, -900]; n]).beat.is_none());
        }
        assert!(Rhythm::listen(&drums(120.0, 0.0, 1.0)).beat.is_none());
    }

    #[test]
    fn a_rough_tap_is_corrected() {
        let r = Rhythm::listen(&drums(96.0, 0.35, 40.0));
        let b = r.near(Beat { bpm: 96.0 * 1.03, first: 10.0 * 60.0 / 96.0 + 0.35 + 0.04 });
        assert!((b.bpm - 96.0).abs() < 0.05 && worst(b, 96.0, 0.35, 40.0) < 0.010, "{b:?}");
    }

    #[test]
    fn a_tap_late_in_the_file_stays_where_it_was_given() {
        // Tapé vers 70 s, 3 % trop vite : ramenée au début, l'erreur ferait plusieurs temps.
        let r = Rhythm::listen(&drums(96.0, 0.35, 90.0));
        let b = r.near(Beat { bpm: 96.0 * 1.03, first: 112.0 * 60.0 / 96.0 + 0.35 - 0.04 });
        assert!((b.bpm - 96.0).abs() < 0.05 && worst(b, 96.0, 0.35, 90.0) < 0.010, "{b:?}");
    }

    #[test]
    fn a_tap_follows_the_music_around_it_when_the_tempo_changes() {
        let mut pcm = drums(100.0, 0.0, 60.0);
        pcm.extend(drums(110.0, 0.0, 60.0));
        let b = Rhythm::listen(&pcm).near(Beat { bpm: 112.0, first: 60.0 + 40.0 * 60.0 / 110.0 + 0.02 });
        // À cet endroit de la vidéo, les repères tombent sur les temps qu'on entend.
        for k in 30..50 {
            let x = (60.0 + k as f64 * 60.0 / 110.0 - b.first) / b.period();
            assert!((x - x.round()).abs() * b.period() < 0.015, "{b:?}");
        }
    }

    #[test]
    fn a_tap_without_attacks_is_kept_as_given() {
        let b = Rhythm::listen(&vec![[0; 2]; RATE as usize * 20]).near(Beat { bpm: 100.0, first: 6.1 });
        assert!((b.bpm - 100.0).abs() < 1e-9 && (b.first - 0.1).abs() < 1e-9, "{b:?}");
    }

    #[test]
    fn a_tempo_is_read_from_taps() {
        let at = |bpm: f64, n: usize| -> Vec<f64> { (0..n).map(|i| 5.0 + i as f64 * 60.0 / bpm + [0.02, -0.02, 0.01][i % 3]).collect() };
        for bpm in [72.0, 120.0, 165.0] {
            assert!(Beat::tapped(&at(bpm, 3)).is_none());
            let b = Beat::tapped(&at(bpm, 8)).unwrap();
            assert!((b.bpm / bpm - 1.0).abs() < 0.02, "{b:?}");
        }
        // Un temps manqué ne ralentit pas le tempo.
        let mut t = at(120.0, 9);
        t.remove(4);
        assert!((Beat::tapped(&t).unwrap().bpm / 120.0 - 1.0).abs() < 0.02);
        assert!(Beat::tapped(&[1.0; 6]).is_none());
    }

    #[test]
    fn half_tempo_keeps_the_strong_beats() {
        // Grosse caisse sur les temps pairs, charleston seul sur les autres.
        let mut b = Band::new(30.0);
        for k in 0..58 {
            if k % 2 == 0 { b.kick(0.4 + k as f64 * 0.5) } else { b.hat(0.4 + k as f64 * 0.5, 0.2) }
        }
        let r = Rhythm::listen(&b.pcm());
        for first in [0.4, 0.9] {
            let h = r.halve(Beat { bpm: 120.0, first });
            assert!((h.bpm - 60.0).abs() < 1e-9 && worst(h, 60.0, 0.4, 28.0) < 0.012, "{h:?}");
        }
    }
}
