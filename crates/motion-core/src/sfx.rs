//! Bruitages fabriqués par calcul : souffles, chocs, montées et petits sons. Aucun enregistrement, donc aucun
//! droit à demander. Chaque son connaît son moment fort, celui qui doit tomber juste sur l'image.

use crate::Within;
use std::f32::consts::{PI, TAU};

const RATE: f32 = 48_000.0;
/// Crête la plus haute d'un bruitage.
const TOP: f32 = 0.88;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sfx {
    Whoosh,
    LongWhoosh,
    Whip,
    Glitch,
    Impact,
    Punch,
    Drop,
    Metal,
    Riser,
    LongRiser,
    Suck,
    Click,
    Pop,
    Key,
    Ding,
    Alert,
    Fire,
    Paper,
    Shutter,
}

/// Un bruitage prêt à jouer, en 48 kHz stéréo.
pub struct Take {
    pub frames: Vec<[f32; 2]>,
    /// Instant de son moment fort, en secondes.
    pub hit: f64,
}

impl Sfx {
    pub const ALL: [Sfx; 19] = [
        Sfx::Whoosh,
        Sfx::LongWhoosh,
        Sfx::Whip,
        Sfx::Glitch,
        Sfx::Fire,
        Sfx::Paper,
        Sfx::Impact,
        Sfx::Punch,
        Sfx::Drop,
        Sfx::Metal,
        Sfx::Riser,
        Sfx::LongRiser,
        Sfx::Suck,
        Sfx::Click,
        Sfx::Shutter,
        Sfx::Pop,
        Sfx::Key,
        Sfx::Ding,
        Sfx::Alert,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Sfx::Whoosh => "Whoosh",
            Sfx::LongWhoosh => "Whoosh long",
            Sfx::Whip => "Balayage",
            Sfx::Glitch => "Glitch",
            Sfx::Impact => "Impact",
            Sfx::Punch => "Coup sec",
            Sfx::Drop => "Grave",
            Sfx::Metal => "Métal",
            Sfx::Riser => "Montée",
            Sfx::LongRiser => "Montée longue",
            Sfx::Suck => "Aspiration",
            Sfx::Click => "Clic",
            Sfx::Pop => "Pop",
            Sfx::Key => "Touche",
            Sfx::Ding => "Ding",
            Sfx::Alert => "Alerte info",
            Sfx::Fire => "Feu",
            Sfx::Paper => "Papier déchiré",
            Sfx::Shutter => "Déclic photo",
        }
    }

    pub fn group(self) -> &'static str {
        match self {
            Sfx::Whoosh | Sfx::LongWhoosh | Sfx::Whip | Sfx::Glitch | Sfx::Fire | Sfx::Paper => "Passages",
            Sfx::Impact | Sfx::Punch | Sfx::Drop | Sfx::Metal => "Impacts",
            Sfx::Riser | Sfx::LongRiser | Sfx::Suck => "Montées",
            _ => "Petits sons",
        }
    }

    pub fn render(self) -> Take {
        match self {
            Sfx::Whoosh => whoosh(&WHOOSH),
            Sfx::LongWhoosh => whoosh(&LONG_WHOOSH),
            Sfx::Whip => whoosh(&WHIP),
            Sfx::Glitch => glitch(),
            Sfx::Impact => impact(),
            Sfx::Punch => punch(),
            Sfx::Drop => drop_low(),
            Sfx::Metal => metal(),
            Sfx::Riser => riser(2.0, 21, 5.0, 14.0),
            Sfx::LongRiser => riser(4.0, 22, 3.0, 16.0),
            Sfx::Suck => suck(),
            Sfx::Click => click(),
            Sfx::Pop => pop(),
            Sfx::Key => key(),
            Sfx::Ding => ding(),
            Sfx::Alert => alert(),
            Sfx::Fire => fire(),
            Sfx::Paper => paper(),
            Sfx::Shutter => shutter(),
        }
    }
}

// ---------------------------------------------------------------- outils

/// Hasard toujours identique : un bruitage doit sonner pareil à chaque fois.
struct Rng(u32);

impl Rng {
    fn unit(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1 << 24) as f32
    }

    fn white(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }
}

/// Filtre à variable d'état : coupure et résonance peuvent changer à chaque échantillon.
#[derive(Default, Clone, Copy)]
struct Svf {
    a: f32,
    b: f32,
}

struct Bands {
    low: f32,
    band: f32,
    high: f32,
}

impl Svf {
    fn run(&mut self, x: f32, hz: f32, q: f32) -> Bands {
        let g = (PI * hz.clamp(10.0, 20_000.0) / RATE).tan();
        let k = 1.0 / q;
        let h = 1.0 / (1.0 + g * (g + k));
        let v3 = x - self.b;
        let v1 = h * (self.a + g * v3);
        let v2 = self.b + g * v1;
        self.a = 2.0 * v1 - self.a;
        self.b = 2.0 * v2 - self.b;
        // La bande passe à 1 au centre, quelle que soit la résonance.
        Bands { low: v2, band: v1 * k, high: x - k * v1 - v2 }
    }
}

/// Valeur lissée au hasard, qui change environ `hz` fois par seconde : un souffle n'est jamais régulier.
struct Drift {
    rng: Rng,
    from: f32,
    to: f32,
    x: f32,
    hz: f32,
}

impl Drift {
    fn new(seed: u32, hz: f32) -> Drift {
        let mut rng = Rng(seed);
        let (from, to) = (rng.white(), rng.white());
        Drift { rng, from, to, x: 0.0, hz }
    }

    fn next(&mut self) -> f32 {
        self.x += self.hz / RATE;
        if self.x >= 1.0 {
            self.x -= 1.0;
            (self.from, self.to) = (self.to, self.rng.white());
        }
        self.from + (self.to - self.from) * ease(self.x)
    }
}

