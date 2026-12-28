//! Les endroits à effacer, d'une image à l'autre. Chaque tache peinte est suivie de deux façons à la fois : par son
//! aspect, et par ce qu'elle change au décor, dont on suit aussi le mouvement. Une ombre qui glisse sur un sol qui
//! défile n'a rien d'autre de stable.

use crate::Within;
use super::super::spot::Gray;
use super::super::threads;
use crate::video::align::{Anchor, Homo};
use super::film::{Film, Still};
use crate::cut::fill::far;
use crate::cut::{Touch, stroke};
use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::sync_channel;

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
/// De combien la lumière de toute l'image peut changer en dix images, en logarithme.
const FADE: f32 = 0.6;
/// Images entre deux références du décor.
const RELAY: usize = 12;
/// Images gardées pour savoir ce qu'il y avait sous la tache.
const KEYS: usize = 24;
/// Une tache perdue de vue est cherchée encore, une image sur `HOP`, jusqu'au bout du passage. Images qu'il faut pour
/// être sûr que c'est bien elle qui revient, et combien on lui en laisse.
const HOP: usize = 2;
const PROOF: usize = 12;
const TRIAL: usize = 60;
/// Plus longue disparition dont on retrouve le chemin, en images.
const GAP: usize = 900;
/// Ressemblance qu'il lui faut pour revenir.
const BACK: f32 = 0.7;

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
    /// Elle serre l'ombre de près : son aspect ne doit presque rien au sol.
    pub tight: f32,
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
        let (cu, cv) = (u.within(0.0, self.w as f32 - 1.001), v.within(0.0, self.h as f32 - 1.001));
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

    /// Ce qui est vraiment sombre, dans un trait bien plus large que l'ombre : c'est elle qu'il faut suivre, pas le sol
    /// autour. Rien si rien ne se détache nettement.
    fn core(&self, s: &Still) -> Option<Blob> {
        let g = |x: usize, y: usize| {
            let p = &s.v[(y * s.w + x) * 3..];
            (p[0] as f32 * 0.3 + p[1] as f32 * 0.59 + p[2] as f32 * 0.11 + 4.0).ln()
        };
        let reach = self.across() * 0.3 + 4.0;
        let cut = |c: f32, half: f32, most: usize| ((c - half - reach).max(1.0) as usize, ((c + half + reach) as usize + 1).min(most - 1));
        let ((x0, x1), (y0, y1)) = (cut(self.x, self.size.0 / 2.0, self.w), cut(self.y, self.size.1 / 2.0, self.h));
        let all: Vec<(usize, usize, f32)> = (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).map(|(x, y)| {
            // Un peu flou : le grain du sol ne compte pas.
            let v = (0..9).map(|n| g(x + n % 3 - 1, y + n / 3 - 1)).sum::<f32>() / 9.0;
            (x, y, v)
        }).collect();
        let edge = |x: usize, y: usize| self.edge[y * self.w + x];
        // La clarté du sol, d'un bord à l'autre du trait.
        let ring: Vec<_> = all.iter().filter(|(x, y, _)| (0.0..reach).contains(&edge(*x, *y))).collect();
        if ring.len() < 40 {
            return None;
        }
        let place = |x: usize, y: usize| [1.0, (x as f64 - self.x as f64) / 20.0, (y as f64 - self.y as f64) / 20.0];
        let (mut ground, mut noise) = ([0.0f64; 3], 1.0f64);
        for _ in 0..4 {
            let (mut m, mut v) = ([[0.0f64; 3]; 3], [0.0f64; 3]);
            for (x, y, c) in &ring {
                let q = place(*x, *y);
                let e = (*c as f64 - (0..3).map(|i| q[i] * ground[i]).sum::<f64>()) / noise;
                let w = 1.0 / (1.0 + e * e * 0.2);
                for i in 0..3 {
                    v[i] += w * q[i] * *c as f64;
                    (0..3).for_each(|j| m[i][j] += w * q[i] * q[j]);
                }
            }
            ground = plane(m, v)?;
            let mut off: Vec<f64> = ring.iter().map(|(x, y, c)| { let q = place(*x, *y); (*c as f64 - (0..3).map(|i| q[i] * ground[i]).sum::<f64>()).abs() }).collect();
            let mid = off.len() / 2;
            noise = *off.select_nth_unstable_by(mid, f64::total_cmp).1 * 1.5 + 0.01;
        }
        let dark = |x: usize, y: usize, c: f32| { let q = place(x, y); ((0..3).map(|i| q[i] * ground[i]).sum::<f64>() - c as f64) as f32 };
        let inside: Vec<(usize, usize, f32)> = all.iter().filter(|(x, y, _)| edge(*x, *y) < 0.0).map(|(x, y, c)| (*x, *y, dark(*x, *y, *c))).collect();
        if inside.len() < 80 {
            return None;
        }
        let mut some: Vec<f32> = inside.iter().map(|p| p.2).collect();
        let top = some.len() - 1 - some.len() / 200;
        let peak = *some.select_nth_unstable_by(top, f32::total_cmp).1;
        // Le grain du sol : ce que valent ses petites différences.
        let wide = x1 - x0;
        let mut grain: Vec<f32> = all.iter().enumerate().filter(|(n, p)| p.0 + 3 < x1 && n + 3 * wide < all.len()).flat_map(|(n, p)| [(p.2 - all[n + 3].2).abs(), (p.2 - all[n + 3 * wide].2).abs()]).collect();
        let mid = grain.len() / 2;
        let grain = *grain.select_nth_unstable_by(mid, f32::total_cmp).1;
        // On cherche une tache isolée, du plus sombre au plus clair : une grande ombre voisine peut l'être bien plus. Et
        // ce qui est plus clair que le sol, pour savoir si elle est seule.
        struct Spot {
            on: Vec<bool>,
            size: usize,
            depth: f32,
            force: f32,
        }
        let mut spots: [Vec<Spot>; 2] = Default::default();
        for (sign, spots) in [1.0f32, -1.0].into_iter().zip(&mut spots) {
            for level in [0.7, 0.55, 0.4, 0.3, 0.2, 0.14, 0.1].map(|k| k * peak).into_iter().filter(|l| *l > 0.07 + grain) {
                let mut on = vec![false; self.w * self.h];
                inside.iter().filter(|p| p.2 * sign > level).for_each(|p| on[p.1 * self.w + p.0] = true);
                for (p, b) in parts(&on, self.w, self.h, 1.0) {
                    let mine = || inside.iter().filter(|q| p[q.1 * self.w + q.0]);
                    let (n, touch) = (mine().count(), mine().filter(|q| edge(q.0, q.1) > -1.5).count());
                    // Ce qui déborde du trait, ou le remplit, n'est pas ce qu'on a voulu entourer.
                    if n < 12 || n * 100 > inside.len() * 45 || touch * 12 > n {
                        continue;
                    }
                    let more = 2.0 + (n as f32).sqrt() * 0.25;
                    let near = far(&p, self.w, self.h);
                    let (r, m) = (more.ceil() as usize + 1, |x: usize, y: usize| near[y * self.w + x]);
                    let round = inside.iter().filter(|q| q.0 + r >= b[0] && q.1 + r >= b[1] && q.0 <= b[2] + r && q.1 <= b[3] + r && (1.5..more + 1.5).contains(&m(q.0, q.1)));
                    let (sum, count) = round.fold((0.0f32, 0.0f32), |s, q| (s.0 + q.2, s.1 + 1.0));
                    let depth = (mine().map(|q| q.2).sum::<f32>() / n as f32 - sum / count.max(1.0)) * sign;
                    if count > 8.0 && depth > 0.08 + 2.0 * grain {
                        spots.push(Spot { on: p, size: n, depth, force: depth * (n as f32).powf(0.3) });
                    }
                }
            }
        }
        let best = spots[0].iter().max_by(|a, b| a.force.total_cmp(&b.force))?;
        let (part, size, depth) = (&best.on, best.size, best.depth);
        let apart = |s: &&Spot| !s.on.iter().zip(part).any(|(a, b)| *a && *b);
        let rival = |s: &Spot| s.force > best.force * 0.6;
        // Au bord d'une grande ombre, le sol au soleil fait une large tache claire : ce n'est pas une rivale.
        if spots[0].iter().filter(apart).any(rival) || spots[1].iter().filter(apart).filter(|s| s.size < 3 * size).any(rival) {
            return None;
        }
        // Ses bords flous, et un peu du sol qui la fait ressortir.
        let more = (size as f32).sqrt() * 0.22 + 1.5;
        let near = far(part, self.w, self.h);
        let on: Vec<bool> = near.iter().zip(&self.edge).map(|(d, e)| *d <= more && *e < 0.0).collect();
        // Le trait entoure bien autre chose qu'elle : c'est lui qui a raison.
        let most = |v: &mut Vec<f32>| { let n = v.len() * 9 / 10; if v.is_empty() { 0.0 } else { *v.select_nth_unstable_by(n, f32::total_cmp).1 } };
        let mut left: Vec<f32> = inside.iter().filter(|q| !on[q.1 * self.w + q.0]).map(|q| q.2.abs()).collect();
        let mut out: Vec<f32> = ring.iter().map(|(x, y, c)| dark(*x, *y, *c).abs()).collect();
        if left.len() > inside.len() / 20 && most(&mut left) > most(&mut out) * 1.3 + depth * 0.3 {
            return None;
        }
        let b = (0..on.len()).filter(|i| on[*i]).fold([self.w, self.h, 0, 0], |b, i| { let (x, y) = (i % self.w, i / self.w); [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)] });
        let size = ((b[2] - b[0] + 1) as f32, (b[3] - b[1] + 1) as f32);
        if left.len() < inside.len() / 2 || size.0 * size.1 > self.size.0 * self.size.1 * 0.55 {
            // Il la suit déjà de près.
            return Some(Blob { tight: 0.5, edge: self.edge.clone(), guard: self.guard.clone(), span: self.span.clone(), ..*self });
        }
        Some(Blob {
            at: self.at,
            span: self.span.clone(),
            keep: self.keep,
            w: self.w,
            h: self.h,
            edge: rim(&on, self.w, self.h),
            guard: self.guard.clone(),
            x: (b[0] + b[2]) as f32 / 2.0,
            y: (b[1] + b[3]) as f32 / 2.0,
            size,
            tight: 0.62,
        })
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
    /// Tout ce qui a été peint, quand la tache suivie n'en est que le cœur.
    whole: Option<Blob>,
}

