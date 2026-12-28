//! Reboucher une photo derrière son sujet : le trou se remplit avec des morceaux du décor alentour, du plus
//! grossier au plus fin. C'est deviné, mais crédible sur la bande qui se découvre quand la caméra bouge.

use crate::Within;
use super::Mask;
use tiny_skia::Pixmap;

/// Demi-côté des morceaux comparés.
const R: usize = 3;
/// Côté auquel on cherche. Au-delà, les mêmes morceaux sont repris dans la photo d'origine.
const WORK: usize = 900;
/// Bandes cherchées en même temps : toujours autant, pour un même résultat sur toutes les machines.
const BANDS: usize = 8;

/// Ce qui est bon à garder, mais pas à recopier ailleurs.
pub const BAR: u8 = 128;

type Px = [f32; 4];

/// Une taille de l'image. `hole` : à inventer. `src` : centre d'un morceau entièrement connu.
struct Level {
    w: usize,
    h: usize,
    img: Vec<Px>,
    hole: Vec<bool>,
    /// Connu, mais à ne pas recopier ailleurs. Vide : rien de tel.
    bar: Vec<bool>,
}

/// La photo sans son sujet. `None` si presque rien ne reste pour deviner le décor.
pub fn behind(img: &Pixmap, mask: &Mask) -> Option<Pixmap> {
    invent(img, mask, false)
}

/// La photo sans ce que couvre le masque, pour un trou qui restera sous les yeux : ce qu'on invente est aussi chargé
/// que ce qui l'entoure, et vient plutôt d'à côté. Le masque est déjà assez large ; à moitié plein (`BAR`), un point
/// est bon à garder mais pas à recopier.
pub fn erase(img: &Pixmap, mask: &Mask) -> Option<Pixmap> {
    invent(img, mask, true)
}

fn invent(img: &Pixmap, mask: &Mask, rich: bool) -> Option<Pixmap> {
    let (fw, fh) = (img.width() as usize, img.height() as usize);
    let k = (WORK as f32 / fw.max(fh) as f32).min(1.0);
    let (w, h) = (((fw as f32 * k).round() as usize).max(1), ((fh as f32 * k).round() as usize).max(1));
    // Le bord du sujet déteint sur le décor : on creuse un peu plus large que lui.
    let grow = if rich { 1 } else { (w.max(h) as f32 * 0.012).ceil() as usize + 1 };
    let hole = dilate(&(0..w * h).map(|i| look(mask, (i % w) as f32 / w as f32, (i / w) as f32 / h as f32, w, h) > if rich { 0.6 } else { 0.08 }).collect::<Vec<_>>(), w, h, grow);
    let mut levels = vec![shrink(img, w, h, hole)];
    if rich {
        levels[0].bar = (0..w * h).map(|i| look(mask, (i % w) as f32 / w as f32, (i / w) as f32 / h as f32, w, h) > 0.4).collect();
    }
    while levels.last().is_some_and(|l| l.w.min(l.h) > 2 * (8 * R + 4)) {
        let next = halve(levels.last()?);
        levels.push(next);
    }
    let mut field: Option<(usize, usize, Vec<[i32; 2]>)> = None;
    let n = levels.len();
    for (i, l) in levels.iter_mut().enumerate().rev() {
        let src = sources(l);
        if src.len() < 60 {
            // Trop grossier pour qu'un seul morceau tienne à côté du trou.
            if i == 0 {
                return None;
            }
            continue;
        }
        let mut s = Search::new(l, src, field.take(), (n - i) as u32, rich);
        let rounds = if i == 0 { 2 } else if i + 1 == n { 14 } else { 5 };
        for r in 0..rounds {
            s.seek(if i == 0 { 3 } else { 4 });
            s.vote(i == 0 && r + 1 == rounds);
        }
        field = Some((s.l.w, s.l.h, s.to));
    }
    let (_, _, to) = field?;
    let level = &levels[0];
    let shift = blend(level, &to);
    Some(patch(img, level, &to, &shift))
}