/// Un salon ou un hangar : huit retards qui se renvoient le son, de plus en plus sourd.
struct Room {
    lines: [Vec<f32>; 8],
    at: [usize; 8],
    dull: [f32; 8],
    gain: [f32; 8],
    damp: f32,
    spread: [(Vec<f32>, usize); 4],
}

impl Room {
    /// `size` : 1 pour un hangar, 0,2 pour une petite pièce. `long` : secondes pour s'éteindre. `hz` : clarté.
    fn new(size: f32, long: f32, hz: f32) -> Room {
        let ms = [29.7, 37.1, 41.1, 43.7, 53.9, 61.7, 71.3, 79.1];
        let n = ms.map(|m: f32| ((m * size * RATE / 1000.0) as usize).max(17) | 1);
        Room {
            lines: n.map(|n| vec![0.0; n]),
            at: [0; 8],
            dull: [0.0; 8],
            gain: n.map(|n| 10f32.powf(-3.0 * n as f32 / (long * RATE))),
            damp: 1.0 - (-TAU * hz / RATE).exp(),
            spread: [142.0f32, 107.0, 379.0, 277.0].map(|n| (vec![0.0; ((n * size.max(0.3)) as usize).max(11)], 0)),
        }
    }

    fn run(&mut self, mut x: f32) -> [f32; 2] {
        for (line, at) in &mut self.spread {
            let d = line[*at];
            let v = x + d * 0.62;
            line[*at] = v;
            *at = (*at + 1) % line.len();
            x = d - v * 0.62;
        }
        let mut v = [0.0; 8];
        for i in 0..8 {
            self.dull[i] += (self.lines[i][self.at[i]] - self.dull[i]) * self.damp;
            v[i] = self.dull[i] * self.gain[i];
        }
        let mean = v.iter().sum::<f32>() / 4.0;
        for i in 0..8 {
            let n = self.lines[i].len();
            self.lines[i][self.at[i]] = x + v[i] - mean;
            self.at[i] = (self.at[i] + 1) % n;
        }
        [v[0] - v[2] + v[4] - v[6], v[1] - v[3] + v[5] - v[7]].map(|s| s * 0.5)
    }
}

/// Dent de scie sans repliement audible.
fn saw(phase: &mut f32, hz: f32) -> f32 {
    let d = hz / RATE;
    *phase = (*phase + d).fract();
    let t = *phase;
    let fix = if t < d {
        let u = t / d;
        u + u - u * u - 1.0
    } else if t > 1.0 - d {
        let u = (t - 1.0) / d;
        u * u + u + u + 1.0
    } else {
        0.0
    };
    2.0 * t - 1.0 - fix
}

fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// D'une fréquence à l'autre, comme l'oreille l'entend.
fn glide(a: f32, b: f32, x: f32) -> f32 {
    a * (b / a).powf(x.clamp(0.0, 1.0))
}

fn fade(t: f32, tau: f32) -> f32 {
    if t < 0.0 { 0.0 } else { (-t / tau).exp() }
}

/// De -1 (gauche) à 1 (droite), à puissance égale.
fn pan(x: f32, p: f32) -> [f32; 2] {
    let a = (p.clamp(-1.0, 1.0) + 1.0) * PI / 4.0;
    [x * a.cos() * 1.414, x * a.sin() * 1.414]
}

fn make(secs: f32, mut f: impl FnMut(f32) -> [f32; 2]) -> Vec<[f32; 2]> {
    (0..(secs * RATE) as usize).map(|i| f(i as f32 / RATE)).collect()
}

/// Force ressentie du passage le plus fort, sur un dixième de seconde, en décibels. L'oreille entend mal les
/// graves et mieux les aigus : pondération K de la norme UIT-R BS.1770.
pub fn loudness(v: &[[f32; 2]]) -> f32 {
    let mut out = vec![0.0f32; v.len()];
    for c in 0..2 {
        let (mut a, mut b) = ([0.0f64; 4], [0.0f64; 4]);
        for (o, x) in out.iter_mut().zip(v) {
            let y = biquad(&mut a, x[c] as f64, [1.53512485958697, -2.69169618940638, 1.19839281085285], [-1.69065929318241, 0.73248077421585]);
            let y = biquad(&mut b, y, [1.0, -2.0, 1.0], [-1.99004745483398, 0.99007225036621]);
            *o += (y * y) as f32;
        }
    }
    let n = (RATE / 10.0) as usize;
    let mut sum: f64 = 0.0;
    let mut best: f64 = 1e-12;
    for i in 0..out.len() {
        sum += out[i] as f64;
        if i >= n {
            sum -= out[i - n] as f64;
        }
        best = best.max(sum / n as f64);
    }
    -0.691 + 10.0 * best.log10() as f32
}

fn biquad(z: &mut [f64; 4], x: f64, b: [f64; 3], a: [f64; 2]) -> f64 {
    let y = b[0] * x + b[1] * z[0] + b[2] * z[1] - a[0] * z[2] - a[1] * z[3];
    *z = [x, z[0], y, z[2]];
    y
}

