//! Les endroits à effacer, d'une image à l'autre. Chaque tache peinte est suivie de deux façons à la fois : par son
//! aspect, et par ce qu'elle change au décor, dont on suit aussi le mouvement. Une ombre qui glisse sur un sol qui
//! défile n'a rien d'autre de stable.

use super::super::spot::Gray;
use super::align::{Anchor, Homo};
use super::film::Film;
use crate::cut::fill::far;
use crate::cut::{Touch, stroke};
use std::ops::Range;

/// Points comparés sur le grand côté d'une tache et de son entourage.
const GRID: f32 = 32.0;
/// Entourage regardé, en part de la tache.
const AROUND: f32 = 1.6;
/// Ressemblance en dessous de laquelle la tache n'est plus reconnue, et celle où son aspect peut être mis à jour.
const LOST: f32 = 0.3;
const SURE: f32 = 0.55;
/// Part de l'aspect du moment dans l'aspect retenu : le sol qui défile s'y efface, la tache reste.
const LEARN: f32 = 0.1;
/// Images sans la reconnaître avant de l'abandonner.
const PATIENCE: usize = 20;
/// Deux images qui n'ont plus rien à voir : un changement de plan.
const LEAP: f32 = 0.35;
/// Images entre deux références du décor.
const RELAY: usize = 12;
/// Images gardées pour savoir ce qu'il y avait sous la tache.
const KEYS: usize = 24;

/// Place d'une tache, en points des petites images.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub x: f32,
    pub y: f32,
    /// Grossissement depuis l'image peinte.
    pub k: f32,
    /// Ce dont elle a tourné depuis, en radians.
    pub turn: f32,
}

impl Place {
    /// D'un point de l'image à un endroit de la tache, donné autour de son milieu et à sa taille d'origine.
    pub fn inside(&self, x: f32, y: f32) -> (f32, f32) {
        let (x, y) = ((x - self.x) / self.k, (y - self.y) / self.k);
        if self.turn == 0.0 {
            return (x, y);
        }
        let (s, c) = self.turn.sin_cos();
        (x * c + y * s, y * c - x * s)
    }

    pub fn outside(&self, u: f32, v: f32) -> (f32, f32) {
        let (s, c) = self.turn.sin_cos();
        (self.x + (u * c - v * s) * self.k, self.y + (u * s + v * c) * self.k)
    }
}

/// Images où la tache fait un écart que ses voisines ne font pas, et où elles la verraient plutôt. `size` : sa taille.
pub fn strays(places: &[Option<Place>], size: f32) -> Vec<(usize, Place)> {
    let one = |i: usize| {
        let p = places[i]?;
        let beside = |r: Range<usize>| r.filter_map(|j| Some((j, places.get(j).copied()??))).collect::<Vec<_>>();
        let (old, new) = (beside(i.saturating_sub(5)..i), beside(i + 1..i + 6));
        let couples = |a: &[(usize, Place)], b: &[(usize, Place)]| a.iter().flat_map(|a| b.iter().filter(|b| b.0 > a.0).map(|b| (*a, *b))).collect::<Vec<_>>();
        let mut pairs = couples(&old, &new);
        if pairs.is_empty() {
            pairs = couples(if old.is_empty() { &new } else { &old }, if old.is_empty() { &new } else { &old });
        }
        if pairs.is_empty() {
            return None;
        }
        let mid = |f: fn(&Place) -> f32| {
            let mut v: Vec<f32> = pairs.iter().map(|((i0, a), (i1, b))| f(a) + (f(b) - f(a)) * (i as f32 - *i0 as f32) / (*i1 as f32 - *i0 as f32)).collect();
            let half = v.len() / 2;
            *v.select_nth_unstable_by(half, f32::total_cmp).1
        };
        let calm = Place { x: mid(|p| p.x), y: mid(|p| p.y), k: mid(|p| p.k).max(0.05), turn: mid(|p| p.turn) };
        let off = (p.x - calm.x).hypot(p.y - calm.y) / (size * calm.k) + (p.k / calm.k).ln().abs() * 0.5;
        (off > 0.025).then_some((i, calm))
    };
    (0..places.len()).filter_map(one).collect()
}