/// Ce qu'il faut ajouter à chaque point copié pour que les morceaux se raccordent : on garde leurs dessins, pas leurs
/// teintes, et la couleur coule depuis le bord du trou (équation de Poisson).
fn blend(l: &Level, to: &[[i32; 2]]) -> Vec<Px> {
    let (w, h) = (l.w, l.h);
    let at = |x: i32, y: i32| y as usize * w + x as usize;
    let sides = [(-1, 0), (1, 0), (0, -1), (0, 1)];
    let sub = |a: Px, b: Px| [a[0] - b[0], a[1] - b[1], a[2] - b[2], 0.0];
    let color = |i: usize| if l.hole[i] { l.img[at(to[i][0], to[i][1])] } else { l.img[i] };
    // Écart entre la pente voulue et celle qu'on a : nul partout sauf aux raccords.
    let mut rest = vec![[0.0f32; 4]; w * h];
    for i in (0..w * h).filter(|i| l.hole[*i]) {
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        for (dx, dy) in sides {
            let (x, y) = (x + dx, y + dy);
            if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
                continue;
            }
            let j = at(x, y);
            let slope = |i: usize, dx: i32, dy: i32| sub(l.img[at(to[i][0], to[i][1])], l.img[at(to[i][0] + dx, to[i][1] + dy)]);
            let mine = slope(i, dx, dy);
            let want = if l.hole[j] {
                let theirs = slope(j, -dx, -dy);
                [0, 1, 2, 3].map(|c| (mine[c] - theirs[c]) * 0.5)
            } else {
                mine
            };
            let have = sub(color(i), color(j));
            (0..3).for_each(|c| rest[i][c] += want[c] - have[c]);
        }
    }
    let mut e = vec![[0.0f32; 4]; w * h];
    solve(&mut e, &rest, &l.hole, w, h);
    e.iter_mut().flatten().for_each(|v| *v = v.clamp(-90.0, 90.0));
    e
}

/// Résout « somme des écarts avec les voisins = `rest` » dans le trou, en partant d'une version plus petite.
fn solve(e: &mut [Px], rest: &[Px], hole: &[bool], w: usize, h: usize) {
    if w.min(h) > 8 {
        let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
        let (mut r, mut o) = (vec![[0.0f32; 4]; cw * ch], vec![true; cw * ch]);
        for i in 0..w * h {
            let j = (i / w / 2) * cw + i % w / 2;
            o[j] &= hole[i];
            (0..3).for_each(|c| r[j][c] += rest[i][c]);
        }
        let mut small = vec![[0.0f32; 4]; cw * ch];
        solve(&mut small, &r, &o, cw, ch);
        for i in (0..w * h).filter(|i| hole[*i]) {
            e[i] = small[(i / w / 2) * cw + i % w / 2];
        }
    }
    let list: Vec<u32> = (0..w * h).filter(|i| hole[*i]).map(|i| i as u32).collect();
    let rounds = if w.max(h) > WORK / 2 { 40 } else { 80 };
    for _ in 0..rounds {
        for odd in 0..2 {
            for i in &list {
                let i = *i as usize;
                let (x, y) = (i % w, i / w);
                if (x + y) % 2 != odd {
                    continue;
                }
                let (mut s, mut n) = (rest[i], 0.0);
                let mut add = |j: usize| {
                    (0..4).for_each(|c| s[c] += e[j][c]);
                    n += 1.0;
                };
                if x > 0 {
                    add(i - 1);
                }
                if x + 1 < w {
                    add(i + 1);
                }
                if y > 0 {
                    add(i - w);
                }
                if y + 1 < h {
                    add(i + w);
                }
                (0..4).for_each(|c| e[i][c] += (s[c] / n - e[i][c]) * 1.7);
            }
        }
    }
}

/// Valeur du masque autour de (u, v), 0..1.
fn look(m: &Mask, u: f32, v: f32, w: usize, h: usize) -> f32 {
    // Le masque est souvent plus fin que l'image de travail : on garde le plus fort de ce qu'un point recouvre.
    let (x0, y0) = ((u * m.w as f32) as usize, (v * m.h as f32) as usize);
    let (nx, ny) = (m.w.div_ceil(w), m.h.div_ceil(h));
    let mut most = 0;
    for y in y0..(y0 + ny).min(m.h) {
        for x in x0..(x0 + nx).min(m.w) {
            most = most.max(m.data[y * m.w + x]);
        }
    }
    most as f32 / 255.0
}

/// Élargit de `r` points, en rond.
fn dilate(m: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
    let d = far(m, w, h);
    d.iter().map(|d| *d <= r as f32).collect()
}

