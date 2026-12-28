//! De combien le décor a bougé entre deux images : la transformation d'un plan vu par une caméra qui se déplace,
//! trouvée en superposant directement les deux images, du flou au net.

use super::spot::Gray;

/// Points gardés dans chaque case de l'image, et nombre de cases en largeur.
const CELLS: usize = 40;
const EACH: usize = 2;
/// Plus petit côté long où l'on commence.
const COARSE: usize = 80;
const ROUNDS: usize = 10;

/// Transformation du plan, en proportion de la largeur, depuis le milieu de l'image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Homo(pub [f64; 9]);

impl Homo {
    pub const SAME: Homo = Homo([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);

    pub fn map(&self, x: f64, y: f64) -> (f64, f64) {
        let m = &self.0;
        let w = m[6] * x + m[7] * y + m[8];
        let w = if w.abs() < 1e-6 { 1e-6 } else { w };
        ((m[0] * x + m[1] * y + m[2]) / w, (m[3] * x + m[4] * y + m[5]) / w)
    }

    /// `self` après `o`.
    pub fn after(&self, o: &Homo) -> Homo {
        let (a, b) = (&self.0, &o.0);
        Homo(std::array::from_fn(|i| (0..3).map(|k| a[i / 3 * 3 + k] * b[k * 3 + i % 3]).sum())).tidy()
    }

    pub fn back(&self) -> Homo {
        let m = &self.0;
        let c = |a: usize, b: usize, c: usize, d: usize| m[a] * m[d] - m[b] * m[c];
        Homo([c(4, 5, 7, 8), c(2, 1, 8, 7), c(1, 2, 4, 5), c(5, 3, 8, 6), c(0, 2, 6, 8), c(2, 0, 5, 3), c(3, 4, 6, 7), c(1, 0, 7, 6), c(0, 1, 3, 4)]).tidy()
    }

    fn tidy(self) -> Homo {
        let k = if self.0[8].abs() < 1e-12 { 1.0 } else { self.0[8] };
        Homo(self.0.map(|v| v / k))
    }

    /// La même, entre des points d'images larges de `w` et hautes de `h`.
    pub fn pixels(&self, w: usize, h: usize) -> Homo {
        let (w, h) = (w as f64, h as f64);
        let from = Homo([1.0 / w, 0.0, -0.5, 0.0, 1.0 / w, -0.5 * h / w, 0.0, 0.0, 1.0]);
        let to = Homo([w, 0.0, 0.5 * w, 0.0, w, 0.5 * h, 0.0, 0.0, 1.0]);
        to.after(&self.after(&from))
    }

    /// Déplacement moyen des coins, en proportion de la largeur.
    pub fn far(&self, o: &Homo, tall: f64) -> f64 {
        let at = |x: f64, y: f64| {
            let (a, b) = (self.map(x, y), o.map(x, y));
            (a.0 - b.0).hypot(a.1 - b.1)
        };
        [(-0.4, -0.4), (0.4, -0.4), (-0.4, 0.4), (0.4, 0.4)].iter().map(|(x, y)| at(*x, y * tall)).sum::<f64>() / 4.0
    }
}

/// Déplacement, rotation et agrandissement, dans les mêmes unités.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sim {
    /// Taille × (cosinus, sinus).
    pub a: f64,
    pub b: f64,
    pub x: f64,
    pub y: f64,
}

impl Sim {
    pub const SAME: Sim = Sim { a: 1.0, b: 0.0, x: 0.0, y: 0.0 };

    pub fn map(&self, x: f64, y: f64) -> (f64, f64) {
        (self.a * x - self.b * y + self.x, self.b * x + self.a * y + self.y)
    }

    /// `self` après `o`.
    pub fn after(&self, o: &Sim) -> Sim {
        let (x, y) = self.map(o.x, o.y);
        Sim { a: self.a * o.a - self.b * o.b, b: self.b * o.a + self.a * o.b, x, y }
    }