impl Track {
    /// Vrai si l'on ne suit que le cœur de ce qui a été peint.
    pub fn cored(&self) -> bool {
        self.whole.is_some()
    }

    /// Part des images où le sol qu'elle couvre se voit à découvert, tout entier, sur une autre image à moins de `reach`.
    pub fn slides(&self, film: &Film, reach: usize) -> f32 {
        let size = self.blob.across();
        let (w, h) = (film.w as f32, film.h as f32);
        let clear = |i: usize, s: &Stand| {
            (i.saturating_sub(reach)..(i + reach + 1).min(self.stands.len())).step_by(5).any(|j| {
                let Some(t) = self.stands[j] else { return false };
                let (x, y) = t.ground.back().after(&s.ground).map(s.at.x as f64, s.at.y as f64);
                let (x, y, r) = (x as f32, y as f32, size * t.at.k);
                (x - t.at.x).hypot(y - t.at.y) > r * 1.4 && x > r * 0.5 && y > r * 0.5 && x < w - r * 0.5 && y < h - r * 0.5
            })
        };
        let seen: Vec<bool> = self.stands.iter().enumerate().step_by(7).filter_map(|(i, s)| Some(clear(i, s.as_ref()?))).collect();
        seen.iter().filter(|c| **c).count() as f32 / seen.len().max(1) as f32
    }