/// Distance au point vrai le plus proche.
pub(crate) fn far(m: &[bool], w: usize, h: usize) -> Vec<f32> {
    const D: f32 = std::f32::consts::SQRT_2;
    let mut d: Vec<f32> = m.iter().map(|m| if *m { 0.0 } else { 1e9 }).collect();
    let mut pass = |order: &mut dyn Iterator<Item = usize>, s: isize| {
        for i in order {
            let (x, y) = ((i % w) as isize, (i / w) as isize);
            for (dx, dy, c) in [(-1, 0, 1.0), (-1, -1, D), (0, -1, 1.0), (1, -1, D)] {
                let (x, y) = (x + dx * s, y + dy * s);
                if x >= 0 && y >= 0 && x < w as isize && y < h as isize {
                    d[i] = d[i].min(d[y as usize * w + x as usize] + c);
                }
            }
        }
    };
    pass(&mut (0..w * h), 1);
    pass(&mut (0..w * h).rev(), -1);
    d
}

/// L'image à la taille de travail. Chaque point est la moyenne de ce qu'il recouvre.
fn shrink(img: &Pixmap, w: usize, h: usize, hole: Vec<bool>) -> Level {
    let (fw, fh) = (img.width() as usize, img.height() as usize);
    let data = img.data();
    let px = |x: usize, y: usize| -> Px {
        let (x0, y0) = (x * fw / w, y * fh / h);
        let (x1, y1) = (((x + 1) * fw / w).max(x0 + 1), ((y + 1) * fh / h).max(y0 + 1));
        let mut s = [0u32; 3];
        for y in y0..y1 {
            for p in data[(y * fw + x0) * 4..(y * fw + x1) * 4].chunks_exact(4) {
                (0..3).for_each(|c| s[c] += p[c] as u32);
            }
        }
        let n = ((x1 - x0) * (y1 - y0)) as f32;
        [s[0] as f32 / n, s[1] as f32 / n, s[2] as f32 / n, 0.0]
    };
    Level { w, h, img: (0..w * h).map(|i| px(i % w, i / w)).collect(), hole, bar: Vec::new() }
}

/// Deux fois plus petit. Le sujet ne déteint pas : seuls les points connus comptent.
fn halve(l: &Level) -> Level {
    let (w, h) = (l.w.div_ceil(2), l.h.div_ceil(2));
    let (mut img, mut hole) = (Vec::with_capacity(w * h), Vec::with_capacity(w * h));
    for y in 0..h {
        for x in 0..w {
            let (mut s, mut n) = ([0.0; 4], 0.0);
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let i = (y * 2 + dy).min(l.h - 1) * l.w + (x * 2 + dx).min(l.w - 1);
                if !l.hole[i] {
                    (0..3).for_each(|c| s[c] += l.img[i][c]);
                    n += 1.0;
                }
            }
            hole.push(n < 2.0);
            img.push(s.map(|v| v / f32::max(n, 1.0)));
        }
    }
    let bar = |i: usize| [(0, 0), (1, 0), (0, 1), (1, 1)].iter().any(|(dx, dy)| l.bar[(i / w * 2 + dy).min(l.h - 1) * l.w + (i % w * 2 + dx).min(l.w - 1)]);
    let bar = if l.bar.is_empty() { Vec::new() } else { (0..w * h).map(bar).collect() };
    Level { w, h, img, hole, bar }
}

/// Centres des morceaux entièrement connus.
fn sources(l: &Level) -> Vec<bool> {
    let shut: Vec<bool>;
    let shut = if l.bar.is_empty() { &l.hole } else { shut = l.hole.iter().zip(&l.bar).map(|(a, b)| *a || *b).collect(); &shut };
    let near = dilate_square(shut, l.w, l.h, R);
    let inside = |i: usize| i % l.w >= R && i % l.w + R < l.w && i / l.w >= R && i / l.w + R < l.h;
    let list: Vec<bool> = near.iter().enumerate().map(|(i, n)| !n && inside(i)).collect();
    if list.iter().filter(|s| **s).count() < 60 { Vec::new() } else { list }
}

fn dilate_square(m: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
    let line = |m: &[bool], n: usize, step: usize, len: usize| -> Vec<bool> {
        let mut out = vec![false; m.len()];
        for a in 0..n {
            let at = |i: usize| if step == 1 { a * len + i } else { i * w + a };
            let mut last = usize::MAX;
            for i in 0..len + r {
                if i < len && m[at(i)] {
                    last = i;
                }
                if last != usize::MAX && i >= r && i - r <= last + r && i - r < len {
                    out[at(i - r)] = true;
                }
            }
        }
        out
    };
    line(&line(m, h, 1, w), w, w, h)
}