/// Met un son au volume voulu, sans saturer, sans composante continue ni claquement au bord.
/// `loud` : force ressentie visée, en décibels.
fn finish(mut v: Vec<[f32; 2]>, hit: f32, loud: f32) -> Take {
    // Rien sous 28 Hz : aucune enceinte ne le rend, et ce grave mangerait le volume.
    for c in 0..2 {
        let mut f = [Svf::default(); 2];
        for s in &mut v {
            s[c] = f[0].run(s[c], 28.0, 0.707).high;
            s[c] = f[1].run(s[c], 17_500.0, 0.707).low;
        }
    }
    // Un silence à la fin ne sert à rien.
    let top = v.iter().flatten().fold(0.0f32, |a, x| a.max(x.abs()));
    let end = v.iter().rposition(|s| s[0].abs().max(s[1].abs()) > top * 0.0012).map_or(0, |i| i + 1);
    v.truncate(end);
    let n = v.len();
    let (start, stop) = (12.min(n), ((0.012 * RATE) as usize).min(n / 4));
    for i in 0..start {
        let k = i as f32 / start as f32;
        v[i] = v[i].map(|x| x * k);
    }
    for i in 0..stop {
        let k = i as f32 / stop as f32;
        v[n - 1 - i] = v[n - 1 - i].map(|x| x * k);
    }
    let gain = 10f32.powf((loud - loudness(&v)) / 20.0);
    v.iter_mut().flatten().for_each(|x| *x *= gain);
    limit(&mut v);
    Take { frames: v, hit: hit as f64 }
}

/// Retient les crêtes en douceur : la baisse de volume commence un peu avant elles.
fn limit(v: &mut [[f32; 2]]) {
    let ahead = (0.0015 * RATE) as usize;
    let want: Vec<f32> = v.iter().map(|s| (TOP / s[0].abs().max(s[1].abs()).max(1e-9)).min(1.0)).collect();
    let back = 1.0 - (-1.0 / (0.06 * RATE)).exp();
    // Le plus bas de ce qui arrive, puis une moyenne sur la même durée : le volume est juste à la crête.
    let mut low = vec![1.0f32; v.len()];
    let mut g = 1.0f32;
    for i in 0..v.len() {
        let next = want[i..(i + ahead + 1).min(v.len())].iter().fold(1.0f32, |a, b| a.min(*b));
        g = if next < g { next } else { g + (next - g) * back };
        low[i] = g;
    }
    let mut sum = ahead as f32;
    for i in 0..v.len() {
        sum += low[i] - if i >= ahead { low[i - ahead] } else { 1.0 };
        let k = sum / ahead as f32;
        v[i] = v[i].map(|x| (x * k).within(-TOP, TOP));
    }
}

// ---------------------------------------------------------------- souffles

struct Wind {
    secs: f32,
    hit: f32,
    /// Hauteur du souffle au début, au plus fort, à la fin.
    hz: [f32; 3],
    q: f32,
    /// Montée et descente : plus c'est grand, plus c'est brusque.
    rise: f32,
    fall: f32,
    /// Part de grave et part d'air.
    body: f32,
    air: f32,
    width: f32,
    room: (f32, f32, f32),
    seed: u32,
}

const WHOOSH: Wind = Wind {
    secs: 1.3,
    hit: 0.34,
    hz: [210.0, 2300.0, 300.0],
    q: 1.35,
    rise: 2.6,
    fall: 5.2,
    body: 0.75,
    air: 0.2,
    width: 0.75,
    room: (0.45, 0.8, 0.16),
    seed: 11,
};

const LONG_WHOOSH: Wind = Wind {
    secs: 3.0,
    hit: 1.05,
    hz: [100.0, 1450.0, 130.0],
    q: 1.25,
    rise: 3.2,
    fall: 3.4,
    body: 1.0,
    air: 0.15,
    width: 0.85,
    room: (0.8, 1.6, 0.24),
    seed: 12,
};

const WHIP: Wind = Wind {
    secs: 0.7,
    hit: 0.15,
    hz: [600.0, 5000.0, 800.0],
    q: 1.8,
    rise: 2.2,
    fall: 9.0,
    body: 0.4,
    air: 0.22,
    width: 0.6,
    room: (0.3, 0.4, 0.12),
    seed: 13,
};

fn whoosh(w: &Wind) -> Take {
    let mut side = [w.seed, w.seed + 100].map(|s| {
        (Rng(s * 7919), [Svf::default(); 2], Svf::default(), Svf::default(), Drift::new(s * 31, 17.0), Drift::new(s * 57, 9.0))
    });
    let mut both = Rng(w.seed * 104_729);
    let mut room = Room::new(w.room.0, w.room.1, 5200.0);
    let v = make(w.secs, |t| {
        let up = (t / w.hit).min(1.0);
        let down = (t - w.hit).max(0.0);
        let amp = if t < w.hit { up.powf(w.rise) } else { (-down * w.fall).exp() };
        let hz = if t < w.hit { glide(w.hz[0], w.hz[1], up.powf(1.6)) } else { glide(w.hz[2], w.hz[1], (-down * w.fall * 0.7).exp()) };
        let common = both.white();
        let mut out = [0.0; 2];
        for (o, (rng, band, body, air, gust, bend)) in out.iter_mut().zip(&mut side) {
            // Un fond commun aux deux oreilles donne un centre, le reste donne la largeur.
            let n = common * 0.75 + rng.white() * 0.66;
            let hz = hz * (1.0 + 0.16 * bend.next());
            let first = band[0].run(n, hz, w.q).band;
            let main = band[1].run(first, hz * 1.12, w.q).band * 2.2;
            let low = body.run(n, hz * 0.3 + 60.0, 1.1).band * 1.5;
            let top = air.run(n, 5200.0, 0.7).high * 0.5;
            *o = (main + low * w.body + top * w.air * amp) * amp * (1.0 + 0.22 * gust.next());
        }
        // Il passe d'un côté à l'autre.
        let p = w.width * ((t - w.hit) * 2.4 / w.hit.max(0.2)).tanh();
        let (l, r) = (pan(1.0, p)[0], pan(1.0, p)[1]);
        let wet = room.run((out[0] + out[1]) * 0.5);
        [out[0] * l + wet[0] * w.room.2 * 6.0, out[1] * r + wet[1] * w.room.2 * 6.0]
    });
    finish(v, w.hit, if w.secs > 2.0 { -14.0 } else { -13.0 })
}

