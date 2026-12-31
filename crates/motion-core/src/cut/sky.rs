//! Trouver le ciel d'une image, pour ne garder que ce qui se découpe dessus : immeubles, arbres, collines, personnes.
//!
//! Le ciel touche le haut de l'image, il est clair ou bleu, et ses couleurs glissent sans rupture. On part donc du
//! haut et on avance tant que rien ne casse ; ce qui arrête, c'est le bord d'un objet.

use super::net::Mask;
use super::{Grid, luma, place, reduce};
use std::collections::VecDeque;
use tiny_skia::Pixmap;

/// Plus grand côté de la petite image où on le cherche.
const SIDE: usize = 320;
/// Part de l'image en dessous de laquelle ce n'est pas un ciel, et au-dessus de laquelle c'en est un.
const LEAST: (f32, f32) = (0.02, 0.05);
/// Couleurs différentes gardées pour décrire un ciel : un coucher de soleil en a plusieurs.
const HUES: usize = 5;

type Rgb = [f32; 3];

fn far(a: &Rgb, b: &Rgb) -> f32 {
    // La teinte compte plus que la clarté : un nuage est plus ou moins blanc, un mur est d'une autre couleur.
    let (la, lb) = (luma(a), luma(b));
    let d = |i: usize| (a[i] - la) - (b[i] - lb);
    ((la - lb).powi(2) * 0.55 + (d(0).powi(2) + d(1).powi(2) + d(2).powi(2)) * 1.6).sqrt()
}

/// Un ciel est clair, ou franchement bleu, ou chaud le soir. Il n'est jamais vert.
fn airy(c: &Rgb) -> bool {
    let l = luma(c);
    let green = c[1] - c[0].max(c[2]);
    l > 0.16 && green < 0.03 && (l > 0.45 || c[2] - c[0] > 0.04 || c[0] - c[2] > 0.12)
}

/// Ce qui est devant le ciel. Rien quand il n'y a pas de ciel.
pub fn front(img: &Pixmap) -> Option<Mask> {
    let (iw, ih) = (img.width() as usize, img.height() as usize);
    let k = SIDE as f32 / iw.max(ih) as f32;
    let (w, h) = (((iw as f32 * k) as usize).clamp(8, iw.max(8)), ((ih as f32 * k) as usize).clamp(8, ih.max(8)));
    let small = reduce(img, w, h).v;
    // Rupture en chaque point : l'écart le plus fort avec ses voisins.
    let edge: Vec<f32> = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let side = |j: usize| far(&small[i], &small[j]);
            let a = if x + 1 < w { side(i + 1) } else { 0.0 };
            let b = if y + 1 < h { side(i + w) } else { 0.0 };
            let c = if x > 0 { side(i - 1) } else { 0.0 };
            let d = if y > 0 { side(i - w) } else { 0.0 };
            a.max(b).max(c).max(d)
        })
        .collect();
    // Le haut de l'image, là où il est calme.
    let seeds: Vec<usize> = (0..w * (h / 40).max(2)).filter(|i| edge[*i] < 0.05 && airy(&small[*i])).collect();
    if seeds.len() * 25 < w * (h / 40).max(2) {
        return None;
    }
    let mut sky = vec![false; w * h];
    let mut todo: VecDeque<usize> = seeds.iter().copied().collect();
    seeds.iter().for_each(|i| sky[*i] = true);
    // La couleur du ciel change en descendant : chaque point se compare à celui d'où l'on vient, et à une mémoire
    // qui glisse lentement avec lui.
    let mut trace: Vec<Rgb> = small.clone();
    while let Some(i) = todo.pop_front() {
        let (x, y) = (i % w, i / w);
        let near = [(x > 0, i.wrapping_sub(1)), (x + 1 < w, i + 1), (y > 0, i.wrapping_sub(w)), (y + 1 < h, i + w)];
        for j in near.into_iter().filter_map(|(ok, j)| ok.then_some(j)) {
            if sky[j] || !airy(&small[j]) {
                continue;
            }
            if far(&small[i], &small[j]) < 0.045 && far(&trace[i], &small[j]) < 0.11 && edge[j] < 0.16 {
                sky[j] = true;
                trace[j] = std::array::from_fn(|c| trace[i][c] * 0.96 + small[j][c] * 0.04);
                todo.push_back(j);
            }
        }
    }
    let hues = palette(&small, &sky);
    // Les trouées du ciel entre deux branches ou dans une charpente : mêmes couleurs, à la même hauteur.
    let low = (0..w * h).rev().find(|i| sky[*i]).map_or(0, |i| i / w);
    let holes: Vec<bool> = (0..w * h).map(|i| !sky[i] && i / w <= low && edge[i] < 0.12 && hues.iter().any(|c| far(c, &small[i]) < 0.035)).collect();
    let near = |v: &[bool], i: usize, r: usize| {
        let (x, y) = (i % w, i / w);
        (y.saturating_sub(r)..=(y + r).min(h - 1)).any(|y| (x.saturating_sub(r)..=(x + r).min(w - 1)).any(|x| v[y * w + x]))
    };
    let open: Vec<usize> = (0..w * h).filter(|i| holes[*i] && near(&sky, *i, 5)).collect();
    open.into_iter().for_each(|i| sky[i] = true);
    specks(&mut sky, &small, w, h);
    let share = sky.iter().filter(|s| **s).count() as f32 / (w * h) as f32;
    // Un ciel qui sort peu à peu du cadre s'efface au lieu de disparaître d'un coup.
    let sure = ((share - LEAST.0) / (LEAST.1 - LEAST.0)).clamp(0.0, 1.0);
    (sure > 0.0).then(|| finer(img, &sky, &small, w, h, sure))
}