/// Une tache sur une image, et de quoi passer de cette image au sol qui l'entoure, en points.
#[derive(Clone, Copy, Debug)]
pub struct Stand {
    pub at: Place,
    pub ground: Homo,
}

pub struct Blob {
    /// Image peinte, et images où la tache agit si l'on y a touché.
    pub at: usize,
    span: Range<usize>,
    /// Le reste est protégé au lieu d'être effacé.
    pub keep: bool,
    w: usize,
    h: usize,
    /// Distance au bord de la tache, négative dedans, sur l'image peinte.
    edge: Vec<f32>,
    /// De même pour ce qui a été protégé sur cette image. Vide : rien.
    guard: Vec<f32>,
    /// Son milieu et sa taille.
    x: f32,
    y: f32,
    pub size: (f32, f32),
}

impl Blob {
    pub fn depth(&self, p: &Place, x: f32, y: f32) -> f32 {
        self.far_from(&self.edge, p, x, y)
    }

    /// Distance au bord de ce qui a été protégé en même temps, négative dedans.
    pub fn guarded(&self, p: &Place, x: f32, y: f32) -> f32 {
        if self.guard.is_empty() { f32::MAX } else { self.far_from(&self.guard, p, x, y) }
    }

    fn far_from(&self, edge: &[f32], p: &Place, x: f32, y: f32) -> f32 {
        let (u, v) = p.inside(x, y);
        let (u, v) = (self.x + u, self.y + v);
        let (cu, cv) = (u.clamp(0.0, self.w as f32 - 1.001), v.clamp(0.0, self.h as f32 - 1.001));
        let (i, j) = (cu as usize, cv as usize);
        let (a, b) = (cu - i as f32, cv - j as f32);
        let e = |i: usize, j: usize| edge[j * self.w + i];
        let (top, low) = (e(i, j) + (e(i + 1, j) - e(i, j)) * a, e(i, j + 1) + (e(i + 1, j + 1) - e(i, j + 1)) * a);
        (top + (low - top) * b + (u - cu).hypot(v - cv)) * p.k
    }

    /// Retire de la tache ce que désigne `spare`, donné autour de son milieu.
    pub fn trim(&mut self, spare: impl Fn(f32, f32) -> bool) {
        let place = |n: usize| ((n % self.w) as f32 - self.x, (n / self.w) as f32 - self.y);
        let on: Vec<bool> = self.edge.iter().enumerate().map(|(n, e)| *e < 0.0 && !spare(place(n).0, place(n).1)).collect();
        self.edge = rim(&on, self.w, self.h);
    }

    /// Sa taille, d'un bout à l'autre, une image dans l'autre.
    pub fn across(&self) -> f32 {
        (self.size.0 * self.size.1).sqrt()
    }

    pub fn home(&self) -> Place {
        Place { x: self.x, y: self.y, k: 1.0, turn: 0.0 }
    }
}

/// Une tache d'un bout à l'autre du film.
pub struct Track {
    pub blob: Blob,
    pub stands: Vec<Option<Stand>>,
}

/// Toutes les taches.
pub struct Zones(pub Vec<Track>);