/// La recherche, à une taille donnée : pour chaque morceau qui touche le trou, celui du décor qui lui ressemble le plus.
struct Search<'a> {
    l: &'a mut Level,
    /// L'image bordée de `R` points recopiés, pour lire sans se soucier des bords. Le 4e nombre est son poids.
    pad: Vec<Px>,
    pw: usize,
    src: Vec<bool>,
    /// Morceaux à placer, dans l'ordre de lecture.
    list: Vec<u32>,
    /// Pour chaque point, le centre du morceau copié.
    to: Vec<[i32; 2]>,
    cost: Vec<f32>,
    seed: u32,
    /// À quel point chaque point est chargé, et ce qu'on attend dans le trou. Vide : on n'y regarde pas.
    busy: Vec<f32>,
}

impl Search<'_> {
    fn new(l: &mut Level, src: Vec<bool>, from: Option<(usize, usize, Vec<[i32; 2]>)>, seed: u32, rich: bool) -> Search<'_> {
        let (w, h) = (l.w, l.h);
        let around = dilate_square(&l.hole, w, h, R);
        let list: Vec<u32> = (0..w * h).filter(|i| around[*i]).map(|i| i as u32).collect();
        let all: Vec<u32> = (0..w * h).filter(|i| src[*i]).map(|i| i as u32).collect();
        let mut rng = Rng(0x9E37_79B9 ^ seed);
        let mut to = vec![[0i32; 2]; w * h];
        for i in &list {
            let (x, y) = (*i as i32 % w as i32, *i as i32 / w as i32);
            // On part de ce qu'on avait trouvé en plus petit.
            let guess = from.as_ref().map(|(fw, fh, f)| {
                let (sx, sy) = ((x / 2).min(*fw as i32 - 1), (y / 2).min(*fh as i32 - 1));
                let t = f[sy as usize * fw + sx as usize];
                [t[0] * 2 + (x & 1), t[1] * 2 + (y & 1)]
            });
            to[*i as usize] = match guess.filter(|t| known(&src, w, h, *t)) {
                Some(t) => t,
                None => {
                    let j = all[rng.below(all.len())] as i32;
                    [j % w as i32, j / w as i32]
                }
            };
        }
        // Loin du bord du trou, on est moins sûr : ces points comptent moins.
        let deep = far(&l.hole.iter().map(|h| !h).collect::<Vec<_>>(), w, h);
        let sure = 1.0 / (w.max(h) as f32 * 0.02).max(1.5);
        l.img.iter_mut().zip(&deep).for_each(|(p, d)| p[3] = (-d * sure).exp().max(0.02));
        if from.is_none() {
            melt(l);
        }
        let busy = if rich { bustle(l) } else { Vec::new() };
        let mut s = Search { pw: w + 2 * R, pad: Vec::new(), cost: vec![f32::MAX; w * h], l, src, list, to, seed, busy };
        s.bord();
        if from.is_some() {
            s.vote(false);
        }
        s
    }

    fn bord(&mut self) {
        let (w, h) = (self.l.w as isize, self.l.h as isize);
        let r = R as isize;
        self.pad = (-r..h + r).flat_map(|y| (-r..w + r).map(move |x| (x, y))).map(|(x, y)| self.l.img[(y.within(0, h - 1) * w + x.within(0, w - 1)) as usize]).collect();
    }

    /// Cherche, pour chaque morceau : le voisin de celui d'à côté, ou un autre au hasard, de plus en plus près.
    fn seek(&mut self, passes: u32) {
        let (w, h) = (self.l.w, self.l.h);
        let rows = h.div_ceil(BANDS);
        let (pad, pw, src, list, busy) = (&self.pad, self.pw, &self.src, &self.list, &self.busy);
        self.seed = self.seed.wrapping_mul(31).wrapping_add(7);
        let seed = self.seed;
        std::thread::scope(|s| {
            for (b, (to, cost)) in self.to.chunks_mut(rows * w).zip(self.cost.chunks_mut(rows * w)).enumerate() {
                let base = b * rows * w;
                let lo = list.partition_point(|i| (*i as usize) < base);
                let hi = list.partition_point(|i| (*i as usize) < base + to.len());
                let mine = &list[lo..hi];
                s.spawn(move || {
                    let mut rng = Rng(seed ^ (b as u32 + 1).wrapping_mul(0x85EB_CA6B));
                    let d = |i: usize, t: [i32; 2], most: f32| {
                        let c = compare(pad, pw, i % w, i / w, t, most);
                        if busy.is_empty() || c >= most {
                            return c;
                        }
                        const N: f32 = ((2 * R + 1) * (2 * R + 1) * 3) as f32;
                        let far = ((t[1] - (i / w) as i32) as f32 / h as f32 * 40.0).powi(2) + ((t[0] - (i % w) as i32) as f32 / w as f32 * 20.0).powi(2);
                        let calm = busy[i] - busy[t[1] as usize * w + t[0] as usize];
                        c + N * pad[(i / w + R) * pw + i % w + R][3] * (far + calm * calm * 2.0)
                    };
                    for i in mine {
                        let i = *i as usize;
                        cost[i - base] = d(i, to[i - base], f32::MAX);
                    }
                    let most = w.max(h) as i32;
                    for pass in 0..passes {
                        let back = pass % 2 == 1;
                        let step = if back { -1i32 } else { 1 };
                        let mut one = |i: usize| {
                            let j = i - base;
                            let (mut best, mut at) = (cost[j], to[j]);
                            let test = |t: [i32; 2], best: &mut f32, at: &mut [i32; 2]| {
                                if t != *at && known(src, w, h, t) {
                                    let c = d(i, t, *best);
                                    if c < *best {
                                        (*best, *at) = (c, t);
                                    }
                                }
                            };
                            let x = i % w;
                            let side = if back { x + 1 < w } else { x > 0 };
                            let up = if back { j + w < cost.len() } else { j >= w };
                            for (ok, dx, dy) in [(side, step, 0), (up, 0, step)] {
                                let n = j as i32 - dx - dy * w as i32;
                                if ok && cost[n as usize] < f32::MAX {
                                    let t = to[n as usize];
                                    test([t[0] + dx, t[1] + dy], &mut best, &mut at);
                                }
                            }
                            let mut r = most / 2;
                            while r >= 1 {
                                let t = [at[0] + rng.within(r), at[1] + rng.within(r)];
                                test(t, &mut best, &mut at);
                                r /= 2;
                            }
                            (cost[j], to[j]) = (best, at);
                        };
                        if back { mine.iter().rev().for_each(|i| one(*i as usize)) } else { mine.iter().for_each(|i| one(*i as usize)) }
                    }
                });
            }
        });
    }

    /// Chaque point du trou devient la moyenne de ce qu'en disent les morceaux qui le couvrent.
    fn vote(&mut self, last: bool) {
        let (w, h) = (self.l.w, self.l.h);
        let mut some: Vec<f32> = self.list.iter().map(|i| self.cost[*i as usize]).filter(|c| *c < f32::MAX).collect();
        let soft = if some.is_empty() {
            1e6
        } else {
            let at = some.len() * if last { 1 } else { 3 } / 4;
            *some.select_nth_unstable_by(at, f32::total_cmp).1 + 1.0
        };
        let (img, hole, to, cost, pad, pw) = (&self.l.img, &self.l.hole, &self.to, &self.cost, &self.pad, self.pw);
        let rows = h.div_ceil(BANDS);
        let mut out = img.clone();
        std::thread::scope(|s| {
            for (b, out) in out.chunks_mut(rows * w).enumerate() {
                s.spawn(move || {
                    let r = R as i32;
                    for (j, o) in out.iter_mut().enumerate() {
                        let i = b * rows * w + j;
                        if !hole[i] {
                            continue;
                        }
                        let (x, y) = ((i % w) as i32, (i / w) as i32);
                        let (mut sum, mut n) = ([0.0f32; 4], 0.0);
                        for dy in -r..=r {
                            for dx in -r..=r {
                                let (cx, cy) = (x + dx, y + dy);
                                if cx < 0 || cy < 0 || cx >= w as i32 || cy >= h as i32 {
                                    continue;
                                }
                                let c = cy as usize * w + cx as usize;
                                let t = to[c];
                                let g = if cost[c] < f32::MAX { (-cost[c] / soft).exp() } else { 1.0 };
                                // Au dernier tour, le milieu d'un morceau parle plus fort : l'image reste nette.
                                let near = if last { (-((dx * dx + dy * dy) as f32) * 0.6).exp() } else { 1.0 };
                                let g = g * near * img[c][3] + 1e-9;
                                let p = &pad[(t[1] - dy + r) as usize * pw + (t[0] - dx + r) as usize];
                                (0..3).for_each(|k| sum[k] += p[k] * g);
                                n += g;
                            }
                        }
                        (0..3).for_each(|k| o[k] = sum[k] / n);
                    }
                });
            }
        });
        self.l.img = out;
        self.bord();
    }
}

