//! Les traits d'une image : son contour, et la limite entre ses couleurs. De quoi la dessiner au crayon.

use crate::Within;
use crate::Color;
use crate::geom::trim;
use tiny_skia::{Path, PathBuilder, Pixmap, Transform};

/// Côté de l'image étudiée, en points.
const SIDE: f32 = 900.0;
/// Couleurs principales retenues, au plus.
const COLOURS: usize = 7;
/// Traits gardés, au plus : les plus longs.
const LINES: usize = 260;

/// Un trait d'un seul tenant, dans le carré de (0, 0) à (1, 1).
#[derive(Debug)]
struct Line {
    path: Path,
    color: Color,
    /// Longueur, en côtés de l'image.
    len: f32,
}

/// Tous les traits d'une image, des plus longs aux plus courts.
#[derive(Debug)]
pub struct Outline {
    lines: Vec<Line>,
}

impl Outline {
    pub fn of(image: &Pixmap) -> Outline {
        let (w, h) = (image.width() as usize, image.height() as usize);
        let side = w.max(h) as f32;
        let (mains, flat) = main_colours(image);
        // Une photo n'a pas d'aplats : on n'en garde que les grandes masses.
        let (soft, short) = if flat { (1.0, 0.012) } else { ((side * 0.007).max(1.0), 0.08) };
        let n = mains.len() + 1;
        let mut share: Vec<Vec<f32>> = vec![vec![0.0; w * h]; n];
        for (i, p) in image.pixels().iter().enumerate() {
            let k = if p.alpha() < 128 { 0 } else { nearest(&mains, rgb(p)) + 1 };
            share[k][i] = 1.0;
        }
        std::thread::scope(|s| {
            for m in &mut share {
                s.spawn(move || blur(m, w, h, soft));
            }
        });
        // Ce qui l'emporte à chaque endroit, et de combien.
        let lead = |k: usize, i: usize| {
            let best = (0..n).filter(|j| *j != k).map(|j| share[j][i]).fold(0.0, f32::max);
            share[k][i] - best
        };
        let win = |i: usize| (0..n).max_by(|a, b| share[*a][i].total_cmp(&share[*b][i])).unwrap_or(0);
        let mut done = vec![false; (w + 1) * (h + 1) * 2];
        let mut lines = Vec::new();
        // Le contour d'abord, puis chaque couleur ; une limite déjà tracée ne l'est pas deux fois.
        for k in 0..n {
            let field = |x: i32, y: i32| {
                if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
                    return if k == 0 { 1.0 } else { -1.0 };
                }
                lead(k, y as usize * w + x as usize)
            };
            for line in contours(w, h, field, &mut done) {
                let len = line.windows(2).map(|p| (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1)).sum::<f32>() / side;
                if len < short {
                    continue;
                }
                let (mut votes, mid) = ([0u32; COLOURS + 1], line.len() / 2);
                for p in line.iter().step_by((mid / 12).max(1)) {
                    for (dx, dy) in [(-3.0, 0.0), (3.0, 0.0), (0.0, -3.0), (0.0, 3.0)] {
                        let (x, y) = ((p.0 + dx).within(0.0, w as f32 - 1.0), (p.1 + dy).within(0.0, h as f32 - 1.0));
                        votes[win(y as usize * w + x as usize)] += 1;
                    }
                }
                let sides = (1..n).filter(|j| votes[*j] * 5 > votes.iter().sum()).map(|j| mains[j - 1]);
                let color = pencil(sides);
                if let Some(path) = smooth(&line, w as f32, h as f32) {
                    lines.push(Line { path, color, len });
                }
            }
        }
        lines.sort_by(|a, b| b.len.total_cmp(&a.len));
        lines.truncate(LINES);
        Outline { lines }
    }

    #[cfg(test)]
    pub fn lengths(&self) -> Vec<f32> {
        self.lines.iter().map(|l| l.len).collect()
    }

    /// Les traits déjà faits quand on en est à `part`, posés par `at`. Une couleur par chemin.
    pub fn drawn(&self, part: f32, at: Transform) -> Vec<(Color, Path)> {
        let mut out: Vec<(Color, PathBuilder)> = Vec::new();
        let n = self.lines.len().max(1) as f32;
        for (i, l) in self.lines.iter().enumerate() {
            // Les grands traits partent les premiers et prennent leur temps.
            let from = 0.55 * (i as f32 / n).sqrt();
            let dur = 0.25 + 0.2 * (l.len / 2.0).min(1.0);
            // Le crayon part tout de suite et ralentit en finissant son trait.
            let p = crate::Ease::Out.apply(((part - from) / dur).clamp(0.0, 1.0));
            if p <= 0.0 {
                continue;
            }
            let path = if p < 1.0 { trim(&l.path, p) } else { Some(l.path.clone()) };
            let Some(path) = path.and_then(|p| p.transform(at)) else { continue };
            match out.iter_mut().find(|o| o.0 == l.color) {
                Some(o) => o.1.push_path(&path),
                None => {
                    let mut b = PathBuilder::new();
                    b.push_path(&path);
                    out.push((l.color, b));
                }
            }
        }
        out.into_iter().filter_map(|(c, b)| Some((c, b.finish()?))).collect()
    }
}