impl Zones {
    /// `at` donne la place, dans le film, d'un instant de la vidéo. `still` : les taches restent où on les a peintes.
    pub fn follow(film: &Film, strokes: &[Touch], still: bool, at: impl Fn(f64) -> usize, step: &(dyn Fn() -> bool + Sync)) -> Result<Zones, String> {
        let track = |blob: Blob| -> Result<Track, String> {
            let mut stands = vec![None; film.len()];
            stands[blob.at] = Some(Stand { at: blob.home(), ground: Homo::SAME });
            walk(film, &blob, still, &mut (blob.at + 1..blob.span.end), &mut stands, step)?;
            walk(film, &blob, still, &mut (blob.span.start..blob.at).rev(), &mut stands, step)?;
            Ok(Track { blob, stands })
        };
        let all = blobs(film.w, film.h, film.len(), strokes, at).into_iter();
        // Chaque tache est suivie de son côté.
        let done = std::thread::scope(|s| {
            let jobs: Vec<_> = all.map(|b| s.spawn(|| track(b))).collect();
            jobs.into_iter().map(|j| j.join().unwrap_or_else(|_| Err("une image est illisible".into()))).collect::<Result<Vec<_>, _>>()
        })?;
        Ok(Zones(done))
    }

    /// La même chose peinte sur deux images : chacune sert de son côté, jusqu'à mi-chemin.
    pub fn share(&mut self) {
        for b in 1..self.0.len() {
            for a in 0..b {
                let (s, t) = (&self.0[a], &self.0[b]);
                if s.blob.keep || t.blob.keep || s.blob.at == t.blob.at {
                    continue;
                }
                let both: Vec<usize> = (0..s.stands.len()).filter(|i| s.stands[*i].is_some() && t.stands[*i].is_some()).collect();
                let some: Vec<f32> = both.iter().step_by(1 + both.len() / 9).map(|i| overlap(s, t, *i)).collect();
                if some.is_empty() || some.iter().sum::<f32>() / (some.len() as f32) < 0.35 {
                    continue;
                }
                let (x, y) = (s.blob.at, t.blob.at);
                for i in both {
                    let loser = if i.abs_diff(x) <= i.abs_diff(y) { b } else { a };
                    self.0[loser].stands[i] = None;
                }
            }
        }
    }

    /// Distance, en points, à ce qui n'est pas du décor sur l'image `i`, à effacer ou protégé : négative dedans.
    pub fn depth(&self, i: usize, x: f32, y: f32) -> f32 {
        let one = |t: &Track| t.stands[i].map(|s| t.blob.depth(&s.at, x, y).min(t.blob.guarded(&s.at, x, y)));
        self.0.iter().filter_map(one).fold(f32::MAX, f32::min)
    }
}

/// Part commune de deux taches sur l'image `i`, par rapport à la plus grande.
fn overlap(a: &Track, b: &Track, i: usize) -> f32 {
    let (Some(p), Some(q)) = (a.stands[i], b.stands[i]) else { return 0.0 };
    let part = |t: &Track, s: &Stand, o: &Track, r: &Stand| {
        let (mut on, mut both) = (0.0f32, 0.0f32);
        for n in 0..24 * 24 {
            let at = |k: usize, size: f32| ((k as f32 + 0.5) / 24.0 - 0.5) * size;
            let (x, y) = s.at.outside(at(n % 24, t.blob.size.0), at(n / 24, t.blob.size.1));
            if t.blob.depth(&s.at, x, y) < 0.0 {
                on += 1.0;
                both += (o.blob.depth(&r.at, x, y) < 0.0) as u8 as f32;
            }
        }
        both / on.max(1.0)
    };
    part(a, &p, b, &q).min(part(b, &q, a, &p))
}

/// Distance au bord de ce qui est peint, négative dedans.
fn rim(on: &[bool], w: usize, h: usize) -> Vec<f32> {
    let off: Vec<bool> = on.iter().map(|v| !v).collect();
    far(on, w, h).iter().zip(far(&off, w, h)).map(|(a, b)| if *a > 0.0 { a - 0.5 } else { 0.5 - b }).collect()
}

