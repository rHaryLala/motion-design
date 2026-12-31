//! Les outils pour la voix : retirer le bruit de fond et l'écho d'une pièce, rendre la voix claire, adoucir les
//! sifflantes, égaliser le volume. Tout se calcule d'avance, sur le fichier entier : on connaît la suite, ce qu'un
//! appareil en direct ne peut pas faire. L'original n'est jamais changé.

use crate::Within;
use crate::audio::{Audio, RATE};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// Réglages d'une voix, chacun de 0 (rien) à 1.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Care {
    /// Bruit de fond : souffle, ventilateur, circulation, grondement.
    pub noise: f32,
    /// Écho de la pièce.
    #[serde(default)]
    pub echo: f32,
    /// Une voix étouffée ou qui bourdonne retrouve l'équilibre d'une voix de studio.
    #[serde(default)]
    pub clear: f32,
    /// Les « s » et les « ch » qui percent.
    #[serde(default)]
    pub hiss: f32,
    /// Les passages faibles remontent, les forts descendent.
    #[serde(default)]
    pub level: f32,
}

impl Default for Care {
    /// Ce que fait « Améliorer la voix ».
    fn default() -> Care {
        Care { noise: 0.7, echo: 0.5, clear: 0.6, hiss: 0.5, level: 0.7 }
    }
}

impl Care {
    pub const NONE: Care = Care { noise: 0.0, echo: 0.0, clear: 0.0, hiss: 0.0, level: 0.0 };

    pub fn is_idle(&self) -> bool {
        *self == Care::NONE
    }

    pub(crate) fn sanitize(&mut self) {
        for v in [&mut self.noise, &mut self.echo, &mut self.clear, &mut self.hiss, &mut self.level] {
            *v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
        }
    }
}

type Frame = [f32; 2];

/// Fenêtre d'analyse : 43 ms, assez longue pour voir le bruit entre les harmoniques d'une voix grave.
const N: usize = 2048;
const HOP: usize = N / 4;
/// Fréquences utiles d'une fenêtre.
const BINS: usize = N / 2 + 1;
const PER_SECOND: f32 = RATE as f32 / HOP as f32;
/// Fenêtres traitées à la fois, et fenêtres lues d'avance pour connaître la suite du bruit.
const BLOCK: usize = 768;
const AHEAD: usize = 192;

/// Constante d'un lissage qui oublie en `t` secondes.
fn keep(t: f32) -> f32 {
    (-1.0 / (t * PER_SECOND)).exp()
}

fn db(power: f32) -> f32 {
    10.0 * power.max(1e-12).log10()
}

/// Gain en amplitude.
fn gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

fn bin(hz: f32) -> usize {
    ((hz * N as f32 / RATE as f32).round() as usize).min(BINS - 1)
}

