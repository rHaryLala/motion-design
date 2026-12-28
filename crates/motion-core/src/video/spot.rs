//! Suivre un petit morceau d'image, d'une image à la suivante. On compare toujours à l'aspect de départ, en
//! cherchant du flou au net sa place, sa taille et son inclinaison : une erreur ne s'ajoute donc pas à la précédente.

use crate::Within;
/// Demi-côté du morceau regardé, en proportion du plus grand côté de l'image, et ce qu'on essaie s'il est trop uni.
const REACH: f32 = 0.018;
/// Au moins autant de points de l'image, pour qu'il reste de quoi comparer dans une petite vidéo.
const LEAST: f32 = 12.0;
const WIDER: [f32; 4] = [1.0, 1.5, 2.25, 3.4];
/// Pente moyenne, dans la direction la moins marquée, qui suffit à se repérer.
const GRIP: f32 = 14.0;
/// Sous un ciel gris ou dans l'ombre, tout est pâle : cela suffit encore, bien au-dessus du grain de l'image.
const PALE: f32 = 1.0;
/// Points comparés sur un côté : pour chercher, pour s'approcher, pour finir.
const FAR: usize = 13;
const NEAR: usize = 21;
const FINE: usize = 41;
/// Ressemblance à partir de laquelle l'aspect de départ sert toujours, et celle où l'objet n'est plus là.
const SURE: f32 = 0.8;
const DOUBT: f32 = 0.6;
/// Pour retrouver un objet perdu, il faut mieux : tout le décor autour est candidat.
const BACK: f32 = 0.87;
/// Baisse, par rapport à d'habitude, qui dit que quelque chose passe devant.
const DROP: f32 = 0.1;
/// Nombre d'images sur lequel se juge « d'habitude ».
const USUAL: f32 = 5.0;
/// Différence de ressemblance entre deux moitiés de l'objet, quand l'une est couverte.
const UNEVEN: f32 = 0.3;
/// Grain d'une image compressée : deux surfaces unies se ressemblent malgré lui.
const GRAIN: f32 = 9.0;

/// Une image en clarté, puis de moitié en moitié.
pub struct Gray {
    pub(super) levels: Vec<Plane>,
}

pub(super) struct Plane {
    pub(super) w: usize,
    pub(super) h: usize,
    pub(super) v: Vec<u8>,
}

/// Place de l'objet, en points de l'image, et ce qu'est devenu son aspect.
#[derive(Clone, Copy, Debug, PartialEq)]
struct State {
    x: f32,
    y: f32,
    /// Grossissement et rotation depuis l'aspect de départ : `(a, b)` = taille × (cosinus, sinus).
    a: f32,
    b: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Step {
    pub x: f32,
    pub y: f32,
    /// Taille par rapport à celle du départ.
    pub scale: f32,
    pub seen: bool,
}

/// Aspect d'un objet, relevé sur une grille de points autour de lui.
#[derive(Clone)]
struct Look {
    far: Vec<f32>,
    near: Vec<f32>,
    fine: Vec<f32>,
}

pub struct Spot {
    reach: f32,
    /// Faux sur une surface unie : rien n'y montre un mouvement.
    grip: bool,
    now: State,
    /// Déplacement d'une image à la suivante, un peu lissé.
    speed: (f32, f32),
    look: Look,
    /// Aspect sur la dernière image sûre.
    last: Look,
    /// Ressemblance habituelle.
    usual: f32,
    /// Dernière place où rien ne le gênait, le déplacement d'alors, et les images passées depuis.
    clear: (State, (f32, f32), usize),
    /// Images passées sans le voir.
    lost: usize,
}

impl Plane {
    fn half(&self) -> Plane {
        let (w, h) = (self.w / 2, self.h / 2);
        let mut v = Vec::with_capacity(w * h);
        for y in 0..h {
            let (a, b) = (&self.v[y * 2 * self.w..][..w * 2], &self.v[(y * 2 + 1) * self.w..][..w * 2]);
            v.extend(a.chunks_exact(2).zip(b.chunks_exact(2)).map(|(a, b)| {
                ((a[0] as u16 + a[1] as u16 + b[0] as u16 + b[1] as u16 + 2) / 4) as u8
            }));
        }
        Plane { w, h, v }
    }