/// Les taches : ce qui a été peint sur une même image, un morceau à la fois.
fn blobs(w: usize, h: usize, len: usize, strokes: &[Touch], at: impl Fn(f64) -> usize) -> Vec<Blob> {
    let when = |t: &Touch| t.when.map_or(0, |w| at(w.at)).min(len - 1);
    let mut days: Vec<usize> = strokes.iter().map(when).collect();
    days.sort_unstable();
    days.dedup();
    let mut out = Vec::new();
    for day in &days {
        let mine: Vec<&Touch> = strokes.iter().filter(|t| when(t) == *day).collect();
        let mut shut = vec![false; w * h];
        for t in &mine {
            stroke(t, w, h, |i, c| shut[i] = if c > 0.4 { t.keep } else { shut[i] });
        }
        let guard = if shut.contains(&true) { rim(&shut, w, h) } else { Vec::new() };
        for keep in [false, true] {
            // Protéger ne sert qu'à retenir une tache venue d'une autre image : sur la même, le dernier trait gagne.
            if keep && days.len() < 2 {
                continue;
            }
            let mut on = vec![false; w * h];
            for t in &mine {
                stroke(t, w, h, |i, c| on[i] = if c > 0.4 { t.keep == keep } else { on[i] });
            }
            for part in parts(&on, w, h) {
                let over = |t: &&&Touch| {
                    let mut hit = false;
                    stroke(t, w, h, |i, c| hit |= c > 0.4 && part.0[i]);
                    hit && t.keep == keep
                };
                let own: Vec<_> = mine.iter().filter(over).filter_map(|t| t.when).collect();
                let from = own.iter().map(|w| w.from.map_or(0, &at)).min().unwrap_or(0);
                let to = own.iter().map(|w| w.to.map_or(len, |t| at(t) + 1)).max().unwrap_or(len);
                let [x0, y0, x1, y1] = part.1;
                out.push(Blob {
                    at: *day,
                    span: from.min(*day)..to.clamp(day + 1, len),
                    keep,
                    w,
                    h,
                    edge: rim(&part.0, w, h),
                    guard: if keep { Vec::new() } else { guard.clone() },
                    x: (x0 + x1) as f32 / 2.0,
                    y: (y0 + y1) as f32 / 2.0,
                    size: ((x1 - x0 + 1) as f32, (y1 - y0 + 1) as f32),
                });
            }
        }
    }
    out
}

/// Morceaux séparés d'un dessin, chacun avec son rectangle. Deux morceaux tout proches n'en font qu'un.
fn parts(on: &[bool], w: usize, h: usize) -> Vec<(Vec<bool>, [usize; 4])> {
    let close = w.max(h) as f32 * 0.015;
    let near: Vec<bool> = far(on, w, h).iter().map(|d| *d <= close).collect();
    let mut seen = vec![false; w * h];
    let mut out = Vec::new();
    for s in 0..w * h {
        if !near[s] || seen[s] {
            continue;
        }
        let (mut part, mut b, mut todo) = (vec![false; w * h], [w, h, 0, 0], vec![s]);
        seen[s] = true;
        while let Some(i) = todo.pop() {
            let (x, y) = (i % w, i / w);
            if on[i] {
                part[i] = true;
                b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
            }
            let mut go = |j: usize| {
                if near[j] && !std::mem::replace(&mut seen[j], true) {
                    todo.push(j);
                }
            };
            if x > 0 {
                go(i - 1);
            }
            if x + 1 < w {
                go(i + 1);
            }
            if y > 0 {
                go(i - w);
            }
            if y + 1 < h {
                go(i + w);
            }
        }
        if b[2] >= b[0] && part.iter().filter(|v| **v).count() > 3 {
            out.push((part, b));
        }
    }
    out
}

/// Ce qu'on compare : des points de la tache et de son entourage, avec leur poids.
pub struct Look {
    pts: Vec<(f32, f32, f32)>,
    step: f32,
}