/// De 0 à 1 entre `a` et `b`, sans angle.
fn ease(x: f32, a: f32, b: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// ---------------------------------------------------------------- transformée

/// Transformée de Fourier de `N` points. Les deux voies y passent ensemble, l'une en réel, l'autre en imaginaire.
struct Fourier {
    wheel: Vec<(f32, f32)>,
    swap: Vec<(u16, u16)>,
    hann: Vec<f32>,
}

struct Spectrum {
    re: Box<[f32; N]>,
    im: Box<[f32; N]>,
}

impl Spectrum {
    fn new() -> Spectrum {
        Spectrum { re: Box::new([0.0; N]), im: Box::new([0.0; N]) }
    }

    /// Énergie des deux voies réunies, fréquence par fréquence.
    fn power(&self, out: &mut [f32]) {
        for (k, o) in out.iter_mut().enumerate() {
            let m = (N - k) % N;
            *o = (self.re[k].powi(2) + self.im[k].powi(2) + self.re[m].powi(2) + self.im[m].powi(2)) * 0.5;
        }
    }

    /// Le même gain sur les deux voies : leur place à gauche ou à droite ne bouge pas.
    fn scale(&mut self, g: &[f32]) {
        for k in 0..BINS {
            let m = (N - k) % N;
            self.re[k] *= g[k];
            self.im[k] *= g[k];
            if m != k {
                self.re[m] *= g[k];
                self.im[m] *= g[k];
            }
        }
    }
}

impl Fourier {
    fn new() -> Fourier {
        let mut wheel = Vec::with_capacity(N);
        let mut len = 2;
        while len <= N {
            wheel.extend((0..len / 2).map(|i| (-TAU * i as f32 / len as f32).sin_cos()).map(|(s, c)| (c, s)));
            len *= 2;
        }
        let bits = N.trailing_zeros();
        let turn = |i: usize| i.reverse_bits() >> (usize::BITS - bits);
        let swap = (0..N).filter(|i| *i < turn(*i)).map(|i| (i as u16, turn(i) as u16)).collect();
        // La racine d'une cloche, à l'aller et au retour : les fenêtres se recouvrent sans couture.
        let hann = (0..N).map(|i| (0.5 - 0.5 * (TAU * i as f32 / N as f32).cos()).sqrt()).collect();
        Fourier { wheel, swap, hann }
    }

    fn turn(&self, s: &mut Spectrum) {
        let (re, im) = (&mut s.re[..], &mut s.im[..]);
        for (a, b) in &self.swap {
            re.swap(*a as usize, *b as usize);
            im.swap(*a as usize, *b as usize);
        }
        let (mut len, mut from) = (2, 0);
        while len <= N {
            let half = len / 2;
            let w = &self.wheel[from..from + half];
            for (r, i) in re.chunks_exact_mut(len).zip(im.chunks_exact_mut(len)) {
                let ((ra, rb), (ia, ib)) = (r.split_at_mut(half), i.split_at_mut(half));
                for ((((ra, rb), ia), ib), (c, s)) in ra.iter_mut().zip(rb).zip(ia).zip(ib).zip(w) {
                    let (x, y) = (*rb * c - *ib * s, *rb * s + *ib * c);
                    (*rb, *ib) = (*ra - x, *ia - y);
                    (*ra, *ia) = (*ra + x, *ia + y);
                }
            }
            from += half;
            len *= 2;
        }
    }

    /// Lit la fenêtre qui commence à l'échantillon `from`, avec du silence hors du son.
    fn read(&self, at: impl Fn(usize) -> Frame, len: usize, from: isize, s: &mut Spectrum) {
        for i in 0..N {
            let f = usize::try_from(from + i as isize).ok().filter(|t| *t < len).map_or([0.0; 2], &at);
            s.re[i] = f[0] * self.hann[i];
            s.im[i] = f[1] * self.hann[i];
        }
        self.turn(s);
    }

    /// Retour au son, ajouté à `out`.
    fn write(&self, s: &mut Spectrum, out: &mut [Frame]) {
        // L'inverse est la même transformée, en échangeant réel et imaginaire.
        std::mem::swap(&mut s.re, &mut s.im);
        self.turn(s);
        let k = 0.5 / N as f32;
        for (i, o) in out.iter_mut().enumerate() {
            o[0] += s.im[i] * self.hann[i] * k;
            o[1] += s.re[i] * self.hann[i] * k;
        }
        std::mem::swap(&mut s.re, &mut s.im);
    }
}

/// Parcourt le son fenêtre par fenêtre, sur place : `f` reçoit chaque spectre dans l'ordre et peut le changer.
fn sweep(z: &Fourier, pcm: &mut [[i16; 2]], mut f: impl FnMut(usize, &mut Spectrum) -> bool) -> bool {
    let mut s = Spectrum::new();
    let mut out = vec![[0.0f32; 2]; N];
    for l in 0..frames(pcm.len()) {
        let from = start(l);
        z.read(|t| pcm[t].map(f32::from), pcm.len(), from, &mut s);
        if !f(l, &mut s) {
            return false;
        }
        z.write(&mut s, &mut out);
        lay(pcm, from, &mut out);
    }
    true
}

/// Les échantillons de `out` que plus aucune fenêtre ne touchera vont dans le son.
fn lay(pcm: &mut [[i16; 2]], from: isize, out: &mut Vec<Frame>) {
    for (i, o) in out.drain(..HOP).enumerate() {
        if let Some(d) = usize::try_from(from + i as isize).ok().and_then(|t| pcm.get_mut(t)) {
            *d = o.map(|v| v.round().clamp(-32768.0, 32767.0) as i16);
        }
    }
    out.resize(N, [0.0; 2]);
}

/// Nombre de fenêtres qui couvrent `len` échantillons, et début de la fenêtre `l`.
fn frames(len: usize) -> usize {
    len.div_ceil(HOP) + 3
}

fn start(l: usize) -> isize {
    (l * HOP) as isize - (N - HOP) as isize
}

// ---------------------------------------------------------------- première écoute

/// Ce qu'on apprend en écoutant une première fois.
struct Ear {
    /// Énergie du bruit, fréquence par fréquence, là où personne ne parle.
    noise: Vec<f32>,
    /// Temps que met le son à s'éteindre dans la pièce, en secondes pour 60 dB.
    room: f32,
    /// Force de cet écho, à côté de la voix : 0, une voix sans pièce.
    ring: f32,
    /// Voie à écouter seule, quand l'autre est vide : un micro branché d'un seul côté.
    only: Option<usize>,
}

/// Bandes d'une première écoute : larges, de 200 à 6 000 Hz, là où vit la voix.
const EARS: [f32; 9] = [200.0, 320.0, 500.0, 780.0, 1200.0, 1800.0, 2700.0, 4000.0, 6000.0];

fn listen(z: &Fourier, pcm: &[[i16; 2]]) -> Ear {
    let count = frames(pcm.len());
    // Une minute suffit, prise en quatre endroits.
    let part = (15.0 * PER_SECOND) as usize;
    let spans: Vec<(usize, usize)> = if count <= part * 4 {
        vec![(0, count)]
    } else {
        (0..4).map(|i| i * (count - part) / 3).map(|a| (a, a + part)).collect()
    };
    let mut s = Spectrum::new();
    let mut p = vec![0.0; BINS];
    let mut soft = vec![0.0f32; BINS];
    let a = keep(0.08);
    let (mut all, mut slopes): (Vec<Vec<f32>>, Vec<f32>) = (vec![Vec::new(); BINS], Vec::new());
    let mut heard = Vec::new();
    for (from, to) in spans {
        let mut bands = vec![Vec::with_capacity(to - from); EARS.len() - 1];
        for l in from..to {
            z.read(|t| pcm[t].map(f32::from), pcm.len(), start(l), &mut s);
            s.power(&mut p);
            for (m, x) in soft.iter_mut().zip(&p) {
                *m = if l == from { *x } else { a * *m + (1.0 - a) * x };
            }
            // Le bord du fichier n'est qu'un demi-silence.
            if (3..count.saturating_sub(3)).contains(&l) && l % 4 == 0 {
                all.iter_mut().zip(&soft).for_each(|(v, m)| v.push(*m));
            }
            for (b, v) in bands.iter_mut().enumerate() {
                v.push(db(p[bin(EARS[b])..bin(EARS[b + 1])].iter().sum()));
            }
        }
        bands.iter().for_each(|b| falls(b, &mut slopes));
        heard.extend(bands);
    }
    // Le bruit est ce qui reste dans les moments les plus calmes. Un silence numérique n'en est pas un.
    let noise = all.iter_mut().map(|v| {
        v.retain(|x| *x > 1.0);
        v.sort_by(f32::total_cmp);
        v.get(v.len() / 8).map_or(1.0, |x| x * 1.35)
    });
    let noise = noise.collect();
    let side = [0, 1].map(|c| pcm.iter().step_by(7).map(|f| (f[c] as f64).powi(2)).sum::<f64>());
    let only = (0..2).find(|c| side[1 - c] < side[*c] * 1e-3 && side[*c] > 0.0);
    let room = room(slopes);
    Ear { noise, room, ring: ring(&heard, room), only }
}

/// Relève les chutes franches d'une bande : combien de décibels perdus par seconde.
fn falls(v: &[f32], out: &mut Vec<f32>) {
    let mut sorted = v.to_vec();
    sorted.sort_by(f32::total_cmp);
    let Some(floor) = sorted.get(v.len() / 8).copied() else { return };
    let mut i = 0;
    while i + 1 < v.len() {
        let top = i;
        // Une légère remontée ne coupe pas la chute.
        while i + 1 < v.len() && v[i + 1] < v[i] + 0.5 && v[i + 1] > floor + 8.0 {
            i += 1;
        }
        // Le début de la chute appartient encore à la voix.
        let (a, b) = (top + 3, i);
        if b >= a + 6 && v[a] - v[b] > 9.0 {
            let n = (b - a + 1) as f32;
            let (mx, my) = ((n - 1.0) / 2.0, v[a..=b].iter().sum::<f32>() / n);
            let (mut xy, mut xx) = (0.0, 0.0);
            for (k, y) in v[a..=b].iter().enumerate() {
                xy += (k as f32 - mx) * (y - my);
                xx += (k as f32 - mx).powi(2);
            }
            out.push(-xy / xx * PER_SECOND);
        }
        i = i.max(top) + 1;
    }
}

/// Durée de l'écho : dans une pièce qui résonne, même les fins de mots les plus nettes s'éteignent lentement.
fn room(mut slopes: Vec<f32>) -> f32 {
    if slopes.len() < 12 {
        return 0.0;
    }
    slopes.sort_by(f32::total_cmp);
    let seen = 60.0 / slopes[slopes.len() * 3 / 4];
    // Mesuré sur des pièces connues : la voix elle-même masque une partie de l'écho.
    const KNOWN: [(f32, f32); 5] = [(0.0, 0.0), (0.24, 0.2), (0.29, 0.3), (0.40, 0.6), (0.46, 1.0)];
    let i = KNOWN.windows(2).position(|w| seen <= w[1].0).unwrap_or(KNOWN.len() - 2);
    let (a, b) = (KNOWN[i], KNOWN[i + 1]);
    (a.1 + (b.1 - a.1) * (seen - a.0) / (b.0 - a.0)).min(1.5)
}

/// Perte de l'écho d'une fenêtre à la suivante, puis sur `LATE` fenêtres, quand il met `room` secondes à s'éteindre.
fn decay(room: f32) -> (f32, f32) {
    let one = 10f32.powf(-6.0 / PER_SECOND / room.max(0.2));
    (one, one.powi(LATE as i32))
}

/// Compare ce qui reste quand la voix se tait à ce que la pièce devrait en garder.
fn ring(bands: &[Vec<f32>], room: f32) -> f32 {
    let (slow, lose) = decay(room);
    let (slow, lose) = (db(slow), db(lose));
    let mut left = Vec::new();
    for v in bands {
        let mut sorted = v.clone();
        sorted.sort_by(f32::total_cmp);
        let floor = sorted[v.len() / 8] + 10.0;
        let mut tail = f32::MIN;
        for l in LATE..v.len() {
            tail = (tail + slow).max(v[l - LATE] + lose);
            if tail > floor {
                left.push(v[l] - tail);
            }
        }
    }
    if left.len() < 200 || room <= 0.0 {
        return 0.0;
    }
    left.sort_by(f32::total_cmp);
    // Pendant qu'on parle, il reste bien plus que l'écho : seuls les moments les plus creux le montrent seul.
    10f32.powf(left[left.len() * 15 / 100] / 10.0).min(1.0)
}

// ---------------------------------------------------------------- bruit et écho

/// Suit le bruit d'une fenêtre à l'autre, fréquence par fréquence : il change peu quand la voix parle, vite sinon.
#[derive(Clone)]
struct Tracker {
    noise: Vec<f32>,
    said: Vec<f32>,
}

impl Tracker {
    fn step(&mut self, power: &[f32], out: &mut [f32]) {
        // Rapport attendu entre une voix et le bruit : 15 dB.
        const XI: f32 = 31.62;
        const K: f32 = XI / (1.0 + XI);
        let (a, b, grow) = (keep(0.072), keep(0.15), 1.015);
        for ((n, s), (x, o)) in self.noise.iter_mut().zip(&mut self.said).zip(power.iter().zip(out)) {
            let post = (x / *n).min(60.0);
            let p = 1.0 / (1.0 + (1.0 + XI) * (-post * K).exp());
            *s = b * *s + (1.0 - b) * p;
            let next = a * *n + (1.0 - a) * (p * *n + (1.0 - p) * x);
            // Une voix ne tient pas la même note longtemps : ce qui dure est du bruit, qui monte peu à peu.
            *n = if *s > 0.99 { *n * grow } else { next }.max(0.1);
            *o = *n;
        }
    }
}

/// `exp(E1(v) / 2)`, tabulé selon le logarithme de `v`.
struct Curve(Vec<f32>);

const CURVE: f32 = 32.0;

impl Curve {
    fn new() -> Curve {
        let e1 = |x: f32| {
            if x < 1.0 {
                -x.ln() - 0.577_215_7 + x * (0.999_991_9 + x * (-0.249_910_6 + x * (0.055_199_7 + x * (-0.009_760_04 + x * 0.001_078_57))))
            } else {
                (-x).exp() / x * (x * x + 2.334_733 * x + 0.250_621) / (x * x + 3.330_657 * x + 1.681_534)
            }
        };
        Curve((0..=(30.0 * CURVE) as usize).map(|i| (0.5 * e1(2f32.powf(i as f32 / CURVE - 24.0))).exp()).collect())
    }

    fn at(&self, v: f32) -> f32 {
        let i = (v.max(1e-7).log2() + 24.0) * CURVE;
        self.0[(i.max(0.0) as usize).min(self.0.len() - 1)]
    }
}

/// Ce que le nettoyage retient d'une fenêtre à l'autre.
struct Cleaner {
    curve: Curve,
    /// Ce qu'on a gardé de la fenêtre d'avant.
    before: Vec<f32>,
    /// Énergie de la voix sur les dernières fenêtres : l'écho en est la trace affaiblie.
    past: Vec<Vec<f32>>,
    tail: Vec<f32>,
}

/// L'écho gênant commence après 50 ms : avant, il porte la voix.
const LATE: usize = 5;

impl Cleaner {
    fn new() -> Cleaner {
        let zero = || vec![0.0; BINS];
        Cleaner { curve: Curve::new(), before: zero(), past: vec![zero(); LATE], tail: zero() }
    }

    /// Gain de chaque fréquence, pour ne garder que la voix.
    fn step(&mut self, l: usize, power: &[f32], noise: &[f32], voice: &[f32], care: &Care, ear: &Ear, out: &mut [f32]) {
        let floor = gain(-34.0 * care.noise);
        // Sans pièce qui résonne, il n'y a rien à retirer. Sinon on en retire large : l'écho varie autour de sa moyenne.
        let echo = care.echo * 5.0 * ear.ring * ease(ear.room, 0.2, 0.45);
        let (slow, lose) = decay(ear.room);
        let quiet = gain(-18.0 * care.echo);
        let old = l % LATE;
        for k in 0..BINS {
            let n = noise[k] + 1.0;
            self.tail[k] = (self.tail[k] * slow).max(self.past[old][k] * lose);
            let gamma = (power[k] / n).min(1000.0);
            let xi = (0.93 * self.before[k] / n + 0.07 * (gamma - 1.0).max(0.0)).max(0.003);
            let v = gamma * xi / (1.0 + xi);
            let g = (xi / (1.0 + xi) * self.curve.at(v)).min(1.0);
            let q = (1.0 - voice[k]).min(0.9999);
            let p = 1.0 / (1.0 + q / (1.0 - q) * (1.0 + xi) * (-v).exp());
            let clean = g.max(1e-4).powf(p) * floor.max(1e-4).powf(1.0 - p);
            let mut g = clean.max(floor);
            let kept = g * g * power[k];
            self.before[k] = (g * g * power[k]).min(1e12);
            if echo > 0.0 {
                // Part de cette fenêtre qui n'est que la trace des précédentes.
                let late = (self.tail[k] * echo / (kept + 1.0)).min(1.0);
                g *= (1.0 - late).max(0.0).sqrt().max(quiet);
            }
            self.past[old][k] = 0.6 * self.past[(l + LATE - 1) % LATE][k] + 0.4 * kept;
            out[k] = g;
        }
    }
}

/// Présence de la voix à chaque fréquence, de 0 à 1, vue de près, de loin, et dans toute la fenêtre. Une voix occupe
/// une région entière ; un point isolé n'est qu'un hasard du bruit. `near` : les fenêtres autour de celle-ci.
fn presence(near: &[&[f32]], noise: &[f32], run: &mut [f32], out: &mut [f32]) {
    let weights: &[f32] = &[0.7, 1.0, 1.0, 1.0, 0.7];
    let all = weights.iter().sum::<f32>();
    for k in 0..BINS {
        let p = near.iter().zip(weights).map(|(p, w)| p[k] * w).sum::<f32>() / all;
        run[k + 1] = run[k] + (p / (noise[k] + 1.0)).min(12.0);
    }
    let mean = |a: usize, b: usize| (run[b] - run[a]) / (b - a) as f32;
    let whole = ease(mean(bin(200.0), bin(7000.0)), 1.15, 1.5);
    for (k, o) in out.iter_mut().enumerate() {
        let around = |r: usize| mean(k.saturating_sub(r), (k + r + 1).min(BINS));
        *o = ease(around(1), 1.1, 2.2) * ease(around(20), 1.35, 2.1) * whole;
    }
}

/// Équilibre d'une voix, bande par bande.
#[derive(Default)]
struct Tone {
    /// Énergie de la voix nettoyée, et du bruit sous elle.
    voice: Vec<f64>,
    noise: Vec<f64>,
}

/// Retire le bruit et l'écho, sur place, et relève l'équilibre de la voix qui reste.
fn clean(z: &Fourier, pcm: &mut [[i16; 2]], ear: &Ear, care: &Care, told: &mut dyn FnMut(f32) -> bool) -> Option<Tone> {
    let total = frames(pcm.len());
    let mut spectra: Vec<Spectrum> = (0..(BLOCK + AHEAD).min(total)).map(|_| Spectrum::new()).collect();
    let mut power = vec![0.0f32; spectra.len() * BINS];
    let (mut fore, mut back) = (vec![0.0f32; spectra.len() * BINS], vec![0.0f32; spectra.len() * BINS]);
    let mut tracker = Tracker { noise: ear.noise.clone(), said: vec![0.5; BINS] };
    let mut cleaner = Cleaner::new();
    let mut tone = Tone { voice: vec![0.0; BINS], noise: vec![0.0; BINS] };
    let (mut g, mut out) = (vec![0.0; BINS], vec![[0.0f32; 2]; N]);
    // Sous 70 Hz, une voix ne dit rien : c'est le vent, la route, ou une main sur le micro.
    let low: Vec<f32> = (0..BINS).map(|k| 1.0 - (1.0 - ease(k as f32 * RATE as f32 / N as f32, 35.0, 80.0)) * care.noise.min(0.5) * 2.0).collect();
    let (mut before, mut run, mut voice) = (vec![0.0f32; 2 * BINS], vec![0.0f32; BINS + 1], vec![0.0f32; BINS]);
    let mut have = 0;
    let mut l = 0;
    while l < total {
        let want = spectra.len().min(total - l);
        {
            let old = &*pcm;
            let cores = std::thread::available_parallelism().map_or(4, |c| c.get());
            let fresh = want - have;
            let size = fresh.div_ceil(cores).max(1);
            let list = spectra[have..want].chunks_mut(size).zip(power[have * BINS..want * BINS].chunks_mut(size * BINS));
            std::thread::scope(|sc| {
                for (i, (s, p)) in list.enumerate() {
                    sc.spawn(move || {
                        for (j, (s, p)) in s.iter_mut().zip(p.chunks_mut(BINS)).enumerate() {
                            z.read(|t| old[t].map(f32::from), old.len(), start(l + have + i * size + j), s);
                            if let Some(c) = ear.only {
                                // `re` porte la gauche, `im` la droite, mêlées dans le spectre : on les sépare.
                                center(s, c);
                            }
                            s.power(p);
                        }
                    });
                }
            });
        }
        let now = want.min(BLOCK);
        // Le bruit suivi à l'endroit puis à l'envers : quand il change, l'un voit venir ce que l'autre découvre.
        let mut state = tracker.clone();
        for i in 0..want {
            state.step(&power[i * BINS..][..BINS], &mut fore[i * BINS..][..BINS]);
            if i + 1 == now {
                tracker = state.clone();
            }
        }
        for i in (0..want).rev() {
            state.step(&power[i * BINS..][..BINS], &mut back[i * BINS..][..BINS]);
        }
        for i in 0..now {
            let row = i * BINS..(i + 1) * BINS;
            for (a, b) in fore[row.clone()].iter_mut().zip(&back[row.clone()]) {
                *a = (*a * b).sqrt();
            }
            let (p, n) = (&power[row.clone()], &fore[row]);
            let near = [-2isize, -1, 0, 1, 2].map(|d| match i as isize + d {
                j if j < 0 => &before[(j + 2) as usize * BINS..][..BINS],
                j => &power[(j as usize).min(want - 1) * BINS..][..BINS],
            });
            presence(&near, n, &mut run, &mut voice);
            cleaner.step(l + i, p, n, &voice, care, ear, &mut g);
            for k in 0..BINS {
                g[k] *= low[k];
                tone.voice[k] += (g[k] * g[k] * p[k]) as f64;
                tone.noise[k] += n[k] as f64;
            }
            spectra[i].scale(&g);
            z.write(&mut spectra[i], &mut out);
            lay(pcm, start(l + i), &mut out);
        }
        // Les fenêtres lues d'avance ouvrent le bloc suivant, qui se souvient des deux dernières de celui-ci.
        if now >= 2 {
            before.copy_from_slice(&power[(now - 2) * BINS..now * BINS]);
        }
        have = want - now;
        for i in 0..have {
            spectra.swap(i, now + i);
            power.copy_within((now + i) * BINS..(now + i + 1) * BINS, i * BINS);
        }
        l += now;
        if !told(l as f32 / total as f32) {
            return None;
        }
    }
    Some(tone)
}

/// Met la voie `c` des deux côtés.
fn center(s: &mut Spectrum, c: usize) {
    for k in 0..=N / 2 {
        let m = (N - k) % N;
        let (a, b) = ((s.re[k], s.im[k]), (s.re[m], s.im[m]));
        // Gauche : partie paire du spectre ; droite : partie impaire.
        let one = if c == 0 { ((a.0 + b.0) / 2.0, (a.1 - b.1) / 2.0) } else { ((a.1 + b.1) / 2.0, (b.0 - a.0) / 2.0) };
        (s.re[k], s.im[k]) = (one.0 - one.1, one.1 + one.0);
        (s.re[m], s.im[m]) = (one.0 + one.1, one.0 - one.1);
    }
}

// ---------------------------------------------------------------- clarté et sifflantes

/// Équilibre moyen d'une voix parlée, par tiers d'octave, en décibels : ce à quoi l'oreille s'attend.
const TARGET: [(f32, f32); 23] = [
    (100.0, 54.4), (125.0, 57.7), (160.0, 57.5), (200.0, 60.0), (250.0, 60.3), (315.0, 59.8), (400.0, 61.8), (500.0, 62.0),
    (630.0, 60.0), (800.0, 57.0), (1000.0, 54.5), (1250.0, 53.5), (1600.0, 52.5), (2000.0, 50.5), (2500.0, 50.0), (3150.0, 49.5),
    (4000.0, 48.5), (5000.0, 47.5), (6300.0, 46.8), (8000.0, 46.0), (10000.0, 44.8), (12500.0, 42.0), (16000.0, 38.0),
];

/// Correction de chaque fréquence pour ramener cette voix vers l'équilibre attendu.
fn balance(tone: &Tone, amount: f32) -> Vec<f32> {
    let sixth = 2f32.powf(1.0 / 6.0);
    let band = |v: &[f64], hz: f32| v[bin(hz / sixth)..=bin(hz * sixth).max(bin(hz / sixth))].iter().sum::<f64>() as f32;
    let have: Vec<f32> = TARGET.iter().map(|(hz, _)| db(band(&tone.voice, *hz))).collect();
    // Une bande où la voix ne dépasse pas le bruit n'a rien à remonter que du souffle.
    let sure: Vec<f32> = TARGET.iter().zip(&have).map(|((hz, _), v)| ease(v - db(band(&tone.noise, *hz)), -6.0, 6.0)).collect();
    let middle = |f: &dyn Fn(usize) -> f32| (4..17).map(f).sum::<f32>() / 13.0;
    let gap = middle(&|i| TARGET[i].1 - have[i]);
    let raw: Vec<f32> = (0..have.len())
        .map(|i| {
            let d = TARGET[i].1 - have[i] - gap;
            // On coupe ce qui bourdonne plus volontiers qu'on ne remonte ce qui manque.
            if d > 0.0 { d.min(9.0) * sure[i] } else { d.max(-10.0) }
        })
        .collect();
    let near = |i: usize, d: isize| raw[(i as isize + d).within(0, raw.len() as isize - 1) as usize];
    let soft: Vec<f32> = (0..raw.len()).map(|i| 0.25 * near(i, -1) + 0.5 * raw[i] + 0.25 * near(i, 1)).collect();
    (0..BINS)
        .map(|k| {
            let hz = (k as f32 * RATE as f32 / N as f32).within(TARGET[0].0, TARGET[22].0);
            let i = TARGET.windows(2).position(|w| hz <= w[1].0).unwrap_or(TARGET.len() - 2);
            let t = (hz / TARGET[i].0).ln() / (TARGET[i + 1].0 / TARGET[i].0).ln();
            // Un peu de présence en plus : c'est là que se comprennent les consonnes.
            let air = 1.5 * ease(hz, 1800.0, 4000.0) * (sure[i] + (sure[i + 1] - sure[i]) * t);
            gain((soft[i] + (soft[i + 1] - soft[i]) * t + air) * amount)
        })
        .collect()
}

/// Sifflantes : au-dessus de cette fréquence.
const SHARP: f32 = 4500.0;

/// Clarté et sifflantes, sur place.
fn polish(z: &Fourier, pcm: &mut [[i16; 2]], tone: &Tone, care: &Care, told: &mut dyn FnMut(f32) -> bool) -> bool {
    let total = frames(pcm.len());
    let eq = if care.clear > 0.0 { balance(tone, care.clear) } else { vec![1.0; BINS] };
    let shelf: Vec<f32> = (0..BINS).map(|k| ease(k as f32 * RATE as f32 / N as f32, SHARP * 0.75, SHARP * 1.25)).collect();
    let (lo, hi, top) = (bin(250.0), bin(SHARP), bin(12_000.0));
    // Niveau des passages parlés, connu dès qu'une voix s'est fait entendre.
    let mut loud = 0.0f32;
    let mut cut = 0.0f32;
    let (mut p, mut g) = (vec![0.0; BINS], eq.clone());
    sweep(z, pcm, |l, s| {
        if care.hiss > 0.0 {
            s.power(&mut p);
            let sum = |a: usize, b: usize| p[a..b].iter().zip(&eq[a..b]).map(|(p, g)| p * g * g).sum::<f32>();
            let (body, sharp) = (sum(lo, hi), sum(hi, top));
            loud = if body > loud { 0.7 * loud + 0.3 * body } else { loud * keep(4.0) };
            // Un « s » normal reste une dizaine de décibels sous la voix.
            let over = db(sharp) - db(loud) + 13.0 + 5.0 * (care.hiss - 0.5);
            let want = if loud > 1.0 { (over * 0.8).clamp(0.0, 14.0) * (care.hiss * 1.4).min(1.0) } else { 0.0 };
            cut = if want > cut { 0.35 * cut + 0.65 * want } else { 0.75 * cut + 0.25 * want };
            let down = gain(-cut);
            for k in 0..BINS {
                g[k] = eq[k] * (1.0 - (1.0 - down) * shelf[k]);
            }
        }
        s.scale(&g);
        l % 256 != 0 || told(l as f32 / total as f32)
    })
}

// ---------------------------------------------------------------- volume

/// Filtre du second ordre.
#[derive(Clone, Copy)]
struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [[f32; 2]; 2],
}