    /// Le cœur d'une tache est déjà suivi au plus juste : affiner sa place ne peut plus l'emmener ailleurs. Un trait qui
    /// la serre de près laisse un peu de jeu, un trait large bien plus, jusqu'à `loose` fois sa taille : le suivi a pu
    /// s'y tromper.
    pub fn hold(&self, i: usize, p: Place, loose: f32) -> Place {
        let Some(s) = self.stands[i].map(|s| s.at) else { return p };
        let (far, grow) = match self.blob.tight {
            _ if self.cored() => (0.2, 1.18),
            t if t > 0.0 => (0.35, 1.35),
            _ => (loose, 1.0 + loose),
        };
        let off = (p.x - s.x).hypot(p.y - s.y) / (self.blob.across() * s.k);
        if off < far && (1.0 / grow..grow).contains(&(p.k / s.k)) { p } else { s }
    }

    /// Revient à tout ce qui a été peint. `places` : les places affinées, à déplacer aussi.
    pub fn widen(&mut self, places: &mut [Option<Place>]) {
        let Some(whole) = self.whole.take() else { return };
        let (u, v) = (whole.x - self.blob.x, whole.y - self.blob.y);
        let shift = |p: &mut Place| (p.x, p.y) = p.outside(u, v);
        self.stands.iter_mut().flatten().for_each(|s| shift(&mut s.at));
        places.iter_mut().flatten().for_each(shift);
        self.blob = whole;
    }
}

/// Toutes les taches.
pub struct Zones(pub Vec<Track>);