impl Look {
    pub fn of(b: &Blob) -> Look {
        let (w, h) = (b.size.0 * AROUND, b.size.1 * AROUND);
        let (w, h) = (w.max(h * 0.3), h.max(w * 0.3));
        let step = (w.max(h) / GRID).max(0.8);
        let (nx, ny) = ((w / step).ceil() as i32 / 2, (h / step).ceil() as i32 / 2);
        let soft = (b.size.0.min(b.size.1) * 0.25).max(2.0);
        let one = |(i, j): (i32, i32)| {
            let (x, y) = (i as f32 * step, j as f32 * step);
            let d = b.depth(&b.home(), b.x + x, b.y + y);
            (x, y, if d <= 0.0 { 1.0 } else { (-(d / soft).powi(2)).exp().max(0.02) })
        };
        Look { pts: (-ny..=ny).flat_map(|j| (-nx..=nx).map(move |i| (i, j))).map(one).collect(), step }
    }

    fn read(&self, g: &Gray, p: &Place, out: &mut Vec<f32>) {
        let (l, k) = g.level(self.step * p.k * 1.3);
        let (w, h) = g.size();
        out.clear();
        out.extend(self.pts.iter().map(|(x, y, _)| {
            let (x, y) = (p.x + x * p.k, p.y + y * p.k);
            if x < 0.0 || y < 0.0 || x >= w || y >= h { f32::NAN } else { l.at((x + 0.5) / k - 0.5, (y + 0.5) / k - 0.5) }
        }));
    }

    /// Ressemblance de deux relevés, de -1 à 1, et part de la tache qui se voit.
    fn alike(&self, a: &[f32], b: &[f32]) -> (f32, f32) {
        let (mut n, mut all, mut sa, mut sb, mut aa, mut bb, mut ab) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        for ((p, a), b) in self.pts.iter().zip(a).zip(b) {
            all += p.2;
            if a.is_nan() || b.is_nan() {
                continue;
            }
            n += p.2;
            sa += p.2 * a;
            sb += p.2 * b;
            aa += p.2 * a * a;
            bb += p.2 * b * b;
            ab += p.2 * a * b;
        }
        if n < 1e-3 {
            return (-1.0, 0.0);
        }
        let (va, vb) = (aa / n - (sa / n).powi(2), bb / n - (sb / n).powi(2));
        // Deux surfaces unies se ressemblent peu : leur grain ne prouve rien.
        ((ab / n - sa / n * sb / n) / ((va + 4.0) * (vb + 4.0)).sqrt(), n / all)
    }
}

/// Une image en tout petit, pour reconnaître un changement de plan.
fn thumb(g: &Gray) -> Vec<f32> {
    let (w, h) = g.size();
    let (l, k) = g.level(w / 24.0);
    (0..14 * 24).map(|i| l.at(((i % 24) as f32 + 0.5) * w / 24.0 / k, ((i / 24) as f32 + 0.5) * h / 14.0 / k)).collect()
}

fn leap(a: &[f32], b: &[f32]) -> bool {
    let n = a.len() as f32;
    let (ma, mb) = (a.iter().sum::<f32>() / n, b.iter().sum::<f32>() / n);
    let (mut va, mut vb, mut ab) = (1.0, 1.0, 0.0);
    a.iter().zip(b).for_each(|(a, b)| (va, vb, ab) = (va + (a - ma).powi(2), vb + (b - mb).powi(2), ab + (a - ma) * (b - mb)));
    ab / (va * vb).sqrt() < LEAP
}

/// Une image déjà faite, où le décor autour de la tache se voit.
pub struct Key {
    pub gray: Gray,
    pub stand: Stand,
}

/// Ce que la tache change vraiment, appris au fil des images : on peint toujours plus large que l'ombre elle-même.
struct Shape {
    n: i32,
    step: f32,
    /// Changement habituel, de 0 à 1, et combien de fois on l'a vu.
    v: Vec<(f32, f32)>,
}

impl Shape {
    fn new(b: &Blob) -> Shape {
        let n = 24;
        Shape { n, step: b.size.0.max(b.size.1) * 1.2 / n as f32, v: vec![(0.0, 0.0); ((2 * n + 1) * (2 * n + 1)) as usize] }
    }