    /// Clarté entre quatre points. Hors de l'image, celle du bord.
    pub(super) fn at(&self, x: f32, y: f32) -> f32 {
        let (x, y) = (x.within(0.0, self.w as f32 - 1.001), y.within(0.0, self.h as f32 - 1.001));
        let (i, j) = (x as usize, y as usize);
        let (u, v) = (x - i as f32, y - j as f32);
        let k = j * self.w + i;
        let p = |k: usize| self.v[k] as f32;
        let (a, b) = (p(k) + (p(k + 1) - p(k)) * u, p(k + self.w) + (p(k + self.w + 1) - p(k + self.w)) * u);
        a + (b - a) * v
    }
}

impl Gray {
    pub fn new(w: usize, h: usize, v: Vec<u8>) -> Gray {
        let mut levels = vec![Plane { w, h, v }];
        while let Some(l) = levels.last().filter(|l| l.w.min(l.h) >= 16) {
            levels.push(l.half());
        }
        Gray { levels }
    }

    fn long(&self) -> f32 {
        self.levels[0].w.max(self.levels[0].h) as f32
    }

    pub fn size(&self) -> (f32, f32) {
        (self.levels[0].w as f32, self.levels[0].h as f32)
    }

    fn holds(&self, x: f32, y: f32) -> bool {
        let l = &self.levels[0];
        (0.0..l.w as f32).contains(&x) && (0.0..l.h as f32).contains(&y)
    }

    /// Réduction dont les points sont espacés d'à peu près `step`, et combien elle en saute.
    pub(super) fn level(&self, step: f32) -> (&Plane, f32) {
        let k = (step.max(1.0).log2().round() as usize).min(self.levels.len() - 1);
        (&self.levels[k], (1 << k) as f32)
    }
}

impl State {
    fn scale(&self) -> f32 {
        self.a.hypot(self.b)
    }

    /// Place, dans l'image, du point (`u`, `v`) de la grille : de -1 à 1 autour de l'objet.
    fn place(&self, reach: f32, u: f32, v: f32) -> (f32, f32) {
        (self.x + reach * (self.a * u - self.b * v), self.y + reach * (self.b * u + self.a * v))
    }
}

/// Points d'une grille de `n` de côté, et leur poids : le milieu compte plus que les bords, où passe le décor.
fn grid(n: usize) -> impl Iterator<Item = (f32, f32, f32)> {
    let at = move |i: usize| i as f32 / (n - 1) as f32 * 2.0 - 1.0;
    (0..n * n).map(move |i| {
        let (u, v) = (at(i % n), at(i / n));
        (u, v, (-2.0 * (u * u + v * v)).exp())
    })
}

/// Clarté autour de l'objet. Hors de l'image : pas de réponse.
fn sample(img: &Gray, s: &State, reach: f32, n: usize) -> Vec<f32> {
    let (l, k) = img.level(2.0 * reach * s.scale() / (n - 1) as f32);
    let one = |(u, v, _)| {
        let (x, y) = s.place(reach, u, v);
        if img.holds(x, y) { l.at((x + 0.5) / k - 0.5, (y + 0.5) / k - 0.5) } else { f32::NAN }
    };
    grid(n).map(one).collect()
}

/// Ressemblance de deux relevés, de -1 à 1. Une lumière qui change n'y fait rien.
fn alike(a: &[f32], b: &[f32], n: usize) -> f32 {
    alike_where(a, b, n, |_, _| true)
}

/// Écart de ressemblance entre deux moitiés opposées. Un objet qui se cache reste intact d'un côté.
fn uneven(a: &[f32], b: &[f32], n: usize) -> f32 {
    let half = |f: fn(f32, f32) -> bool| alike_where(a, b, n, f);
    let (x, y) = (half(|u, _| u < 0.0) - half(|u, _| u > 0.0), half(|_, v| v < 0.0) - half(|_, v| v > 0.0));
    x.abs().max(y.abs())
}

fn alike_where(a: &[f32], b: &[f32], n: usize, part: impl Fn(f32, f32) -> bool) -> f32 {
    let mut m = [0.0f32; 6];
    let mut all = 0.0;
    for ((x, y), (u, v, w)) in a.iter().zip(b).zip(grid(n)) {
        if !part(u, v) {
            continue;
        }
        all += w;
        if !x.is_nan() && !y.is_nan() {
            let add = [1.0, *x, *y, x * x, y * y, x * y];
            m.iter_mut().zip(add).for_each(|(m, v)| *m += w * v);
        }
    }
    if m[0] < all * 0.4 {
        return -1.0;
    }
    let [_, x, y, xx, yy, xy] = m.map(|v| v / m[0]);
    let (vx, vy, c) = ((xx - x * x).max(0.0) + GRAIN, (yy - y * y).max(0.0) + GRAIN, xy - x * y + GRAIN);
    c / (vx * vy).sqrt()
}

impl Look {
    fn new(img: &Gray, s: &State, reach: f32) -> Look {
        let [far, near, fine] = [FAR, NEAR, FINE].map(|n| sample(img, s, reach, n));
        Look { far, near, fine }
    }