    pub fn back(&self) -> Sim {
        let k = 1.0 / (self.a * self.a + self.b * self.b).max(1e-12);
        let (a, b) = (self.a * k, -self.b * k);
        Sim { a, b, x: -(a * self.x - b * self.y), y: -(b * self.x + a * self.y) }
    }

    /// La même, faite par une caméra qui tourne au lieu de glisser. `bow` : 1 / (focale en largeurs d'image)². Nul, rien
    /// ne change.
    pub fn bent(&self, bow: f64) -> Homo {
        let (p, q) = (-bow * self.x, -bow * self.y);
        Homo([self.a, -self.b, self.x, self.b, self.a, self.y, p * self.a + q * self.b, q * self.a - p * self.b, 1.0])
    }
}

/// Points où l'on compare deux transformations, en part de la largeur, et leur carré moyen.
const GRID: [f64; 5] = [-0.4, -0.2, 0.0, 0.2, 0.4];
pub const SPREAD: f64 = 0.08;

impl Homo {
    /// Déplacement, rotation et agrandissement qui s'en approchent le plus sur une image haute de `tall` largeurs.
    pub fn sim(&self, tall: f64) -> Sim {
        let (mut x, mut y, mut a, mut b, mut all) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for (u, v) in GRID.iter().flat_map(|v| GRID.map(|u| (u, v * tall))) {
            let (p, q) = self.map(u, v);
            (x, y) = (x + p / 25.0, y + q / 25.0);
            (a, b) = (a + u * p + v * q, b + u * q - v * p);
            all += u * u + v * v;
        }
        Sim { a: a / all, b: b / all, x, y }
    }
}

struct Dot {
    x: f32,
    y: f32,
    v: f32,
    /// Ce que la clarté y change quand la transformation bouge un peu.
    slope: [f32; 8],
    weight: f32,
}

/// Image de référence, prête à être superposée à d'autres.
pub struct Anchor {
    /// Du plus flou au plus net : combien de fois réduit de moitié, et ses points.
    levels: Vec<(usize, Vec<Dot>)>,
}

/// Une superposition, et ce qu'elle vaut.
#[derive(Clone, Copy, Debug)]
pub struct Fit {
    /// De la référence vers l'image.
    pub to: Homo,
    /// Part des points bien superposés, et part de ceux qui se voient encore.
    pub good: f32,
    pub seen: f32,
}

impl Anchor {
    /// `weight` : ce que compte un point, donné en points de la plus grande taille. Nul là où le décor est caché.
    pub fn new(g: &Gray, weight: impl Fn(f32, f32) -> f32) -> Anchor {
        let (fw, fh) = g.size();
        let mut levels = Vec::new();
        for (rank, l) in g.levels.iter().enumerate().filter(|l| l.1.w.max(l.1.h) >= COARSE && l.1.w.min(l.1.h) > 12).rev() {
            let k = (1 << rank) as f32;
            let cell = (l.w.max(l.h) as f32 / CELLS as f32).max(2.0);
            let (nx, ny) = ((l.w as f32 / cell).ceil() as usize, (l.h as f32 / cell).ceil() as usize);
            let mut best: Vec<[(f32, u32); EACH]> = vec![[(0.0, 0); EACH]; nx * ny];
            for y in 2..l.h - 2 {
                for x in 2..l.w - 2 {
                    let i = y * l.w + x;
                    let v = |i: usize| l.v[i] as f32;
                    let s = (v(i + 1) - v(i - 1)).abs() + (v(i + l.w) - v(i - l.w)).abs();
                    let c = &mut best[(y as f32 / cell) as usize * nx + (x as f32 / cell) as usize];
                    if s > c[EACH - 1].0 {
                        c[EACH - 1] = (s, i as u32);
                        c.sort_by(|a, b| b.0.total_cmp(&a.0));
                    }
                }
            }
            let w = fw / k;
            let dots = best.iter().flatten().filter(|b| b.0 > 3.0).filter_map(|b| {
                let (i, j) = (b.1 as usize % l.w, b.1 as usize / l.w);
                let weight = weight((i as f32 + 0.5) * k, (j as f32 + 0.5) * k);
                if weight <= 0.0 {
                    return None;
                }
                let v = |i: usize, j: usize| l.v[j * l.w + i] as f32;
                let (gx, gy) = ((v(i + 1, j) - v(i - 1, j)) * 0.5 * w, (v(i, j + 1) - v(i, j - 1)) * 0.5 * w);
                let (x, y) = ((i as f32 + 0.5) / w - 0.5, (j as f32 + 0.5 - fh / k / 2.0) / w);
                let slope = [gx * x, gx * y, gx, gy * x, gy * y, gy, -x * (gx * x + gy * y), -y * (gx * x + gy * y)];
                Some(Dot { x, y, v: v(i, j), slope, weight })
            });
            levels.push((rank, dots.collect()));
        }
        Anchor { levels }
    }