    fn spot(&self, p: &Place, x: f32, y: f32) -> Option<usize> {
        let at = |v: f32| (v / p.k / self.step).round() as i32;
        let (i, j) = (at(x - p.x), at(y - p.y));
        (i.abs() <= self.n && j.abs() <= self.n).then(|| ((j + self.n) * (2 * self.n + 1) + i + self.n) as usize)
    }

    fn learn(&mut self, c: &Change, p: &Place) {
        for (x, y, c) in &c.pts {
            if let Some(i) = self.spot(p, *x, *y) {
                let v = &mut self.v[i];
                v.1 += 1.0;
                v.0 += (c - v.0) / v.1.min(8.0);
            }
        }
    }
}

/// Points autour de la tache : leur place, si le décor y est connu, et de combien il a changé, de 0 à 1.
pub struct Change {
    pub pts: Vec<(f32, f32, f32)>,
    /// Combien il en faudrait pour couvrir la tache.
    room: f32,
}

impl Change {
    /// Compare l'image à ce que les précédentes ont montré du même sol.
    pub fn of(b: &Blob, look: &Look, g: &Gray, ground: &Homo, guess: &Place, keys: &[Key]) -> Change {
        let (w, h) = g.size();
        let size = b.across();
        let step = (look.step * guess.k * 1.2).max(1.0);
        let (l, k) = g.level(step);
        let (rx, ry) = (b.size.0 * guess.k * 0.5 + size * guess.k * 0.7, b.size.1 * guess.k * 0.5 + size * guess.k * 0.7);
        let (nx, ny) = ((rx / step).min(40.0) as i32, (ry / step).min(40.0) as i32);
        let ways: Vec<Homo> = keys.iter().map(|q| q.stand.ground.back().after(ground)).collect();
        let clear = 1.5 + size * guess.k * 0.03;
        let (mut pts, mut calm) = (Vec::new(), Vec::new());
        for (x, y) in (-ny..=ny).flat_map(|j| (-nx..=nx).map(move |i| (i, j))).map(|(i, j)| (guess.x + i as f32 * step, guess.y + j as f32 * step)) {
            if x < 1.0 || y < 1.0 || x > w - 2.0 || y > h - 2.0 {
                continue;
            }
            // La plus récente où ce point du sol se voyait.
            for (key, way) in keys.iter().zip(&ways).rev() {
                let (u, v) = way.map(x as f64, y as f64);
                let (u, v) = (u as f32, v as f32);
                if u < 1.0 || v < 1.0 || u > w - 2.0 || v > h - 2.0 || b.depth(&key.stand.at, u, v) < clear {
                    continue;
                }
                let read = |l: &super::super::spot::Plane, x: f32, y: f32| l.at((x + 0.5) / k - 0.5, (y + 0.5) / k - 0.5);
                let m = key.gray.level(step).0;
                let (here, s) = (read(m, u, v), step * 0.7);
                // Là où le décor est chargé, le moindre décalage fait une différence qui ne veut rien dire.
                let busy = [(s, 0.0), (-s, 0.0), (0.0, s), (0.0, -s)].iter().map(|(a, b)| (read(m, u + a, v + b) - here).abs()).fold(0.0, f32::max);
                pts.push((x, y, read(l, x, y) - here));
                calm.push(2.5 + here * 0.04 + busy * 0.6);
                break;
            }
        }
        // La lumière peut changer partout à la fois ; ce qui dépasse l'écart habituel est un vrai changement.
        let room = (size * guess.k / step).powi(2);
        let mut out: Vec<f32> = pts.iter().filter(|p| b.depth(guess, p.0, p.1) > size * guess.k * 0.12).map(|p| p.2).collect();
        if out.len() < 30 {
            return Change { pts: Vec::new(), room };
        }
        let mid = out.len() / 2;
        let base = *out.select_nth_unstable_by(mid, f32::total_cmp).1;
        pts.iter_mut().zip(calm).for_each(|(p, calm)| p.2 = ((p.2 - base).abs() / calm - 1.0).clamp(0.0, 1.0));
        Change { pts, room }
    }