impl Biquad {
    fn run(&mut self, x: Frame) -> Frame {
        std::array::from_fn(|c| {
            let z = &mut self.z[c];
            let y = self.b[0] * x[c] + z[0];
            z[0] = self.b[1] * x[c] - self.a[0] * y + z[1];
            z[1] = self.b[2] * x[c] - self.a[1] * y;
            y
        })
    }
}

/// Pas de la mesure du volume : un dixième de seconde.
const STEP: usize = RATE as usize / 10;

/// Énergie perçue de chaque dixième de seconde (norme ITU-R BS.1770, à 48 kHz).
pub(crate) fn weigh(pcm: &[[i16; 2]]) -> Vec<f32> {
    let still = |b, a| Biquad { b, a, z: [[0.0; 2]; 2] };
    let mut head = still([1.535_124_9, -2.691_696_2, 1.198_392_8], [-1.690_659_3, 0.732_480_77]);
    let mut low = still([1.0, -2.0, 1.0], [-1.990_047_5, 0.990_072_25]);
    let one = |c: &[[i16; 2]]| {
        let sum: f32 = c.iter().map(|f| low.run(head.run(f.map(|v| v as f32 / 32768.0)))).map(|y| y[0] * y[0] + y[1] * y[1]).sum();
        sum / c.len() as f32
    };
    pcm.chunks(STEP).map(one).collect()
}