/// Écart moyen entre chaque point et ses alentours. Dans le trou, ce qu'en dit le bord, de proche en proche.
fn bustle(l: &Level) -> Vec<f32> {
    let (w, h) = (l.w, l.h);
    let gray: Vec<f32> = l.img.iter().map(|p| p[0] * 0.3 + p[1] * 0.6 + p[2] * 0.1).collect();
    // Sommes glissantes : poids, valeur, carré.
    let mut sums = vec![[0.0f64; 3]; (w + 1) * (h + 1)];
    for y in 0..h {
        let mut line = [0.0f64; 3];
        for x in 0..w {
            let i = y * w + x;
            if !l.hole[i] {
                let v = gray[i] as f64;
                line = [line[0] + 1.0, line[1] + v, line[2] + v * v];
            }
            let up = sums[y * (w + 1) + x + 1];
            sums[(y + 1) * (w + 1) + x + 1] = [up[0] + line[0], up[1] + line[1], up[2] + line[2]];
        }
    }
    let around = |x: usize, y: usize, r: usize| {
        let (x0, y0, x1, y1) = (x.saturating_sub(r), y.saturating_sub(r), (x + r + 1).min(w), (y + r + 1).min(h));
        let at = |x: usize, y: usize| sums[y * (w + 1) + x];
        let (a, b, c, d) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
        let s: [f64; 3] = std::array::from_fn(|k| d[k] - b[k] - c[k] + a[k]);
        (s[0] > 6.0).then(|| ((s[2] / s[0] - (s[1] / s[0]).powi(2)).max(0.0).sqrt()) as f32)
    };
    // Le plus calme des quatre coins : une bande lisse bordée d'un trait sombre n'est pas un feuillage.
    let around = |x: usize, y: usize| {
        let corner = |dx: usize, dy: usize| around((x + dx).saturating_sub(R).min(w - 1), (y + dy).saturating_sub(R).min(h - 1), R);
        [corner(0, 0), corner(2 * R, 0), corner(0, 2 * R), corner(2 * R, 2 * R)].into_iter().flatten().reduce(f32::min)
    };
    let mut out: Vec<f32> = (0..w * h).map(|i| if l.hole[i] { -1.0 } else { around(i % w, i / w).unwrap_or(0.0) }).collect();
    // Le trou, en fondant depuis ses bords.
    let deep = far(&l.hole.iter().map(|h| !h).collect::<Vec<_>>(), w, h);
    let mut order: Vec<usize> = (0..w * h).filter(|i| l.hole[*i]).collect();
    order.sort_by(|a, b| deep[*a].total_cmp(&deep[*b]));
    for i in order {
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        let (mut s, mut n) = (0.0, 0.0);
        for (dx, dy) in (-2..=2).flat_map(|dy| (-2..=2).map(move |dx| (dx, dy))) {
            let (x, y) = (x + dx, y + dy);
            if x >= 0 && y >= 0 && x < w as i32 && y < h as i32 && out[y as usize * w + x as usize] >= 0.0 {
                s += out[y as usize * w + x as usize];
                n += 1.0;
            }
        }
        out[i] = if n > 0.0 { s / n } else { 0.0 };
    }
    out
}