/// Des flammes qui montent d'un coup : un souffle grave qui ronfle, et du bois qui craque.
fn fire() -> Take {
    const HIT: f32 = 0.55;
    let mut side = [71u32, 171].map(|s| (Rng(s * 7919), [Svf::default(); 3], Drift::new(s * 31, 23.0), Drift::new(s * 57, 6.0)));
    let (mut both, mut sparks) = (Rng(71 * 104_729), Rng(8117));
    let mut room = Room::new(0.6, 0.9, 4200.0);
    // Chaque craquement : son départ, sa hauteur, sa force, son côté.
    let mut crack = (-1.0f32, 0.0f32, 0.0f32, 0.0f32);
    let mut bark = Svf::default();
    let v = make(2.4, |t| {
        let amp = if t < HIT { (t / HIT).powf(2.4) } else { (-(t - HIT) * 2.1).exp() };
        let hz = if t < HIT { glide(120.0, 900.0, (t / HIT).powf(1.4)) } else { glide(170.0, 900.0, (-(t - HIT) * 2.6).exp()) };
        let common = both.white();
        let mut out = [0.0; 2];
        for (o, (rng, f, flap, slow)) in out.iter_mut().zip(&mut side) {
            let n = common * 0.8 + rng.white() * 0.6;
            let roar = f[0].run(n, hz, 0.8).band * 2.0 + f[1].run(n, hz * 0.32 + 45.0, 1.0).band * 2.2;
            let air = f[2].run(n, 2600.0, 0.6).band * 0.4;
            // Une flamme bat : son souffle n'est jamais régulier.
            *o = (roar + air) * amp * (1.0 + 0.5 * flap.next()) * (1.0 + 0.25 * slow.next());
        }
        if sparks.unit() < 34.0 * (0.25 + amp) / RATE {
            crack = (t, 1500.0 + 3800.0 * sparks.unit(), 0.35 + 0.65 * sparks.unit().powi(2), sparks.white() * 0.7);
        }
        let u = t - crack.0;
        let snap = if crack.0 < 0.0 { 0.0 } else { bark.run(sparks.white(), crack.1, 1.6).band * fade(u, 0.0035) * crack.2 * 2.6 * (0.3 + 0.7 * amp) };
        let snap = pan(snap, crack.3);
        let wet = room.run((out[0] + out[1]) * 0.5 + (snap[0] + snap[1]) * 0.25);
        [0, 1].map(|c| out[c] + snap[c] + wet[c] * 0.9)
    });
    finish(v, HIT, -13.0)
}

/// Une feuille qu'on déchire d'un geste : des fibres qui cèdent l'une après l'autre, de plus en plus vite.
fn paper() -> Take {
    const HIT: f32 = 0.27;
    let mut rng = Rng(60_013);
    let mut f = [Svf::default(); 4];
    let mut hand = Drift::new(4409, 38.0);
    let mut room = Room::new(0.25, 0.22, 6500.0);
    let mut fiber = 0.0f32;
    let v = make(0.75, |t| {
        let pull = if t < HIT { 0.22 + 0.78 * (t / HIT).powf(1.7) } else { (-(t - HIT) * 11.0).exp() };
        let start = ease(t / 0.02);
        if rng.unit() < (420.0 + 1500.0 * pull) / RATE {
            fiber = 0.35 + 0.65 * rng.unit();
        }
        fiber *= 1.0 - 1.0 / (0.0011 * RATE);
        let n = rng.white();
        let hz = glide(1500.0, 3300.0, pull);
        let rip = f[0].run(n * fiber, hz, 0.9).band * 2.6 + f[1].run(n * fiber, hz * 2.3, 0.8).band * 1.3;
        // La feuille elle-même, qui plie.
        let sheet = f[2].run(n, 700.0, 0.8).band * 0.35 + f[3].run(n, 5200.0, 0.7).band * 0.16;
        let dry = (rip + sheet) * pull * start * (1.0 + 0.35 * hand.next());
        let wet = room.run(dry);
        let out = pan(dry, 0.5 * ((t - HIT) * 5.0).tanh());
        [0, 1].map(|c| out[c] + wet[c] * 0.4)
    });
    finish(v, HIT, -13.0)
}

