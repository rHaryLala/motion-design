//! Supprimer le fond : le réglage gardé dans le projet, et la découpe d'une image.
//! Le reste du rendu ne voit qu'une image à fond transparent.

pub(crate) mod fill;
mod logo;
pub mod net;
mod sky;

use crate::Within;
pub use fill::{behind, erase};
pub use logo::{bright, free, graphic};
pub use sky::{Horizon, horizon};
pub use net::{Brain, Mask, Net};

use crate::model::{Color, Vec2};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tiny_skia::Pixmap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CutMode {
    /// Tout garder.
    #[default]
    Keep,
    /// Le sujet est reconnu tout seul.
    Auto,
    /// Une couleur unie est retirée.
    Key,
    /// Rien n'est gardé, sauf ce qui est peint.
    Paint,
    /// Le ciel est retiré : il reste ce qui se découpe sur lui. Sans ciel, il ne reste rien.
    Sky,
}

/// Ce qu'on retire d'une photo ou d'une vidéo.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cut {
    pub mode: CutMode,
    /// Déplace le bord : -1 plus serré, 1 plus large.
    pub edge: f32,
    pub key: Color,
    /// Étendue des couleurs retirées, 0..1.
    pub tol: f32,
    /// Coups de pinceau, dans l'ordre.
    pub touches: Vec<Touch>,
}

impl Default for Cut {
    fn default() -> Cut {
        Cut { mode: CutMode::Keep, edge: 0.0, key: Color::hex(0x00B140), tol: 0.35, touches: Vec::new() }
    }
}

/// Un coup de pinceau. Tout est en proportion de l'image, pour rester juste à toutes les tailles.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Touch {
    /// Garder ce qui est peint, ou l'effacer.
    pub keep: bool,
    /// Largeur du pinceau, en part du plus grand côté.
    pub size: f32,
    /// De (0, 0) en haut à gauche à (1, 1) en bas à droite.
    pub points: Vec<Vec2>,
    /// Sur une vidéo, quand il a été peint : il suit ensuite ce qu'il couvrait.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<When>,
}

/// Moments d'un coup de pinceau, en secondes dans le fichier vidéo.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct When {
    /// Image peinte.
    pub at: f64,
    /// Première et dernière image où il agit. Sans réglage : tant qu'on reconnaît ce qui était peint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<f64>,
}

impl When {
    pub fn new(at: f64) -> When {
        When { at, from: None, to: None }
    }
}

impl Cut {
    pub fn is_none(&self) -> bool {
        self.mode == CutMode::Keep
    }

    /// Vrai si rien n'a jamais été réglé : le fichier projet n'en parle pas.
    pub fn is_default(&self) -> bool {
        *self == Cut::default()
    }
}

/// Opacité en dessous de laquelle un point est vide, au-dessus de laquelle il est plein.
const FAINT: f32 = 0.004;

/// Découpe une image. Sans masque, le mode automatique la rend telle quelle.
pub fn apply(img: &Pixmap, mask: Option<&Mask>, cut: &Cut) -> Pixmap {
    let mut out = bare(img, mask, cut);
    if !cut.is_none() && !cut.touches.is_empty() && !(cut.mode == CutMode::Auto && mask.is_none()) {
        let mut paint = Paint::new(img.width() as usize, img.height() as usize);
        cut.touches.iter().for_each(|t| paint.touch(t));
        paint.over(&mut out, img);
    }
    out
}

/// Même découpe pour une image de vidéo, où chaque trait a suivi ce qu'il couvrait.
pub fn apply_moved(img: &Pixmap, mask: Option<&Mask>, cut: &Cut, moved: &[(&Touch, Arc<Grid<3>>)]) -> Pixmap {
    let mut out = bare(img, mask, cut);
    if !moved.is_empty() {
        let mut paint = Paint::new(img.width() as usize, img.height() as usize);
        moved.iter().for_each(|(t, g)| paint.touch_moved(t, g));
        paint.over(&mut out, img);
    }
    out
}

/// Même découpe, avant les coups de pinceau.
pub fn bare(img: &Pixmap, mask: Option<&Mask>, cut: &Cut) -> Pixmap {
    let mut out = img.clone();
    match (cut.mode, mask) {
        (CutMode::Auto, Some(m)) => auto(&mut out, m, cut.edge),
        (CutMode::Key, _) => key(&mut out, cut),
        (CutMode::Sky, _) => match sky::front(img) {
            Some(m) => auto(&mut out, &m, cut.edge),
            None => out.fill(tiny_skia::Color::TRANSPARENT),
        },
        (CutMode::Paint, _) => out.fill(tiny_skia::Color::TRANSPARENT),
        _ => {}
    }
    out
}

/// Couleur la plus présente au bord de l'image : celle du fond, s'il est uni.
pub fn backdrop(img: &Pixmap) -> Color {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let band = (w.min(h) / 40).max(1);
    let mut bins = vec![(0u32, [0u32; 3]); 4096];
    for y in 0..h {
        for x in 0..w {
            if x >= band && x + band < w && y >= band && y + band < h {
                continue;
            }
            let p = &img.data()[(y * w + x) * 4..][..4];
            if p[3] < 250 {
                continue;
            }
            let b = &mut bins[(p[0] as usize >> 4) << 8 | (p[1] as usize >> 4) << 4 | p[2] as usize >> 4];
            b.0 += 1;
            (0..3).for_each(|c| b.1[c] += p[c] as u32);
        }
    }
    let (n, sum) = bins.into_iter().max_by_key(|b| b.0).unwrap();
    if n == 0 {
        return Cut::default().key;
    }
    let c = |i: usize| ((sum[i] + n / 2) / n) as u8;
    Color { r: c(0), g: c(1), b: c(2), a: 255 }
}

// ---------------------------------------------------------------- pinceau

/// Coups de pinceau posés sur une image, à sa taille.
#[derive(Clone)]
pub struct Paint {
    w: usize,
    h: usize,
    /// Part rendue à l'original et part effacée, en chaque point.
    marks: Vec<(f32, f32)>,
}

impl Paint {
    pub fn new(w: usize, h: usize) -> Paint {
        Paint { w, h, marks: vec![(0.0, 0.0); w * h] }
    }

    pub fn touch(&mut self, t: &Touch) {
        stroke(t, self.w, self.h, |i, c| dab(&mut self.marks[i], t.keep, c));
    }