pub(crate) fn lufs(energy: f32) -> f32 {
    db(energy) - 0.691
}

/// Volume d'ensemble, en LUFS, silences exceptés, et seuil sous lequel personne ne parle.
pub(crate) fn loudness(steps: &[f32]) -> Option<(f32, f32)> {
    let blocks: Vec<f32> = steps.windows(4.min(steps.len().max(1))).map(|w| w.iter().sum::<f32>() / w.len() as f32).collect();
    let mean = |least: f32| {
        let (n, sum) = blocks.iter().filter(|e| lufs(**e) > least).fold((0, 0.0f64), |(n, s), e| (n + 1, s + *e as f64));
        (n > 0).then(|| lufs((sum / n as f64) as f32))
    };
    let gate = mean(-70.0)? - 10.0;
    Some((mean(gate)?, gate))
}

/// Volume visé : celui des vidéos parlées en ligne.
const AIM: f32 = -16.0;
/// Le son ne dépasse jamais ce niveau.
const CEILING: f32 = 0.89;

/// Un volume égal du début à la fin, sur place.
fn even(pcm: &mut [[i16; 2]], amount: f32) {
    let steps = weigh(pcm);
    let Some((all, gate)) = loudness(&steps) else { return };
    // Quelqu'un parle là où le son dépasse nettement les moments les plus calmes, même s'il parle tout bas.
    let mut calm: Vec<f32> = steps.iter().map(|e| lufs(*e)).collect();
    calm.sort_by(f32::total_cmp);
    let least = (calm[calm.len() / 10] + 9.0).within(gate - 16.0, gate);
    let voiced: Vec<bool> = steps.iter().map(|e| lufs(*e) > least).collect();
    // Niveau de la phrase autour de chaque instant ; dans un silence, celui des phrases voisines.
    const FAR: isize = 30;
    let bell: Vec<f32> = (-FAR..=FAR).map(|d| (-(d as f32 / 12.0).powi(2) / 2.0).exp()).collect();
    let around = |i: usize| {
        let (mut sum, mut n) = (0.0, 0.0);
        for (d, w) in (-FAR..=FAR).zip(&bell) {
            if let Some(j) = i.checked_add_signed(d).filter(|j| *j < steps.len() && voiced[*j]) {
                (sum, n) = (sum + w * steps[j], n + w);
            }
        }
        (n > 0.5).then(|| (AIM - lufs(sum / n)).within(AIM - all - 9.0, AIM - all + 18.0))
    };
    let mut lift: Vec<Option<f32>> = (0..steps.len()).map(around).collect();
    fill(&mut lift, AIM - all);
    let fixed = (AIM - all).min(30.0) * (amount * 4.0).min(1.0);
    let ride = |i: usize| fixed + (lift[i.min(lift.len() - 1)].unwrap_or(0.0) - (AIM - all)) * amount;
    // Les éclats à l'intérieur d'une phrase : un compresseur doux, qui voit venir cinq millisecondes d'avance.
    let ratio = 0.55 * amount;
    let (up, down) = ((-1.0 / (0.004 * RATE as f32)).exp(), (-1.0 / (0.14 * RATE as f32)).exp());
    let knee = -14.0;
    const EARLY: usize = RATE as usize / 200;
    let mut held = 0.0f32;
    let mut energy = 0.0f32;
    let soft = (-1.0 / (0.01 * RATE as f32)).exp();
    let mut loudest = 0.0f32;
    let mut gains = Vec::with_capacity(pcm.len().div_ceil(16));
    // Un gain tous les 16 échantillons suffit à le suivre sans marches.
    for t in 0..pcm.len() {
        let s = t as f32 / STEP as f32 - 0.5;
        let i = s.max(0.0) as usize;
        let x = pcm.get(t + EARLY).map_or([0.0; 2], |f| f.map(|v| v as f32 / 32768.0));
        energy = soft * energy + (1.0 - soft) * (x[0] * x[0] + x[1] * x[1]).max(0.0);
        if t % 16 == 0 {
            let slow = ride(i) + (ride(i + 1) - ride(i)) * (s.max(0.0) - i as f32);
            let over = (db(energy) + slow - knee).max(0.0) * ratio;
            let k = if over > held { up } else { down }.powi(16);
            held = k * held + (1.0 - k) * over;
            gains.push(gain(slow - held));
        }
        let g = gains[t / 16];
        let f = pcm[t].map(|v| v as f32 / 32768.0 * g);
        loudest = loudest.max(f[0].abs()).max(f[1].abs());
        _ = f;
    }
    // Ce que le compresseur a pris, on le rend d'un bloc.
    let after: Vec<f32> = steps.iter().enumerate().map(|(i, e)| e * gains[(i * STEP + STEP / 2) / 16 % gains.len()].powi(2)).collect();
    let back = loudness(&after).map_or(0.0, |(l, _)| (all + fixed - l).clamp(-6.0, 9.0));
    limit(pcm, &gains, gain(back));
}