    /// Superpose cette référence à `g`, en partant de `guess`. `weight` : comme pour la référence, dans l'image `g`.
    pub fn fit(&self, g: &Gray, guess: Homo, weight: impl Fn(f32, f32) -> f32) -> Fit {
        self.settle(g, guess, usize::MAX, |x, y, _| weight(x, y))
    }

    /// La même chose, sans regarder plus flou que `top` moitiés. `weight` connaît aussi le point de la référence, en
    /// proportion de la largeur depuis le milieu.
    fn settle(&self, g: &Gray, guess: Homo, top: usize, weight: impl Fn(f32, f32, (f32, f32)) -> f32) -> Fit {
        let (fw, fh) = g.size();
        let mut to = guess;
        let (mut gain, mut base) = (1.0f64, 0.0f64);
        let mut fit = Fit { to, good: 0.0, seen: 0.0 };
        for (rank, dots) in self.levels.iter().filter(|l| l.0 <= top) {
            let Some(l) = g.levels.get(*rank) else { continue };
            let scale = (1 << rank) as f32;
            let (w, h) = (fw / scale, fh / scale);
            let all: f32 = dots.iter().map(|d| d.weight).sum();
            let mut found: Vec<(f32, f32, &Dot)> = Vec::with_capacity(dots.len());
            for round in 0..ROUNDS {
                let mut look = |to: &Homo, gain: f64, base: f64| {
                    found.clear();
                    let m = to.0.map(|v| v as f32);
                    for d in dots {
                        let z = m[6] * d.x + m[7] * d.y + m[8];
                        if z < 0.05 {
                            continue;
                        }
                        let x = ((m[0] * d.x + m[1] * d.y + m[2]) / z + 0.5) * w;
                        let y = (m[3] * d.x + m[4] * d.y + m[5]) / z * w + h / 2.0;
                        if x < 1.0 || y < 1.0 || x > w - 2.0 || y > h - 2.0 {
                            continue;
                        }
                        let k = d.weight * weight(x * scale, y * scale, (d.x, d.y));
                        if k > 0.0 {
                            found.push((l.at(x - 0.5, y - 0.5) - (gain as f32 * d.v + base as f32), k, d));
                        }
                    }
                };
                look(&to, gain, base);
                if found.len() < 24 {
                    break;
                }
                // Écart typique : la moitié des points font mieux.
                let mut sizes: Vec<f32> = found.iter().map(|f| f.0.abs()).collect();
                let mid = sizes.len() / 2;
                let s = (*sizes.select_nth_unstable_by(mid, f32::total_cmp).1 * 1.5).max(2.0);
                let (mut a, mut b) = ([[0.0f64; 10]; 10], [0.0f64; 10]);
                let (mut good, mut seen) = (0.0, 0.0);
                for (r, k, d) in &found {
                    let trust = 1.0 / (1.0 + (r / (2.0 * s)).powi(2)).powi(2);
                    let w = (k * trust) as f64;
                    let mut row = [0.0f64; 10];
                    (0..8).for_each(|i| row[i] = d.slope[i] as f64 * gain);
                    (row[8], row[9]) = (d.v as f64 / 128.0, 1.0);
                    for i in 0..10 {
                        b[i] += w * row[i] * *r as f64;
                        (0..=i).for_each(|j| a[i][j] += w * row[i] * row[j]);
                    }
                    good += if r.abs() < (3.0 * s).min(12.0) { *k } else { 0.0 };
                    seen += *k;
                }
                fit = Fit { to, good: good / seen.max(1e-6), seen: seen / all.max(1e-6) };
                // Une surface où rien n'accroche ne doit pas tout emporter.
                let hold = (0..6).map(|i| a[i][i]).sum::<f64>() / 6.0;
                for i in 0..8 {
                    a[i][i] = a[i][i] * 1.001 + hold * if i < 6 { 1e-4 } else { 1e-2 } + 1e-6;
                }
                a[8][8] = a[8][8] * 1.01 + 1e-3;
                a[9][9] = a[9][9] * 1.01 + 1e-3;
                let Some(d) = solve(a, b) else { break };
                let small = Homo([1.0 + d[0], d[1], d[2], d[3], 1.0 + d[4], d[5], d[6], d[7], 1.0]);
                let next = to.after(&small.back());
                (gain, base) = ((gain + d[8] / 128.0).clamp(0.3, 3.0), (base + d[9]).clamp(-120.0, 120.0));
                let moved = next.far(&to, (h / w) as f64) * w as f64;
                to = next;
                if moved < 0.01 || round + 1 == ROUNDS || !moved.is_finite() {
                    break;
                }
            }
            if to.0.iter().any(|v| !v.is_finite()) {
                return Fit { to: guess, good: 0.0, seen: 0.0 };
            }
        }
        Fit { to, ..fit }
    }
}