    /// Pose un trait peint sur une autre image de la vidéo. `moved` dit, pour chaque point de
    /// celle-ci, de combien il faut se déplacer pour retrouver l'image peinte, et s'il y était (0 à 1).
    pub fn touch_moved(&mut self, t: &Touch, moved: &Grid<3>) {
        let (w, h) = (self.w, self.h);
        // Seul ce qui entoure le trait est gardé : en 4K, une image entière pèserait lourd.
        let Some((x0, y0, x1, y1)) = around(t, w, h) else { return };
        let bw = x1 - x0;
        let mut cover = vec![0.0f32; bw * (y1 - y0)];
        stroke(t, w, h, |i, c| cover[(i / w - y0) * bw + i % w - x0] = c);
        let at = |x: usize, y: usize| {
            if x < x0 || x >= x1 || y < y0 || y >= y1 { 0.0 } else { cover[(y - y0) * bw + x - x0] }
        };
        let (fw, fh) = (w as f32, h as f32);
        // Une case de la carte dont les coins tombent loin du trait n'a rien à recevoir.
        let (gw, gh) = (moved.w, moved.h);
        let ends: Vec<(f32, f32)> = (0..gw * gh)
            .map(|i| {
                let (x, y, m) = ((i % gw) as f32 + 0.5, (i / gw) as f32 + 0.5, moved.v[i]);
                ((x / gw as f32 + m[0]) * fw, (y / gh as f32 + m[1]) * fh)
            })
            .collect();
        let slack = (fw / gw as f32).max(fh / gh as f32) + 2.0;
        let live = |c: usize, r: usize| {
            let four = [(c, r), (c + 1, r), (c, r + 1), (c + 1, r + 1)];
            let mut four = four.iter().map(|(c, r)| ends[(*r).min(gh - 1) * gw + (*c).min(gw - 1)]);
            let first = four.next().unwrap();
            let b = four.fold((first, first), |(a, b), p| ((a.0.min(p.0), a.1.min(p.1)), (b.0.max(p.0), b.1.max(p.1))));
            b.0.0 < x1 as f32 + slack && b.1.0 > x0 as f32 - slack && b.0.1 < y1 as f32 + slack && b.1.1 > y0 as f32 - slack
        };
        // Chaque case, telle que le trait la couvre, puis sans ses petits trous.
        let sure = |(e, m): (&(f32, f32), &[f32; 3])| match e.0 >= 0.0 && e.1 >= 0.0 {
            true => at(e.0 as usize, e.1 as usize) * firm(m[2]),
            false => 0.0,
        };
        let mut mend = fill(gw, gh, &ends.iter().zip(&moved.v).map(sure).collect::<Vec<_>>());
        // Un vide laissé exprès, comme au milieu d'un anneau, reste vide partout.
        let spot = |i: usize| at((i % gw * 2 + 1) * w / (gw * 2), (i / gw * 2 + 1) * h / (gh * 2));
        if fill(gw, gh, &(0..gw * gh).map(spot).collect::<Vec<_>>()).iter().any(|m| m[0] > 0.0) {
            mend.fill([0.0]);
        }
        let mend = Grid { w: gw, h: gh, v: mend };
        let hits: Vec<bool> = (0..gw * gh)
            .map(|i| {
                let (c, r) = (i % gw, i / gw);
                let (d, s) = ((c + 1).min(gw - 1), (r + 1).min(gh - 1));
                live(c, r) || [(c, r), (d, r), (c, s), (d, s)].iter().any(|(c, r)| mend.v[r * gw + c][0] > 0.0)
            })
            .collect();
        let cols: Vec<_> = (0..w).map(|x| place(x, w, gw)).collect();
        for y in 0..h {
            let gy = place(y, h, gh);
            let row = &hits[gy.0 * gw..][..gw];
            if !row.contains(&true) {
                continue;
            }
            for (x, gx) in cols.iter().enumerate().filter(|(_, c)| row[c.0]) {
                let m = moved.at(*gx, gy);
                let mut c = mend.at(*gx, gy)[0];
                // Un point venu du dehors de l'image peinte n'a pas pu être peint.
                let (px, py) = (x as f32 + m[0] * fw, y as f32 + m[1] * fh);
                if px >= -0.5 && py >= -0.5 && px <= fw - 0.5 && py <= fh - 0.5 {
                    let (px, py) = (px.max(0.0), py.max(0.0));
                    let (cx, cy) = (px as usize, py as usize);
                    let (dx, dy) = ((cx + 1).min(w - 1), (cy + 1).min(h - 1));
                    let (kx, ky) = (px - cx as f32, py - cy as f32);
                    let (a, b) = (at(cx, cy), at(cx, dy));
                    let (a, b) = (a + (at(dx, cy) - a) * kx, b + (at(dx, dy) - b) * kx);
                    c = c.max((a + (b - a) * ky) * firm(m[2]));
                }
                if c > 0.0 {
                    dab(&mut self.marks[y * w + x], t.keep, c);
                }
            }
        }
    }

    /// Montre où sont les coups de pinceau, dans une couleur.
    pub fn tint(&self, c: Color, alpha: f32) -> Pixmap {
        let mut out = Pixmap::new(self.w as u32, self.h as u32).unwrap();
        for (d, (keep, erase)) in out.data_mut().chunks_exact_mut(4).zip(&self.marks) {
            let a = keep.max(*erase) * alpha;
            d.copy_from_slice(&[c.r as f32 * a, c.g as f32 * a, c.b as f32 * a, 255.0 * a].map(|v| (v + 0.5) as u8));
        }
        out
    }

    /// Montre ce qui est à effacer et ce qui est à protéger, chacun dans sa couleur.
    pub fn stain(&self, off: Color, keep: Color, alpha: f32) -> Pixmap {
        veiled(self.w, self.h, self.marks.iter().map(|m| [m.1, m.0]), off, keep, alpha)
    }

    /// Retouche la découpe `out` de l'image `img`.
    pub fn over(&self, out: &mut Pixmap, img: &Pixmap) {
        let pixels = out.data_mut().chunks_exact_mut(4).zip(img.data().chunks_exact(4));
        for ((d, s), (keep, erase)) in pixels.zip(&self.marks).filter(|(_, m)| **m != (0.0, 0.0)) {
            for n in 0..4 {
                let (a, b) = (d[n] as f32, s[n] as f32);
                d[n] = ((a + (b - a) * keep) * (1.0 - erase) + 0.5) as u8;
            }
        }
    }
}

/// Deux masques, chacun dans sa couleur : ce qui est à effacer, et par-dessus ce qui est à protéger.
pub fn veil([off, keep]: &[Mask; 2], a: Color, b: Color, alpha: f32) -> Pixmap {
    let part = |v: &u8| *v as f32 / 255.0;
    veiled(off.w, off.h, off.data.iter().zip(&keep.data).map(|(o, k)| [part(o), part(k)]), a, b, alpha)
}