/// Comble les trous d'une ligne droite, et prolonge les bouts.
fn fill(v: &mut [Option<f32>], none: f32) {
    let known: Vec<(usize, f32)> = v.iter().enumerate().filter_map(|(i, x)| Some((i, (*x)?))).collect();
    let mut next = 0;
    for (i, x) in v.iter_mut().enumerate() {
        while next < known.len() && known[next].0 < i {
            next += 1;
        }
        *x = Some(match (next.checked_sub(1).map(|k| known[k]), known.get(next)) {
            (Some(a), Some(b)) => a.1 + (b.1 - a.1) * (i - a.0) as f32 / (b.0 - a.0) as f32,
            (Some(a), None) => a.1,
            (None, Some(b)) => b.1,
            (None, None) => none,
        });
    }
}

/// Applique les gains, et retient les pointes avant qu'elles n'arrivent.
fn limit(pcm: &mut [[i16; 2]], gains: &[f32], more: f32) {
    const LOOK: usize = RATE as usize / 400;
    let n = pcm.len();
    let at = |t: usize| {
        let (i, f) = (t / 16, (t % 16) as f32 / 16.0);
        let b = gains.get(i + 1).unwrap_or(&gains[i]);
        (gains[i] + (b - gains[i]) * f) * more
    };
    // Le plus petit gain permis dans les instants qui viennent, puis lissé sur la même durée.
    let need = |pcm: &[[i16; 2]], t: usize| {
        let peak = pcm[t].iter().map(|v| (*v as f32 / 32768.0).abs()).fold(0.0, f32::max) * at(t);
        if peak > CEILING { CEILING / peak } else { 1.0 }
    };
    let mut low: std::collections::VecDeque<(usize, f32)> = Default::default();
    let mut ring = vec![1.0f32; LOOK];
    let mut sum = LOOK as f64;
    let mut held = 1.0f32;
    let free = (-1.0 / (0.05 * RATE as f32)).exp();
    let mut seen = 0;
    for t in 0..n {
        while seen < n && seen <= t + LOOK {
            let g = need(pcm, seen);
            while low.back().is_some_and(|b| b.1 >= g) {
                low.pop_back();
            }
            low.push_back((seen, g));
            seen += 1;
        }
        while low.front().is_some_and(|f| f.0 < t) {
            low.pop_front();
        }
        let least = low.front().map_or(1.0, |f| f.1);
        held = if least < held { least } else { free * held + (1.0 - free) * least };
        let slot = &mut ring[t % LOOK];
        sum += held as f64 - *slot as f64;
        *slot = held;
        let g = at(t) * (sum / LOOK as f64) as f32;
        pcm[t] = pcm[t].map(|v| (v as f32 * g).round().clamp(-32768.0, 32767.0) as i16);
    }
}

