//! Mouvement entre deux images voisines d'une vidéo : où se trouve, dans l'autre, chaque point de l'une.
//! De petits carrés sont cherchés d'une image à l'autre, du plus flou au plus net, puis leurs réponses se mêlent.

use crate::Within;
use crate::cut::{Grid, luma, reduce};
use tiny_skia::Pixmap;

/// Plus grand côté des images comparées, et des cartes de mouvement.
pub const SIDE: usize = 192;
const CELLS: usize = 64;
/// Côté des carrés cherchés, et écart entre deux carrés.
const PATCH: usize = 8;
const STRIDE: usize = 4;
const TURNS: usize = 12;
/// Pente en dessous de laquelle un carré n'a rien à suivre.
const CALM: f32 = 1500.0;
/// Gain à partir duquel la réponse d'un voisin vaut mieux que la sienne.
const CLEAR: f32 = 0.9;

/// Une image réduite à sa clarté, de 0 à 255, puis de moitié en moitié.
pub struct Small {
    levels: Vec<Grid<1>>,
    /// Taille des cartes de mouvement.
    cells: (usize, usize),
}

/// Taille d'une réduction de `w` x `h` dont le plus grand côté vaut `side`.
fn fit(w: usize, h: usize, side: usize, least: usize) -> (usize, usize) {
    let k = side as f32 / w.max(h) as f32;
    let one = |v: usize| ((v as f32 * k).round() as usize).max(least);
    (one(w), one(h))
}

/// Taille des cartes de mouvement pour des images de `w` x `h`.
pub fn cells(w: usize, h: usize) -> (usize, usize) {
    fit(w, h, CELLS, 2)
}

impl Small {
    pub fn new(img: &Pixmap, cells: (usize, usize)) -> Small {
        let (iw, ih) = (img.width() as usize, img.height() as usize);
        let (w, h) = fit(iw, ih, SIDE, PATCH);
        let mut levels = vec![reduce(img, w, h).map(|c| [luma(c) * 255.0])];
        while let Some(l) = levels.last().filter(|l| l.w.min(l.h) >= PATCH * 3) {
            levels.push(l.half());
        }
        Small { levels, cells }
    }

    /// Clarté de l'image, à la taille des cartes de mouvement.
    pub fn thumb(&self) -> Grid<1> {
        gather(&self.levels[0], self.cells)
    }
}

/// Déplacement vers `b` de chaque case de `a`, en proportion de l'image. Les deux ont la même taille.
pub fn flow(a: &Small, b: &Small) -> Grid<2> {
    let mut moves: Option<Grid<2>> = None;
    for (a, b) in a.levels.iter().zip(&b.levels).rev() {
        let start = match &moves {
            Some(m) => finer(m, a.w, a.h),
            None => Grid { w: a.w, h: a.h, v: vec![[0.0; 2]; a.w * a.h] },
        };
        moves = Some(search(a, b, &start));
    }
    let (m, one) = (moves.unwrap(), &a.levels[0]);
    gather(&m, a.cells).map(|v| [v[0] / one.w as f32, v[1] / one.h as f32])
}

/// Carte plus petite : chaque case prend la moyenne de ce qu'elle couvre.
fn gather<const N: usize>(m: &Grid<N>, (w, h): (usize, usize)) -> Grid<N> {
    let span = |i: usize, n: usize, size: usize| (i * size / n, ((i + 1) * size).div_ceil(n).min(size));
    let one = |i: usize| {
        let ((x0, x1), (y0, y1)) = (span(i % w, w, m.w), span(i / w, h, m.h));
        let mut s = [0.0; N];
        for y in y0..y1 {
            m.v[y * m.w + x0..y * m.w + x1].iter().for_each(|v| (0..N).for_each(|c| s[c] += v[c]));
        }
        s.map(|s| s / ((x1 - x0) * (y1 - y0)) as f32)
    };
    Grid { w, h, v: (0..w * h).map(one).collect() }
}