/// Tout ce que l'image recouvre, trous compris, dans le carré de (0, 0) à (1, 1). À remplir en pair-impair.
pub fn silhouette(image: &Pixmap) -> Option<Path> {
    let (w, h) = (image.width() as usize, image.height() as usize);
    let field = |x: i32, y: i32| {
        let inside = x >= 0 && y >= 0 && x < w as i32 && y < h as i32;
        if inside { image.pixels()[y as usize * w + x as usize].alpha() as f32 - 127.5 } else { -127.5 }
    };
    let mut b = PathBuilder::new();
    let mut done = vec![false; (w + 1) * (h + 1) * 2];
    for line in contours(w, h, field, &mut done).iter().filter(|l| l.len() > 8) {
        if let Some(p) = smooth(line, w as f32, h as f32) {
            b.push_path(&p);
            b.close();
        }
    }
    b.finish()
}

/// Largeur maximale conseillée de l'image à étudier.
pub fn scale(w: u32, h: u32) -> f32 {
    SIDE / w.max(h) as f32
}

type Rgb = [f32; 3];

fn rgb(p: &tiny_skia::PremultipliedColorU8) -> Rgb {
    let c = p.demultiply();
    [c.red() as f32, c.green() as f32, c.blue() as f32]
}

fn far(a: Rgb, b: Rgb) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
}

fn nearest(mains: &[Rgb], c: Rgb) -> usize {
    (0..mains.len()).min_by(|a, b| far(mains[*a], c).total_cmp(&far(mains[*b], c))).unwrap_or(0)
}

/// Couleurs qui couvrent le plus de place, et vrai si l'image n'est faite que d'aplats.
pub(crate) fn main_colours(image: &Pixmap) -> (Vec<Rgb>, bool) {
    let mut bins = vec![(0u32, [0.0f32; 3]); 4096];
    let (mut seen, step) = (0, (image.pixels().len() / 250_000).max(1));
    let sample = || image.pixels().iter().step_by(step).filter(|p| p.alpha() > 200);
    for p in sample() {
        let c = rgb(p);
        let b = &mut bins[(c[0] as usize / 16) << 8 | (c[1] as usize / 16) << 4 | c[2] as usize / 16];
        (b.0, seen) = (b.0 + 1, seen + 1);
        (0..3).for_each(|i| b.1[i] += c[i]);
    }
    bins.retain(|b| b.0 > 0);
    bins.sort_by_key(|b| std::cmp::Reverse(b.0));
    let mut out: Vec<Rgb> = Vec::new();
    for (n, sum) in bins {
        let c = sum.map(|v| v / n as f32);
        if n * 250 < seen || out.len() == COLOURS {
            break;
        }
        if out.iter().all(|o| far(*o, c) > 62.0) {
            out.push(c);
        }
    }
    if out.is_empty() {
        out.push([128.0; 3]);
    }
    let close = sample().filter(|p| far(out[nearest(&out, rgb(p))], rgb(p)) < 26.0).count();
    let flat = close * 100 >= sample().count() * 82;
    (out, flat)
}