/// Un signal numérique qui accroche : grains de bruit, bips et répétitions, tous sur la même grille.
fn glitch() -> Take {
    let step = 0.031;
    // Pour chaque pas : genre, hauteur, force, côté.
    let score: [(u8, f32, f32, f32); 17] = [
        (1, 1.0, 1.0, 0.0),
        (2, 1480.0, 0.7, -0.6),
        (1, 0.5, 0.75, 0.5),
        (0, 0.0, 0.0, 0.0),
        (3, 220.0, 0.9, 0.0),
        (3, 220.0, 0.8, 0.0),
        (2, 2960.0, 0.5, 0.7),
        (0, 0.0, 0.0, 0.0),
        (1, 0.25, 0.85, -0.4),
        (1, 0.25, 0.7, 0.4),
        (1, 0.25, 0.55, -0.4),
        (2, 740.0, 0.5, 0.3),
        (0, 0.0, 0.0, 0.0),
        (3, 110.0, 0.7, 0.0),
        (0, 0.0, 0.0, 0.0),
        (2, 4400.0, 0.3, -0.7),
        (1, 1.0, 0.28, 0.0),
    ];
    let mut rng = Rng(4242);
    let (mut held, mut wait, mut phase) = (0.0f32, 0.0f32, 0.0f32);
    let mut soft = [Svf::default(); 2];
    let mut thump = 0.0f32;
    let v = make(0.62, |t| {
        let i = (t / step) as usize;
        let u = t / step - i as f32;
        let (kind, tone, force, side) = score.get(i).copied().unwrap_or((0, 0.0, 0.0, 0.0));
        // Chaque grain a des bords nets, mais jamais assez pour claquer.
        let gate = (u * 22.0).min(1.0) * ((1.0 - u) * 9.0).min(1.0);
        let x = match kind {
            1 => {
                // Bruit dont la cadence est abaissée : le grain d'un vieux signal.
                wait += tone * 0.24;
                if wait >= 1.0 {
                    wait -= 1.0;
                    held = (rng.white() * 6.0).round() / 6.0;
                }
                held
            }
            2 => {
                phase = (phase + tone / RATE).fract();
                (TAU * phase).sin() * 0.8 + (TAU * phase * 2.0).sin() * 0.25
            }
            3 => {
                phase = (phase + tone / RATE).fract();
                ((TAU * phase).sin() * 3.0).tanh() * 0.7 + ((phase * 24.0).floor() / 12.0 - 1.0) * 0.3
            }
            _ => 0.0,
        };
        thump = (TAU * (58.0 * t + 1.6 * (1.0 - fade(t, 0.02)))).sin() * fade(t, 0.07);
        let s = pan(x * gate * force, side);
        [0, 1].map(|c| soft[c].run(s[c], 9000.0, 0.7).low + thump * 0.9)
    });
    finish(v, 0.005, -14.0)
}

// ---------------------------------------------------------------- chocs

fn impact() -> Take {
    let mut rng = Rng(501);
    let (mut crack, mut dust, mut dark) = (Svf::default(), Svf::default(), [Svf::default(); 2]);
    let mut room = Room::new(1.0, 2.6, 2600.0);
    let mut lean = [Svf::default(); 2];
    let (mut a, mut b) = (0.0f32, 0.0f32);
    let v = make(4.0, |t| {
        let n = rng.white();
        // Le corps : une peau énorme, dont la hauteur tombe d'un coup.
        a += TAU * (46.0 + 130.0 * fade(t, 0.035) + 40.0 * fade(t, 0.16)) / RATE;
        b += TAU * (92.0 + 210.0 * fade(t, 0.03)) / RATE;
        let skin = (a.sin() * 2.4 * fade(t, 0.55)).tanh() + b.sin() * 0.45 * fade(t, 0.16);
        // L'attaque et les médiums : c'est ce qu'on entend sur un téléphone.
        let snap = crack.run(n, glide(5200.0, 900.0, t / 0.05), 0.8).band * fade(t, 0.026) * 3.4;
        let debris = dust.run(n, glide(1700.0, 300.0, t / 0.5), 0.8).band * fade(t, 0.2) * 2.6;
        let dry = skin + snap + debris;
        let wet = room.run((snap * 1.2 + debris + skin * 0.35) * 0.8);
        // Les graves restent au centre : sinon ils flottent, et se perdent en mono.
        [0, 1].map(|c| dry + lean[c].run(dark[c].run(wet[c], 2200.0, 0.6).low, 150.0, 0.6).high * 2.6)
    });
    finish(v, 0.012, -8.5)
}

fn punch() -> Take {
    let mut rng = Rng(77);
    let (mut slap, mut chest) = (Svf::default(), Svf::default());
    let mut room = Room::new(0.22, 0.32, 4200.0);
    let mut a = 0.0f32;
    let v = make(0.8, |t| {
        let n = rng.white();
        a += TAU * (58.0 + 240.0 * fade(t, 0.013)) / RATE;
        let body = (a.sin() * 2.0 * fade(t, 0.075)).tanh();
        let slap = slap.run(n, glide(4200.0, 1400.0, t / 0.03), 0.9).band * fade(t, 0.011) * 3.0;
        let chest = chest.run(n, 420.0, 1.3).band * fade(t, 0.035) * 1.8;
        let dry = body + slap + chest;
        let wet = room.run(slap + chest + body * 0.3);
        [0, 1].map(|c| dry + wet[c] * 0.8)
    });
    finish(v, 0.008, -9.5)
}

/// Un grave qui s'enfonce. Ses harmoniques le font exister sur une petite enceinte.
fn drop_low() -> Take {
    let mut a = 0.0f32;
    let mut rng = Rng(90);
    let (mut warm, mut rub) = (Svf::default(), Svf::default());
    let v = make(2.6, |t| {
        a += TAU * glide(150.0, 33.0, (t / 1.7).powf(0.55)) / RATE;
        let env = ease(t / 0.012) * (1.0 - ease((t - 0.35) / 2.1));
        let x = (a.sin() * (4.5 - 2.5 * (t / 2.0).min(1.0))).tanh() + 0.3 * (2.0 * a).sin() + 0.2 * (3.0 * a).sin() + 0.14 * (5.0 * a).sin();
        let edge = rub.run(rng.white(), 1100.0, 0.8).band * fade(t, 0.03) * 1.6;
        let x = warm.run(x, glide(4200.0, 520.0, t / 1.6), 0.7).low * env + edge;
        [x, x]
    });
    finish(v, 0.02, -10.0)
}