fn known(src: &[bool], w: usize, h: usize, t: [i32; 2]) -> bool {
    t[0] >= 0 && t[1] >= 0 && t[0] < w as i32 && t[1] < h as i32 && src[t[1] as usize * w + t[0] as usize]
}

/// Différence entre le morceau de (x, y) et celui de `t`. S'arrête dès qu'elle dépasse `most`.
#[inline]
fn compare(pad: &[Px], pw: usize, x: usize, y: usize, t: [i32; 2], most: f32) -> f32 {
    const N: usize = 2 * R + 1;
    let mut sum = 0.0;
    let (tx, ty) = (t[0] as usize, t[1] as usize);
    for r in 0..N {
        let a = &pad[(y + r) * pw + x..][..N];
        let b = &pad[(ty + r) * pw + tx..][..N];
        let mut s = [0.0f32; 4];
        for (a, b) in a.iter().zip(b) {
            for k in 0..4 {
                let d = a[k] - b[k];
                s[k] += d * d * a[3];
            }
        }
        sum += s[0] + s[1] + s[2];
        if sum >= most {
            return f32::MAX.min(sum);
        }
    }
    sum
}

/// Premier remplissage : les couleurs du bord coulent vers l'intérieur du trou.
fn melt(l: &mut Level) {
    let mut ok: Vec<bool> = l.hole.iter().map(|h| !h).collect();
    while ok.iter().any(|o| !o) && ok.iter().any(|o| *o) {
        let was = ok.clone();
        for i in 0..ok.len() {
            if was[i] {
                continue;
            }
            let (x, y) = ((i % l.w) as i32, (i / l.w) as i32);
            let (mut s, mut n) = ([0.0; 3], 0.0);
            for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)] {
                let (x, y) = (x + dx, y + dy);
                if x >= 0 && y >= 0 && x < l.w as i32 && y < l.h as i32 && was[y as usize * l.w + x as usize] {
                    (0..3).for_each(|c| s[c] += l.img[y as usize * l.w + x as usize][c]);
                    n += 1.0;
                }
            }
            if n > 0.0 {
                (0..3).for_each(|c| l.img[i][c] = s[c] / n);
                ok[i] = true;
            }
        }
    }
}