/// Un crayon qui se voit autant sur du blanc que sur du noir, à partir des couleurs qu'il sépare.
fn pencil(sides: impl Iterator<Item = Rgb>) -> Color {
    let luma = |c: &Rgb| 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
    let best = sides.min_by(|a, b| (luma(a) - 128.0).abs().total_cmp(&(luma(b) - 128.0).abs())).unwrap_or([128.0; 3]);
    let l = luma(&best);
    let gray = ((l - 128.0).abs() / 128.0 - 0.45).max(0.0) * 1.1;
    let v = best.map(|v| (v + (122.0 - v) * gray.min(1.0)).round() as u8);
    Color { r: v[0], g: v[1], b: v[2], a: 255 }
}

/// Flou rapide, en largeur puis en hauteur.
pub(crate) fn blur(v: &mut [f32], w: usize, h: usize, sigma: f32) {
    if sigma < 0.3 {
        return;
    }
    // Deux passages d'une moyenne glissante, aux bords fondus : assez rond pour ce qu'on en fait.
    let r = (sigma * 1.73 - 0.5).max(0.5);
    let (n, edge) = (r.floor() as i32, r.fract());
    let line = |get: &dyn Fn(usize) -> f32, len: usize, out: &mut [f32]| {
        let at = |i: i32| get(i.within(0, len as i32 - 1) as usize);
        let mut sum: f32 = (-n..=n).map(at).sum();
        for (i, o) in out.iter_mut().enumerate().take(len) {
            let i = i as i32;
            *o = (sum + edge * (at(i - n - 1) + at(i + n + 1))) / (2.0 * r + 1.0);
            sum += at(i + n + 1) - at(i - n);
        }
    };
    let (mut row, mut col) = (vec![0.0; w], vec![0.0; h]);
    for _ in 0..2 {
        for y in 0..h {
            let l = &v[y * w..][..w];
            line(&|i| l[i], w, &mut row);
            v[y * w..][..w].copy_from_slice(&row);
        }
        for x in 0..w {
            line(&|i| v[i * w + x], h, &mut col);
            (0..h).for_each(|y| v[y * w + x] = col[y]);
        }
    }
}

type Pt = (f32, f32);