fn metal() -> Take {
    // Une plaque : des hauteurs sans rapport simple entre elles, chacune doublée pour battre un peu.
    let modes = [
        (1.0f32, 0.55f32, 0.7f32),
        (1.483, 0.5, 0.8),
        (1.932, 0.7, 0.66),
        (2.546, 0.62, 0.72),
        (2.91, 0.5, 0.5),
        (3.31, 0.5, 0.62),
        (3.76, 0.55, 0.56),
        (4.27, 0.42, 0.42),
        (4.61, 0.45, 0.5),
        (5.23, 0.4, 0.36),
        (5.87, 0.42, 0.4),
        (6.68, 0.34, 0.3),
        (7.32, 0.34, 0.33),
        (8.51, 0.28, 0.24),
        (9.4, 0.28, 0.22),
        (10.9, 0.22, 0.17),
        (12.1, 0.2, 0.15),
        (14.6, 0.14, 0.1),
        (17.3, 0.1, 0.08),
    ];
    let mut rng = Rng(311);
    let set = modes.map(|(r, g, d)| (r, g, d, rng.white() * 0.8, rng.unit() * TAU, rng.unit() * TAU, 1.0 + 0.0022 * rng.unit()));
    let mut strike = Svf::default();
    let mut room = Room::new(0.9, 2.4, 4200.0);
    let mut low = 0.0f32;
    let v = make(3.8, |t| {
        let mut s = [0.0f32; 2];
        for (r, g, d, side, p, q, off) in set {
            // Frappée, la plaque est un instant plus tendue.
            let hz = 318.0 * r;
            let bend = t + 0.0009 * (1.0 - fade(t, 0.05)) * 0.6;
            let x = ((TAU * hz * bend + p).sin() + 0.8 * (TAU * hz * off * bend + q).sin()) * g * fade(t, d * 0.8);
            let x = pan(x, side);
            (s[0], s[1]) = (s[0] + x[0], s[1] + x[1]);
        }
        let hit = strike.run(rng.white(), 3100.0, 0.7).band * fade(t, 0.012) * 11.0;
        low += TAU * (52.0 + 90.0 * fade(t, 0.03)) / RATE;
        let boom = (low.sin() * 1.8 * fade(t, 0.28)).tanh() * 2.1;
        let grow = ease(t / 0.0015);
        let dry = [0, 1].map(|c| s[c] * grow * 0.36 + hit + boom);
        let wet = room.run((dry[0] + dry[1]) * 0.35);
        [0, 1].map(|c| dry[c] + wet[c] * 0.55)
    });
    finish(v, 0.008, -10.5)
}

// ---------------------------------------------------------------- montées

/// Tout grimpe, hauteur, clarté, force et battement, puis s'arrête net au moment fort.
fn riser(secs: f32, seed: u32, slow: f32, fast: f32) -> Take {
    let mut side = [seed, seed + 50].map(|s| (Rng(s * 7331), [Svf::default(); 2], Svf::default(), [0.0f32, 0.31, 0.67]));
    let mut room = Room::new(0.8, 1.3, 5000.0);
    let mut beat = 0.0f32;
    let v = make(secs + 1.3, |t| {
        let x = (t / secs).min(1.0);
        // Coupé net : le vide qui suit fait la place au titre ou à l'impact.
        let on = 1.0 - ease((t - secs) / 0.035);
        let amp = (0.05 + 0.95 * x.powf(2.1)) * ease(t / 0.15) * on;
        beat += glide(slow, fast, x) / RATE;
        let throb = 1.0 - (0.12 + 0.4 * x) * (0.5 + 0.5 * (TAU * beat).cos());
        let hz = glide(320.0, 7600.0, x.powf(1.25));
        let note = glide(98.0, 392.0, x.powf(1.5));
        let mut out = [0.0; 2];
        for (c, (o, (rng, wind, tone, phase))) in out.iter_mut().zip(&mut side).enumerate() {
            let n = rng.white();
            let w = wind[0].run(n, hz, 1.6).band * 1.9 + wind[1].run(n, hz * 0.42, 1.0).band * 0.9;
            // Trois cordes légèrement désaccordées, différentes à gauche et à droite.
            let off = if c == 0 { [1.0, 1.006, 1.4983] } else { [0.9965, 1.0031, 1.5021] };
            let s: f32 = phase.iter_mut().zip(off).map(|(p, k)| saw(p, note * k)).sum();
            let s = tone.run(s, glide(240.0, 5200.0, x.powf(1.4)), 0.9).low * 0.34;
            *o = (w * 0.8 + s) * amp * throb;
        }
        let wet = room.run((out[0] + out[1]) * 0.5);
        [0, 1].map(|c| out[c] + wet[c] * 0.8)
    });
    finish(v, secs, -12.0)
}

/// L'écho d'un choc joué à l'envers : tout est avalé vers le moment fort.
fn suck() -> Take {
    let secs = 1.25;
    let mut rng = Rng(613);
    let mut room = Room::new(0.9, 2.1, 7800.0);
    let (mut hiss, mut core) = (Svf::default(), Svf::default());
    let mut low = 0.0f32;
    // L'écho met un instant à s'établir : cet instant-là est jeté.
    let skip = 0.05;
    let mut v = make(secs + skip, |t| {
        let n = rng.white();
        let burst = hiss.run(n, 3600.0, 0.6).band * fade(t, 0.03) * 2.0 + core.run(n, 520.0, 0.9).band * fade(t, 0.06) * 2.4;
        let u = (t - skip).max(0.0);
        low += TAU * glide(58.0, 190.0, u / secs) / RATE;
        let wet = room.run(burst);
        let tail = (1.0 - ease(u / secs)) * fade(u, 0.6);
        [0, 1].map(|c| (wet[c] * 2.4 + low.sin() * 0.2 * fade(u, 0.25)) * tail)
    });
    v.drain(..(skip * RATE) as usize);
    v.reverse();
    finish(v, secs - 0.012, -12.5)
}

// ---------------------------------------------------------------- petits sons