    /// Ce qui cloche si la tache est posée là, à peu près de 0 à 1 ; part connue du dedans ; et combien il a changé.
    fn clash(&self, b: &Blob, shape: &Shape, p: &Place) -> (f32, f32, f32) {
        let soft = b.across() * p.k;
        let (mut sum, mut inside, mut moved) = (0.0f32, 0.0f32, 0.0f32);
        for (x, y, c) in &self.pts {
            let d = b.depth(p, *x, *y);
            if d >= 0.0 {
                // Dehors, rien ne doit avoir changé.
                sum += c * (-(d / soft).powi(2)).exp();
                continue;
            }
            inside += 1.0;
            moved += c;
            let known = shape.spot(p, *x, *y).map(|i| shape.v[i]).filter(|v| v.1 >= 3.0);
            sum += known.map_or((1.0 - c) * 0.1, |v| (c - v.0).abs());
        }
        // Rapporté à la taille de la tache, connue ou non.
        let all = self.room.max(1.0) * 0.1;
        ((sum / all).min(2.0), inside / self.pts.len().max(1) as f32, moved / inside.max(1.0))
    }
}

/// Suit une tache le long de `way`, et le sol sous elle.
fn walk(film: &Film, b: &Blob, still: bool, way: &mut dyn Iterator<Item = usize>, all: &mut [Option<Stand>], step: &dyn Fn() -> bool) -> Result<(), String> {
    let look = Look::of(b);
    let size = b.across();
    let start = film.gray(b.at)?;
    let (mut first, mut now, mut old) = (Vec::new(), Vec::new(), thumb(&start));
    look.read(&start, &b.home(), &mut first);
    let mut kept = first.clone();
    let mut shape = Shape::new(b);
    // Le décor compte là où il est à découvert, et surtout près de la tache.
    let near = size.max(film.w as f32 * 0.08);
    let bare = |p: Place| {
        move |x: f32, y: f32| {
            let d = b.depth(&p, x, y) - 2.0 - size * p.k * 0.05;
            if d < 0.0 { 0.0 } else { 0.08 + (-(d / near).powi(2)).exp() }
        }
    };
    let mut anchor = (Anchor::new(&start, bare(b.home())), Homo::SAME, b.at);
    let (mut to, mut keys) = (Homo::SAME, vec![Key { gray: start, stand: Stand { at: b.home(), ground: Homo::SAME } }]);
    let (mut p, mut v, mut lost) = (b.home(), (0.0f32, 0.0f32, 1.0f32), 0);
    let forced = |i: usize| i >= b.at && b.span.end < film.len() || i < b.at && b.span.start > 0;
    for i in way {
        if !step() {
            return Err("abandon".into());
        }
        let g = film.gray(i)?;
        let new = thumb(&g);
        if leap(&old, &new) {
            return Ok(());
        }
        old = new;
        let guess = if still { p } else { Place { x: p.x + v.0, y: p.y + v.1, k: (p.k * v.2).clamp(0.1, 10.0), turn: 0.0 } };
        let fit = anchor.0.fit(&g, to, bare(guess));
        if fit.good > 0.0 {
            to = fit.to;
        }
        let ground = anchor.1.after(&to.pixels(film.w, film.h).back());
        if !still {
            let change = Change::of(b, &look, &g, &ground, &guess, &keys);
            let mut score = |q: &Place| {
                look.read(&g, q, &mut now);
                let ((a, _), (c, seen)) = (look.alike(&first, &now), look.alike(&kept, &now));
                let off = ((q.x - guess.x).hypot(q.y - guess.y) / (size * q.k)).powi(2) * 0.15 + (q.k / guess.k).ln().abs() * 3.0;
                let (clash, known, moved) = change.clash(b, &shape, q);
                let there = c.max(if known > 0.05 { moved } else { 0.0 });
                (a.max(c - 0.3) * 0.25 + c * 0.35 - clash * 0.6 - off, there, seen, c)
            };
            let mut best = (score(&guess), guess);
            // D'abord tout autour, puis de plus en plus finement, en laissant aussi varier la taille.
            let far = (size * 0.4 * guess.k).max(4.0) + v.0.hypot(v.1) * 0.5;
            let wide = look.step * guess.k * 1.6;
            let n = (far / wide).ceil().min(8.0) as i32;
            for (dx, dy) in (-n..=n).flat_map(|y| (-n..=n).map(move |x| (x, y))) {
                let q = Place { x: guess.x + dx as f32 * wide, y: guess.y + dy as f32 * wide, k: guess.k, turn: 0.0 };
                let s = score(&q);
                if s.0 > best.0.0 {
                    best = (s, q);
                }
            }
            let (mut near, mut zoom) = (wide / 2.0, 0.02f32);
            while near > look.step * guess.k * 0.08 {
                let q = best.1;
                let sides = [(near, 0.0, 1.0), (-near, 0.0, 1.0), (0.0, near, 1.0), (0.0, -near, 1.0), (0.0, 0.0, 1.0 + zoom), (0.0, 0.0, 1.0 / (1.0 + zoom))];
                let mut moved = false;
                for (dx, dy, k) in sides {
                    let q = Place { x: q.x + dx, y: q.y + dy, k: (q.k * k).clamp(0.1, 10.0), turn: 0.0 };
                    let s = score(&q);
                    if s.0 > best.0.0 {
                        (best, moved) = ((s, q), true);
                    }
                }
                if !moved {
                    (near, zoom) = (near / 2.0, zoom / 2.0);
                }
            }
            let ((_, there, seen, like), q) = best;
            // Presque sortie de l'image, il n'en reste pas assez pour juger : elle continue sur sa lancée.
            if there < LOST || seen < 0.25 {
                lost += 1;
                p = guess;
                v = (v.0 * 0.97, v.1 * 0.97, 1.0);
                if lost > PATIENCE && seen >= 0.25 && !forced(i) {
                    (1..=PATIENCE).for_each(|n| all[if i > b.at { (i - n).max(b.at + 1) } else { (i + n).min(b.at - 1) }] = None);
                    return Ok(());
                }
            } else {
                lost = 0;
                let mix = |a: f32, b: f32| a + (b - a) * 0.6;
                v = (mix(v.0, q.x - p.x), mix(v.1, q.y - p.y), (1.0 + (q.k / p.k - 1.0) * 0.3).clamp(0.98, 1.02));
                p = q;
                shape.learn(&change, &p);
                if like > SURE {
                    look.read(&g, &q, &mut now);
                    kept.iter_mut().zip(&now).filter(|n| !n.1.is_nan()).for_each(|(k, n)| *k = if k.is_nan() { *n } else { *k + (n - *k) * LEARN });
                }
            }
            let (w, h) = (film.w as f32, film.h as f32);
            let (hw, hh) = (b.size.0 * p.k * 0.6, b.size.1 * p.k * 0.6);
            if p.x + hw < 0.0 || p.y + hh < 0.0 || p.x - hw > w || p.y - hh > h {
                return Ok(());
            }
        }
        let stand = Stand { at: p, ground };
        all[i] = Some(stand);
        if i.abs_diff(anchor.2) >= RELAY || fit.seen < 0.3 {
            (anchor, to) = ((Anchor::new(&g, bare(p)), ground, i), Homo::SAME);
        }
        // De nouveau du sol à découvert : le décor derrière la tache a glissé depuis la dernière fois.
        let last = &keys[keys.len() - 1].stand;
        let (x, y) = last.ground.back().after(&ground).map(p.x as f64, p.y as f64);
        if (x as f32 - last.at.x).hypot(y as f32 - last.at.y) > size * p.k * 0.1 {
            keys.push(Key { gray: g, stand });
            if keys.len() > KEYS {
                keys.remove(0);
            }
        }
    }
    Ok(())
}