fn veiled(w: usize, h: usize, marks: impl Iterator<Item = [f32; 2]>, off: Color, keep: Color, alpha: f32) -> Pixmap {
    let mut out = Pixmap::new(w as u32, h as u32).unwrap();
    for (d, [o, k]) in out.data_mut().chunks_exact_mut(4).zip(marks) {
        let (k, o) = (k * alpha, o * (1.0 - k) * alpha);
        let mix = |a: u8, b: u8| a as f32 * o + b as f32 * k;
        d.copy_from_slice(&[mix(off.r, keep.r), mix(off.g, keep.g), mix(off.b, keep.b), 255.0 * (o + k)].map(|v| (v + 0.5) as u8));
    }
    out
}

/// À demi reconnu, ce qui est peint ne doit pas l'être à demi : il resterait un voile. Seul le bord reste doux.
fn firm(trust: f32) -> f32 {
    ((trust - 0.35) / 0.3).clamp(0.0, 1.0)
}

/// Demi-largeur, en cases, des trous qu'on bouche au milieu d'un trait suivi.
const HOLE: usize = 2;

/// De quoi boucher les petits trous entourés de toutes parts : le suivi s'y est trompé, mais ce qui était peint
/// y est encore. Zéro loin d'un trou. Ce qui touche le bord, ou qui est plus grand, est laissé tel quel : le
/// décor découvert, un objet passé devant.
fn fill(w: usize, h: usize, v: &[f32]) -> Vec<[f32; 1]> {
    // Dilater puis resserrer fait disparaître ce qui est étroit.
    let close = |r: usize| -> Vec<f32> {
        let wide: Vec<f32> = (0..w * h).map(|i| around_cell(i, w, h, r).fold(0.0f32, |a, j| a.max(v[j]))).collect();
        (0..w * h).map(|i| around_cell(i, w, h, r).fold(1.0f32, |a, j| a.min(wide[j]))).collect()
    };
    // Ce qui est entouré, à une fente près : on ne peut pas en sortir sans passer par plus sûr.
    let ring = close(1);
    let edge = |i: usize| i % w == 0 || i % w == w - 1 || i / w == 0 || i / w == h - 1;
    let mut shut: Vec<f32> = (0..w * h).map(|i| if edge(i) { ring[i] } else { 1.0 }).collect();
    let mut order: Vec<usize> = (0..w * h).collect();
    loop {
        let mut calm = true;
        for &i in &order {
            let way = around_cell(i, w, h, 1).fold(1.0f32, |a, j| a.min(shut[j])).max(ring[i]);
            if way < shut[i] {
                (shut[i], calm) = (way, false);
            }
        }
        if calm {
            break;
        }
        order.reverse();
    }
    let full = close(HOLE).into_iter().zip(shut).zip(v).map(|((a, b), v)| match a.min(b) {
        f if f - v <= 0.02 => f,
        // Bouché pour de bon, ou pas du tout.
        f if f > 0.5 => 1.0,
        _ => *v,
    });
    let full: Vec<f32> = full.collect();
    // Les cases voisines aussi : entre deux cases, le suivi passe déjà à côté.
    let hole = |i: usize| full[i] - v[i] > 0.02;
    (0..w * h).map(|i| [if around_cell(i, w, h, 1).any(hole) { full[i] } else { 0.0 }]).collect()
}

/// Cases à `r` ou moins de la case `i`, elle comprise.
fn around_cell(i: usize, w: usize, h: usize, r: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (i % w, i / w);
    (y.saturating_sub(r)..(y + r + 1).min(h)).flat_map(move |b| (x.saturating_sub(r)..(x + r + 1).min(w)).map(move |a| b * w + a))
}

fn radius(t: &Touch, w: usize, h: usize) -> f32 {
    (t.size * w.max(h) as f32 / 2.0).max(0.5)
}

/// Rectangle de pixels où tient un trait. Rien s'il est vide ou hors de l'image.
fn around(t: &Touch, w: usize, h: usize) -> Option<(usize, usize, usize, usize)> {
    let r = radius(t, w, h);
    let mut pts = t.points.iter().map(|p| (p.x * w as f32, p.y * h as f32));
    let (x, y) = pts.next()?;
    let b = pts.fold((x, y, x, y), |b, p| (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1)));
    let cell = |v: f32, max: usize| (v.max(0.0) as usize).min(max);
    let (bx, by) = (cell(b.0 - r - 1.0, w), cell(b.1 - r - 1.0, h));
    let (ex, ey) = (cell(b.2 + r + 2.0, w), cell(b.3 + r + 2.0, h));
    (ex > bx && ey > by).then_some((bx, by, ex, ey))
}

/// Le dernier coup recouvre les précédents.
fn dab((keep, erase): &mut (f32, f32), kept: bool, c: f32) {
    let (up, down) = if kept { (keep, erase) } else { (erase, keep) };
    *up += (1.0 - *up) * c;
    *down *= 1.0 - c;
}

/// Points couverts par un trait, avec leur couverture de 0 à 1. Chaque point n'est donné qu'une fois.
pub(crate) fn stroke(t: &Touch, w: usize, h: usize, mut f: impl FnMut(usize, f32)) {
    let Some((bx, by, ex, ey)) = around(t, w, h) else { return };
    let r = radius(t, w, h);
    let pts: Vec<(f32, f32)> = t.points.iter().map(|p| (p.x * w as f32, p.y * h as f32)).collect();
    let cell = |v: f32, max: usize| (v.max(0.0) as usize).min(max);
    let bw = ex - bx;
    // Distance au trait, au carré.
    let mut near = vec![f32::MAX; bw * (ey - by)];
    let one = [(pts[0], pts[0])];
    let legs = pts.windows(2).map(|p| (p[0], p[1]));
    for (a, b) in legs.chain(one.into_iter().filter(|_| pts.len() == 1)) {
        let (sx, ex2) = (cell(a.0.min(b.0) - r - 1.0, w).max(bx), cell(a.0.max(b.0) + r + 2.0, w).min(ex));
        let (sy, ey2) = (cell(a.1.min(b.1) - r - 1.0, h).max(by), cell(a.1.max(b.1) + r + 2.0, h).min(ey));
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = (dx * dx + dy * dy).max(1e-9);
        for y in sy..ey2 {
            for x in sx..ex2 {
                let (px, py) = (x as f32 + 0.5 - a.0, y as f32 + 0.5 - a.1);
                let k = ((px * dx + py * dy) / len).clamp(0.0, 1.0);
                let (qx, qy) = (px - k * dx, py - k * dy);
                let n = &mut near[(y - by) * bw + x - bx];
                *n = n.min(qx * qx + qy * qy);
            }
        }
    }
    // Bord doux : le dernier quart du rayon, un pixel au moins.
    let soft = (r * 0.25).max(1.0);
    for (i, d) in near.into_iter().enumerate() {
        let c = ((r + 0.5 - d.sqrt()) / soft).clamp(0.0, 1.0);
        if c > 0.0 {
            f((by + i / bw) * w + bx + i % bw, c * c * (3.0 - 2.0 * c));
        }
    }
}