/// Plus grand côté du contour affiné.
const FINE: usize = 1120;

/// Repasse sur le contour avec plus de détails : chaque point s'y mesure à la couleur du ciel et à celle du décor,
/// prises juste à côté. Sans cela, un liseré de ciel resterait accroché au décor.
fn finer(img: &Pixmap, sky: &[bool], small: &[Rgb], w: usize, h: usize, sure: f32) -> Mask {
    const EDGE: usize = 2;
    let (iw, ih) = (img.width() as usize, img.height() as usize);
    let k = (FINE as f32 / iw.max(ih) as f32).min(1.0);
    let (fw, fh) = (((iw as f32 * k) as usize).max(w), ((ih as f32 * k) as usize).max(h));
    let fine = reduce(img, fw, fh).v;
    let part = Grid { w, h, v: sky.iter().map(|s| [*s as u8 as f32]).collect() };
    let around = part.blur(EDGE);
    // Couleur moyenne de ce dont on est sûr, autour de chaque point.
    let hue = |want: &dyn Fn(f32) -> bool| {
        let v = (0..w * h).map(|i| if want(around.v[i][0]) { [small[i][0], small[i][1], small[i][2], 1.0] } else { [0.0; 4] }).collect();
        Grid { w, h, v }.blur(5)
    };
    let (up, down) = (hue(&|a| a > 0.999), hue(&|a| a < 0.001));
    let mut data = vec![0u8; fw * fh];
    let cols: Vec<_> = (0..fw).map(|x| (x * w / fw, place(x, fw, w))).collect();
    for (y, row) in data.chunks_exact_mut(fw).enumerate() {
        let (cy, py) = (y * h / fh, place(y, fh, h));
        for (x, d) in row.iter_mut().enumerate() {
            let (cx, px) = cols[x];
            let near = around.v[cy * w + cx][0];
            let kept = if near > 0.999 {
                0.0
            } else if near < 0.001 {
                1.0
            } else {
                let c = &fine[y * fw + x];
                let (b, f) = (up.at(px, py), down.at(px, py));
                let rough = 1.0 - part.at(px, py)[0];
                if b[3] < 0.01 {
                    rough
                } else {
                    let b: Rgb = std::array::from_fn(|n| b[n] / b[3]);
                    // Un détail fin, une antenne ou une branche, n'a pas d'intérieur : seul son écart au ciel compte.
                    let apart = ((far(c, &b) - 0.05) / 0.12).clamp(0.0, 1.0);
                    if f[3] < 0.01 {
                        apart
                    } else {
                        let f: Rgb = std::array::from_fn(|n| f[n] / f[3]);
                        let d: Rgb = std::array::from_fn(|n| f[n] - b[n]);
                        let long = d.iter().map(|v| v * v).sum::<f32>();
                        let on = (0..3).map(|n| (c[n] - b[n]) * d[n]).sum::<f32>() / long.max(1e-6);
                        let on = ((on - 0.12) / 0.7).clamp(0.0, 1.0);
                        // Décor et ciel de la même couleur : on garde le contour grossier.
                        let trust = ((long.sqrt() - 0.04) / 0.08).clamp(0.0, 1.0);
                        rough + (on.max(apart * 0.6) - rough) * trust
                    }
                }
            };
            *d = (kept * sure * 255.0) as u8;
        }
    }
    Mask { w: fw, h: fh, data }
}