impl Zones {
    /// `at` donne la place, dans le film, d'un instant de la vidéo. `still` : les taches restent où on les a peintes.
    /// `tight` : ne suivre que ce qui est sombre dans chaque trait.
    pub fn follow(film: &Film, strokes: &[Touch], (still, tight): (bool, bool), at: impl Fn(f64) -> usize, step: &(dyn Fn() -> bool + Sync)) -> Result<Zones, String> {
        let track = |blob: Blob| -> Result<Track, String> {
            let core = film.still(blob.at).filter(|_| tight && !still && !blob.keep).and_then(|s| blob.core(&s));
            let (blob, whole) = match core {
                Some(c) if c.size == blob.size => (c, None),
                Some(c) => (c, Some(blob)),
                None => (blob, None),
            };
            let mut road = Road { stands: vec![None; film.len()], grounds: vec![None; film.len()] };
            road.stands[blob.at] = Some(Stand { at: blob.home(), ground: Homo::SAME });
            // Vers la fin et vers le début en même temps.
            let (low, high) = road.cut(blob.at);
            let (a, b) = std::thread::scope(|s| {
                let job = s.spawn(|| walk(film, &blob, still, true, low, step));
                let b = walk(film, &blob, still, false, high, step);
                (job.join().unwrap_or_else(|_| Err("une image est illisible".into())), b)
            });
            a.and(b)?;
            if blob.tight > 0.0 {
                bridge(film, &blob, &mut road, step)?;
            }
            Ok(Track { blob, stands: road.stands, whole })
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

/// Les trois inconnues d'un plan.
fn plane(mut m: [[f64; 3]; 3], mut v: [f64; 3]) -> Option<[f64; 3]> {
    for i in 0..3 {
        m[i][i] += 1e-9;
        if m[i][i].abs() < 1e-12 {
            return None;
        }
        for j in (0..3).filter(|j| *j != i) {
            let k = m[j][i] / m[i][i];
            (i..3).for_each(|c| m[j][c] -= k * m[i][c]);
            v[j] -= k * v[i];
        }
    }
    Some(std::array::from_fn(|i| v[i] / m[i][i]))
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
            for part in parts(&on, w, h, w.max(h) as f32 * 0.015) {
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
                    span: from.min(*day)..to.within(day + 1, len),
                    keep,
                    w,
                    h,
                    edge: rim(&part.0, w, h),
                    guard: if keep { Vec::new() } else { guard.clone() },
                    x: (x0 + x1) as f32 / 2.0,
                    y: (y0 + y1) as f32 / 2.0,
                    size: ((x1 - x0 + 1) as f32, (y1 - y0 + 1) as f32),
                    tight: 0.0,
                });
            }
        }
    }
    out
}