/// Même carte pour une image deux fois plus fine.
fn finer(m: &Grid<2>, w: usize, h: usize) -> Grid<2> {
    let at = |i: usize, n: usize| {
        let g = ((i as f32 + 0.5) / 2.0 - 0.5).within(0.0, n as f32 - 1.0);
        (g as usize, (g as usize + 1).min(n - 1), g.fract())
    };
    let one = |i: usize| m.at(at(i % w, m.w), at(i / w, m.h)).map(|v| v * 2.0);
    Grid { w, h, v: (0..w * h).map(one).collect() }
}

/// Un carré de l'image de départ, prêt à être cherché dans l'autre.
struct Patch {
    x: usize,
    y: usize,
    /// Clarté et pentes, moins leur moyenne : un éclairage qui change ne trompe pas.
    v: [f32; PATCH * PATCH],
    gx: [f32; PATCH * PATCH],
    gy: [f32; PATCH * PATCH],
    /// Inverse de ce que les pentes permettent de distinguer.
    inv: [f32; 3],
}

impl Patch {
    fn new(a: &Grid<1>, x: usize, y: usize) -> Patch {
        let at = |x: usize, y: usize| a.v[y.min(a.h - 1) * a.w + x.min(a.w - 1)][0];
        let mut p = Patch { x, y, v: [0.0; 64], gx: [0.0; 64], gy: [0.0; 64], inv: [0.0; 3] };
        for i in 0..PATCH * PATCH {
            let (x, y) = (x + i % PATCH, y + i / PATCH);
            p.v[i] = at(x, y);
            p.gx[i] = (at(x + 1, y) - at(x.saturating_sub(1), y)) / 2.0;
            p.gy[i] = (at(x, y + 1) - at(x, y.saturating_sub(1))) / 2.0;
        }
        for t in [&mut p.v, &mut p.gx, &mut p.gy] {
            let mean = t.iter().sum::<f32>() / t.len() as f32;
            t.iter_mut().for_each(|v| *v -= mean);
        }
        let sum = |a: &[f32; 64], b: &[f32; 64]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>();
        // Sur un carré presque uni, le grain de l'image ne doit pas passer pour un mouvement.
        let (xx, yy, xy) = (sum(&p.gx, &p.gx) + CALM, sum(&p.gy, &p.gy) + CALM, sum(&p.gx, &p.gy));
        let det = xx * yy - xy * xy;
        p.inv = [yy / det, xx / det, -xy / det];
        p
    }

    /// Différence avec `b` une fois déplacé de `u`, moins sa moyenne. Renvoie sa force.
    fn compare(&self, b: &Grid<1>, u: [f32; 2], out: &mut [f32; PATCH * PATCH]) -> f32 {
        let (fx, fy) = (self.x as f32 + u[0], self.y as f32 + u[1]);
        let (x, y) = (fx.floor(), fy.floor());
        let (kx, ky) = (fx - x, fy - y);
        let (x, y) = (x as isize, y as isize);
        let col = |i: usize| (x + i as isize).within(0, b.w as isize - 1) as usize;
        let row = |j: usize| &b.v[(y + j as isize).within(0, b.h as isize - 1) as usize * b.w..][..b.w];
        let mut sum = 0.0;
        for j in 0..PATCH {
            let (r0, r1) = (row(j), row(j + 1));
            let mut left = r0[col(0)][0] * (1.0 - ky) + r1[col(0)][0] * ky;
            for i in 0..PATCH {
                let c = col(i + 1);
                let right = r0[c][0] * (1.0 - ky) + r1[c][0] * ky;
                let d = left + (right - left) * kx - self.v[j * PATCH + i];
                (out[j * PATCH + i], left) = (d, right);
                sum += d;
            }
        }
        let mean = sum / (PATCH * PATCH) as f32;
        out.iter_mut().map(|d| { *d -= mean; *d * *d }).sum()
    }