/// Le ciel d'une image, et la ligne où il s'arrête.
#[derive(Clone, Debug, PartialEq)]
pub struct Horizon {
    /// À quel point on peut y glisser un titre, de 0 à 1 : du ciel sur toute la largeur en haut, un décor franc en bas.
    pub score: f32,
    /// Où finit le ciel dans chaque bande, de gauche à droite, en part de la hauteur.
    pub line: [f32; Horizon::BANDS],
    /// Sa clarté, de 0 à 1.
    pub light: f32,
}

impl Horizon {
    pub const BANDS: usize = 24;
}

pub fn horizon(img: &Pixmap) -> Option<Horizon> {
    let m = front(img)?;
    let free = |i: usize| m.data[i] < 128;
    let open = |rows: std::ops::Range<usize>| {
        let n = rows.len().max(1) * m.w;
        (rows.start * m.w..rows.end * m.w).filter(|i| free(*i)).count() as f32 / n as f32
    };
    let (all, top, low) = (open(0..m.h), open(0..m.h / 12 + 1), open(m.h * 4 / 5..m.h));
    let room = (1.0 - (all - 0.45).abs() / 0.33).max(0.0).sqrt();
    let score = room * ((top - 0.5) / 0.4).clamp(0.0, 1.0) * (1.0 - low * 6.0).max(0.0);
    let deep = |x: usize| (0..m.h).find(|y| !free(y * m.w + x)).unwrap_or(m.h) as f32 / m.h as f32;
    let line = std::array::from_fn(|b| {
        let xs = b * m.w / Horizon::BANDS..((b + 1) * m.w / Horizon::BANDS).max(b * m.w / Horizon::BANDS + 1);
        let n = xs.len() as f32;
        xs.map(deep).sum::<f32>() / n
    });
    let (w, h) = (m.w.min(120), m.h.min(120));
    let small = reduce(img, w, h).v;
    let sky: Vec<f32> = (0..w * h).filter(|i| free(i / w * m.h / h * m.w + i % w * m.w / w)).map(|i| luma(&small[i])).collect();
    Some(Horizon { score, line, light: sky.iter().sum::<f32>() / sky.len().max(1) as f32 })
}

/// Les couleurs qui résument le ciel, de haut en bas.
fn palette(small: &[Rgb], sky: &[bool]) -> Vec<Rgb> {
    let all: Vec<&Rgb> = small.iter().zip(sky).filter(|(_, s)| **s).map(|(c, _)| c).collect();
    all.chunks(all.len().div_ceil(HUES).max(1))
        .map(|c| std::array::from_fn(|n| c.iter().map(|c| c[n]).sum::<f32>() / c.len() as f32))
        .collect()
}