// ---------------------------------------------------------------- petites cartes

/// Carte réduite, lue en douceur à n'importe quelle taille.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid<const N: usize> {
    pub w: usize,
    pub h: usize,
    pub v: Vec<[f32; N]>,
}

/// Place d'un pixel dans une carte : colonne, colonne suivante, part de la suivante.
fn place(i: usize, n: usize, size: usize) -> (usize, usize, f32) {
    let g = (i as f32 + 0.5) * size as f32 / n as f32 - 0.5;
    let a = g.floor().within(0.0, size as f32 - 1.0);
    (a as usize, (a as usize + 1).min(size - 1), (g - a).clamp(0.0, 1.0))
}

impl<const N: usize> Grid<N> {
    /// Valeur au point (x, y), en proportion de l'image.
    pub fn look(&self, x: f32, y: f32) -> [f32; N] {
        let spot = |p: f32, size: usize| {
            let g = (p * size as f32 - 0.5).within(0.0, size as f32 - 1.0);
            (g as usize, (g as usize + 1).min(size - 1), g.fract())
        };
        self.at(spot(x, self.w), spot(y, self.h))
    }

    pub(crate) fn at(&self, (x0, x1, fx): (usize, usize, f32), (y0, y1, fy): (usize, usize, f32)) -> [f32; N] {
        let (a, b) = (&self.v[y0 * self.w + x0], &self.v[y0 * self.w + x1]);
        let (c, d) = (&self.v[y1 * self.w + x0], &self.v[y1 * self.w + x1]);
        std::array::from_fn(|n| {
            let (t, u) = (a[n] + (b[n] - a[n]) * fx, c[n] + (d[n] - c[n]) * fx);
            t + (u - t) * fy
        })
    }

    /// Moyenne sur un carré de côté `2r + 1`, coupé au bord de la carte.
    pub(crate) fn blur(&self, r: usize) -> Grid<N> {
        let (w, h) = (self.w, self.h);
        let mut rows = vec![[0.0f32; N]; w * h];
        for (src, out) in self.v.chunks_exact(w).zip(rows.chunks_exact_mut(w)) {
            let mut sum = [0.0f64; N];
            let mut add = |i: usize, k: f64| (0..N).for_each(|c| sum[c] += src[i][c] as f64 * k);
            (0..r.min(w)).for_each(|i| add(i, 1.0));
            for (i, o) in out.iter_mut().enumerate() {
                let mut add = |i: usize, k: f64| (0..N).for_each(|c| sum[c] += src[i][c] as f64 * k);
                if i + r < w {
                    add(i + r, 1.0);
                }
                if i > r {
                    add(i - r - 1, -1.0);
                }
                let n = 1.0 / ((i + r).min(w - 1) - i.saturating_sub(r) + 1) as f64;
                *o = sum.map(|s| (s * n) as f32);
            }
        }
        // De haut en bas, une ligne entière à la fois : la mémoire est lue dans l'ordre.
        let mut out = vec![[0.0f32; N]; w * h];
        let mut sums = vec![[0.0f64; N]; w];
        let add = |y: usize, k: f64, sums: &mut [[f64; N]]| {
            for (s, v) in sums.iter_mut().zip(&rows[y * w..][..w]) {
                (0..N).for_each(|c| s[c] += v[c] as f64 * k);
            }
        };
        (0..r.min(h)).for_each(|y| add(y, 1.0, &mut sums));
        for (y, o) in out.chunks_exact_mut(w).enumerate() {
            if y + r < h {
                add(y + r, 1.0, &mut sums);
            }
            if y > r {
                add(y - r - 1, -1.0, &mut sums);
            }
            let n = 1.0 / ((y + r).min(h - 1) - y.saturating_sub(r) + 1) as f64;
            o.iter_mut().zip(&sums).for_each(|(o, s)| *o = s.map(|s| (s * n) as f32));
        }
        Grid { w, h, v: out }
    }

    /// Carte deux fois plus petite.
    pub(crate) fn half(&self) -> Grid<N> {
        let (w, h) = ((self.w / 2).max(1), (self.h / 2).max(1));
        let at = |x: usize, y: usize| &self.v[y.min(self.h - 1) * self.w + x.min(self.w - 1)];
        let one = |x: usize, y: usize| {
            let four = [at(2 * x, 2 * y), at(2 * x + 1, 2 * y), at(2 * x, 2 * y + 1), at(2 * x + 1, 2 * y + 1)];
            std::array::from_fn(|c| four.iter().map(|v| v[c]).sum::<f32>() / 4.0)
        };
        Grid { w, h, v: (0..w * h).map(|i| one(i % w, i / w)).collect() }
    }

    pub(crate) fn map<const M: usize>(&self, f: impl Fn(&[f32; N]) -> [f32; M]) -> Grid<M> {
        Grid { w: self.w, h: self.h, v: self.v.iter().map(f).collect() }
    }

    fn with<const K: usize, const M: usize>(&self, o: &Grid<K>, f: impl Fn(&[f32; N], &[f32; K]) -> [f32; M]) -> Grid<M> {
        Grid { w: self.w, h: self.h, v: self.v.iter().zip(&o.v).map(|(a, b)| f(a, b)).collect() }
    }
}

impl Grid<1> {
    fn of(m: &Mask) -> Grid<1> {
        Grid { w: m.w, h: m.h, v: m.data.iter().map(|v| [*v as f32 / 255.0]).collect() }
    }
}

/// Image réduite à `w` x `h`, moyennée, en couleurs droites de 0 à 1.
pub(crate) fn reduce(img: &Pixmap, w: usize, h: usize) -> Grid<3> {
    let (iw, ih) = (img.width() as usize, img.height() as usize);
    let mut v = Vec::with_capacity(w * h);
    let span = |i: usize, n: usize, size: usize| {
        let a = i * size / n;
        (a, ((i + 1) * size).div_ceil(n).within(a + 1, size))
    };
    for y in 0..h {
        let (y0, y1) = span(y, h, ih);
        for x in 0..w {
            let (x0, x1) = span(x, w, iw);
            let mut s = [0u32; 4];
            for row in y0..y1 {
                for p in img.data()[(row * iw + x0) * 4..(row * iw + x1) * 4].chunks_exact(4) {
                    (0..4).for_each(|c| s[c] += p[c] as u32);
                }
            }
            let a = s[3].max(1) as f32;
            v.push([s[0] as f32 / a, s[1] as f32 / a, s[2] as f32 / a]);
        }
    }
    Grid { w, h, v }
}