    /// Pente moyenne dans la direction la moins marquée : une surface unie, ou un simple bord, n'en a pas.
    /// D'abord brute, puis sans la part du grain : entre deux points, un vrai dégradé double quand l'écart double,
    /// pas le grain.
    fn grip(&self, reach: f32) -> (f32, f32) {
        let (t, n) = (&self.near, NEAR);
        let step = 2.0 * reach / (n - 1) as f32;
        let (mut raw, mut clean, mut all) = ([0.0f32; 3], [0.0f32; 3], 0.0);
        for (i, (_, _, w)) in grid(n).enumerate() {
            let (x, y) = (i % n, i / n);
            if x == 0 || y == 0 || x == n - 1 || y == n - 1 {
                continue;
            }
            let side = |d: usize| (t[i] - t[i - d], t[i + d] - t[i]);
            let ((a, b), (c, d)) = (side(1), side(n));
            if (a + b + c + d).is_nan() {
                continue;
            }
            let (xx, yy, xy) = ((a + b).powi(2), (c + d).powi(2), (a + b) * (c + d));
            let add = [xx, yy, xy].map(|v| v / 4.0);
            let less = [xx - (a * a + b * b) / 2.0, yy - (c * c + d * d) / 2.0, xy].map(|v| v / 3.0);
            raw.iter_mut().zip(add).for_each(|(m, v)| *m += w * v);
            clean.iter_mut().zip(less).for_each(|(m, v)| *m += w * v);
            all += w;
        }
        let least = |[xx, yy, xy]: [f32; 3]| (xx + yy) / 2.0 - ((xx - yy) / 2.0).hypot(xy);
        let k = f32::max(all, 1e-3) * step * step;
        (least(raw) / k, least(clean) / k)
    }
}

/// Résout un petit système symétrique. Rien s'il n'a pas de réponse nette.
fn solve(mut m: [[f32; 7]; 6]) -> Option<[f32; 6]> {
    for i in 0..6 {
        let p = (i..6).max_by(|a, b| m[*a][i].abs().total_cmp(&m[*b][i].abs()))?;
        m.swap(i, p);
        if m[i][i].abs() < 1e-6 {
            return None;
        }
        for j in i + 1..6 {
            let k = m[j][i] / m[i][i];
            let row = m[i];
            m[j].iter_mut().zip(row).for_each(|(v, r)| *v -= k * r);
        }
    }
    let mut x = [0.0; 6];
    for i in (0..6).rev() {
        x[i] = (m[i][6] - (i + 1..6).map(|j| m[i][j] * x[j]).sum::<f32>()) / m[i][i];
    }
    Some(x)
}

impl Spot {
    /// Se pose sur le point (`x`, `y`) de l'image.
    pub fn new(img: &Gray, x: f32, y: f32) -> Spot {
        let now = State { x, y, a: 1.0, b: 0.0 };
        let all = WIDER.map(|k| {
            let reach = (img.long() * REACH).max(LEAST) * k;
            let look = Look::new(img, &now, reach);
            (look.grip(reach), reach, look)
        });
        // Le plus serré qui se reconnaît ; à défaut, le plus large.
        let i = all.iter().position(|a| a.0.0 >= GRIP).or_else(|| all.iter().position(|a| a.0.1 >= PALE));
        let (_, reach, look) = all.into_iter().nth(i.unwrap_or(WIDER.len() - 1)).unwrap();
        Spot { reach, grip: i.is_some(), now, speed: (0.0, 0.0), last: look.clone(), look, usual: 1.0, clear: (now, (0.0, 0.0), 0), lost: 0 }
    }