/// Morceaux de l'image qui votent, sur le grand côté et sur le petit.
const VOTES: (usize, usize) = (8, 5);
/// Écart sous lequel deux morceaux sont d'accord, en part de la largeur.
const AGREE: f64 = 0.0012;
/// Part du dessin d'un morceau qui doit se retrouver pour qu'il vote.
const LIKE: f32 = 0.6;

/// Avis de chaque morceau de la référence.
pub struct Ballot {
    pub to: Homo,
    /// Morceaux d'accord avec `to`, de 0 à 1 ; nul pour ceux qui n'ont rien à dire.
    pub votes: Vec<f32>,
    /// Somme de ces accords, et nombre de morceaux qui ont un avis.
    pub score: f32,
    pub heard: usize,
    /// La même somme, où ceux de la fois d'avant comptent davantage.
    pub weight: f32,
}

impl Anchor {
    /// Le décor bouge d'un bloc ; ce qui bouge dedans, non. Chaque morceau de l'image dit où il est allé, et la
    /// transformation qui met d'accord le plus de monde l'emporte, quelle que soit la netteté de chacun.
    /// `faith` : accords de la fois d'avant, s'il y en a. Devant des arbres proches et des collines lointaines, la
    /// caméra bouge de deux façons à la fois : autant suivre toujours les mêmes.
    pub fn vote(&self, g: &Gray, guess: &Homo, faith: &[f32]) -> Ballot {
        let (fw, fh) = g.size();
        let (nx, ny) = if fw >= fh { VOTES } else { (VOTES.1, VOTES.0) };
        let tall = fh / fw;
        let zone = |x: f32, y: f32| {
            let i = ((x + 0.5) * nx as f32) as usize;
            let j = ((y / tall + 0.5) * ny as f32) as usize;
            j.min(ny - 1) * nx + i.min(nx - 1)
        };
        let m = guess.0.map(|v| v as f32);
        // Déplacement de chaque morceau après `guess`, en part de la largeur, et où il se trouve.
        let mut moves: Vec<Option<(f32, f32)>> = vec![Some((0.0, 0.0)); nx * ny];
        let mut spots = vec![(0.0f64, 0.0f64); nx * ny];
        let fine: Vec<_> = self.levels.iter().filter(|l| l.0 <= 2).collect();
        for (turn, (rank, dots)) in fine.iter().enumerate() {
            let Some(l) = g.levels.get(*rank) else { continue };
            let (w, h) = (l.w as f32, l.h as f32);
            let mut groups: Vec<Vec<(f32, f32, &Dot)>> = vec![Vec::new(); nx * ny];
            for d in dots {
                let z = m[6] * d.x + m[7] * d.y + m[8];
                if z > 0.05 {
                    let at = ((m[0] * d.x + m[1] * d.y + m[2]) / z, (m[3] * d.x + m[4] * d.y + m[5]) / z);
                    groups[zone(d.x, d.y)].push((at.0, at.1, d));
                }
            }
            for (n, group) in groups.iter().enumerate() {
                let Some(mut at) = moves[n] else { continue };
                let mut sure = false;
                for _ in 0..4 {
                    let seen: Vec<(f32, &Dot)> = group.iter().filter_map(|(x, y, d)| {
                        let (x, y) = ((x + at.0 + 0.5) * w - 0.5, (y + at.1) * w + h / 2.0 - 0.5);
                        (x > 0.0 && y > 0.0 && x < w - 1.0 && y < h - 1.0).then(|| (l.at(x, y) - d.v, *d))
                    }).collect();
                    if seen.len() < 10 {
                        sure = false;
                        break;
                    }
                    let middle = |v: &mut Vec<f32>| {
                        let k = v.len() / 2;
                        *v.select_nth_unstable_by(k, f32::total_cmp).1
                    };
                    let base = middle(&mut seen.iter().map(|s| s.0).collect());
                    let rest = middle(&mut seen.iter().map(|s| (s.0 - base).abs()).collect());
                    let mid = middle(&mut seen.iter().map(|s| s.1.v).collect());
                    let ink = middle(&mut seen.iter().map(|s| (s.1.v - mid).abs()).collect());
                    let s = (rest * 1.5).max(1.0);
                    let (mut a, mut b, mut c, mut u, mut v) = (0.0, 0.0, 0.0, 0.0, 0.0);
                    for (r, d) in &seen {
                        let r = r - base;
                        let k = 1.0 / (1.0 + (r / (2.0 * s)).powi(2)).powi(2);
                        let (gx, gy) = (d.slope[2], d.slope[5]);
                        (a, b, c) = (a + k * gx * gx, b + k * gx * gy, c + k * gy * gy);
                        (u, v) = (u + k * gx * r, v + k * gy * r);
                    }
                    let det = a * c - b * b;
                    // Un bord droit ne dit rien du mouvement qui le suit.
                    let least = (a + c) / 2.0 - ((a - c).powi(2) / 4.0 + b * b).sqrt();
                    sure = rest <= LIKE * ink && least > 0.0 && s / least.sqrt() < 1.5 * AGREE as f32;
                    if det <= 1e-6 * a * c || det <= 0.0 {
                        sure = false;
                        break;
                    }
                    let (dx, dy) = (-(c * u - b * v) / det, -(a * v - b * u) / det);
                    let most = 3.0 / w;
                    let k = (most / dx.hypot(dy).max(1e-9)).min(1.0);
                    at = (at.0 + dx * k, at.1 + dy * k);
                    if dx.hypot(dy) * w < 0.02 {
                        break;
                    }
                }
                let last = turn + 1 == fine.len();
                moves[n] = (sure || !last).then_some(at);
                if last && sure {
                    let k = group.len() as f64;
                    spots[n] = group.iter().fold((0.0, 0.0), |t, p| (t.0 + p.0 as f64 / k, t.1 + p.1 as f64 / k));
                }
            }
        }
        // Chaque couple de morceaux propose un déplacement, une rotation et une taille.
        let own: Vec<(usize, (f64, f64), (f64, f64))> = moves.iter().enumerate()
            .filter_map(|(n, d)| d.map(|d| (n, spots[n], (spots[n].0 + d.0 as f64, spots[n].1 + d.1 as f64)))).collect();
        let votes = |s: &Sim| -> Vec<f32> {
            let mut all = vec![0.0; nx * ny];
            for (n, a, b) in &own {
                let (x, y) = s.map(a.0, a.1);
                all[*n] = (1.0 - ((x - b.0).hypot(y - b.1) / AGREE).powi(2)).max(0.0) as f32;
            }
            all
        };
        let score = |s: &Sim| votes(s).iter().enumerate().map(|(n, v)| v * (1.0 + faith.get(n).unwrap_or(&0.0))).sum::<f32>();
        let mut best = (score(&Sim::SAME), Sim::SAME);
        for (i, p) in own.iter().enumerate() {
            for q in &own[i + 1..] {
                let (dx, dy) = (q.1.0 - p.1.0, q.1.1 - p.1.1);
                let far = dx * dx + dy * dy;
                if far < 0.04 {
                    continue;
                }
                let (ex, ey) = (q.2.0 - p.2.0, q.2.1 - p.2.1);
                let (a, b) = ((ex * dx + ey * dy) / far, (ey * dx - ex * dy) / far);
                let s = Sim { a, b, x: (p.2.0 + q.2.0) / 2.0, y: (p.2.1 + q.2.1) / 2.0 };
                let (cx, cy) = ((p.1.0 + q.1.0) / 2.0, (p.1.1 + q.1.1) / 2.0);
                let s = Sim { x: s.x - a * cx + b * cy, y: s.y - b * cx - a * cy, ..s };
                let k = score(&s);
                if k > best.0 + 1e-3 {
                    best = (k, s);
                }
            }
        }
        let small = best.1;
        let votes = votes(&small);
        Ballot { to: small.bent(0.0).after(guess), score: votes.iter().sum(), weight: best.0, votes, heard: own.len() }
    }