/// Recopie, en pleine taille, les morceaux trouvés.
fn patch(img: &Pixmap, l: &Level, to: &[[i32; 2]], shift: &[Px]) -> Pixmap {
    let (fw, fh, w, h) = (img.width() as usize, img.height() as usize, l.w, l.h);
    let (kx, ky) = (fw as f32 / w as f32, fh as f32 / h as f32);
    let data = img.data();
    // Le trou, adouci au bord pour que le raccord ne se voie pas.
    let edge = far(&l.hole, w, h);
    let mut out = img.clone();
    let rows = fh.div_ceil(BANDS);
    let edge = &edge;
    std::thread::scope(|s| {
        for (b, out) in out.data_mut().chunks_mut(rows * fw * 4).enumerate() {
            s.spawn(move || {
                for (j, o) in out.chunks_exact_mut(4).enumerate() {
                    let (x, y) = (j % fw, b * rows + j / fw);
                    let (u, v) = (((x as f32 + 0.5) / kx - 0.5).within(0.0, (w - 1) as f32), ((y as f32 + 0.5) / ky - 0.5).within(0.0, (h - 1) as f32));
                    let (x0, y0) = (u as usize, v as usize);
                    let (fu, fv) = (u - x0 as f32, v - y0 as f32);
                    let four = [(0, 0, (1.0 - fu) * (1.0 - fv)), (1, 0, fu * (1.0 - fv)), (0, 1, (1.0 - fu) * fv), (1, 1, fu * fv)];
                    let four = four.map(|(dx, dy, g)| ((y0 + dy).min(h - 1) * w + (x0 + dx).min(w - 1), g));
                    let dist: f32 = four.iter().map(|(i, g)| edge[*i] * g).sum();
                    let k = 1.0 - (dist / 2.5).clamp(0.0, 1.0);
                    if k <= 0.0 {
                        continue;
                    }
                    let mut new = [0.0f32; 3];
                    let mut n = 0.0;
                    for (i, g) in four {
                        let t = to[i];
                        if t == [0, 0] || g <= 0.0 {
                            continue;
                        }
                        let (sx, sy) = (x as f32 + (t[0] - (i % w) as i32) as f32 * kx, y as f32 + (t[1] - (i / w) as i32) as f32 * ky);
                        let (sx, sy) = ((sx.round().max(0.0) as usize).min(fw - 1), (sy.round().max(0.0) as usize).min(fh - 1));
                        let p = &data[(sy * fw + sx) * 4..][..3];
                        (0..3).for_each(|c| new[c] += (p[c] as f32 + shift[i][c]) * g);
                        n += g;
                    }
                    if n > 0.0 {
                        (0..3).for_each(|c| o[c] = (o[c] as f32 * (1.0 - k) + new[c] / n * k + 0.5) as u8);
                        o[3] = 255;
                    }
                }
            });
        }
    });
    out
}