    /// Cherche l'objet sur l'image suivante.
    pub fn next(&mut self, img: &Gray) -> Step {
        let guess = State { x: self.now.x + self.speed.0, y: self.now.y + self.speed.1, ..self.now };
        let away = |s: &State| (s.x - guess.x).hypot(s.y - guess.y) / self.reach;
        let near = |s: State| self.judge(img, &self.look, s);
        let mut best = near(guess);
        if best.1 < 0.9 && self.grip {
            // Il a pu accélérer ; perdu, il a pu s'arrêter derrière ce qui le cache.
            let wide = self.reach * if self.lost == 0 { 2.5 } else { (1.0 + 0.1 * self.lost as f32).min(3.0) };
            for s in self.seek(img, guess, wide).into_iter().map(near) {
                // Ailleurs, un air de ressemblance ne suffit pas.
                if away(&s.0) < 0.5 && s.1 > best.1 + 0.02 || s.1 > SURE.max(best.1 + 0.1) {
                    best = s;
                }
            }
        }
        let mut found = self.finish(img, &self.look, best);
        let usual = self.usual;
        if self.lost == 0 && found.1 < SURE {
            // Il a changé d'aspect depuis le départ : on repart du dernier sûr, sauf si quelque chose le couvre.
            let fresh = self.finish(img, &self.last, self.judge(img, &self.last, found.0));
            let split = uneven(&self.last.near, &sample(img, &found.0, self.reach, NEAR), NEAR);
            if fresh.1 >= 0.9 && found.1 >= usual - DROP && split < UNEVEN {
                (self.look, found) = (self.last.clone(), fresh);
                self.usual = fresh.1;
            }
        }
        let (s, like) = found;
        let calm = (s.scale() / self.now.scale() - 1.0).abs() < 0.2;
        let enough = if self.lost == 0 { DOUBT } else { BACK };
        if !img.holds(s.x, s.y) || !calm || like < enough {
            // Il continue sans doute comme avant d'être gêné.
            let (old, v, n) = self.clear;
            let k = (n + 1) as f32;
            (self.now, self.speed) = (State { x: old.x + v.0 * k, y: old.y + v.1 * k, ..old }, v);
            (self.clear.2, self.lost) = (n + 1, self.lost + 1);
            return self.step(false);
        }
        let moved = (s.x - self.now.x, s.y - self.now.y);
        if self.lost > 0 {
            // La prévision a son erreur : le trajet depuis la perte est plus juste.
            let (old, _, n) = self.clear;
            let k = (n + 1) as f32;
            self.speed = ((s.x - old.x) / k, (s.y - old.y) / k);
        } else if self.grip {
            let mix = |old: f32, new: f32| old * 0.3 + new * 0.7;
            self.speed = (mix(self.speed.0, moved.0), mix(self.speed.1, moved.1));
        }
        self.usual += (like - self.usual) / USUAL;
        (self.now, self.lost) = (s, 0);
        if like >= SURE && like >= self.usual - DROP {
            self.last = Look::new(img, &s, self.reach);
        }
        let clear = like >= self.usual - 0.04;
        self.clear = if clear { (s, self.speed, 0) } else { (self.clear.0, self.clear.1, self.clear.2 + 1) };
        self.step(true)
    }