/// Un petit objet frappé : quelques résonances courtes (hauteur, force, durée) et un soupçon de bruit.
fn knock(t: f32, modes: &[(f32, f32, f32)]) -> f32 {
    if t < 0.0 {
        return 0.0;
    }
    modes.iter().map(|(hz, g, d)| (TAU * hz * t).sin() * g * fade(t, *d)).sum()
}

fn click() -> Take {
    let mut rng = Rng(9);
    let (mut a, mut b) = (Svf::default(), Svf::default());
    let mut room = Room::new(0.2, 0.12, 6000.0);
    let v = make(0.3, |t| {
        let n = rng.white();
        // Appui, puis relâchement plus léger.
        let down = knock(t, &[(1650.0, 0.55, 0.0055), (2850.0, 0.5, 0.004), (4700.0, 0.32, 0.0026), (420.0, 0.35, 0.007)])
            + a.run(n, 3800.0, 0.8).band * fade(t, 0.0018) * 1.5;
        let u = t - 0.082;
        let up = knock(u, &[(2150.0, 0.3, 0.004), (3600.0, 0.26, 0.003)]) + b.run(n, 4600.0, 0.8).band * fade(u, 0.0014) * 0.7;
        let dry = down + up * 0.6;
        let wet = room.run(dry);
        [0, 1].map(|c| dry + wet[c] * 0.35)
    });
    finish(v, 0.002, -21.0)
}

/// Un appareil photo : le miroir se lève, le rideau passe, puis tout retombe.
fn shutter() -> Take {
    let mut rng = Rng(83);
    let mut f = [Svf::default(); 3];
    let mut room = Room::new(0.3, 0.2, 5600.0);
    let v = make(0.5, |t| {
        let n = rng.white();
        let mirror = knock(t, &[(310.0, 0.7, 0.012), (1240.0, 0.5, 0.006), (2900.0, 0.36, 0.0035)]) + f[0].run(n, 2700.0, 0.7).band * fade(t, 0.005) * 2.2;
        let u = t - 0.034;
        let blade = f[1].run(n, 5400.0, 0.9).band * fade(u, 0.011) * 0.9;
        let u = t - 0.098;
        let back = knock(u, &[(255.0, 0.62, 0.014), (980.0, 0.42, 0.007), (2300.0, 0.26, 0.004)]) + f[2].run(n, 2100.0, 0.7).band * fade(u, 0.007) * 1.7;
        let dry = mirror + blade + back * 0.8;
        let wet = room.run(dry);
        [0, 1].map(|c| dry + wet[c] * 0.4)
    });
    finish(v, 0.003, -15.0)
}

/// Une bulle : la hauteur bondit pendant que le son s'éteint.
fn pop() -> Take {
    let mut a = 0.0f32;
    let mut rng = Rng(19);
    let mut lips = Svf::default();
    let mut room = Room::new(0.2, 0.14, 5000.0);
    let v = make(0.35, |t| {
        a += TAU * (310.0 + 780.0 * (1.0 - fade(t, 0.022))) / RATE;
        let env = ease(t / 0.004) * fade(t - 0.004, 0.026).max(if t < 0.004 { 1.0 } else { 0.0 });
        let x = (a.sin() + 0.18 * (2.0 * a).sin()) * env + lips.run(rng.white(), 1500.0, 0.9).band * fade(t, 0.004) * 0.7;
        let wet = room.run(x);
        [0, 1].map(|c| x + wet[c] * 0.3)
    });
    finish(v, 0.01, -17.0)
}

/// Une touche de machine à écrire : le doigt, le marteau, puis le chariot.
fn key() -> Take {
    let mut rng = Rng(29);
    let (mut a, mut b) = (Svf::default(), Svf::default());
    let mut room = Room::new(0.25, 0.2, 5200.0);
    let v = make(0.4, |t| {
        let n = rng.white();
        let hammer = knock(t, &[(210.0, 0.9, 0.018), (540.0, 0.6, 0.012), (1320.0, 0.5, 0.009), (2740.0, 0.42, 0.011), (4150.0, 0.25, 0.007)])
            + a.run(n, 3300.0, 0.7).band * fade(t, 0.004) * 2.0;
        let u = t - 0.047;
        let rest = knock(u, &[(330.0, 0.3, 0.012), (1750.0, 0.2, 0.007), (3400.0, 0.12, 0.005)]) + b.run(n, 2400.0, 0.8).band * fade(u, 0.005) * 0.5;
        let dry = hammer + rest * 0.7;
        let wet = room.run(dry);
        [0, 1].map(|c| dry + wet[c] * 0.4)
    });
    finish(v, 0.003, -17.0)
}

fn ding() -> Take {
    // Lame de métal : les rapports d'une barre libre, plus l'octave du résonateur.
    let bar = [(1.0f32, 1.0f32, 0.62f32), (2.0, 0.22, 0.4), (2.756, 0.34, 0.2), (5.404, 0.16, 0.07), (8.933, 0.06, 0.03)];
    let mut rng = Rng(39);
    let mut felt = Svf::default();
    let mut room = Room::new(0.7, 1.7, 6000.0);
    let v = make(3.0, |t| {
        let note = |t: f32, hz: f32| {
            let grow = ease(t / 0.0012);
            let s = [0.0f32, 0.0007].map(|off| {
                bar.iter().map(|(r, g, d)| (TAU * hz * r * (1.0 + off) * t).sin() * g * fade(t, *d)).sum::<f32>() * grow
            });
            if t < 0.0 { [0.0; 2] } else { s }
        };
        let (a, b) = (note(t, 1174.66), note(t - 0.085, 1760.0));
        let tap = felt.run(rng.white(), 2600.0, 0.8).band * fade(t, 0.003) * 0.5;
        let dry = [0, 1].map(|c| a[c] + b[c] * 0.6 + tap);
        let wet = room.run((dry[0] + dry[1]) * 0.5);
        [0, 1].map(|c| dry[c] + wet[c] * 0.55)
    });
    finish(v, 0.0, -15.0)
}