    /// Affine un déplacement tant que la ressemblance augmente.
    fn settle(&self, b: &Grid<1>, from: [f32; 2]) -> ([f32; 2], f32) {
        let mut d = [0.0; PATCH * PATCH];
        let (mut best, mut cost) = (from, self.compare(b, from, &mut d));
        for _ in 0..TURNS {
            let along = |g: &[f32; 64]| g.iter().zip(&d).map(|(g, d)| g * d).sum::<f32>();
            let (x, y) = (along(&self.gx), along(&self.gy));
            let step = [self.inv[0] * x + self.inv[2] * y, self.inv[2] * x + self.inv[1] * y];
            let u = [best[0] - step[0], best[1] - step[1]];
            if (u[0] - from[0]).hypot(u[1] - from[1]) > PATCH as f32 {
                break;
            }
            let c = self.compare(b, u, &mut d);
            if c >= cost {
                break;
            }
            (best, cost) = (u, c);
            if step[0].hypot(step[1]) < 0.02 {
                break;
            }
        }
        (best, cost)
    }
}

/// Cherche tous les carrés de `a` dans `b`, en partant de `start`.
fn search(a: &Grid<1>, b: &Grid<1>, start: &Grid<2>) -> Grid<2> {
    let (w, h) = (a.w, a.h);
    let spots = |n: usize| {
        let mut v: Vec<usize> = (0..=n - PATCH).step_by(STRIDE).collect();
        if v.last() != Some(&(n - PATCH)) {
            v.push(n - PATCH);
        }
        v
    };
    let (xs, ys) = (spots(w), spots(h));
    let patches: Vec<Patch> = ys.iter().flat_map(|y| xs.iter().map(|x| Patch::new(a, *x, *y))).collect();
    let mut d = [0.0; PATCH * PATCH];
    let mut found: Vec<([f32; 2], f32)> = Vec::with_capacity(patches.len());
    // Un voisin a souvent la réponse : elle passe de proche en proche, dans un sens puis dans l'autre.
    let cols = xs.len();
    for (i, p) in patches.iter().enumerate() {
        let mut from = start.v[(p.y + PATCH / 2) * w + p.x + PATCH / 2];
        let mut cost = p.compare(b, from, &mut d);
        for j in [(i % cols > 0).then(|| i - 1), i.checked_sub(cols)].into_iter().flatten() {
            let c = p.compare(b, found[j].0, &mut d);
            if c < cost * CLEAR {
                (from, cost) = (found[j].0, c);
            }
        }
        found.push(p.settle(b, from));
    }
    for i in (0..patches.len()).rev() {
        for j in [(i % cols + 1 < cols).then_some(i + 1), Some(i + cols).filter(|j| *j < found.len())] {
            let Some(j) = j else { continue };
            if patches[i].compare(b, found[j].0, &mut d) < found[i].1 * CLEAR {
                found[i] = patches[i].settle(b, found[j].0);
            }
        }
    }
    // Chaque point écoute les carrés qui le couvrent, surtout ceux qui lui ressemblent.
    let mut sums = vec![[0.0f32; 3]; w * h];
    for (p, (u, _)) in patches.iter().zip(&found) {
        p.compare(b, *u, &mut d);
        for (i, d) in d.iter().enumerate() {
            let s = &mut sums[(p.y + i / PATCH) * w + p.x + i % PATCH];
            let k = 1.0 / d.abs().max(1.0);
            (s[0] += u[0] * k, s[1] += u[1] * k, s[2] += k).0
        }
    }
    Grid { w, h, v: sums.into_iter().map(|s| [s[0] / s[2], s[1] / s[2]]).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Texture sans répétition, douce, continue : sa valeur au point (x, y).
    fn cloth(x: f32, y: f32) -> f32 {
        let dot = |i: i32, j: i32| {
            let n = (i.wrapping_mul(374_761_393) ^ j.wrapping_mul(668_265_263)) as u32;
            let n = (n ^ n >> 13).wrapping_mul(1_274_126_177);
            ((n ^ n >> 16) & 1023) as f32 / 1023.0
        };
        let one = |x: f32, y: f32| {
            let (i, j) = (x.floor(), y.floor());
            let s = |t: f32| t * t * (3.0 - 2.0 * t);
            let (u, v) = (s(x - i), s(y - j));
            let (i, j) = (i as i32, j as i32);
            let row = |j: i32| dot(i, j) + (dot(i + 1, j) - dot(i, j)) * u;
            row(j) + (row(j + 1) - row(j)) * v
        };
        one(x / 31.0, y / 31.0) * 0.5 + one(x / 11.0 + 9.0, y / 11.0) * 0.3 + one(x / 5.0, y / 5.0 + 4.0) * 0.2
    }

    fn paint(w: u32, h: u32, f: impl Fn(f32, f32) -> f32) -> Pixmap {
        let mut p = Pixmap::new(w, h).unwrap();
        for (i, d) in p.data_mut().chunks_exact_mut(4).enumerate() {
            let v = (f((i as u32 % w) as f32, (i as u32 / w) as f32).clamp(0.0, 1.0) * 255.0) as u8;
            d.copy_from_slice(&[v, v, v, 255]);
        }
        p
    }

    fn small(p: &Pixmap) -> Small {
        Small::new(p, cells(p.width() as usize, p.height() as usize))
    }

    /// Déplacements trouvés, en pixels d'une image de 384 x 216.
    fn shifts(a: &Pixmap, b: &Pixmap) -> Grid<2> {
        let g = flow(&small(a), &small(b));
        assert_eq!((g.w, g.h), (64, 36));
        g.map(|v| [v[0] * 384.0, v[1] * 216.0])
    }

    fn near(v: [f32; 2], x: f32, y: f32, gap: f32) -> bool {
        (v[0] - x).hypot(v[1] - y) < gap
    }

    #[test]
    fn a_scenery_that_slides_is_followed() {
        let a = paint(384, 216, cloth);
        let b = paint(384, 216, |x, y| cloth(x - 7.0, y + 4.0));
        let g = shifts(&a, &b);
        let inside = |i: &usize| (4..60).contains(&(i % 64)) && (3..33).contains(&(i / 64));
        for i in (0..g.v.len()).filter(inside) {
            assert!(near(g.v[i], 7.0, -4.0, 0.5), "case {} {} : {:?}", i % 64, i / 64, g.v[i]);
        }
    }

    #[test]
    fn an_object_moves_without_its_scenery() {
        let scene = |s: f32| {
            paint(384, 216, move |x, y| {
                let on = (x - s - 190.0).abs() < 50.0 && (y - 108.0).abs() < 50.0;
                if on { cloth(x - s + 900.0, y) } else { cloth(x, y) }
            })
        };
        let g = shifts(&scene(0.0), &scene(12.0));
        for y in 0..36 {
            for x in 0..64 {
                let (px, py) = (x as f32 * 6.0 + 3.0, y as f32 * 6.0 + 3.0);
                let (dx, dy) = ((px - 190.0).abs(), (py - 108.0).abs());
                let v = g.v[y * 64 + x];
                if dx < 38.0 && dy < 38.0 {
                    assert!(near(v, 12.0, 0.0, 1.0), "objet {x} {y} : {v:?}");
                } else if dx > 78.0 || dy > 66.0 {
                    assert!(near(v, 0.0, 0.0, 1.0), "décor {x} {y} : {v:?}");
                }
            }
        }
    }

    #[test]
    fn nothing_moves_when_nothing_changes() {
        let a = paint(384, 216, cloth);
        assert!(shifts(&a, &a).v.iter().all(|v| near(*v, 0.0, 0.0, 0.01)));
        // Un mur uni, avec le grain d'une vidéo : rien à suivre, donc rien qui bouge.
        let wall = |n: f32| paint(384, 216, move |x, y| 0.5 + (cloth(x * 13.0 + n, y * 17.0) - 0.5) * 0.02);
        assert!(shifts(&wall(0.0), &wall(5000.0)).v.iter().all(|v| near(*v, 0.0, 0.0, 0.05)));
        // Une image toute petite ou très étirée ne pose pas de problème.
        for (w, h) in [(9, 5), (600, 8), (3, 400)] {
            let p = paint(w, h, cloth);
            let g = flow(&small(&p), &small(&p));
            assert!(g.v.iter().all(|v| near(*v, 0.0, 0.0, 0.01)));
        }
    }
}