pub(crate) fn luma(c: &[f32; 3]) -> f32 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

fn smooth(x: f32, a: f32, b: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Déplace le bord d'une carte d'opacité. Le résultat se combine avec l'opacité fine par `shifted`.
struct Shift {
    limit: Grid<1>,
    /// Force du réglage : il s'installe en douceur autour de zéro.
    k: f32,
    grow: bool,
}

impl Shift {
    fn new(p: &Grid<1>, edge: f32) -> Option<Shift> {
        let e = edge.clamp(-1.0, 1.0);
        if e.abs() < 0.005 {
            return None;
        }
        // À fond, le bord bouge d'un centième du plus grand côté.
        let r = (p.w.max(p.h) / 100).max(2);
        let span = (2 * r + 1) as f32;
        let line = 0.5 - e * r as f32 / span;
        let limit = p.blur(r).map(|b| [((b[0] - line) * span / 1.5 + 0.5).clamp(0.0, 1.0)]);
        Some(Shift { limit, k: smooth(e.abs(), 0.0, 0.12), grow: e > 0.0 })
    }

    fn apply(&self, a: f32, x: (usize, usize, f32), y: (usize, usize, f32)) -> f32 {
        let l = self.limit.at(x, y)[0];
        a + (if self.grow { a.max(l) } else { a.min(l) } - a) * self.k
    }
}

/// Écrit un point : couleur droite de 0 à 1, opacité, sur la transparence d'origine.
fn put(d: &mut [u8], c: [f32; 3], a: f32) {
    let a = a * d[3] as f32;
    for n in 0..3 {
        d[n] = (c[n].clamp(0.0, 1.0) * a + 0.5) as u8;
    }
    d[3] = (a + 0.5) as u8;
    for n in 0..3 {
        d[n] = d[n].min(d[3]);
    }
}

fn straight(d: &[u8]) -> [f32; 3] {
    let k = 1.0 / d[3].max(1) as f32;
    [d[0] as f32 * k, d[1] as f32 * k, d[2] as f32 * k]
}

// ---------------------------------------------------------------- sujet reconnu

fn auto(img: &mut Pixmap, m: &Mask, edge: f32) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let mut p = Grid::of(m);
    // Un masque plus fin que l'image n'apporte que du calcul.
    while p.w / 2 * (p.h / 2) * 5 >= w * h * 4 {
        p = p.half();
    }
    let (gw, gh) = (p.w, p.h);
    let side = gw.max(gh);
    // Le masque est réduit : la clarté de l'image dit où passe exactement le bord.
    let small = reduce(img, gw, gh);
    let guide = (w * h > gw * gh).then(|| {
        let r = (side / 256).max(2);
        let pair = small.with(&p, |c, p| {
            let l = luma(c);
            [l, p[0], l * l, l * p[0]]
        });
        let slope = pair.blur(r).map(|s| [(s[3] - s[0] * s[1]) / (s[2] - s[0] * s[0] + 4e-4)]);
        slope.blur(r).with(&small, |a, c| [a[0], luma(c)])
    });
    let shift = Shift::new(&p, edge);
    let area = flat(&p, if shift.is_some() { (side / 100).max(2) + 2 } else { 2 });
    let hues = Hues::new(&small, &p);
    let cols: Vec<_> = (0..w).map(|x| (place(x, w, gw), place(x, w, hues.front.w))).collect();
    for (y, row) in img.data_mut().chunks_exact_mut(w * 4).enumerate() {
        let (gy, hy) = (place(y, h, gh), place(y, h, hues.front.h));
        for (x, d) in row.chunks_exact_mut(4).enumerate() {
            let (gx, hx) = cols[x];
            match area[gy.0 * gw + gx.0] {
                Area::Full => continue,
                Area::Empty => {
                    d.fill(0);
                    continue;
                }
                Area::Edge => {}
            }
            let c = straight(d);
            let mut a = p.at(gx, gy)[0];
            if let Some(g) = &guide {
                let [slope, l] = g.at(gx, gy);
                a = (a + slope * (luma(&c) - l)).clamp(0.0, 1.0);
            }
            if let Some(s) = &shift {
                a = s.apply(a, gx, gy);
            }
            let mut out = c;
            if a < 1.0 {
                let (f, b) = (hues.front.at(hx, hy), hues.back.at(hx, hy));
                out = std::array::from_fn(|n| (f[n] + a * (c[n] - a * f[n] - (1.0 - a) * b[n])).clamp(0.0, 1.0));
            }
            if a < FAINT { d.fill(0) } else { put(d, out, a) }
        }
    }
}

/// Couleurs du sujet et du fond autour du bord, pour retirer l'une de l'autre. Elles varient lentement :
/// une petite carte suffit.
struct Hues {
    front: Grid<3>,
    back: Grid<3>,
}