/// Lignes où `field` passe par zéro. `done` retient les croisements déjà suivis par une autre ligne.
fn contours(w: usize, h: usize, field: impl Fn(i32, i32) -> f32, done: &mut [bool]) -> Vec<Vec<Pt>> {
    // Une grille plus large d'un point de chaque côté : une forme qui touche le bord se referme.
    let gw = w + 1;
    let id = |x: usize, y: usize, down: bool| (y * gw + x) * 2 + down as usize;
    let mut above = vec![0.0; w + 2];
    let mut below: Vec<f32> = (0..w as i32 + 2).map(|x| field(x - 1, -1)).collect();
    let mut next: Vec<(u32, u32, Pt)> = Vec::new();
    for y in 0..=h {
        std::mem::swap(&mut above, &mut below);
        (0..w + 2).for_each(|x| below[x] = field(x as i32 - 1, y as i32));
        for x in 0..=w {
            let v = [above[x], above[x + 1], below[x + 1], below[x]];
            let on = v.map(|v| v > 0.0);
            if on == [on[0]; 4] {
                continue;
            }
            // Côtés du carreau, dans le sens des aiguilles : haut, droite, bas, gauche.
            let (ox, oy) = (x as f32 - 0.5, y as f32 - 0.5);
            let cut = |a: usize, b: usize| (v[a] / (v[a] - v[b])).clamp(0.02, 0.98);
            let side = |s: usize| match s {
                0 => (id(x, y, false), (ox + cut(0, 1), oy)),
                1 => (if x < w { id(x + 1, y, true) } else { usize::MAX >> 1 }, (ox + 1.0, oy + cut(1, 2))),
                2 => (if y < h { id(x, y + 1, false) } else { usize::MAX >> 1 }, (ox + cut(3, 2), oy + 1.0)),
                _ => (id(x, y, true), (ox, oy + cut(0, 3))),
            };
            // Le trait garde toujours l'intérieur du même côté : il entre où l'on passe de vide à plein.
            let mut ins = (0..4).filter(|s| !on[*s] && on[(s + 1) % 4]);
            let outs: Vec<usize> = (0..4).filter(|s| on[*s] && !on[(s + 1) % 4]).collect();
            let mut link = |a: usize, b: usize| {
                let ((a, p), (b, _)) = (side(a), side(b));
                next.push((a as u32, b as u32, p));
            };
            match (ins.next(), ins.next()) {
                (Some(a), None) => link(a, outs[0]),
                (Some(a), Some(b)) => {
                    let joined = v.iter().sum::<f32>() > 0.0;
                    let turn = |s: usize| if joined { (s + 3) % 4 } else { (s + 1) % 4 };
                    link(a, turn(a));
                    link(b, turn(b));
                }
                _ => {}
            }
        }
    }
    next.sort_unstable_by_key(|n| n.0);
    let find = |e: u32| next.binary_search_by_key(&e, |n| n.0).ok();
    let mut used = vec![false; next.len()];
    let mut out = Vec::new();
    for start in 0..next.len() {
        if used[start] {
            continue;
        }
        let (mut line, mut i) = (Vec::new(), start);
        let mut pieces: Vec<Vec<Pt>> = Vec::new();
        let mut whole = true;
        // Vrai si la ligne commence au milieu d'un trait encore à faire.
        let open = !done.get(next[start].0 as usize).copied().unwrap_or(false);
        while !used[i] {
            used[i] = true;
            let (e, to, p) = next[i];
            let seen = done.get_mut(e as usize).map(|d| std::mem::replace(d, true)).unwrap_or(false);
            line.push(p);
            if seen {
                whole = false;
                if line.len() > 2 {
                    pieces.push(std::mem::take(&mut line));
                }
                line.clear();
                line.push(p);
            }
            match find(to) {
                Some(n) => i = n,
                None => break,
            }
        }
        if whole && i == start {
            line.push(line[0]);
        } else if open && i == start && !pieces.is_empty() {
            line.append(&mut pieces.remove(0));
        }
        pieces.push(line);
        out.extend(pieces.into_iter().filter(|p| p.len() > 2));
    }
    out
}