/// Hasard toujours le même.
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> u32 {
        self.0 = if self.0 == 0 { 1 } else { self.0 };
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() as u64 * n as u64 >> 32) as usize
    }

    fn within(&mut self, r: i32) -> i32 {
        self.below(2 * r as usize + 1) as i32 - r
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_skia::PremultipliedColorU8;

    const W: usize = 480;
    const H: usize = 300;

    /// Un ciel dégradé, un mur de briques, un sol : de quoi voir si les lignes se prolongent.
    fn decor() -> Pixmap {
        let mut p = Pixmap::new(W as u32, H as u32).unwrap();
        for (i, o) in p.pixels_mut().iter_mut().enumerate() {
            let (x, y) = (i % W, i / W);
            let c = if y < 110 {
                [90 + y as u8, 140 + (y / 2) as u8, 230]
            } else if y < 220 {
                let row = (y - 110) / 14;
                let joint = (y - 110) % 14 < 2 || (x + row % 2 * 15) % 30 < 2;
                if joint { [205, 196, 186] } else { [168, 84, 60] }
            } else {
                [120, 118, 112]
            };
            *o = PremultipliedColorU8::from_rgba(c[0], c[1], c[2], 255).unwrap();
        }
        p
    }

    /// Un disque vert vif posé dessus, et son masque.
    fn posed() -> (Pixmap, Mask) {
        let mut p = decor();
        let mut m = Mask { w: W, h: H, data: vec![0; W * H] };
        for i in 0..W * H {
            let (x, y) = ((i % W) as f32 - 240.0, (i / W) as f32 - 165.0);
            if x.hypot(y) < 62.0 {
                p.pixels_mut()[i] = PremultipliedColorU8::from_rgba(20, 240, 40, 255).unwrap();
                m.data[i] = 255;
            }
        }
        (p, m)
    }

    #[test]
    fn the_decor_comes_back_behind_the_subject() {
        let (img, mask) = posed();
        let (out, real) = (behind(&img, &mask).unwrap(), decor());
        let (mut sum, mut n) = (0.0, 0);
        for i in 0..W * H {
            let (a, b) = (out.pixels()[i], real.pixels()[i]);
            let d = |a: u8, b: u8| a.abs_diff(b) as f32;
            if mask.data[i] > 0 {
                sum += (d(a.red(), b.red()) + d(a.green(), b.green()) + d(a.blue(), b.blue())) / 3.0;
                n += 1;
                assert!(a.green() < 200 || a.blue() > 150, "du sujet reste en {}, {}", i % W, i / W);
            }
            assert_eq!(a.alpha(), 255);
        }
        let err = sum / n as f32;
        assert!(err < 12.0, "écart moyen {err}");
        // Loin du sujet, rien n'a bougé.
        assert!((0..W * H).filter(|i| (i % W).abs_diff(240) > 90).all(|i| out.pixels()[i] == img.pixels()[i]));
        assert_eq!(out, behind(&img, &mask).unwrap(), "le même résultat à chaque fois");
    }

    #[test]
    fn an_erased_spot_is_as_busy_as_what_surrounds_it() {
        // Un champ moucheté, sous un ciel uni : le trou est tout en haut du champ.
        let mut rng = Rng(7);
        let mut img = Pixmap::new(W as u32, H as u32).unwrap();
        for (i, p) in img.pixels_mut().iter_mut().enumerate() {
            let v = if i / W < 100 { 190 } else { 110 + rng.below(140) as u8 };
            *p = PremultipliedColorU8::from_rgba(v, v, 40, 255).unwrap();
        }
        let mut mask = Mask { w: W, h: H, data: vec![0; W * H] };
        let hole: Vec<usize> = (0..W * H).filter(|i| (200..280).contains(&(i % W)) && (112..180).contains(&(i / W))).collect();
        hole.iter().for_each(|i| mask.data[*i] = 255);
        let out = erase(&img, &mask).unwrap();
        let v: Vec<f32> = hole.iter().map(|i| out.pixels()[*i].red() as f32).collect();
        let mean = v.iter().sum::<f32>() / v.len() as f32;
        let dev = (v.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / v.len() as f32).sqrt();
        assert!(dev > 28.0, "trop lisse : {dev}");
    }

    #[test]
    fn a_plain_backdrop_stays_plain() {
        let (mut img, mask) = posed();
        for (i, p) in img.pixels_mut().iter_mut().enumerate() {
            if mask.data[i] == 0 {
                let v = (60 + i % W / 6 + i / W / 5) as u8;
                *p = PremultipliedColorU8::from_rgba(v, v / 2, 200, 255).unwrap();
            }
        }
        let out = behind(&img, &mask).unwrap();
        for i in (0..W * H).filter(|i| mask.data[*i] > 0) {
            let v = (60 + i % W / 6 + i / W / 5) as i32;
            assert!((out.pixels()[i].red() as i32 - v).abs() < 14, "{} au lieu de {v} en {}, {}", out.pixels()[i].red(), i % W, i / W);
        }
    }

    #[test]
    fn odd_photos_never_break_it() {
        let (img, mut mask) = posed();
        // Rien à reboucher : la photo revient telle quelle.
        mask.data.fill(0);
        assert_eq!(behind(&img, &mask).unwrap(), img);
        // Tout est sujet : rien pour deviner.
        mask.data.fill(255);
        assert!(behind(&img, &mask).is_none());
        // Toute petite, ou très allongée.
        for (w, h) in [(1, 1), (9, 5), (40, 3), (700, 12), (30, 30)] {
            let img = Pixmap::new(w, h).unwrap();
            let mut m = Mask { w: 10, h: 10, data: vec![0; 100] };
            m.data[44] = 255;
            _ = behind(&img, &m);
        }
    }
}