/// Retire les taches : un oiseau ou un bout de nuage au milieu du ciel, un éclat de mur pris pour lui.
fn specks(sky: &mut [bool], small: &[Rgb], w: usize, h: usize) {
    let mut seen = vec![false; w * h];
    for i in 0..w * h {
        if seen[i] {
            continue;
        }
        let (kind, mut group, mut at) = (sky[i], vec![i], 0);
        let mut held = false;
        seen[i] = true;
        while at < group.len() {
            let j = group[at];
            at += 1;
            let (x, y) = (j % w, j / w);
            // Ce qui touche le bas ou les côtés tient à quelque chose.
            held |= y + 1 == h || (x == 0 || x + 1 == w) && !kind;
            let near = [(x > 0, j.wrapping_sub(1)), (x + 1 < w, j + 1), (y > 0, j.wrapping_sub(w)), (y + 1 < h, j + w)];
            for n in near.into_iter().filter_map(|(ok, n)| ok.then_some(n)) {
                if !seen[n] && sky[n] == kind {
                    seen[n] = true;
                    group.push(n);
                }
            }
        }
        // Un nuage ou le soleil, entourés de ciel, ne sont devant rien. Une branche qui descend du haut, si.
        let mean: Rgb = std::array::from_fn(|c| group.iter().map(|j| small[*j][c]).sum::<f32>() / group.len() as f32);
        held |= !kind && group.iter().any(|j| *j < w) && !airy(&mean);
        let least = if kind { w * h / 4000 } else { w * h / 10 };
        if !held && group.len() < least {
            group.iter().for_each(|j| sky[*j] = !kind);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(f: impl Fn(u32, u32) -> [u8; 3]) -> Pixmap {
        let mut p = Pixmap::new(640, 360).unwrap();
        for (i, d) in p.data_mut().chunks_exact_mut(4).enumerate() {
            let c = f(i as u32 % 640, i as u32 / 640);
            d.copy_from_slice(&[c[0], c[1], c[2], 255]);
        }
        p
    }

    fn at(m: &Mask, x: usize, y: usize) -> u8 {
        m.data[y * m.h / 360 * m.w + x * m.w / 640]
    }

    #[test]
    fn a_tower_stands_out_against_the_sky() {
        // Un dégradé du bleu au blanc, un nuage, une tour plus haute que lui, une lampe dans le ciel.
        let p = scene(|x, y| match (x, y) {
            (300..=360, 40..) => [90, 80, 78],
            (_, 230..) => [120, 118, 110],
            (100..=104, 60..=64) => [20, 20, 20],
            _ => [120 + (y / 2) as u8, 160 + (y / 3) as u8, 225],
        });
        let m = front(&p).unwrap();
        assert_eq!((at(&m, 330, 100), at(&m, 330, 60)), (255, 255));
        assert_eq!((at(&m, 20, 20), at(&m, 600, 200), at(&m, 102, 62)), (0, 0, 0));
        assert_eq!(at(&m, 20, 300), 255);
        let h = horizon(&p).unwrap();
        assert!(h.score > 0.6 && h.light > 0.5, "{h:?}");
        assert!((h.line[2] - 230.0 / 360.0).abs() < 0.03 && (h.line[12] - 40.0 / 360.0).abs() < 0.06, "{h:?}");
    }

    #[test]
    fn a_room_or_a_forest_has_no_sky() {
        assert!(front(&scene(|x, y| if (x / 9 + y / 9) % 2 == 0 { [30, 70, 25] } else { [60, 110, 40] })).is_none());
        assert!(front(&scene(|_, _| [18, 16, 15])).is_none());
        // Un mur clair n'est pas un horizon.
        assert_eq!(horizon(&scene(|_, _| [225, 225, 228])).map_or(0.0, |h| h.score), 0.0);
    }
}