impl Hues {
    fn new(small: &Grid<3>, p: &Grid<1>) -> Hues {
        // Les points à moitié couverts comptent peu : ils mêlent déjà les deux.
        let part = |f: fn(f32) -> f32| {
            let mut g = small.with(p, |c, p| {
                let k = f(p[0]) + 1e-5;
                [c[0] * k, c[1] * k, c[2] * k, k]
            });
            while g.w.max(g.h) > 320 {
                g = g.half();
            }
            g.blur((g.w.max(g.h) / 80).max(3)).map(|s| [s[0] / s[3], s[1] / s[3], s[2] / s[3]])
        };
        Hues { front: part(|a| a * a * a * a), back: part(|a| (1.0 - a).powi(4)) }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Area {
    Full,
    Empty,
    Edge,
}

/// Cases de la carte loin de tout bord : leurs pixels sont recopiés ou vidés sans calcul.
fn flat(p: &Grid<1>, r: usize) -> Vec<Area> {
    // Une moyenne exacte de 0 ou 1 sur le voisinage : aucune case mêlée autour.
    let near = p.map(|a| [(a[0] > 0.004) as u8 as f32, (a[0] > 0.996) as u8 as f32]).blur(r);
    let one = |b: &[f32; 2]| match b {
        [some, _] if *some < 1e-6 => Area::Empty,
        [_, full] if *full > 1.0 - 1e-6 => Area::Full,
        _ => Area::Edge,
    };
    near.v.iter().map(one).collect()
}

// ---------------------------------------------------------------- couleur unie

/// Clarté et teinte d'une couleur droite.
fn tint(c: &[f32; 3]) -> [f32; 3] {
    let y = luma(c);
    [y, (c[2] - y) * 0.564, (c[0] - y) * 0.713]
}

struct Keyer {
    key: [f32; 3],
    tint: [f32; 3],
    /// Force de la teinte : un fond gris, noir ou blanc n'en a pas.
    sat: f32,
    from: f32,
    to: f32,
}

impl Keyer {
    fn new(cut: &Cut) -> Keyer {
        let key = [cut.key.r, cut.key.g, cut.key.b].map(|v| v as f32 / 255.0);
        let t = tint(&key);
        let from = 0.02 + cut.tol.clamp(0.0, 1.0) * 0.3;
        Keyer { key, tint: t, sat: t[1].hypot(t[2]), from, to: from + 0.09 }
    }

    fn far(&self, c: &[f32; 3]) -> f32 {
        let t = tint(c);
        // Sur un fond coloré, une ombre change la clarté mais pas la teinte : elle doit partir aussi.
        let k = 1.0 - 0.72 * smooth(self.sat, 0.05, 0.22);
        let (l, u, v) = ((t[0] - self.tint[0]) * k, t[1] - self.tint[1], t[2] - self.tint[2]);
        (l * l + u * u + v * v).sqrt()
    }

    fn alpha(&self, c: &[f32; 3]) -> f32 {
        smooth(self.far(c), self.from, self.to)
    }

    /// Couleur sans ce que le fond y a laissé.
    fn clean(&self, c: [f32; 3], a: f32) -> [f32; 3] {
        let mut c = c;
        if a < 1.0 {
            c = std::array::from_fn(|n| ((c[n] - (1.0 - a) * self.key[n]) / a.max(0.05)).clamp(0.0, 1.0));
        }
        if self.sat < 0.08 {
            return c;
        }
        // Un reflet du fond tire la couleur vers sa teinte.
        let k = 1.0 - smooth(self.far(&c), self.to + 0.05, self.to + 0.3);
        let t = tint(&c);
        let (ux, uy) = (self.tint[1] / self.sat, self.tint[2] / self.sat);
        let (along, across) = (t[1] * ux + t[2] * uy, (t[1] * uy - t[2] * ux).abs());
        let extra = (along - across * 0.6).max(0.0) * k;
        if extra <= 0.0 {
            return c;
        }
        let (u, v) = (t[1] - ux * extra, t[2] - uy * extra);
        let (r, b) = (t[0] + v / 0.713, t[0] + u / 0.564);
        [r, (t[0] - 0.299 * r - 0.114 * b) / 0.587, b].map(|v| v.clamp(0.0, 1.0))
    }
}

fn key(img: &mut Pixmap, cut: &Cut) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let k = Keyer::new(cut);
    let size = (w.max(h) as f32 / 1024.0).max(1.0);
    let (gw, gh) = (((w as f32 / size) as usize).max(1), ((h as f32 / size) as usize).max(1));
    let shift = (cut.edge.abs() >= 0.005)
        .then(|| Shift::new(&reduce(img, gw, gh).map(|c| [k.alpha(c)]), cut.edge))
        .flatten();
    let cols: Vec<_> = (0..w).map(|x| place(x, w, gw)).collect();
    for (y, row) in img.data_mut().chunks_exact_mut(w * 4).enumerate() {
        let gy = place(y, h, gh);
        for (x, d) in row.chunks_exact_mut(4).enumerate() {
            if d[3] == 0 {
                continue;
            }
            let c = straight(d);
            let mut a = k.alpha(&c);
            let out = k.clean(c, a);
            if let Some(s) = &shift {
                a = s.apply(a, cols[x], gy);
            }
            if a < FAINT { d.fill(0) } else { put(d, out, a) }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::model::{Asset, vec2};
    use crate::templates;

    /// Objet détouré livré avec le logiciel : sa transparence donne la bonne réponse.
    pub fn object(name: &str) -> Arc<Asset> {
        let i = ["micro", "megaphone", "trophee", "ampoule", "fusee", "casque"].iter().position(|n| *n == name);
        templates::object(i.unwrap())
    }

    /// Pose un objet au milieu d'un décor chargé. Rend l'image et l'opacité exacte de l'objet.
    pub fn on_scenery(a: &Asset, w: u32, h: u32) -> (Pixmap, Mask) {
        let scenery = |x: u32, y: u32| {
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            let n = ((x / 7 * 31 + y / 9 * 57) % 23) as f32;
            [90.0 + 90.0 * u + n, 120.0 + 60.0 * v + n, 150.0 - 70.0 * u * v + n].map(|v| v as u8)
        };
        on(a, w, h, scenery)
    }

    fn on(a: &Asset, w: u32, h: u32, back: impl Fn(u32, u32) -> [u8; 3]) -> (Pixmap, Mask) {
        let mut top = Pixmap::new(w, h).unwrap();
        let k = (w as f32 / a.image.width() as f32).min(h as f32 / a.image.height() as f32) * 0.8;
        let (dx, dy) = (w as f32 - a.image.width() as f32 * k, h as f32 - a.image.height() as f32 * k);
        let ts = tiny_skia::Transform::from_scale(k, k).post_translate(dx / 2.0, dy / 2.0);
        let q = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
        top.draw_pixmap(0, 0, a.image.as_ref(), &q, ts, None);
        let truth = top.data().chunks_exact(4).map(|p| p[3]).collect();
        for (i, d) in top.data_mut().chunks_exact_mut(4).enumerate() {
            let b = back(i as u32 % w, i as u32 / w);
            let k = 255 - d[3] as u32;
            (0..3).for_each(|c| d[c] = (d[c] as u32 + (b[c] as u32 * k + 127) / 255).min(255) as u8);
            d[3] = 255;
        }
        (top, Mask { w: w as usize, h: h as usize, data: truth })
    }

    /// Part commune de deux masques, quelles que soient leurs tailles.
    pub fn overlap(a: &Mask, b: &Mask) -> f32 {
        let (mut both, mut any) = (0, 0);
        for y in 0..300 {
            for x in 0..300 {
                let at = |m: &Mask| m.data[(y * m.h / 300) * m.w + x * m.w / 300] > 127;
                both += (at(a) && at(b)) as i32;
                any += (at(a) || at(b)) as i32;
            }
        }
        both as f32 / any.max(1) as f32
    }

    fn alpha(p: &Pixmap) -> Mask {
        let data = p.data().chunks_exact(4).map(|p| p[3]).collect();
        Mask { w: p.width() as usize, h: p.height() as usize, data }
    }

    fn error(a: &Mask, b: &Mask) -> f32 {
        a.data.iter().zip(&b.data).map(|(a, b)| a.abs_diff(*b) as f32).sum::<f32>() / a.data.len() as f32 / 255.0
    }

    fn shrunk(m: &Mask, w: usize, h: usize) -> Mask {
        let img = image::GrayImage::from_raw(m.w as u32, m.h as u32, m.data.clone()).unwrap();
        let s = image::imageops::resize(&img, w as u32, h as u32, image::imageops::FilterType::Triangle);
        Mask { w, h, data: s.into_raw() }
    }

    fn cut(mode: CutMode) -> Cut {
        Cut { mode, ..Cut::default() }
    }

    /// Un disque clair au milieu d'un fond sombre, et son masque à la taille voulue.
    fn disc(w: u32, h: u32, r: f32, gw: usize, gh: usize) -> (Pixmap, Mask) {
        let cover = |x: f32, y: f32| (r + 0.5 - (x - w as f32 / 2.0).hypot(y - h as f32 / 2.0)).clamp(0.0, 1.0);
        let mut p = Pixmap::new(w, h).unwrap();
        let mut full = vec![0; (w * h) as usize];
        for (i, d) in p.data_mut().chunks_exact_mut(4).enumerate() {
            let a = cover((i as u32 % w) as f32 + 0.5, (i as u32 / w) as f32 + 0.5);
            full[i] = (a * 255.0) as u8;
            let v = |f: f32, b: f32| (b + (f - b) * a) as u8;
            d.copy_from_slice(&[v(240.0, 20.0), v(200.0, 60.0), v(170.0, 30.0), 255]);
        }
        (p, shrunk(&Mask { w: w as usize, h: h as usize, data: full }, gw, gh))
    }

    /// Rayon du disque découpé, d'après sa surface.
    fn radius(p: &Pixmap) -> f32 {
        (p.data().chunks_exact(4).map(|p| p[3] as f32 / 255.0).sum::<f32>() / std::f32::consts::PI).sqrt()
    }

    #[test]
    fn keeping_everything_changes_nothing() {
        let (p, m) = disc(200, 100, 30.0, 64, 64);
        let mut c = cut(CutMode::Keep);
        c.edge = 0.5;
        assert!(apply(&p, Some(&m), &c) == p);
        // Tant que le masque n'est pas prêt, l'image reste entière.
        assert!(apply(&p, None, &cut(CutMode::Auto)) == p);
    }

    #[test]
    fn a_large_photo_keeps_a_sharp_well_placed_edge() {
        let (p, m) = disc(3000, 2000, 700.0, 512, 512);
        let out = apply(&p, Some(&m), &cut(CutMode::Auto));
        assert!((radius(&out) - 700.0).abs() < 1.0, "{}", radius(&out));
        // Largeur du passage de vide à plein, sur la ligne du milieu : l'agrandissement seul en ferait douze.
        let row = &out.data()[1000 * 3000 * 4..][..3000 * 4];
        let soft = row.chunks_exact(4).filter(|p| p[3] > 12 && p[3] < 243).count();
        assert!(soft <= 8, "{soft}");
    }

    #[test]
    fn the_edge_moves_both_ways() {
        let (p, m) = disc(1000, 1000, 300.0, 500, 500);
        let r = |edge| radius(&apply(&p, Some(&m), &Cut { edge, ..cut(CutMode::Auto) }));
        assert!((r(0.0) - 300.0).abs() < 1.0, "{}", r(0.0));
        assert!((r(-1.0) - 290.0).abs() < 2.0, "{}", r(-1.0));
        assert!((r(1.0) - 310.0).abs() < 2.0, "{}", r(1.0));
        assert!(r(-0.5) < r(0.0) && r(0.0) < r(0.5) && r(0.5) < r(1.0));
        // Le réglage part de zéro sans à-coup.
        assert!((r(-0.01) - r(0.0)).abs() < 0.3);
    }

    #[test]
    fn a_transparent_picture_stays_transparent() {
        let (mut p, m) = disc(300, 300, 100.0, 128, 128);
        for (i, d) in p.data_mut().chunks_exact_mut(4).enumerate() {
            if i % 300 < 150 {
                d.fill(0);
            }
        }
        for mode in [CutMode::Auto, CutMode::Key] {
            let c = Cut { key: Color::hex(0x143C1E), ..cut(mode) };
            let out = apply(&p, Some(&m), &c);
            let at = |x: usize| out.data()[(150 * 300 + x) * 4 + 3];
            assert_eq!((at(100), at(200)), (0, 255), "{mode:?}");
            assert_eq!(at(10), 0);
        }
    }

    #[test]
    fn a_plain_colour_goes_away_with_its_rim() {
        let (green, truth) = on(&object("trophee"), 800, 800, |x, y| {
            // Un vrai fond vert n'est jamais éclairé partout pareil.
            let k = 0.85 + 0.15 * (x as f32 / 800.0) + 0.05 * (y as f32 / 90.0).sin();
            [30.0, 180.0, 70.0].map(|v| (v * k) as u8)
        });
        let c = Cut { key: backdrop(&green), ..cut(CutMode::Key) };
        assert!(c.key.g > 140 && c.key.r < 50, "{:?}", c.key);
        let out = apply(&green, None, &c);
        assert!(error(&alpha(&out), &truth) < 0.012, "{}", error(&alpha(&out), &truth));
        // Aucun liseré : nulle part le vert ne domine franchement.
        let rim = out.data().chunks_exact(4).filter(|p| p[3] > 30);
        let bad = rim.filter(|p| p[1] as i32 - p[0].max(p[2]) as i32 > 24).count();
        assert!(bad < 60, "{bad}");
    }

    #[test]
    fn a_white_background_goes_away_too() {
        let (white, truth) = on(&object("casque"), 600, 600, |_, _| [250, 250, 250]);
        let key = backdrop(&white);
        assert_eq!((key.r, key.g, key.b), (250, 250, 250));
        let out = apply(&white, None, &Cut { key, tol: 0.1, ..cut(CutMode::Key) });
        assert!(overlap(&alpha(&out), &truth) > 0.9, "{}", overlap(&alpha(&out), &truth));
    }

    #[test]
    fn the_old_background_leaves_no_colour_on_the_edge() {
        let (p, m) = disc(1200, 1200, 400.0, 400, 400);
        let out = apply(&p, Some(&m), &cut(CutMode::Auto));
        // Le disque est (240, 200, 170) : son bord doit l'être aussi.
        for q in out.data().chunks_exact(4).filter(|q| q[3] > 60 && q[3] < 250) {
            let c = straight(q).map(|v| v * 255.0);
            assert!((c[0] - 240.0).abs() < 34.0 && (c[1] - 200.0).abs() < 30.0, "{c:?} {}", q[3]);
        }
    }

    #[test]
    fn the_brush_has_the_last_word() {
        let (p, m) = disc(400, 200, 60.0, 128, 64);
        let line = |keep, size, pts: &[(f32, f32)]| Touch {
            when: None,
            keep,
            size,
            points: pts.iter().map(|p| vec2(p.0, p.1)).collect(),
        };
        let look = |touches: Vec<Touch>, w: u32, h: u32, mode| {
            let mut q = Pixmap::new(w, h).unwrap();
            let k = w as f32 / 400.0;
            q.draw_pixmap(0, 0, p.as_ref(), &Default::default(), tiny_skia::Transform::from_scale(k, k), None);
            let out = apply(&q, Some(&m), &Cut { touches, key: Color::hex(0x143C1E), ..cut(mode) });
            move |x: f32, y: f32| {
                let i = (y * h as f32) as usize * w as usize + (x * w as f32) as usize;
                <[u8; 4]>::try_from(&out.data()[i * 4..][..4]).unwrap()
            }
        };
        let keep = line(true, 0.1, &[(0.05, 0.1), (0.25, 0.1)]);
        let erase = line(false, 0.05, &[(0.5, 0.5)]);
        for mode in [CutMode::Auto, CutMode::Key] {
            // La même retouche tombe au même endroit à toutes les tailles.
            for (w, h) in [(400, 200), (1600, 800)] {
                let at = look(vec![keep.clone(), erase.clone()], w, h, mode);
                assert_eq!(at(0.15, 0.1), [20, 60, 30, 255], "le fond revient avec sa couleur");
                assert_eq!(at(0.15, 0.3)[3], 0);
                assert_eq!(at(0.5, 0.5)[3], 0);
                assert_eq!(at(0.45, 0.5)[3], 255);
                // Un coup posé après recouvre les précédents.
                let again = line(true, 0.05, &[(0.5, 0.5)]);
                let at = look(vec![erase.clone(), again], w, h, mode);
                assert_eq!(at(0.5, 0.5)[3], 255);
            }
        }
    }

    #[test]
    fn a_stroke_may_leave_the_picture() {
        let t = Touch { keep: true, size: 0.2, points: vec![vec2(-0.5, -0.5), vec2(1.5, 1.5)], when: None };
        let mut n = 0;
        stroke(&t, 100, 50, |i, c| {
            assert!(i < 5000 && c > 0.0 && c <= 1.0);
            n += 1;
        });
        assert!(n > 1000);
        stroke(&Touch { points: vec![], ..t.clone() }, 100, 50, |_, _| panic!());
        stroke(&Touch { points: vec![vec2(3.0, 3.0)], ..t }, 100, 50, |_, _| panic!());
    }

    /// Un disque de 20 cases de large, suivi sans bouger. Certaines cases sont perdues : non reconnues, ou
    /// (`astray`) prises pour un point loin du trait.
    fn holed(astray: bool, lost: impl Fn(i32, i32) -> bool) -> Paint {
        let bad = if astray { [0.4, 0.0, 1.0] } else { [0.0, 0.0, 0.0] };
        let v = (0..64 * 36).map(|i| if lost(i % 64 - 32, i / 64 - 18) { bad } else { [0.0, 0.0, 1.0] }).collect();
        let t = Touch { keep: false, size: 20.0 / 64.0, points: vec![vec2(0.5, 0.5)], when: None };
        let mut p = Paint::new(640, 360);
        p.touch_moved(&t, &Grid { w: 64, h: 36, v });
        p
    }

    /// Part effacée au milieu de la case (x, y), comptée depuis le centre du disque.
    fn wiped(p: &Paint, x: i32, y: i32) -> f32 {
        p.marks[((18 + y) * 10 + 5) as usize * 640 + ((32 + x) * 10 + 5) as usize].1
    }

    #[test]
    fn a_ring_stays_open_wherever_it_goes() {
        let around = |i: i32| (i as f32 * 0.1).sin_cos();
        let points = (0..64).map(|i| vec2(0.5 + around(i).0 * 40.0 / 640.0, 0.5 + around(i).1 * 40.0 / 360.0)).collect();
        let t = Touch { keep: false, size: 50.0 / 640.0, points, when: None };
        let mut p = Paint::new(640, 360);
        // Déplacé de dix cases vers la gauche.
        p.touch_moved(&t, &Grid { w: 64, h: 36, v: vec![[10.0 / 64.0, 0.0, 1.0]; 64 * 36] });
        assert_eq!((wiped(&p, -10, 0), wiped(&p, -14, 0)), (0.0, 1.0));
    }

    #[test]
    fn a_doubt_leaves_no_veil() {
        let t = Touch { keep: false, size: 20.0 / 64.0, points: vec![vec2(0.5, 0.5)], when: None };
        for (trust, erased) in [(0.8, 1.0), (0.2, 0.0)] {
            let mut p = Paint::new(640, 360);
            p.touch_moved(&t, &Grid { w: 64, h: 36, v: vec![[0.0, 0.0, trust]; 64 * 36] });
            assert_eq!(wiped(&p, 0, 0), erased);
        }
    }

    #[test]
    fn a_small_hole_inside_a_moved_stroke_is_filled() {
        for astray in [false, true] {
            let p = holed(astray, |x, y| (0..3).contains(&x) && (0..3).contains(&y));
            // Aucun point du trou, ni de son pourtour, ne reste sale.
            let inside = (150..215).flat_map(|y| p.marks[y * 640 + 290..y * 640 + 370].iter().map(|m| m.1));
            assert!(inside.fold(1.0f32, f32::min) > 0.97, "{astray}");
            assert_eq!(wiped(&p, 14, 0), 0.0, "rien ne déborde du trait");
            // Un liseré découvert derrière le sujet touche le bord du trait : il reste intact.
            let p = holed(astray, |x, _| x >= 7);
            assert!(wiped(&p, 8, 0) < 0.01 && wiped(&p, 8, 3) < 0.01 && wiped(&p, 4, 0) > 0.99);
            // Un objet passé devant est trop grand pour être une erreur.
            let p = holed(astray, |x, y| x.abs() <= 4 && y.abs() <= 4);
            assert!(wiped(&p, 0, 0) < 0.01 && wiped(&p, -7, 0) > 0.99);
        }
    }
}