/// Morceaux séparés d'un dessin, chacun avec son rectangle. À deux fois `close` ou moins, deux n'en font qu'un.
fn parts(on: &[bool], w: usize, h: usize, close: f32) -> Vec<(Vec<bool>, [usize; 4])> {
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

impl Look {
    /// De combien le contraste de `b` dépasse celui de `a`, là où les deux se voient.
    fn force(&self, a: &[f32], b: &[f32]) -> f32 {
        let (mut n, mut sa, mut sb, mut aa, mut ab) = (1e-6, 0.0, 0.0, 0.0, 0.0);
        for ((p, a), b) in self.pts.iter().zip(a).zip(b).filter(|((_, a), b)| !a.is_nan() && !b.is_nan()) {
            (n, sa, sb, aa, ab) = (n + p.2, sa + p.2 * a, sb + p.2 * b, aa + p.2 * a * a, ab + p.2 * a * b);
        }
        (ab / n - sa / n * sb / n) / (aa / n - (sa / n).powi(2)).max(1e-3)
    }

    /// Vrai si `b` montre bien la tache dont `a` est l'aspect, aussi marquée ou presque.
    fn same(&self, a: &[f32], b: &[f32]) -> bool {
        self.alike(a, b).0 > BACK && (0.45..2.2).contains(&self.force(a, b))
    }

    /// Cherche une tache perdue de vue autour de l'endroit où elle a disparu. Rien si elle n'y est pas, nettement.
    fn find(&self, g: &Gray, face: &Face, b: &Blob, last: &Place, away: usize) -> Option<Place> {
        let (kept, size) = (&face.kept, b.across());
        let by = self.pts.len().div_ceil(300);
        let few = Look { pts: self.pts.iter().step_by(by).copied().collect(), step: self.step * (by as f32).sqrt().min(2.0) };
        let some: Vec<f32> = kept.iter().step_by(by).copied().collect();
        let hop = size * last.k * 0.16;
        // Elle n'a pas pu aller bien loin, et de moins près une autre lui ressemble peut-être.
        let reach = g.size().0 * (0.02 + away as f32 * 0.0006).min(0.14);
        let n = (reach / hop).clamp(2.0, 40.0) as i32;
        let mut now = Vec::new();
        let mut best = (0.0f32, *last);
        for k in [1.0, 0.78, 1.28] {
            for (dx, dy) in (-n..=n).flat_map(|y| (-n..=n).map(move |x| (x, y))) {
                let q = Place { x: last.x + dx as f32 * hop, y: last.y + dy as f32 * hop, k: last.k * k, turn: 0.0 };
                few.read(g, &q, &mut now);
                let (a, seen) = few.alike(&some, &now);
                let a = a - ((q.x - last.x).hypot(q.y - last.y) / g.size().0) * 1.5;
                if seen > 0.9 && a > best.0 {
                    best = (a, q);
                }
            }
        }
        // Puis juste autour, avec tous les points.
        let mut fine = (0.0f32, best.1);
        for n in 0..75 {
            let (c, s) = (best.1, hop * 0.4);
            let q = Place { x: c.x + (n % 5 - 2) as f32 * s, y: c.y + (n / 5 % 5 - 2) as f32 * s, k: c.k * [0.9, 1.0, 1.1][n as usize / 25], turn: 0.0 };
            self.read(g, &q, &mut now);
            let a = self.alike(kept, &now).0;
            if a > fine.0 {
                fine = (a, q);
            }
        }
        self.read(g, &fine.1, &mut now);
        face.is(self, b, &now).then_some(fine.1)
    }
}

/// Deux images qui n'ont plus rien à voir, vues en tout petit.
fn leap(a: &[f32], b: &[f32]) -> bool {
    let n = a.len() as f32;
    let (ma, mb) = (a.iter().sum::<f32>() / n, b.iter().sum::<f32>() / n);
    let (mut va, mut vb, mut ab) = (1.0, 1.0, 0.0);
    a.iter().zip(b).for_each(|(a, b)| (va, vb, ab) = (va + (a - ma).powi(2), vb + (b - mb).powi(2), ab + (a - ma) * (b - mb)));
    ab / (va * vb).sqrt() < LEAP
}

/// La lumière de toute l'image a basculé : un fondu, un titre plein écran. Ce qui suit n'est plus le même décor.
fn fade(a: &[f32], b: &[f32]) -> bool {
    let mid = |v: &[f32]| {
        let mut v = v.to_vec();
        let n = v.len() / 2;
        (*v.select_nth_unstable_by(n, f32::total_cmp).1 + 8.0).ln()
    };
    a.len() == b.len() && !a.is_empty() && (mid(a) - mid(b)).abs() > FADE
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

/// Ce qu'on sait de l'aspect d'une tache : sur l'image peinte, puis en moyenne depuis.
struct Face {
    first: Vec<f32>,
    kept: Vec<f32>,
}

impl Face {
    /// Vrai si ce relevé montre bien la tache.
    fn is(&self, look: &Look, b: &Blob, now: &[f32]) -> bool {
        look.same(&self.kept, now) && (b.tight == 0.0 || look.same(&self.first, now))
    }
}

/// Une place, ce qu'elle vaut, à quel point la tache s'y reconnaît, ce qui s'en voit, et sa ressemblance.
type Found = ((f32, f32, f32, f32), Place);

/// La meilleure place de la tache sur une image, autour de `guess`.
#[allow(clippy::too_many_arguments)]
fn seek(b: &Blob, look: &Look, shape: &Shape, face: &Face, change: &Change, g: &Gray, guess: &Place, v: (f32, f32, f32), now: &mut Vec<f32>) -> Found {
    let size = b.across();
    let mut score = |q: &Place| {
        look.read(g, q, now);
        let ((a, _), (c, seen)) = (look.alike(&face.first, now), look.alike(&face.kept, now));
        let off = ((q.x - guess.x).hypot(q.y - guess.y) / (size * q.k)).powi(2) * 0.15 + (q.k / guess.k).ln().abs() * 3.0;
        let (clash, known, moved) = change.clash(b, shape, q);
        let there = c.max(if known > 0.05 { moved } else { 0.0 });
        (a.max(c - 0.3) * 0.25 + c * 0.35 - clash * 0.6 - off, there, seen, c)
    };
    let mut best = (score(guess), *guess);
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
    best
}

/// Une tache cherchée après avoir été perdue de vue.
struct Hunt {
    /// Dernière place sûre, le sol sous elle, et l'image d'alors.
    last: Stand,
    since: usize,
    /// Image où elle semble revenue, avec sa place ; combien d'images l'ont confirmé, et combien on en a vu.
    back: Option<(usize, Stand, usize, usize)>,
}

/// Le chemin d'une tache, et comment le sol a bougé sous elle, même là où elle a disparu.
struct Road {
    stands: Vec<Option<Stand>>,
    grounds: Vec<Option<Homo>>,
}

/// Le même, d'un seul côté de l'image peinte.
type Side<'a> = (&'a mut [Option<Stand>], &'a mut [Option<Homo>]);

impl Road {
    fn cut(&mut self, at: usize) -> (Side<'_>, Side<'_>) {
        let ((a, b), (c, d)) = (self.stands.split_at_mut(at), self.grounds.split_at_mut(at));
        ((a, c), (b, d))
    }
}

/// Donne ces images l'une après l'autre à `f`, qui répond faux pour s'arrêter. Les suivantes se préparent pendant ce
/// temps.
fn ahead(film: &Film, way: &[usize], mut f: impl FnMut(usize, Gray) -> Result<bool, String>) -> Result<(), String> {
    const HANDS: usize = 3;
    std::thread::scope(|s| {
        let lanes: Vec<_> = (0..HANDS)
            .map(|n| {
                let (tx, rx) = sync_channel(3);
                s.spawn(move || way.iter().skip(n).step_by(HANDS).try_for_each(|i| tx.send(film.gray(*i))));
                rx
            })
            .collect();
        for (n, i) in way.iter().enumerate() {
            let g = lanes[n % HANDS].recv().map_err(|_| "une image est illisible")??;
            if !f(*i, g)? {
                break;
            }
        }
        Ok(())
    })
}

/// Là où une ombre a disparu puis est revenue, son chemin le plus probable : le plus continu qui passe par ce qui lui
/// ressemble. Elle peut n'y être vue que par moments ; ce sera à qui rend la lumière d'en juger.
fn bridge(film: &Film, b: &Blob, road: &mut Road, step: &(dyn Fn() -> bool + Sync)) -> Result<(), String> {
    let look = Look::of(b);
    let start = film.gray(b.at)?;
    let mut first = Vec::new();
    look.read(&start, &b.home(), &mut first);
    let by = look.pts.len().div_ceil(260);
    let few = Look { pts: look.pts.iter().step_by(by).copied().collect(), step: look.step * (by as f32).sqrt().min(2.0) };
    let first: Vec<f32> = first.into_iter().step_by(by).collect();
    let mut last: Option<(usize, Stand)> = None;
    for z in 0..film.len() {
        let Some(end) = road.stands[z] else { continue };
        let Some((a, begin)) = last.replace((z, end)) else { continue };
        if z - a < 2 || z - a > GAP || (a..z).any(|i| i != a && road.grounds[i].is_none()) {
            continue;
        }
        let (p, q, len) = (begin.at, end.at, (z - a) as f32);
        let line = |i: usize| {
            let u = (i - a) as f32 / len;
            Place { x: p.x + (q.x - p.x) * u, y: p.y + (q.y - p.y) * u, k: p.k * (q.k / p.k).powf(u), turn: 0.0 }
        };
        let hop = b.across() * p.k.min(q.k) * 0.2;
        let n = (film.w as f32 * 0.045 / hop).clamp(4.0, 24.0) as i32;
        let wide = (2 * n + 1) as usize;
        let at = |i: usize, c: usize| { let l = line(i); Place { x: l.x + ((c % wide) as i32 - n) as f32 * hop, y: l.y + ((c / wide) as i32 - n) as f32 * hop, ..l } };
        // À quel point chaque endroit lui ressemble, image par image.
        let next = AtomicUsize::new(a + 1);
        let mut maps: Vec<(usize, Vec<f32>)> = std::thread::scope(|s| {
            let jobs: Vec<_> = (0..threads()).map(|_| s.spawn(|| {
                let (mut out, mut now) = (Vec::new(), Vec::new());
                loop {
                    let i = next.fetch_add(1, Relaxed);
                    if i >= z || !step() {
                        return out;
                    }
                    let Ok(g) = film.gray(i) else { continue };
                    let one = |c: usize| {
                        few.read(&g, &at(i, c), &mut now);
                        few.alike(&first, &now).0.max(0.0) * (few.force(&first, &now) / 0.4).clamp(0.0, 1.0)
                    };
                    out.push((i, (0..wide * wide).map(one).collect()));
                }
            })).collect();
            jobs.into_iter().filter_map(|j| j.join().ok()).flatten().collect()
        });
        if !step() {
            return Err("abandon".into());
        }
        maps.sort_by_key(|m| m.0);
        // Le meilleur chemin, de proche en proche : elle ne saute jamais de plus d'une case ou deux.
        let middle = wide * wide / 2;
        let mut sum: Vec<f32> = (0..wide * wide).map(|c| if c == middle { 0.0 } else { f32::MIN / 2.0 }).collect();
        let mut from: Vec<Vec<u16>> = Vec::new();
        let steps: Vec<(i32, i32, f32)> = (-2..=2).flat_map(|y: i32| (-2..=2).map(move |x: i32| (x, y, (x * x + y * y) as f32 * 0.06))).collect();
        for (_, m) in &maps {
            let mut best = vec![(f32::MIN, 0u16); wide * wide];
            for (c, best) in best.iter_mut().enumerate() {
                let (x, y) = ((c % wide) as i32, (c / wide) as i32);
                for (dx, dy, cost) in &steps {
                    let (u, v) = (x + dx, y + dy);
                    if u >= 0 && v >= 0 && u < wide as i32 && v < wide as i32 {
                        let o = v as usize * wide + u as usize;
                        if sum[o] - cost > best.0 {
                            *best = (sum[o] - cost, o as u16);
                        }
                    }
                }
                best.0 += m[c];
            }
            sum = best.iter().map(|b| b.0).collect();
            from.push(best.into_iter().map(|b| b.1).collect());
        }
        let mut c = middle;
        for ((i, _), from) in maps.iter().zip(&from).rev() {
            if let Some(ground) = road.grounds[*i] {
                road.stands[*i] = Some(Stand { at: at(*i, c), ground });
            }
            c = from[c] as usize;
        }
    }
    Ok(())
}

/// Suit une tache d'un côté de l'image peinte, et le sol sous elle. `back` : vers le début, `all` finissant juste avant
/// l'image peinte ; sinon vers la fin, `all` commençant à elle.
fn walk(film: &Film, b: &Blob, still: bool, back: bool, (all, grounds): Side, step: &(dyn Fn() -> bool + Sync)) -> Result<(), String> {
    let look = Look::of(b);
    let size = b.across();
    let slot = |i: usize| if back { i } else { i - b.at };
    let way: Vec<usize> = if back { (b.span.start..b.at).rev().collect() } else { (b.at + 1..b.span.end).collect() };
    let start = film.gray(b.at)?;
    let mut first = Vec::new();
    look.read(&start, &b.home(), &mut first);
    let mut face = Face { kept: first.clone(), first };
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
    let mut hunt: Option<Hunt> = None;
    // Dernière image où elle a été reconnue.
    let mut sure = Stand { at: b.home(), ground: Homo::SAME };
    let forced = !back && b.span.end < film.len() || back && b.span.start > 0;
    let mut now = Vec::new();
    ahead(film, &way, |i, g| {
        if !step() {
            return Err("abandon".into());
        }
        let ago = |n: usize| film.tiny(if back { (i + n).min(b.at) } else { i.saturating_sub(n).max(b.at) });
        if leap(ago(1), film.tiny(i)) || fade(ago(10), film.tiny(i)) {
            return Ok(false);
        }
        let guess = if still { p } else { Place { x: p.x + v.0, y: p.y + v.1, k: (p.k * v.2).clamp(0.1, 10.0), turn: 0.0 } };
        let fit = anchor.0.fit(&g, to, bare(guess));
        if fit.good > 0.0 {
            to = fit.to;
        }
        let ground = anchor.1.after(&to.pixels(film.w, film.h).back());
        grounds[slot(i)] = Some(ground);
        let away = hunt.as_ref().is_some_and(|h| h.back.is_none());
        if away {
            // Elle a disparu : on la cherche là où elle était, et de plus en plus loin.
            let h = hunt.as_mut().unwrap_or_else(|| unreachable!());
            if i % HOP == 0 && let Some(q) = look.find(&g, &face, b, &h.last.at, i.abs_diff(h.since)) {
                let stand = Stand { at: q, ground };
                h.back = Some((i, stand, 1, 1));
                (p, v) = (q, (0.0, 0.0, 1.0));
                all[slot(i)] = Some(stand);
                keys = vec![Key { gray: film.gray(i)?, stand }];
            }
        } else if !still {
            let change = Change::of(b, &look, &g, &ground, &guess, &keys);
            let ((_, there, seen, like), q) = seek(b, &look, &shape, &face, &change, &g, &guess, v, &mut now);
            // Presque sortie de l'image, il n'en reste pas assez pour juger : elle continue sur sa lancée.
            look.read(&g, &q, &mut now);
            // Serrée de près, elle garde l'aspect qu'elle avait sous le pinceau. Sinon, c'est autre chose qu'on suit.
            let known = there >= LOST && seen >= 0.25 && (b.tight == 0.0 || seen < 0.6 || look.alike(&face.first, &now).0 > b.tight && look.force(&face.first, &now) > b.tight * 0.65);
            if known {
                lost = 0;
                let mix = |a: f32, b: f32| a + (b - a) * 0.6;
                v = (mix(v.0, q.x - p.x), mix(v.1, q.y - p.y), (1.0 + (q.k / p.k - 1.0) * 0.3).clamp(0.98, 1.02));
                p = q;
                shape.learn(&change, &p);
                if like > SURE && hunt.is_none() {
                    face.kept.iter_mut().zip(&now).filter(|n| !n.1.is_nan()).for_each(|(k, n)| *k = if k.is_nan() { *n } else { *k + (n - *k) * LEARN });
                }
            } else {
                lost += 1;
                p = guess;
                v = (v.0 * 0.97, v.1 * 0.97, 1.0);
            }
            let stand = Stand { at: p, ground };
            if let Some(h) = &mut hunt {
                // On ne la croit revenue que si elle reste reconnaissable, et ne fait pas partie du sol.
                let Some((from, begin, good, tries)) = h.back else { return Ok(true) };
                look.read(&g, &p, &mut now);
                let good = good + face.is(&look, b, &now) as usize;
                let glide = |a: &Stand| { let (x, y) = a.ground.back().after(&ground).map(p.x as f64, p.y as f64); (x as f32 - a.at.x).hypot(y as f32 - a.at.y) / (size * p.k) };
                let own = glide(&begin) > 0.6 || glide(&h.last) < 0.3;
                if tries + 1 - good > PROOF / 4 || tries > TRIAL {
                    (from.min(i)..=from.max(i)).for_each(|n| all[slot(n)] = None);
                    h.back = None;
                    lost = 0;
                    return Ok(true);
                }
                h.back = Some((from, begin, good, tries + 1));
                all[slot(i)] = Some(stand);
                if good >= PROOF && own {
                    hunt = None;
                    sure = stand;
                    lost = 0;
                }
            } else if known {
                sure = stand;
            } else if lost > PATIENCE && seen >= 0.25 && !forced {
                (1..=PATIENCE).for_each(|n| {
                    let j = if back { i + n } else { i - n };
                    if j != b.at && j < film.len() {
                        all[slot(j)] = None;
                    }
                });
                hunt = Some(Hunt { last: sure, since: if back { i + lost } else { i - lost }, back: None });
                lost = 0;
                p = sure.at;
                v = (0.0, 0.0, 1.0);
                return Ok(true);
            }
            let (w, h) = (film.w as f32, film.h as f32);
            let (hw, hh) = (b.size.0 * p.k * 0.6, b.size.1 * p.k * 0.6);
            if p.x + hw < 0.0 || p.y + hh < 0.0 || p.x - hw > w || p.y - hh > h {
                return Ok(false);
            }
        }
        if i.abs_diff(anchor.2) >= RELAY || fit.seen < 0.3 {
            (anchor, to) = ((Anchor::new(&g, bare(p)), ground, i), Homo::SAME);
        }
        if hunt.as_ref().is_some_and(|h| h.back.is_none()) {
            return Ok(true);
        }
        let stand = Stand { at: p, ground };
        all[slot(i)] = Some(stand);
        // De nouveau du sol à découvert : le décor derrière la tache a glissé depuis la dernière fois.
        let last = &keys[keys.len() - 1].stand;
        let (x, y) = last.ground.back().after(&ground).map(p.x as f64, p.y as f64);
        if (x as f32 - last.at.x).hypot(y as f32 - last.at.y) > size * p.k * 0.1 {
            keys.push(Key { gray: g, stand });
            if keys.len() > KEYS {
                keys.remove(0);
            }
        }
        Ok(true)
    })?;
    // Une réapparition que rien n'a eu le temps de confirmer.
    if let Some((from, ..)) = hunt.and_then(|h| h.back) {
        let n = slot(from);
        if back { all[..=n].fill(None) } else { all[n..].fill(None) }
    }
    Ok(())
}
