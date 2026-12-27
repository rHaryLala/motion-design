//! De combien le décor a bougé entre deux images : la transformation d'un plan vu par une caméra qui se déplace,
//! trouvée en superposant directement les deux images, du flou au net.

use super::super::spot::Gray;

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
        let (fw, fh) = g.size();
        let mut to = guess;
        let (mut gain, mut base) = (1.0f64, 0.0f64);
        let mut fit = Fit { to, good: 0.0, seen: 0.0 };
        for (rank, dots) in &self.levels {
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
                        let k = d.weight * weight(x * scale, y * scale);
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
    fn a_blank_wall_does_not_run_away() {
        let g = Gray::new(320, 180, vec![128; 320 * 180]);
        let f = Anchor::new(&g, |_, _| 1.0).fit(&g, Homo::SAME, |_, _| 1.0);
        assert_eq!(f.to, Homo::SAME);
    }
}