/// Ligne en escalier → courbe douce, ramenée entre 0 et 1.
fn smooth(line: &[Pt], w: f32, h: f32) -> Option<Path> {
    let closed = line.first() == line.last();
    // Un point sur trois suffit, la courbe arrondit le reste.
    let mut p: Vec<Pt> = line.iter().copied().step_by(3).collect();
    if !closed || p.len() < 3 {
        p.push(*line.last()?);
    }
    let mid = |a: Pt, b: Pt| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    let mut b = PathBuilder::new();
    let n = p.len();
    if closed && n > 3 {
        if p[0] == p[n - 1] {
            p.pop();
        }
        let n = p.len();
        let first = mid(p[n - 1], p[0]);
        b.move_to(first.0, first.1);
        for i in 0..n {
            let m = mid(p[i], p[(i + 1) % n]);
            b.quad_to(p[i].0, p[i].1, m.0, m.1);
        }
    } else {
        b.move_to(p[0].0, p[0].1);
        for i in 1..n - 1 {
            let m = if i == n - 2 { p[n - 1] } else { mid(p[i], p[i + 1]) };
            b.quad_to(p[i].0, p[i].1, m.0, m.1);
        }
        b.line_to(p[n - 1].0, p[n - 1].1);
    }
    b.finish()?.transform(Transform::from_translate(0.5, 0.5).post_scale(1.0 / w, 1.0 / h))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(w: u32, h: u32, of: impl Fn(f32, f32) -> [u8; 4]) -> Pixmap {
        let mut pm = Pixmap::new(w, h).unwrap();
        for (i, d) in pm.data_mut().chunks_exact_mut(4).enumerate() {
            let c = of((i as u32 % w) as f32 + 0.5, (i as u32 / w) as f32 + 0.5);
            d.copy_from_slice(&if c[3] == 0 { [0; 4] } else { c });
        }
        pm
    }

    #[test]
    fn a_disc_is_one_round_line() {
        let o = Outline::of(&image(300, 300, |x, y| if (x - 150.0).hypot(y - 150.0) < 100.0 { [200, 40, 40, 255] } else { [0; 4] }));
        let l = o.lengths();
        assert_eq!(l.len(), 1, "{l:?}");
        assert!((l[0] - std::f32::consts::TAU / 3.0).abs() < 0.12, "{l:?}");
        let b = o.lines[0].path.bounds();
        for v in [b.left() - 1.0 / 6.0, b.top() - 1.0 / 6.0, b.right() - 5.0 / 6.0, b.bottom() - 5.0 / 6.0] {
            assert!(v.abs() < 0.01, "{b:?}");
        }
        assert_eq!(o.lines[0].color, Color::hex(0xC82828));
    }

    #[test]
    fn two_colours_make_two_lines_and_a_shared_border_is_drawn_once() {
        // Un disque dans un disque.
        let o = Outline::of(&image(300, 300, |x, y| match (x - 150.0).hypot(y - 150.0) {
            r if r < 50.0 => [20, 20, 120, 255],
            r if r < 100.0 => [220, 180, 40, 255],
            _ => [0; 4],
        }));
        assert_eq!(o.lengths().len(), 2, "{:?}", o.lengths());
        // Deux moitiés collées : le tour, et une ligne au milieu.
        let o = Outline::of(&image(300, 300, |x, y| match (x, y) {
            _ if !(50.0..250.0).contains(&x) || !(50.0..250.0).contains(&y) => [0; 4],
            _ if x < 150.0 => [20, 20, 120, 255],
            _ => [220, 180, 40, 255],
        }));
        let all: f32 = o.lengths().iter().sum();
        assert!((all - (4.0 * 200.0 + 200.0) / 300.0).abs() < 0.15, "{:?}", o.lengths());
    }

    #[test]
    fn the_drawing_grows_until_it_is_whole() {
        let o = Outline::of(&image(400, 200, |x, _| if x % 100.0 < 60.0 { [30, 90, 200, 255] } else { [0; 4] }));
        let len = |part| -> f32 {
            let lines = o.drawn(part, Transform::from_scale(400.0, 200.0));
            lines.iter().map(|(_, p)| crate::geom::length(p)).sum()
        };
        let l: Vec<f32> = [0.0, 0.2, 0.5, 0.8, 1.0].map(len).to_vec();
        assert!(l[0] == 0.0 && l.is_sorted() && l[1] > 0.0 && l[3] > l[2] * 1.05, "{l:?}");
        assert!((l[4] / (4.0 * 520.0) - 1.0).abs() < 0.06, "{l:?}");
    }

    #[test]
    fn a_photo_an_empty_picture_or_a_tiny_one_stay_reasonable() {
        let noisy = image(600, 400, |x, y| {
            let v = |k: f32| (((x * k).sin() + (y * k * 0.7).cos()) * 60.0 + 128.0) as u8;
            [v(0.02), v(0.05), v(0.3), 255]
        });
        let l = Outline::of(&noisy).lengths();
        assert!(!l.is_empty() && l.len() <= LINES && l.iter().all(|l| *l >= 0.08), "{}", l.len());
        assert!(Outline::of(&image(64, 64, |_, _| [0; 4])).lengths().is_empty());
        Outline::of(&image(1, 1, |_, _| [9, 9, 9, 255]));
        Outline::of(&image(300, 2, |_, _| [9, 9, 9, 255]));
    }
}