// ---------------------------------------------------------------- ensemble

/// La voix améliorée. `told` reçoit la part déjà faite, et répond faux pour tout arrêter.
pub fn improve(pcm: &[[i16; 2]], care: &Care, told: &mut dyn FnMut(f32) -> bool) -> Option<Vec<[i16; 2]>> {
    let mut out = pcm.to_vec();
    if pcm.is_empty() || care.is_idle() {
        return Some(out);
    }
    let z = Fourier::new();
    let ear = listen(&z, pcm);
    let tone = clean(&z, &mut out, &ear, care, &mut |x| told(0.05 + 0.55 * x))?;
    if (care.clear > 0.0 || care.hiss > 0.0) && !polish(&z, &mut out, &tone, care, &mut |x| told(0.6 + 0.3 * x)) {
        return None;
    }
    if care.level > 0.0 {
        even(&mut out, care.level);
    }
    told(1.0).then_some(out)
}

/// Au-delà de cette durée, un son pèse assez lourd en mémoire pour qu'on n'en garde pas de trop.
const LONG: f64 = 300.0;

/// Les versions améliorées d'un son, à côté de l'original.
#[derive(Default)]
pub(crate) struct Shelf {
    /// La dernière demandée, et celle d'avant : annuler un réglage ne refait pas le travail.
    done: Mutex<Vec<(Care, Arc<Audio>)>>,
    /// Celle qui se prépare.
    want: Mutex<Option<Care>>,
    busy: AtomicBool,
    part: AtomicU32,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Audio {
    /// Ce son amélioré, si c'est prêt.
    pub fn cared_ready(&self, care: &Care) -> Option<Arc<Audio>> {
        lock(&self.shelf.done).iter().find(|d| d.0 == *care).map(|d| d.1.clone())
    }

    /// Ce son amélioré ; en attendant, avec le réglage d'avant, ou tel quel.
    pub fn cared_near(self: &Arc<Self>, care: &Care) -> Arc<Audio> {
        let done = lock(&self.shelf.done);
        done.iter().find(|d| d.0 == *care).or(done.first()).map_or_else(|| self.clone(), |d| d.1.clone())
    }

    /// Ce son amélioré, préparé maintenant s'il ne l'est pas encore.
    pub fn cared(&self, care: &Care) -> Arc<Audio> {
        while self.shelf.busy.load(Relaxed) && *lock(&self.shelf.want) == Some(*care) {
            std::thread::sleep(Duration::from_millis(15));
        }
        self.cared_ready(care).unwrap_or_else(|| self.improve(care, &mut |_| true).expect("rien ne l'arrête"))
    }

    /// Prépare en tâche de fond ce que ce réglage demande. Un nouveau réglage arrête le travail en cours.
    pub fn tend(self: &Arc<Self>, care: Option<&Care>) {
        let all = care.filter(|c| !c.is_idle());
        let care = all.filter(|c| self.cared_ready(c).is_none());
        *lock(&self.shelf.want) = care.copied();
        if all.is_none() && self.duration() > LONG {
            lock(&self.shelf.done).clear();
        }
        if care.is_none() || self.shelf.busy.swap(true, Relaxed) {
            return;
        }
        self.shelf.part.store(0, Relaxed);
        let me = self.clone();
        std::thread::spawn(move || {
            loop {
                let Some(care) = *lock(&me.shelf.want) else { break };
                let told = &mut |x: f32| {
                    me.shelf.part.store(x.to_bits(), Relaxed);
                    *lock(&me.shelf.want) == Some(care)
                };
                if me.improve(&care, told).is_some() {
                    let mut want = lock(&me.shelf.want);
                    *want = want.filter(|w| *w != care);
                }
            }
            me.shelf.busy.store(false, Relaxed);
        });
    }

    /// Part déjà faite de la préparation. Rien quand il n'y a rien à attendre.
    pub fn tending(&self) -> Option<f32> {
        let busy = self.shelf.busy.load(Relaxed) && lock(&self.shelf.want).is_some();
        busy.then(|| f32::from_bits(self.shelf.part.load(Relaxed)))
    }

    fn improve(&self, care: &Care, told: &mut dyn FnMut(f32) -> bool) -> Option<Arc<Audio>> {
        let a = Arc::new(Audio::made(improve(&self.pcm, care, told)?));
        let mut done = lock(&self.shelf.done);
        done.retain(|d| d.0 != *care);
        done.insert(0, (*care, a.clone()));
        // Une longue conférence pèse lourd : une seule version à la fois.
        done.truncate(if self.duration() > LONG { 1 } else { 2 });
        Some(a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{Mix, Sound};
    use crate::model::{Aspect, Project};

    /// Une voix de synthèse : des syllabes à harmoniques, séparées de silences, avec un « s » de temps en temps.
    fn voice(secs: f32) -> Vec<f32> {
        let mut noise = hiss();
        let mut high = 0.0;
        let mut phase = 0.0f32;
        (0..(secs * RATE as f32) as usize)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                let (word, x) = ((t / 0.35) as usize, t % 0.35 / 0.35);
                let white = noise();
                let sharp = white - high;
                high = white;
                if word % 6 == 5 || x > 0.8 {
                    return 0.0;
                }
                let env = (x / 0.8 * std::f32::consts::PI).sin();
                if word % 6 == 2 {
                    return sharp * env * 0.05;
                }
                let hz = 120.0 + 30.0 * (t * 2.1).sin();
                phase = (phase + TAU * hz / RATE as f32) % TAU;
                (1..28).map(|k| (phase * k as f32).sin() / k as f32).sum::<f32>() * env * 0.12
            })
            .collect()
    }

    fn hiss() -> impl FnMut() -> f32 {
        let mut s = 0x2545_F491u32;
        move || {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            s as f32 / u32::MAX as f32 * 2.0 - 1.0
        }
    }

    fn pcm(v: &[f32]) -> Vec<[i16; 2]> {
        v.iter().map(|x| [(x * 32767.0) as i16; 2]).collect()
    }

    fn with(mut v: Vec<f32>, noise: f32) -> Vec<[i16; 2]> {
        let mut n = hiss();
        v.iter_mut().for_each(|x| *x += n() * noise);
        pcm(&v)
    }

    fn power(v: &[[i16; 2]], a: f32, b: f32) -> f32 {
        let part = &v[(a * RATE as f32) as usize..(b * RATE as f32) as usize];
        db(part.iter().map(|f| (f[0] as f32 / 32768.0).powi(2)).sum::<f32>() / part.len() as f32)
    }

    /// Part de `clean` retrouvée dans `v`, contre ce qui n'en est pas, en décibels.
    fn truth(clean: &[f32], v: &[[i16; 2]]) -> f32 {
        let x: Vec<f64> = v.iter().map(|f| f[0] as f64 / 32768.0).collect();
        let (dot, own) = clean.iter().zip(&x).fold((0.0, 0.0), |(d, o), (c, x)| (d + *c as f64 * x, o + (*c as f64).powi(2)));
        let a = dot / own;
        let off: f64 = clean.iter().zip(&x).map(|(c, x)| (x - a * *c as f64).powi(2)).sum();
        (10.0 * (a * a * own / off).log10()) as f32
    }

    const NOISE: Care = Care { noise: 0.7, ..Care::NONE };

    fn run(v: &[[i16; 2]], care: Care) -> Vec<[i16; 2]> {
        improve(v, &care, &mut |_| true).unwrap()
    }

    #[test]
    fn nothing_asked_nothing_changed() {
        let v = with(voice(2.0), 0.01);
        assert_eq!(run(&v, Care::NONE), v);
        // Une voix déjà propre ressort telle quelle.
        let clean = voice(6.0);
        assert!(truth(&clean, &run(&pcm(&clean), NOISE)) > 25.0);
    }

    #[test]
    fn the_noise_goes_and_the_voice_stays() {
        let clean = voice(12.0);
        let v = with(clean.clone(), 0.03);
        let out = run(&v, NOISE);
        assert_eq!(out.len(), v.len());
        // Un silence entre deux phrases : 1,75 s à 2,1 s.
        let (before, after) = (power(&v, 1.82, 2.04), power(&out, 1.82, 2.04));
        assert!(after < before - 18.0, "silence {before:.1} -> {after:.1} dB");
        let (was, is) = (truth(&clean, &v), truth(&clean, &out));
        assert!(is > was + 5.0, "voix {was:.1} -> {is:.1} dB");
        // Moitié moins fort, on garde davantage de l'ambiance.
        let half = run(&v, Care { noise: 0.3, ..Care::NONE });
        assert!((after + 5.0..before - 6.0).contains(&power(&half, 1.82, 2.04)));
    }

    #[test]
    fn a_noise_that_changes_is_followed() {
        let clean = voice(16.0);
        let mut n = hiss();
        // Quelqu'un ouvre la fenêtre au milieu.
        let v: Vec<f32> = clean.iter().enumerate().map(|(i, c)| c + n() * if i < RATE as usize * 8 { 0.004 } else { 0.03 }).collect();
        let v = pcm(&v);
        let out = run(&v, NOISE);
        let (before, after) = (power(&v, 14.42, 14.64), power(&out, 14.42, 14.64));
        assert!(after < before - 15.0, "{before:.1} -> {after:.1}");
    }

    #[test]
    fn a_room_that_rings_is_dried() {
        let clean = voice(12.0);
        // Un écho diffus de 0,8 s, fait d'un souffle qui s'éteint.
        let mut n = hiss();
        let echo: Vec<(usize, f32)> = (0..900).map(|_| ((n().abs() * 0.7 * RATE as f32) as usize + 200, n())).collect();
        let mut v = clean.clone();
        for (d, g) in echo {
            let g = g * 0.09 * 10f32.powf(-3.0 * d as f32 / RATE as f32 / 0.8);
            for i in d..v.len() {
                v[i] += clean[i - d] * g;
            }
        }
        let v = pcm(&v);
        assert!(listen(&Fourier::new(), &v).room > 0.45 && listen(&Fourier::new(), &pcm(&clean)).room < 0.35);
        let out = run(&v, Care { echo: 1.0, ..Care::NONE });
        // La traîne qui suit une phrase.
        let (before, after) = (power(&v, 1.85, 2.05), power(&out, 1.85, 2.05));
        assert!(after < before - 8.0, "traîne {before:.1} -> {after:.1}");
        // La voix elle-même ne perd presque rien.
        let (was, is) = (truth(&clean, &v), truth(&clean, &out));
        let (loud, left) = (power(&v, 4.2, 6.0), power(&out, 4.2, 6.0));
        assert!(is > was - 1.0 && left > loud - 2.5, "voix {was:.1} -> {is:.1}, niveau {loud:.1} -> {left:.1}");
    }

    #[test]
    fn a_muffled_voice_opens_and_a_sharp_s_softens() {
        let bright = |v: &[[i16; 2]]| {
            // Aigu contre grave, par simple différence.
            let hi: f32 = v.windows(2).map(|w| (w[1][0] as f32 - w[0][0] as f32).powi(2)).sum();
            db(hi) - db(v.iter().map(|f| (f[0] as f32).powi(2)).sum())
        };
        let mut low = 0.0;
        let dull: Vec<f32> = voice(12.0).iter().map(|x| { low += (x - low) * 0.08; low * 1.5 }).collect();
        let v = pcm(&dull);
        let out = run(&v, Care { clear: 1.0, ..Care::NONE });
        assert!(bright(&out) > bright(&v) + 1.0, "{} -> {}", bright(&v), bright(&out));
        // Un « s » trop fort : la troisième syllabe de chaque phrase.
        let mut v = voice(12.0);
        for (i, x) in v.iter_mut().enumerate() {
            if (i as f32 / RATE as f32 / 0.35) as usize % 6 == 2 {
                *x *= 6.0;
            }
        }
        let v = pcm(&v);
        let out = run(&v, Care { hiss: 1.0, ..Care::NONE });
        let (s, a) = (|v: &[[i16; 2]]| power(v, 4.97, 5.1), |v: &[[i16; 2]]| power(v, 5.32, 5.45));
        assert!(s(&out) < s(&v) - 5.0 && (a(&out) - a(&v)).abs() < 1.0, "{} -> {}, {} -> {}", s(&v), s(&out), a(&v), a(&out));
    }

    #[test]
    fn soft_and_loud_sentences_meet() {
        // Une phrase loin du micro, une autre trop près.
        let v: Vec<f32> = voice(24.0).iter().enumerate().map(|(i, x)| x * if i < RATE as usize * 12 { 0.12 } else { 1.6 }).collect();
        let v = pcm(&v);
        let out = run(&v, Care { level: 1.0, ..Care::NONE });
        let gap = |v: &[[i16; 2]]| power(v, 14.0, 22.0) - power(v, 2.0, 10.0);
        assert!(gap(&v) > 20.0 && gap(&out) < 6.0, "{} -> {}", gap(&v), gap(&out));
        let (all, _) = loudness(&weigh(&out)).unwrap();
        assert!((all - AIM).abs() < 1.0, "{all}");
        assert!(out.iter().flatten().all(|x| x.unsigned_abs() < 30_000));
        // Un silence ne devient pas du bruit.
        assert!(run(&vec![[1, -1]; RATE as usize * 3], Care::default()).iter().flatten().all(|x| x.unsigned_abs() < 200));
    }

    #[test]
    fn a_microphone_on_one_side_comes_to_the_middle() {
        let v: Vec<[i16; 2]> = pcm(&voice(4.0)).iter().map(|f| [0, f[1]]).collect();
        let out = run(&v, NOISE);
        assert!(out.iter().zip(&v).skip(4000).step_by(97).all(|(o, v)| o[0].abs_diff(o[1]) < 4 && o[1].abs_diff(v[1]) < 1500));
        assert!(out.iter().any(|f| f[0].unsigned_abs() > 2000));
        // Deux voix différentes restent chacune à leur place.
        let (a, b) = (voice(4.0), voice(5.0));
        let v: Vec<[i16; 2]> = a.iter().zip(&b[RATE as usize..]).map(|(a, b)| [(a * 32767.0) as i16, (b * 16384.0) as i16]).collect();
        let out = run(&v, NOISE);
        assert!(out.iter().zip(&v).step_by(97).all(|(o, v)| o[0].abs_diff(v[0]) < 1500 && o[1].abs_diff(v[1]) < 1500));
    }

    #[test]
    fn any_length_is_accepted() {
        for n in [0, 1, 5, HOP - 1, HOP, N, N + 1, STEP + 3, BLOCK * HOP - 7, (BLOCK + AHEAD) * HOP + 11] {
            let v: Vec<[i16; 2]> = (0..n).map(|i| [((i * 7919) % 20_000) as i16 - 10_000; 2]).collect();
            assert_eq!(run(&v, Care::default()).len(), n);
            let full = vec![[i16::MIN, i16::MAX]; n];
            assert_eq!(run(&full, Care { noise: 1.0, echo: 1.0, clear: 1.0, hiss: 1.0, level: 1.0 }).len(), n);
        }
        // On peut s'arrêter en route.
        assert!(improve(&pcm(&voice(3.0)), &Care::default(), &mut |x| x < 0.5).is_none());
    }

    #[test]
    fn a_project_plays_the_better_voice_and_keeps_the_original() {
        let raw = with(voice(3.0), 0.03);
        let mut p = Project::blank(Aspect::Wide);
        let (id, key) = (p.new_id(), p.new_id());
        let a = Audio::decode("voix", crate::audio::wav(&raw, RATE)).unwrap();
        p.sounds.push(Sound::new(id, key, &a, 0.0));
        p.audios.insert(key, Arc::new(a));
        p.sounds[0].start = 0.0;
        let quiet = |m: &Mix| {
            let mut out = vec![[0.0; 2]; RATE as usize / 5];
            m.read((1.83 * RATE as f64) as u64, &mut out);
            db(out.iter().map(|f| f[0] * f[0]).sum::<f32>() / out.len() as f32)
        };
        let before = quiet(&Mix::new(&p));
        p.care.insert(key, NOISE);
        // Pas encore prête : l'original s'entend.
        assert!((quiet(&Mix::ready(&p)) - before).abs() < 0.1);
        let a = p.audios[&key].clone();
        a.tend(p.care_of(key));
        assert!(a.tending().is_some());
        while a.cared_ready(&NOISE).is_none() {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(Mix::ready(&p) == Mix::new(&p) && quiet(&Mix::new(&p)) < before - 15.0);
        // Comparer avec l'original, sans toucher au réglage.
        assert!((quiet(&Mix::preview(&p, Some(key))) - before).abs() < 0.1);
        // Un autre réglage : on entend le précédent en attendant.
        p.care.insert(key, Care { noise: 0.2, ..NOISE });
        assert!(quiet(&Mix::ready(&p)) < before - 15.0);
        // Le réglage voyage avec le projet, le son d'origine aussi.
        let q = Project::from_json(&p.to_json().unwrap()).unwrap();
        assert!(q == p && q.audios[&key].pcm == a.pcm && q.care_of(key).unwrap().noise == 0.2);
        // Un réglage abîmé ou sans son ne gêne pas.
        p.care.insert(key, Care { noise: 7.0, echo: -1.0, ..Care::NONE });
        p.care.insert(999, NOISE);
        let q = Project::from_json(&p.to_json().unwrap()).unwrap();
        assert_eq!((q.care.len(), q.care[&key]), (1, Care { noise: 1.0, ..Care::NONE }));
        p.care.clear();
        assert!(!p.to_json().unwrap().contains("\"care\""));
    }
}
