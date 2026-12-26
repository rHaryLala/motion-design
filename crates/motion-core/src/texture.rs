//! Matières calculées : un mur usé, un plâtre. Elles ne pèsent rien dans le logiciel et prennent les couleurs du calque.

use crate::model::Asset;
use crate::scene::rnd;
use std::sync::{Arc, LazyLock};
use tiny_skia::Pixmap;

/// Côté d'une matière, en points. Elle se répète sans couture.
const SIDE: usize = 1536;

pub static WALL: LazyLock<Arc<Asset>> = LazyLock::new(|| gray(wall()));
pub static PLASTER: LazyLock<Arc<Asset>> = LazyLock::new(|| gray(plaster()));

/// Hasard lissé en deux dimensions, entre 0 et 1. Il se répète tous les `wrap` carreaux.
pub fn noise(seed: u32, x: f32, y: f32, wrap: u32) -> f32 {
    let (fx, fy) = (x.floor(), y.floor());
    let at = |i: i32, j: i32| {
        let turn = |v: i32| if wrap == 0 { v as u32 } else { v.rem_euclid(wrap as i32) as u32 };
        rnd(seed, turn(i), turn(j).wrapping_add(4000))
    };
    let (i, j) = (fx as i32, fy as i32);
    let soft = |v: f32| v * v * (3.0 - 2.0 * v);
    let (u, v) = (soft(x - fx), soft(y - fy));
    let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i, j + 1), at(i + 1, j + 1));
    a + (b - a) * u + (c - a) * v + (a - b - c + d) * u * v
}

/// Plusieurs hasards superposés, de plus en plus fins : `cells` carreaux dans la largeur, puis le double, etc.
fn cloud(seed: u32, cells: u32, depth: u32) -> Vec<f32> {
    let mut out = vec![0.0f32; SIDE * SIDE];
    let rows = SIDE.div_ceil(std::thread::available_parallelism().map_or(4, |n| n.get()));
    std::thread::scope(|sc| {
        for (n, part) in out.chunks_mut(rows * SIDE).enumerate() {
            sc.spawn(move || {
                for (i, d) in part.iter_mut().enumerate() {
                    let (x, y) = ((i % SIDE) as f32 / SIDE as f32, (n * rows + i / SIDE) as f32 / SIDE as f32);
                    let (mut sum, mut force, mut all, mut k) = (0.0, 1.0, 0.0, cells);
                    for o in 0..depth {
                        sum += force * noise(seed + o, x * k as f32, y * k as f32, k);
                        (all, force, k) = (all + force, force * 0.55, k * 2);
                    }
                    *d = sum / all;
                }
            });
        }
    });
    out
}

fn wall() -> Vec<f32> {
    let (big, fine, worn) = (cloud(1, 6, 5), cloud(9, 58, 3), cloud(4, 26, 3));
    let mut lines = vec![0.0f32; SIDE * SIDE];
    let mut dot = |x: f32, y: f32, r: f32, v: f32| {
        let m = r.ceil() as i32;
        for dy in -m..=m {
            for dx in -m..=m {
                let cover = (r + 0.5 - (dx as f32).hypot(dy as f32)).clamp(0.0, 1.0);
                let turn = |v: f32| (v as i32).rem_euclid(SIDE as i32) as usize;
                let i = turn(y + dy as f32) * SIDE + turn(x + dx as f32);
                lines[i] = lines[i].max(v * cover);
            }
        }
    };
    let far = |i: u32, j: u32| -(1.0 - rnd(3, i, j)).max(1e-4).ln();
    for i in 0..330 {
        let r = |j| rnd(3, i, j);
        let (mut x, mut y, mut a) = (r(0) * SIDE as f32, r(1) * SIDE as f32, 0.6 + (r(2) - 0.5) * 2.0);
        let (steps, thick, force) = (((far(i, 3) * 34.0 + 6.0) as u32).min(260), 0.25 + 0.65 * r(4), 0.18 + 0.6 * r(5));
        for k in 0..steps {
            dot(x, y, thick, force);
            a += (rnd(8, i, k / 9) - 0.5) * 0.09;
            (x, y) = (x + a.cos(), y + a.sin());
        }
    }
    for i in 0..1500 {
        let r = |j| rnd(6, i, j);
        dot(r(0) * SIDE as f32, r(1) * SIDE as f32, (far(i, 2) * 0.8).min(5.0), 0.12 + 0.5 * r(3));
    }
    (0..SIDE * SIDE)
        .map(|i| {
            let stain = ((big[i] - 0.36) * 1.9).clamp(0.0, 1.0) * 0.3 + (fine[i] - 0.45).max(0.0) * 0.5;
            let scratch = if worn[i] > 0.47 { lines[i] } else { lines[i] * 0.25 };
            0.05 + stain + scratch * 0.8 + (rnd(5, i as u32, 0) - 0.5) * 0.06
        })
        .collect()
}

fn plaster() -> Vec<f32> {
    let (h, big) = (cloud(21, 96, 4), cloud(33, 5, 3));
    let at = |x: usize, y: usize| h[(y % SIDE) * SIDE + x % SIDE];
    (0..SIDE * SIDE)
        .map(|i| {
            let (x, y) = (i % SIDE + SIDE, i / SIDE + SIDE);
            // Éclairé d'en haut à gauche, à travers un peu de flou.
            let lit = at(x + 2, y) + at(x + 3, y + 1) - at(x - 2, y) - at(x - 3, y - 1);
            let low = at(x, y + 2) + at(x + 1, y + 3) - at(x, y - 2) - at(x - 1, y - 3);
            0.6 + (lit + low) * 0.62 + (big[i] - 0.5) * 0.22
        })
        .collect()
}

fn gray(v: Vec<f32>) -> Arc<Asset> {
    let mut pm = Pixmap::new(SIDE as u32, SIDE as u32).unwrap();
    for (d, v) in pm.data_mut().chunks_exact_mut(4).zip(v) {
        let v = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        d.copy_from_slice(&[v, v, v, 255]);
    }
    Arc::new(Asset::plain(pm))
}

/// Morceau de matière montré dans un cadre de `w` × `h` : gauche, haut, droite, bas, entre 0 et 1.
/// `points` : points de matière par pixel du projet.
pub fn piece(w: f32, h: f32, points: f32, seed: u32) -> [f32; 4] {
    let k = (points / SIDE as f32).min(1.0 / w.max(h).max(1.0));
    let (pw, ph) = (w * k, h * k);
    let (x, y) = (rnd(seed, 1, 1) * (1.0 - pw), rnd(seed, 2, 1) * (1.0 - ph));
    [x, y, x + pw, y + ph]
}