    /// Superposition précise, d'après les seuls morceaux qui sont d'accord.
    pub fn refine(&self, g: &Gray, b: &Ballot) -> Fit {
        let (fw, fh) = g.size();
        let (nx, ny) = if fw >= fh { VOTES } else { (VOTES.1, VOTES.0) };
        let tall = fh / fw;
        self.settle(g, b.to, 1, |_, _, (x, y)| {
            let i = ((x + 0.5) * nx as f32) as usize;
            let j = ((y / tall + 0.5) * ny as f32) as usize;
            b.votes[j.min(ny - 1) * nx + i.min(nx - 1)]
        })
    }
}

/// Système symétrique, dont seule la moitié basse est remplie (Cholesky).
fn solve(mut a: [[f64; 10]; 10], mut b: [f64; 10]) -> Option<[f64; 10]> {
    for i in 0..10 {
        for j in 0..=i {
            let s = a[i][j] - (0..j).map(|k| a[i][k] * a[j][k]).sum::<f64>();
            if i == j {
                if s <= 1e-12 {
                    return None;
                }
                a[i][i] = s.sqrt();
            } else {
                a[i][j] = s / a[j][j];
            }
        }
    }
    for i in 0..10 {
        b[i] = (b[i] - (0..i).map(|k| a[i][k] * b[k]).sum::<f64>()) / a[i][i];
    }
    for i in (0..10).rev() {
        b[i] = (b[i] - (i + 1..10).map(|k| a[k][i] * b[k]).sum::<f64>()) / a[i][i];
    }
    Some(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un décor sans répétition, vu à travers une transformation.
    fn scene(w: usize, h: usize, m: &Homo, gain: f64, spot: Option<(f64, f64)>) -> Gray {
        let one = |i: usize| {
            let (x, y) = (((i % w) as f64 + 0.5) / w as f64 - 0.5, ((i / w) as f64 + 0.5 - h as f64 / 2.0) / w as f64);
            let (u, v) = m.map(x, y);
            let s = (u * 41.0 + (v * 17.0).sin() * 3.0).sin() + (v * 53.0 + (u * 23.0).cos() * 2.0).sin() + (u * 97.0 + v * 71.0).sin() * 0.6;
            let dark = spot.is_some_and(|(a, b)| (x - a).hypot(y - b) < 0.09);
            ((120.0 + 38.0 * s) * gain * if dark { 0.4 } else { 1.0 }) as u8
        };
        Gray::new(w, h, (0..w * h).map(one).collect())
    }

    #[test]
    fn a_plane_is_found_back_even_with_a_shadow_on_it() {
        let m = Homo([1.03, 0.02, 0.031, -0.015, 0.99, -0.02, 0.05, -0.04, 1.0]);
        let (a, b) = (scene(480, 270, &Homo::SAME, 1.0, Some((0.05, 0.02))), scene(480, 270, &m, 0.85, Some((0.0, 0.05))));
        let f = Anchor::new(&a, |_, _| 1.0).fit(&b, Homo::SAME, |_, _| 1.0);
        // `m` va de l'image vers le décor, c'est-à-dire vers la référence.
        let e = f.to.far(&m.back(), 0.56) * 480.0;
        assert!(e < 0.25 && f.good > 0.8 && f.seen > 0.7, "{e} {f:?}");
    }

    #[test]
    fn maths_hold() {
        let m = Homo([1.1, 0.1, 0.2, -0.1, 0.9, 0.05, 0.1, 0.03, 1.0]);
        assert!(m.after(&m.back()).far(&Homo::SAME, 1.0) < 1e-9);
        let (x, y) = m.pixels(200, 100).map(60.0, 80.0);
        let (u, v) = m.map(60.0 / 200.0 - 0.5, 30.0 / 200.0);
        assert!((x - (u + 0.5) * 200.0).abs() < 1e-6 && (y - (v * 200.0 + 50.0)).abs() < 1e-6);
    }

    #[test]
    fn a_turning_camera_is_told_from_a_sliding_one() {
        let s = Sim { a: 1.02 * 0.05f64.cos(), b: 1.02 * 0.05f64.sin(), x: 0.03, y: -0.02 };
        let t = s.after(&s.back());
        assert!((t.a - 1.0).abs() < 1e-12 && t.b.abs() + t.x.abs() + t.y.abs() < 1e-12);
        let same = |a: Sim, b: Sim| (a.a - b.a).abs() + (a.b - b.b).abs() + (a.x - b.x).abs() + (a.y - b.y).abs();
        assert!(same(s.bent(0.0).sim(0.56), s) < 1e-12);
        // Une vraie rotation autour de l'axe vertical, avec une focale de 0,8 largeur.
        let (f, r) = (0.8f64, 0.03f64);
        let turn = Homo([r.cos(), 0.0, f * r.sin(), 0.0, 1.0, 0.0, -r.sin() / f, 0.0, r.cos()]).tidy();
        let own = Sim { x: f * r.tan(), ..Sim::SAME };
        assert!(own.bent(1.0 / (f * f)).far(&turn, 0.56) < 3e-4, "{}", own.bent(1.0 / (f * f)).far(&turn, 0.56));
        assert!(own.bent(0.0).far(&turn, 0.56) > 2e-3);
    }

    #[test]
    fn a_blank_wall_does_not_run_away() {
        let g = Gray::new(320, 180, vec![128; 320 * 180]);
        let f = Anchor::new(&g, |_, _| 1.0).fit(&g, Homo::SAME, |_, _| 1.0);
        assert_eq!(f.to, Homo::SAME);
    }
}