/// Trois notes pressées, la dernière tenue : l'annonce d'une nouvelle importante.
fn alert() -> Take {
    // Début, durée, hauteur de base, force.
    let notes = [(0.0f32, 0.1f32, 220.0f32, 0.7f32), (0.15, 0.1, 220.0, 0.78), (0.3, 0.62, 293.66, 1.0)];
    // Fondamentale, quinte, octave, chacune doublée.
    let voices = [(0.5f32, 0.8f32), (1.0, 1.0), (1.004, 0.9), (1.4983, 0.62), (2.0, 0.55), (2.007, 0.45), (3.0, 0.2)];
    let mut phase = [[0.0f32; 7]; 2];
    let mut lip = [Svf::default(); 2];
    let mut drum = [0.0f32; 3];
    let mut skin = Svf::default();
    let mut rng = Rng(49);
    let mut room = Room::new(0.85, 1.7, 4200.0);
    let v = make(3.0, |t| {
        let (at, long, hz, force) = *notes.iter().rev().find(|n| t >= n.0).unwrap();
        let u = t - at;
        let gate = ease(u / 0.007) * if u < long { 1.0 - 0.25 * (u / long) } else { 0.75 * fade(u - long, 0.09) };
        // Un cuivre s'éclaircit en attaquant puis s'assombrit.
        let bright = 700.0 + 3600.0 * force * ease(u / 0.02) * (0.35 + 0.65 * fade(u, 0.13));
        let mut out = [0.0; 2];
        for c in 0..2 {
            let s: f32 = phase[c].iter_mut().zip(voices).map(|(p, (k, g))| {
                let wide = if c == 0 { 1.0011 } else { 0.9989 };
                saw(p, hz * k * wide) * g
            }).sum();
            out[c] = (lip[c].run(s, bright, 0.9).low * 0.5).tanh() * gate * force;
        }
        let mut boom = 0.0;
        for (i, (at, _, _, force)) in notes.iter().enumerate() {
            let u = t - at;
            if u >= 0.0 {
                drum[i] += TAU * (73.4 + 70.0 * fade(u, 0.025)) / RATE;
                boom += (drum[i].sin() * 1.6).tanh() * fade(u, if i == 2 { 0.34 } else { 0.08 }) * force;
                boom += skin.run(rng.white(), 1900.0, 0.8).band * fade(u, 0.008) * 0.9 * force / 3.0;
            }
        }
        let wet = room.run((out[0] + out[1]) * 0.5 + boom * 0.25);
        [0, 1].map(|c| out[c] * 0.85 + boom * 0.8 + wet[c] * 0.6)
    });
    finish(v, 0.305, -11.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(v: &[[f32; 2]]) -> f32 {
        v.iter().flatten().map(|x| x * x).sum::<f32>()
    }

    #[test]
    fn every_sound_is_clean_and_always_the_same() {
        for s in Sfx::ALL {
            let (a, b) = (s.render(), s.render());
            let name = s.label();
            assert_eq!(a.frames, b.frames, "{name}");
            assert!(a.frames.iter().flatten().all(|x| x.is_finite() && x.abs() <= TOP), "{name}");
            // Ni claquement au bord, ni composante continue.
            let (first, last) = (a.frames[0], a.frames[a.frames.len() - 1]);
            assert!(first.iter().chain(&last).all(|x| x.abs() < 0.01), "{name}");
            let mean = a.frames.iter().map(|x| (x[0] + x[1]) as f64).sum::<f64>() / a.frames.len() as f64;
            assert!(mean.abs() < 0.001, "{name} : {mean}");
            // Lisible sur une seule enceinte.
            let mono: f32 = a.frames.iter().map(|x| (x[0] + x[1]).powi(2) / 2.0).sum();
            assert!(mono > level(&a.frames) * 0.47, "{name}");
        }
    }

    #[test]
    fn the_strong_moment_is_where_the_sound_says() {
        for s in Sfx::ALL {
            let t = s.render();
            let n = (RATE * 0.02) as usize;
            let force: Vec<f32> = t.frames.chunks(n).map(level).collect();
            let best = force.iter().fold(0.0f32, |a, b| a.max(*b));
            let at = (t.hit * RATE as f64) as usize / n;
            // Autour de ce moment, le son est à peu près aussi fort qu'il le sera jamais.
            let here = force[at.saturating_sub(2)..(at + 4).min(force.len())].iter().fold(0.0f32, |a, b| a.max(*b));
            assert!(here > best * 0.5, "{} : {here} contre {best}", s.label());
            assert!(t.hit < t.frames.len() as f64 / RATE as f64, "{}", s.label());
        }
    }

    #[test]
    fn sounds_of_a_group_feel_equally_loud() {
        for s in Sfx::ALL {
            let (lo, hi) = match s.group() {
                "Petits sons" => (-22.0, -11.0),
                "Impacts" => (-13.0, -8.0),
                _ => (-15.0, -11.0),
            };
            let l = loudness(&s.render().frames);
            assert!((lo..=hi).contains(&l), "{} : {l}", s.label());
        }
    }

    #[test]
    fn low_sounds_still_exist_on_a_phone() {
        for s in Sfx::ALL {
            let mut v = s.render().frames;
            let all = loudness(&v);
            for c in 0..2 {
                let mut f = Svf::default();
                v.iter_mut().for_each(|x| x[c] = f.run(x[c], 350.0, 0.7).high);
            }
            assert!(loudness(&v) > all - 12.0, "{} : {} contre {all}", s.label(), loudness(&v));
        }
    }
}