    /// Ajuste la place, et dit à quel point l'objet s'y reconnaît.
    fn judge(&self, img: &Gray, look: &Look, s: State) -> (State, f32) {
        let s = self.settle(img, &look.near, NEAR, s);
        (s, alike(&look.near, &sample(img, &s, self.reach, NEAR), NEAR))
    }

    /// Même chose sur l'image nette.
    fn finish(&self, img: &Gray, look: &Look, rough: (State, f32)) -> (State, f32) {
        let s = self.settle(img, &look.fine, FINE, rough.0);
        let like = alike(&look.near, &sample(img, &s, self.reach, NEAR), NEAR);
        if like < rough.1 - 0.03 { rough } else { (s, like) }
    }

    fn step(&self, seen: bool) -> Step {
        Step { x: self.now.x, y: self.now.y, scale: self.now.scale(), seen }
    }

    /// Endroits où l'aspect de l'objet se retrouve à peu près, du plus ressemblant au moins ressemblant.
    fn seek(&self, img: &Gray, from: State, wide: f32) -> Vec<State> {
        let step = 2.0 * self.reach * from.scale() / (FAR - 1) as f32;
        let n = (wide / step).ceil() as i32;
        let mut all: Vec<(f32, State)> = Vec::new();
        for (i, j) in (-n..=n).flat_map(|j| (-n..=n).map(move |i| (i, j))) {
            let s = State { x: from.x + i as f32 * step, y: from.y + j as f32 * step, ..from };
            if i * i + j * j <= n * n && img.holds(s.x, s.y) {
                all.push((alike(&self.look.far, &sample(img, &s, self.reach, FAR), FAR), s));
            }
        }
        all.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut out: Vec<State> = Vec::new();
        for (_, s) in all {
            if out.iter().all(|o| (o.x - s.x).hypot(o.y - s.y) > self.reach * 0.6) {
                out.push(s);
            }
            if out.len() == 4 {
                break;
            }
        }
        out
    }

    /// Ajuste place, taille et rotation jusqu'à ce que l'image ressemble au mieux à l'aspect cherché.
    fn settle(&self, img: &Gray, look: &[f32], n: usize, from: State) -> State {
        let r = self.reach;
        let (l, k) = img.level(2.0 * r * from.scale() / (n - 1) as f32);
        let at = |x: f32, y: f32| l.at((x + 0.5) / k - 0.5, (y + 0.5) / k - 0.5);
        let mut s = from;
        // Clarté de l'image = gain × aspect + décalage.
        let (mut gain, mut lift, mut noise) = (1.0f32, 0.0f32, f32::MAX);
        for turn in 0..14 {
            let mut m = [[0.0f32; 7]; 6];
            let (mut sum, mut all) = (0.0, 0.0);
            for ((u, v, w), t) in grid(n).zip(look) {
                let (x, y) = s.place(r, u, v);
                if t.is_nan() || !img.holds(x, y) {
                    continue;
                }
                let (gx, gy) = ((at(x + k, y) - at(x - k, y)) / (2.0 * k), (at(x, y + k) - at(x, y - k)) / (2.0 * k));
                let e = at(x, y) - gain * t - lift;
                // Ce qui ne ressemble à rien de connu, comme un poteau qui passe, compte moins.
                let w = w / (1.0 + (e / noise).powi(2));
                (sum, all) = (sum + w * e.abs(), all + w);
                let g = [gx, gy, r * (gx * u + gy * v), r * (gy * u - gx * v), -t, -1.0];
                for i in 0..6 {
                    (0..6).for_each(|j| m[i][j] += w * g[i] * g[j]);
                    m[i][6] -= w * g[i] * e;
                }
            }
            if all < 1e-3 {
                break;
            }
            noise = (sum / all * 2.5).max(6.0);
            // D'une image à l'autre, la taille et l'inclinaison changent peu.
            let still = if self.grip { 0.02 } else { 2.0 };
            let firm = [still * all, still * all, 40.0 * all, 40.0 * all, 1e-3 * all, 1e-4 * all];
            let back = [s.x - from.x, s.y - from.y, s.a - from.a, s.b - from.b, 0.0, 0.0];
            for i in 0..6 {
                m[i][i] += firm[i];
                m[i][6] -= firm[i] * back[i];
            }
            let Some(d) = solve(m) else { break };
            let long = d[0].hypot(d[1]);
            let cap = (r * 0.5 / long.max(1e-6)).min(1.0);
            (s.x, s.y) = (s.x + d[0] * cap, s.y + d[1] * cap);
            (s.a, s.b) = (s.a + d[2].clamp(-0.1, 0.1), s.b + d[3].clamp(-0.1, 0.1));
            (gain, lift) = ((gain + d[4]).clamp(0.2, 5.0), lift + d[5]);
            if (s.x - from.x).hypot(s.y - from.y) > r * 1.5 {
                return from;
            }
            if turn > 2 && long < 0.01 {
                break;
            }
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 640;
    const H: usize = 360;

    /// Texture douce et sans répétition, de 0 à 255.
    fn cloth(w: usize, h: usize, seed: u32, grain: f32) -> Vec<f32> {
        let dot = |i: i32, j: i32| {
            let n = (i.wrapping_mul(374_761_393) ^ j.wrapping_mul(668_265_263)) as u32 ^ seed.wrapping_mul(69_069);
            let n = (n ^ n >> 13).wrapping_mul(1_274_126_177);
            ((n ^ n >> 16) % 1024) as f32 / 1023.0
        };
        let one = |x: f32, y: f32| {
            let (i, j) = (x.floor(), y.floor());
            let ease = |t: f32| t * t * (3.0 - 2.0 * t);
            let (u, v) = (ease(x - i), ease(y - j));
            let (i, j) = (i as i32, j as i32);
            let row = |j| dot(i, j) + (dot(i + 1, j) - dot(i, j)) * u;
            row(j) + (row(j + 1) - row(j)) * v
        };
        let at = |k: usize| {
            let (x, y) = ((k % w) as f32, (k / w) as f32);
            255.0 * (one(x / grain, y / grain) * 0.6 + one(x / grain * 3.3, y / grain * 3.3) * 0.4)
        };
        (0..w * h).map(at).collect()
    }

    struct World {
        back: Vec<f32>,
        thing: Vec<f32>,
        other: Vec<f32>,
        /// Côté de l'objet, en points de sa texture.
        side: usize,
    }

    /// Où est l'objet, sa taille, son inclinaison en degrés, et d'où est vu le décor.
    #[derive(Clone, Copy)]
    struct Pose {
        x: f32,
        y: f32,
        size: f32,
        turn: f32,
        back: (f32, f32),
        light: f32,
        /// Part d'un autre aspect.
        other: f32,
    }

    impl Default for Pose {
        fn default() -> Pose {
            Pose { x: 320.0, y: 180.0, size: 30.0, turn: 0.0, back: (0.0, 0.0), light: 1.0, other: 0.0 }
        }
    }

    const BW: usize = W + 400;

    impl World {
        fn new() -> World {
            let side = 64;
            World { back: cloth(BW, H + 200, 1, 26.0), thing: cloth(side, side, 7, 14.0), other: cloth(side, side, 9, 14.0), side }
        }

        fn draw(&self, p: Pose, seed: u32, over: impl Fn(f32, f32) -> Option<f32>) -> Gray {
            let bilinear = |t: &[f32], w: usize, x: f32, y: f32| {
                let h = t.len() / w;
                let (x, y) = (x.within(0.0, w as f32 - 1.001), y.within(0.0, h as f32 - 1.001));
                let (i, j, u, v) = (x as usize, y as usize, x.fract(), y.fract());
                let row = |j: usize| t[j * w + i] * (1.0 - u) + t[j * w + i + 1] * u;
                row(j) * (1.0 - v) + row(j + 1) * v
            };
            let (s, c) = p.turn.to_radians().sin_cos();
            let mut n = seed.wrapping_mul(2_654_435_761) | 1;
            let v = (0..W * H).map(|k| {
                let (x, y) = ((k % W) as f32, (k / W) as f32);
                let (dx, dy) = ((x - p.x) / p.size, (y - p.y) / p.size);
                let (u, w) = (dx * c + dy * s, dy * c - dx * s);
                // Bord adouci, comme à la prise de vue.
                let edge = ((0.5 - u.abs().max(w.abs())) * p.size + 0.5).clamp(0.0, 1.0);
                let back = bilinear(&self.back, BW, x + 200.0 + p.back.0, y + 100.0 + p.back.1) * 0.55 + 20.0;
                let g = self.side as f32;
                let own = |t: &[f32]| bilinear(t, self.side, (u + 0.5) * g, (w + 0.5) * g);
                let own = if edge > 0.0 { own(&self.thing) * (1.0 - p.other) + own(&self.other) * p.other } else { 0.0 };
                let v = over(x, y).unwrap_or(back + (own - back) * edge);
                n ^= n << 13;
                n ^= n >> 17;
                n ^= n << 5;
                (v * p.light + (n % 1000) as f32 / 1000.0 * 5.0 - 2.5).clamp(0.0, 255.0) as u8
            });
            Gray::new(W, H, v.collect())
        }
    }

    /// Suit l'objet le long d'un trajet. Rend, à chaque image, l'écart avec la vraie place et ce qu'il en dit.
    fn follow(n: usize, at: impl Fn(usize) -> Pose, over: impl Fn(usize, f32, f32) -> Option<f32>) -> Vec<(f32, Step)> {
        let w = World::new();
        let p = at(0);
        let mut s = Spot::new(&w.draw(p, 1, |x, y| over(0, x, y)), p.x, p.y);
        let one = |k: usize| {
            let p = at(k);
            let r = s.next(&w.draw(p, k as u32 + 1, |x, y| over(k, x, y)));
            ((r.x - p.x).hypot(r.y - p.y), r)
        };
        (1..n).map(one).collect()
    }

    fn worst(r: &[(f32, Step)]) -> f32 {
        assert!(r.iter().all(|r| r.1.seen), "perdu à {:?}", r.iter().position(|r| !r.1.seen));
        r.iter().map(|r| r.0).fold(0.0, f32::max)
    }

    #[test]
    fn a_small_fast_thing_is_followed() {
        let at = |k: usize| Pose { x: 40.0 + 12.0 * k as f32, y: 180.0 + 60.0 * (k as f32 / 9.0).sin(), size: 16.0, ..Pose::default() };
        let r = follow(46, at, |_, _, _| None);
        assert!(worst(&r) < 1.0, "{}", worst(&r));
    }

    #[test]
    fn a_still_thing_does_not_tremble() {
        let r = follow(30, |_| Pose::default(), |_, _, _| None);
        let mean = |f: fn(&Step) -> f32| r.iter().map(|r| f(&r.1)).sum::<f32>() / r.len() as f32;
        let (mx, my) = (mean(|s| s.x), mean(|s| s.y));
        let shake = r.iter().map(|r| (r.1.x - mx).hypot(r.1.y - my)).fold(0.0, f32::max);
        assert!(shake < 0.1 && worst(&r) < 0.2, "{shake} {}", worst(&r));
    }

    #[test]
    fn a_thing_that_turns_and_grows_is_followed() {
        let at = |k: usize| {
            let t = k as f32 / 60.0;
            Pose { x: 200.0 + 240.0 * t, y: 180.0, size: 30.0 * (1.0 + t), turn: 90.0 * t, back: (60.0 * t, 0.0), ..Pose::default() }
        };
        let r = follow(61, at, |_, _, _| None);
        assert!(worst(&r) < 1.5, "{}", worst(&r));
        let scale = r.last().unwrap().1.scale;
        assert!((1.85..2.15).contains(&scale), "{scale}");
    }

    #[test]
    fn a_falling_light_changes_nothing() {
        let at = |k: usize| Pose { x: 150.0 + 4.0 * k as f32, light: 1.0 - 0.5 * k as f32 / 40.0, ..Pose::default() };
        let r = follow(41, at, |_, _, _| None);
        assert!(worst(&r) < 0.6, "{}", worst(&r));
    }

    #[test]
    fn a_thing_behind_a_post_is_lost_then_found() {
        for step in [1.0, 3.0, 6.0] {
            let at = |k: usize| Pose { x: 150.0 + step * k as f32, ..Pose::default() };
            let post = |_: usize, x: f32, _: f32| (x - 320.0).abs().lt(&28.0).then_some(120.0);
            let r = follow((330.0 / step) as usize, at, post);
            for (k, (gap, s)) in r.iter().enumerate() {
                let x = at(k + 1).x;
                // Entier d'un côté ou de l'autre du poteau, il est vu, et au bon endroit.
                if (x - 320.0).abs() > 28.0 + 24.0 {
                    assert!(s.seen && *gap < 1.0, "à {x} : {s:?} {gap}");
                }
                if (x - 320.0).abs() < 8.0 {
                    assert!(!s.seen, "à {x} : {s:?}");
                }
                assert!(!s.seen || *gap < 4.0, "à {x} : {s:?} {gap}");
            }
        }
    }

    #[test]
    fn a_thing_that_slowly_changes_is_still_followed() {
        let at = |k: usize| Pose { x: 150.0 + 3.0 * k as f32, other: k as f32 / 90.0, ..Pose::default() };
        let r = follow(91, at, |_, _, _| None);
        assert!(worst(&r) < 3.0, "{}", worst(&r));
    }

    #[test]
    fn a_thing_that_leaves_is_lost_for_good() {
        let at = |k: usize| Pose { x: 560.0 + 5.0 * k as f32, ..Pose::default() };
        let r = follow(60, at, |_, _, _| None);
        assert!(r[..10].iter().all(|r| r.1.seen && r.0 < 1.0));
        assert!(r[20..].iter().all(|r| !r.1.seen), "{:?}", r[20..].iter().find(|r| r.1.seen));
    }

    #[test]
    fn another_scene_is_never_taken_for_the_thing() {
        let other = cloth(BW, H + 200, 5, 26.0);
        let over = |k: usize, x: f32, y: f32| (k >= 10).then(|| other[(y as usize) * BW + x as usize]);
        let r = follow(60, |_| Pose::default(), over);
        assert!(r[..9].iter().all(|r| r.1.seen));
        assert!(r[9..].iter().all(|r| !r.1.seen), "{:?}", r[9..].iter().position(|r| r.1.seen));
    }

    #[test]
    fn a_plain_wall_does_not_move() {
        let r = follow(40, |_| Pose::default(), |_, _, _| Some(200.0));
        assert!(worst(&r) < 0.5, "{}", worst(&r));
    }

    #[test]
    fn a_grainy_wall_does_not_move_either() {
        let grain = |k: usize, x: f32, y: f32| {
            let n = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263) ^ (k as u32).wrapping_mul(2_147_001_325);
            let n = (n ^ n >> 13).wrapping_mul(1_274_126_177);
            Some(120.0 + ((n ^ n >> 16) % 1000) as f32 / 1000.0 * 14.0 - 7.0)
        };
        let r = follow(60, |_| Pose::default(), grain);
        assert!(worst(&r) < 1.0, "{}", worst(&r));
    }

    #[test]
    fn a_thing_in_the_shade_is_followed() {
        let at = |k: usize| {
            let k = k as f32;
            Pose { x: 120.0 + 5.0 * k, y: 180.0 - k, size: 24.0 + 0.1 * k, light: 0.13, back: (5.0 * k, -k), ..Pose::default() }
        };
        let r = follow(60, at, |_, _, _| None);
        assert!(worst(&r) < 1.0, "{}", worst(&r));
    }

    #[test]
    fn a_point_near_the_edge_is_followed() {
        let at = |k: usize| Pose { x: 6.0 + 3.0 * k as f32, y: 8.0, ..Pose::default() };
        let r = follow(30, at, |_, _, _| None);
        assert!(worst(&r) < 1.0, "{}", worst(&r));
    }
}
