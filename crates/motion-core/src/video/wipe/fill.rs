//! Ce qu'on met à la place de ce qu'on efface. Chaque point du sol caché est repris dans une autre image de la vidéo,
//! celle où il venait de se voir ; ce qui ne se voit jamais est inventé une fois pour toutes à partir des alentours,
//! puis suit le sol. Un même point garde donc toujours la même source : rien ne scintille.

use crate::Within;
use super::super::decode::Reader;
use super::super::index::{Index, Tint};
use super::super::{SLACK, color, lock, threads};
use crate::video::align::Homo;
use super::film::{Film, Still};
use super::zone::{Track, Zones};
use crate::cut::fill::BAR;
use crate::cut::{Mask, erase};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use tiny_skia::Pixmap;

/// Images essayées de chaque côté pour trouver un point du sol.
pub const REACH: usize = 90;
/// Images inventées, au plus, pour une même tache.
const MADE: usize = 12;
/// Plus grand côté d'un morceau rapporté.
const LARGE: f32 = 1400.0;
/// De combien la lumière d'un même endroit peut changer d'une image à l'autre, en logarithme.
const LIGHT: f32 = 0.22;
/// À partir de quel écart, en logarithme, un morceau du décor est caché par autre chose.
const OVER: f32 = 1.0;
/// Images de la vidéo gardées ouvertes en petit.
const OPEN: usize = 40;

/// Morceau d'image rapporté, en points de l'original redressé.
pub struct Patch {
    pub x: i32,
    pub y: i32,
    /// Points de l'original pour un point du morceau.
    pub unit: f32,
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<u8>,
    /// Opacité, en plus petit.
    pub alpha: Mask,
}

/// Bords d'une tache, en points des petites images : jusqu'où tout est remplacé, où le morceau s'arrête, et où une
/// autre image devient digne de confiance.
#[derive(Clone, Copy)]
struct Rims {
    full: f32,
    end: f32,
    clean: f32,
    sure: f32,
}

impl Rims {
    fn of(size: f32) -> Rims {
        let full = 1.5 + size * 0.03;
        let end = full + (size * 0.06).clamp(2.0, 10.0);
        let clean = end + 0.5;
        Rims { full, end, clean, sure: clean + (size * 0.05).clamp(2.0, 8.0) }
    }
}

fn ease(v: f32, a: f32, b: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Une carte posée sur une image : où une image inventée peut servir.
struct Area {
    x: f32,
    y: f32,
    step: f32,
    w: usize,
    h: usize,
    v: Vec<f32>,
}

impl Area {
    fn at(&self, x: f32, y: f32) -> f32 {
        let (x, y) = ((x - self.x) / self.step, (y - self.y) / self.step);
        if x < 0.0 || y < 0.0 || x >= self.w as f32 - 1.0 || y >= self.h as f32 - 1.0 {
            return 0.0;
        }
        let (i, j) = (x as usize, y as usize);
        let (u, v) = (x - i as f32, y - j as f32);
        let p = |i: usize, j: usize| self.v[j * self.w + i];
        let (a, b) = (p(i, j) + (p(i + 1, j) - p(i, j)) * u, p(i, j + 1) + (p(i + 1, j + 1) - p(i, j + 1)) * u);
        a + (b - a) * v
    }

    fn node(&self, i: usize) -> (f32, f32) {
        (self.x + (i % self.w) as f32 * self.step, self.y + (i / self.w) as f32 * self.step)
    }
}

/// Une image où prendre des points.
struct Source {
    frame: usize,
    /// Rien pour une vraie image : ce qui n'est pas caché s'y voit. Sinon, où l'image inventée sert.
    made: Option<Area>,
}

/// Chemin vers une source, et ce qu'elle vaut pour cette image-ci.
#[derive(Clone, Copy)]
struct Way {
    to: Homo,
    /// Le sol y est vu d'assez près : 1 ; de trop loin, étiré, il serait flou : 0.
    near: f32,
}

/// Morceau d'une image à sa taille d'origine.
#[derive(Clone)]
pub struct Crop {
    x: i32,
    y: i32,
    w: usize,
    h: usize,
    v: Vec<u8>,
}

impl Crop {
    fn cut(pm: &Pixmap, [x0, y0, x1, y1]: [i32; 4]) -> Crop {
        let (x0, y0) = (x0.within(0, pm.width() as i32 - 1), y0.within(0, pm.height() as i32 - 1));
        let (x1, y1) = (x1.within(x0 + 1, pm.width() as i32), y1.within(y0 + 1, pm.height() as i32));
        let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let mut v = Vec::with_capacity(w * h * 3);
        for y in y0..y1 {
            let from = (y as usize * pm.width() as usize + x0 as usize) * 4;
            pm.data()[from..from + w * 4].chunks_exact(4).for_each(|p| v.extend(&p[..3]));
        }
        Crop { x: x0, y: y0, w, h, v }
    }

    /// Couleur entre les points, sans perdre de netteté (Catmull-Rom).
    fn at(&self, x: f32, y: f32) -> [f32; 3] {
        let (x, y) = (x - 0.5 - self.x as f32, y - 0.5 - self.y as f32);
        let (i, j) = (x.floor(), y.floor());
        let bend = |t: f32| {
            let (t2, t3) = (t * t, t * t * t);
            [-0.5 * t3 + t2 - 0.5 * t, 1.5 * t3 - 2.5 * t2 + 1.0, -1.5 * t3 + 2.0 * t2 + 0.5 * t, 0.5 * t3 - 0.5 * t2]
        };
        let (a, b) = (bend(x - i), bend(y - j));
        let (i, j) = (i as i32, j as i32);
        let mut out = [0.0f32; 3];
        for (n, b) in b.iter().enumerate() {
            let row = (j - 1 + n as i32).within(0, self.h as i32 - 1) as usize * self.w;
            for (m, a) in a.iter().enumerate() {
                let p = (row + (i - 1 + m as i32).within(0, self.w as i32 - 1) as usize) * 3;
                let k = a * b;
                (0..3).for_each(|c| out[c] += k * self.v[p + c] as f32);
            }
        }
        out.map(|v| v.clamp(0.0, 255.0))
    }
}

/// Comment remplir une tache sur une image : ses sources, par ordre de préférence.
struct Recipe {
    from: Vec<usize>,
    /// Même les sources vues de trop loin sont bonnes à prendre.
    any: bool,
}

/// Une image inventée, prête à resservir.
pub struct Made {
    frame: usize,
    area: Area,
    crop: Option<Arc<Crop>>,
}

/// Le travail pour une tache.
pub struct Job<'a> {
    film: &'a Film,
    zones: &'a Zones,
    track: &'a Track,
    rims: Vec<Rims>,
    sources: Vec<Source>,
    recipes: BTreeMap<usize, Recipe>,
    /// Pour chaque source, ce qui servira, en points de l'original.
    crops: Vec<Option<Arc<Crop>>>,
    /// Images inventées par un travail d'avant : leur place parmi les sources, et ce qu'elles montrent.
    kept: std::ops::Range<usize>,
    ready: Vec<Option<Arc<Crop>>>,
    open: Mutex<Vec<(usize, Arc<Still>)>>,
}

impl<'a> Job<'a> {
    /// Prévoit tout pour les images `want` du film, sans rien lire encore. `made` : ce qui a déjà été inventé.
    pub fn plan(film: &'a Film, zones: &'a Zones, track: &'a Track, want: &BTreeSet<usize>, made: Vec<Made>) -> Job<'a> {
        let size = track.blob.across();
        let stands = &track.stands;
        let rims: Vec<Rims> = stands.iter().map(|s| Rims::of(s.map_or(size, |s| size * s.at.k))).collect();
        // Une image sur quelques-unes suffit : dès que le sol a glissé d'un peu derrière la tache.
        let mut sources: Vec<Source> = Vec::new();
        for (i, s) in stands.iter().enumerate() {
            let Some(s) = s else { continue };
            let last = sources.last().and_then(|l| stands[l.frame].map(|s| (l.frame, s)));
            let fresh = last.is_none_or(|(n, l)| {
                let (x, y) = l.ground.back().after(&s.ground).map(s.at.x as f64, s.at.y as f64);
                i - n >= 10 || (x as f32 - l.at.x).hypot(y as f32 - l.at.y) > size * s.at.k * 0.06
            });
            if fresh {
                sources.push(Source { frame: i, made: None });
            }
        }
        let kept = sources.len()..sources.len() + made.len();
        let mut ready = Vec::new();
        for m in made {
            sources.push(Source { frame: m.frame, made: Some(m.area) });
            ready.push(m.crop);
        }
        let crops = Vec::new();
        let mut job = Job { film, zones, track, rims, sources, recipes: BTreeMap::new(), crops, kept, ready, open: Mutex::default() };
        let mut left: BTreeMap<usize, Area> = BTreeMap::new();
        for i in want.iter().copied().filter(|i| stands[*i].is_some()) {
            let (recipe, rest) = job.cover(i, false);
            job.recipes.insert(i, recipe);
            left.extend(rest.map(|r| (i, r)));
        }
        // Ce que personne n'a vu : on l'invente là où il en manque le plus, et les autres images s'en servent.
        for _ in 0..MADE {
            let lack = |a: &Area| (a.v.iter().sum::<f32>() * a.step * a.step) as i64;
            let Some(worst) = left.iter().max_by_key(|(_, a)| lack(a)).map(|(i, _)| *i) else { break };
            let mut area = left.remove(&worst).unwrap();
            area.spread();
            job.sources.push(Source { frame: worst, made: Some(area) });
            let again: Vec<usize> = left.keys().copied().chain([worst]).collect();
            left.clear();
            for i in again {
                let (recipe, rest) = job.cover(i, false);
                job.recipes.insert(i, recipe);
                left.extend(rest.map(|r| (i, r)));
            }
        }
        // Trop à inventer : mieux vaut du flou que rien.
        for i in left.into_keys() {
            let (recipe, _) = job.cover(i, true);
            job.recipes.insert(i, recipe);
        }
        job
    }

    /// De l'image `i` du film vers l'image `s`, en points des petites images.
    fn way(&self, i: usize, s: usize, any: bool) -> Option<Way> {
        let (a, b) = (self.track.stands[i]?, self.track.stands[s]?);
        let to = b.ground.back().after(&a.ground);
        let (x, y) = (a.at.x as f64, a.at.y as f64);
        let ((x0, y0), (x1, y1), (x2, y2)) = (to.map(x, y), to.map(x + 4.0, y), to.map(x, y + 4.0));
        let scale = (((x1 - x0) * (y2 - y0) - (x2 - x0) * (y1 - y0)).abs().sqrt() / 4.0) as f32;
        Some(Way { to, near: if any { 1.0 } else { ease(scale, 0.5, 0.75) } })
    }

    /// De combien le décor autour de la tache est plus clair sur l'image `i` que sur l'image `s`, en logarithme ; et
    /// si quelque chose en recouvre un morceau sur l'une des deux.
    fn shift(&self, i: usize, s: usize, way: &Way) -> (f32, bool) {
        let Some(at) = self.track.stands[i].map(|s| s.at) else { return (0.0, false) };
        let (w, h) = (self.film.w as f32, self.film.h as f32);
        let (hw, hh) = (self.track.blob.size.0 * at.k * 0.6 + w / 24.0, self.track.blob.size.1 * at.k * 0.6 + w / 24.0);
        let inside = |x: f32, y: f32| x >= 0.0 && y >= 0.0 && x < w && y < h;
        let ring = (0..16).map(|n| (n as f32 * std::f32::consts::TAU / 16.0).sin_cos()).map(|(b, a)| (at.x + a * hw, at.y + b * hh));
        let mut off: Vec<f32> = ring.filter(|(x, y)| inside(*x, *y)).filter_map(|(x, y)| {
            let (u, v) = way.to.map(x as f64, y as f64);
            let (u, v) = (u as f32, v as f32);
            inside(u, v).then(|| ((self.film.light(i, x, y) + 8.0) / (self.film.light(s, u, v) + 8.0)).ln())
        }).collect();
        let mid = off.len() / 2;
        if off.len() < 4 {
            return (0.0, false);
        }
        let mid = *off.select_nth_unstable_by(mid, f32::total_cmp).1;
        (mid, off.iter().filter(|v| (**v - mid).abs() > OVER).count() > 1)
    }

    /// Bord de ce qu'il faut remplacer pour cette tache-ci.
    fn depth(&self, i: usize, x: f32, y: f32) -> f32 {
        let Some(s) = &self.track.stands[i] else { return f32::MAX };
        let kept = self.zones.0.iter().filter(|t| t.blob.keep).filter_map(|t| Some(t.blob.depth(&t.stands[i]?.at, x, y)));
        let kept = kept.fold(self.track.blob.guarded(&s.at, x, y), f32::min);
        // Le bord de ce qui est protégé est net : il n'a pas la marge qu'on laisse autour d'un objet.
        let e = (0.5 - kept) / 1.5;
        let shut = if e > 0.0 { self.rims[i].full + e * (self.rims[i].end - self.rims[i].full) } else { f32::MIN };
        self.track.blob.depth(&s.at, x, y).max(shut)
    }

    /// Confiance en un point d'une source.
    fn trust(&self, s: &Source, way: &Way, x: f32, y: f32) -> f32 {
        if way.near == 0.0 {
            return 0.0;
        }
        if let Some(a) = &s.made {
            return a.at(x, y) * way.near;
        }
        let side = x.min(y).min(self.film.w as f32 - x).min(self.film.h as f32 - y);
        if side < 2.0 {
            return 0.0;
        }
        let r = &self.rims[s.frame];
        ease(self.zones.depth(s.frame, x, y), r.clean, r.sure) * ease(side, 2.0, 10.0) * way.near
    }

    /// Sources à essayer pour l'image `i`, dans l'ordre : juste avant, de plus en plus tôt, puis juste après, puis ce
    /// qu'on a inventé.
    fn tries(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        let real = self.sources.partition_point(|s| s.made.is_none());
        let now = self.sources[..real].partition_point(|s| s.frame <= i);
        (now.saturating_sub(REACH)..now).rev().chain(now..real.min(now + REACH)).chain(real..self.sources.len())
    }

    /// Rectangle de la tache et de son bord sur l'image `i`, coupé à l'image.
    fn frame(&self, i: usize, more: f32) -> [f32; 4] {
        let p = self.track.stands[i].map_or(self.track.blob.home(), |s| s.at);
        let (hw, hh) = (self.track.blob.size.0 / 2.0 * p.k + more, self.track.blob.size.1 / 2.0 * p.k + more);
        let (w, h) = (self.film.w as f32, self.film.h as f32);
        [(p.x - hw).within(0.0, w), (p.y - hh).within(0.0, h), (p.x + hw).within(0.0, w), (p.y + hh).within(0.0, h)]
    }

    /// Choisit les sources de l'image `i`, et rend ce qu'aucune ne montre.
    /// `any` : même vues de trop loin.
    fn cover(&self, i: usize, any: bool) -> (Recipe, Option<Area>) {
        let r = self.rims[i];
        let step = (self.track.blob.across() * self.track.stands[i].map_or(1.0, |s| s.at.k) / 28.0).max(1.5);
        let b = self.frame(i, r.end + step);
        let (w, h) = (((b[2] - b[0]) / step).ceil() as usize + 2, ((b[3] - b[1]) / step).ceil() as usize + 2);
        let mut rest = Area { x: b[0] - step * 0.5, y: b[1] - step * 0.5, step, w, h, v: vec![0.0; w * h] };
        for n in 0..w * h {
            let (x, y) = rest.node(n);
            rest.v[n] = (self.depth(i, x, y) < r.end + step && x > -step && y > -step && x < self.film.w as f32 + step && y < self.film.h as f32 + step) as u8 as f32;
        }
        let mut from = Vec::new();
        for s in self.tries(i) {
            let src = &self.sources[s];
            let Some(way) = self.way(i, src.frame, any).filter(|w| w.near > 0.0) else { continue };
            // Un fondu, un titre plein écran, un volet qui passe : ce qu'on y voit n'est pas le sol.
            let (off, over) = self.shift(i, src.frame, &way);
            if off.abs() > LIGHT || over {
                continue;
            }
            let (mut used, mut most) = (false, 0.0f32);
            for n in 0..w * h {
                if rest.v[n] > 0.0 {
                    let (x, y) = rest.node(n);
                    let (x, y) = (x.within(0.5, self.film.w as f32 - 0.5), y.within(0.5, self.film.h as f32 - 0.5));
                    let (u, v) = way.to.map(x as f64, y as f64);
                    let t = self.trust(src, &way, u as f32, v as f32);
                    used |= t * rest.v[n] > 0.02;
                    rest.v[n] *= 1.0 - t;
                    if rest.v[n] < 0.03 {
                        rest.v[n] = 0.0;
                    }
                    most = most.max(rest.v[n]);
                }
            }
            if used {
                from.push(s);
            }
            if most == 0.0 {
                break;
            }
        }
        let left = rest.v.iter().filter(|v| **v > 0.25).count();
        (Recipe { from, any }, (left > 2).then_some(rest))
    }

    /// Images de la vidéo à lire en grand, et le rectangle utile de chacune, en points de l'original.
    pub fn needs(&self) -> HashMap<usize, [i32; 4]> {
        let mut out: HashMap<usize, [i32; 4]> = HashMap::new();
        let u = self.film.unit;
        let mut add = |f: usize, b: [f32; 4]| {
            let b = [(b[0] * u) as i32 - 6, (b[1] * u) as i32 - 6, (b[2] * u) as i32 + 7, (b[3] * u) as i32 + 7];
            out.entry(f).and_modify(|o| *o = [o[0].min(b[0]), o[1].min(b[1]), o[2].max(b[2]), o[3].max(b[3])]).or_insert(b);
        };
        for (i, r) in &self.recipes {
            let b = self.frame(*i, self.rims[*i].end + 1.0);
            for s in r.from.iter().filter(|s| self.sources[**s].made.is_none()) {
                add(self.sources[*s].frame, self.reached(*i, *s, b));
            }
        }
        for s in self.sources.iter().skip(self.kept.end) {
            // Il faut aussi de quoi s'inspirer autour.
            let b = self.around(s);
            add(s.frame, b);
        }
        out
    }

    /// Autour d'une image inventée : ce dont elle s'inspire.
    fn around(&self, s: &Source) -> [f32; 4] {
        let more = self.track.blob.size.0.max(self.track.blob.size.1) * 0.9 + 24.0;
        self.frame(s.frame, more)
    }

    /// Rectangle de la source `s` que montre le rectangle `b` de l'image `i`, là où elle sert vraiment.
    fn reached(&self, i: usize, s: usize, b: [f32; 4]) -> [f32; 4] {
        let src = &self.sources[s];
        let mut out = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        let Some(way) = self.way(i, src.frame, true) else { return [0.0; 4] };
        for n in 0..=16 * 17 + 16 {
            let (x, y) = (b[0] + (b[2] - b[0]) * (n % 17) as f32 / 16.0, b[1] + (b[3] - b[1]) * (n / 17) as f32 / 16.0);
            let (u, v) = way.to.map(x as f64, y as f64);
            let (u, v) = (u as f32, v as f32);
            let gap = (b[2] - b[0]).max(b[3] - b[1]) / 16.0;
            if self.depth(i, x, y) < self.rims[i].end + gap && self.zones.depth(src.frame, u, v) > self.rims[src.frame].clean - gap * 1.5 {
                out = [out[0].min(u - gap), out[1].min(v - gap), out[2].max(u + gap), out[3].max(v + gap)];
            }
        }
        if out[0] > out[2] { [0.0; 4] } else { [out[0].max(0.0), out[1].max(0.0), out[2].min(self.film.w as f32), out[3].min(self.film.h as f32)] }
    }

    /// Garde ce qui a été lu, puis invente ce qui manque.
    pub fn stock(&mut self, read: HashMap<usize, Arc<Crop>>) {
        for n in 0..self.sources.len() {
            let crop = if self.kept.contains(&n) { self.ready[n - self.kept.start].clone() } else { read.get(&self.sources[n].frame).cloned() };
            let fresh = n >= self.kept.end;
            self.crops.push(crop.map(|c| if fresh { Arc::new(self.invent(n, Crop::clone(&c))) } else { c }));
        }
    }

    /// Ce qui a été inventé, pour la suite.
    pub fn made(self) -> Vec<Made> {
        let all = self.sources.into_iter().zip(self.crops).skip(self.kept.start);
        all.filter_map(|(s, crop)| Some(Made { frame: s.frame, area: s.made?, crop })).collect()
    }

    /// Ce qui l'était déjà, si l'on renonce à ce travail.
    pub fn made_before(self) -> Vec<Made> {
        let all = self.sources.into_iter().skip(self.kept.start).zip(self.ready);
        all.filter_map(|(s, crop)| Some(Made { frame: s.frame, area: s.made?, crop })).collect()
    }

    /// Remplit la source `n` : par les autres quand elles savent, puis avec des morceaux des alentours.
    fn invent(&self, n: usize, mut c: Crop) -> Crop {
        let (i, u) = (self.sources[n].frame, self.film.unit);
        let Some(area) = &self.sources[n].made else { return c };
        let mut hole = Mask { w: c.w, h: c.h, data: vec![0; c.w * c.h] };
        let recipe = &self.recipes[&i];
        let from: Vec<_> = recipe.from.iter().filter(|s| **s < n).filter_map(|s| Some((&self.sources[*s], self.crops[*s].as_deref()?, self.way(i, self.sources[*s].frame, recipe.any)?))).collect();
        for y in 0..c.h {
            for x in 0..c.w {
                let (px, py) = ((c.x as f32 + x as f32 + 0.5) / u, (c.y as f32 + y as f32 + 0.5) / u);
                if self.zones.depth(i, px, py) >= self.rims[i].end {
                    continue;
                }
                let (sum, all) = self.mix(&from, px, py, &[]);
                let p = (y * c.w + x) * 3;
                if all > 0.7 && area.at(px, py) < 0.5 {
                    (0..3).for_each(|k| c.v[p + k] = (sum[k] / all + 0.5) as u8);
                    hole.data[y * c.w + x] = BAR;
                } else {
                    hole.data[y * c.w + x] = 255;
                }
            }
        }
        let mut pm = Pixmap::new(c.w as u32, c.h as u32).expect("un rectangle n'est jamais vide");
        pm.data_mut().chunks_exact_mut(4).zip(c.v.chunks_exact(3)).for_each(|(d, s)| d.copy_from_slice(&[s[0], s[1], s[2], 255]));
        if let Some(done) = erase(&pm, &hole) {
            c.v = done.data().chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
        }
        c
    }

    /// Couleur d'un point de l'image, prise dans ses sources ; et combien elles en savent.
    fn mix(&self, from: &[(&Source, &Crop, Way)], x: f32, y: f32, gains: &[[f32; 3]]) -> ([f32; 3], f32) {
        let (mut sum, mut rest, u) = ([0.0f32; 3], 1.0f32, self.film.unit);
        for (n, (s, c, way)) in from.iter().enumerate() {
            let (a, b) = way.to.map(x as f64, y as f64);
            let (a, b) = (a as f32, b as f32);
            let t = self.trust(s, way, a, b) * rest;
            if t < 0.004 {
                continue;
            }
            let p = c.at(a * u, b * u);
            let g = gains.get(n).copied().unwrap_or([1.0; 3]);
            (0..3).for_each(|k| sum[k] += t * p[k] * g[k]);
            rest -= t;
            if rest < 0.01 {
                break;
            }
        }
        (sum, 1.0 - rest)
    }

    fn still(&self, i: usize) -> Option<Arc<Still>> {
        if let Some(s) = lock(&self.open).iter().find(|s| s.0 == i) {
            return Some(s.1.clone());
        }
        let s = Arc::new(self.film.still(i)?);
        let mut open = lock(&self.open);
        open.push((i, s.clone()));
        if open.len() > OPEN {
            open.remove(0);
        }
        Some(s)
    }

    /// Le morceau à poser sur l'image `i`.
    pub fn paint(&self, i: usize) -> Option<Patch> {
        let recipe = self.recipes.get(&i)?;
        let (r, unit) = (self.rims[i], self.film.unit);
        let b = self.frame(i, r.end + 1.0).map(|v| v * unit);
        let (x, y) = (b[0].floor() as i32, b[1].floor() as i32);
        let (bw, bh) = (b[2].ceil() as i32 - x, b[3].ceil() as i32 - y);
        if bw < 2 || bh < 2 {
            return None;
        }
        let scale = (bw.max(bh) as f32 / LARGE).max(1.0);
        let (w, h) = ((bw as f32 / scale).ceil() as usize, (bh as f32 / scale).ceil() as usize);
        let now = self.still(i)?;
        let from: Vec<_> = recipe.from.iter().filter_map(|s| Some((&self.sources[*s], self.crops[*s].as_deref()?, self.way(i, self.sources[*s].frame, recipe.any)?))).collect();
        let gains = self.gains(i, &now, &from);
        let mend = self.mend(i, &now, &from, &gains);
        let mut rgb = vec![0u8; w * h * 3];
        let mut mean = ([0.0f32; 3], 0.0f32);
        let mut out = Vec::new();
        for n in 0..w * h {
            let (px, py) = ((x as f32 + ((n % w) as f32 + 0.5) * scale) / unit, (y as f32 + ((n / w) as f32 + 0.5) * scale) / unit);
            let d = self.depth(i, px, py);
            // Un peu au-delà du bord aussi : la compression y déteint.
            if d > r.end + 3.0 {
                out.push(n);
                continue;
            }
            let (sum, all) = self.mix(&from, px, py, &gains);
            let e = mend.look(px, py);
            let own = now.at(px - 0.5, py - 0.5);
            for c in 0..3 {
                // Personne ne sait : la teinte des alentours, faute de mieux.
                let v = if all > 0.05 { sum[c] / all + e[c] } else { own[c] };
                rgb[n * 3 + c] = (v + 0.5).clamp(0.0, 255.0) as u8;
                mean.0[c] += v;
            }
            mean.1 += 1.0;
        }
        let mean = mean.0.map(|v| (v / mean.1.max(1.0)).clamp(0.0, 255.0) as u8);
        out.into_iter().for_each(|n| rgb[n * 3..n * 3 + 3].copy_from_slice(&mean));
        let (aw, ah) = (w.div_ceil(4).max(2), h.div_ceil(4).max(2));
        let data = (0..aw * ah).map(|n| {
            let at = |i: usize, n: usize, all: i32| (i as f32 + 0.5) / n as f32 * all as f32;
            let (px, py) = ((x as f32 + at(n % aw, aw, bw)) / unit, (y as f32 + at(n / aw, ah, bh)) / unit);
            (255.0 * (1.0 - ease(self.depth(i, px, py), r.full, r.end)) + 0.5) as u8
        });
        let alpha = Mask { w: aw, h: ah, data: data.collect() };
        Some(Patch { x, y, unit: scale, w, h, rgb, alpha })
    }

    /// La lumière a pu changer entre deux images : ce par quoi multiplier chaque source.
    fn gains(&self, i: usize, now: &Still, from: &[(&Source, &Crop, Way)]) -> Vec<[f32; 3]> {
        let r = self.rims[i];
        let size = self.track.blob.across() * self.track.stands[i].map_or(1.0, |s| s.at.k);
        let b = self.frame(i, r.end + size * 0.6 + 8.0);
        let step = (size / 40.0).max(1.5);
        let (nx, ny) = (((b[2] - b[0]) / step) as usize, ((b[3] - b[1]) / step) as usize);
        let ring: Vec<(f32, f32)> = (0..nx * ny).map(|n| (b[0] + ((n % nx) as f32 + 0.5) * step, b[1] + ((n / nx) as f32 + 0.5) * step)).filter(|p| self.zones.depth(i, p.0, p.1) > r.end).collect();
        let mut last = [1.0f32; 3];
        from.iter()
            .map(|(s, _, way)| {
                let Some(there) = self.still(s.frame) else { return last };
                let (mut a, mut b, mut n) = ([8.0f32; 3], [8.0f32; 3], 0);
                let near = self.shift(i, s.frame, way).0.exp();
                for (x, y) in &ring {
                    let (u, v) = way.to.map(*x as f64, *y as f64);
                    let (u, v) = (u as f32, v as f32);
                    if u < 2.0 || v < 2.0 || u > self.film.w as f32 - 2.0 || v > self.film.h as f32 - 2.0 || self.zones.depth(s.frame, u, v) < self.rims[s.frame].clean {
                        continue;
                    }
                    let (p, q) = (now.at(x - 0.5, y - 0.5), there.at(u - 0.5, v - 0.5));
                    // Deux points trop différents ne sont pas le même endroit du sol.
                    if (0..3).map(|c| (p[c] - q[c] * near).abs()).sum::<f32>() < 150.0 {
                        (0..3).for_each(|c| (a[c], b[c]) = (a[c] + p[c], b[c] + q[c]));
                        n += 1;
                    }
                }
                if n > 60 {
                    last = std::array::from_fn(|c| (a[c] / b[c]).clamp(0.6, 1.6));
                }
                last
            })
            .collect()
    }

    /// Petite différence de teinte qui reste au bord, étalée en douceur vers l'intérieur.
    fn mend(&self, i: usize, now: &Still, from: &[(&Source, &Crop, Way)], gains: &[[f32; 3]]) -> Mend {
        let r = self.rims[i];
        let size = self.track.blob.across() * self.track.stands[i].map_or(1.0, |s| s.at.k);
        let wide = (size * 0.22).max(6.0);
        let b = self.frame(i, r.end + wide);
        let cell = (size / 14.0).max(4.0);
        let (w, h) = (((b[2] - b[0]) / cell).ceil().max(1.0) as usize, ((b[3] - b[1]) / cell).ceil().max(1.0) as usize);
        let mut v = vec![[0.0f32; 4]; w * h];
        let near: Vec<_> = from.iter().zip(gains).take(12).filter_map(|((s, _, way), g)| Some((*s, self.still(s.frame)?, *way, *g))).collect();
        let step = (size / 60.0).max(1.0);
        let (nx, ny) = (((b[2] - b[0]) / step) as usize, ((b[3] - b[1]) / step) as usize);
        for n in 0..nx * ny {
            let (x, y) = (b[0] + ((n % nx) as f32 + 0.5) * step, b[1] + ((n / nx) as f32 + 0.5) * step);
            let d = self.zones.depth(i, x, y);
            if d < r.full || d > r.end + wide {
                continue;
            }
            for (s, there, way, g) in &near {
                if s.made.is_some() {
                    continue;
                }
                let (a, b2) = way.to.map(x as f64, y as f64);
                let (a, b2) = (a as f32, b2 as f32);
                if self.trust(s, way, a, b2) < 0.5 {
                    continue;
                }
                let (p, q) = (now.at(x - 0.5, y - 0.5), there.at(a - 0.5, b2 - 0.5));
                let c = &mut v[((y - b[1]) / cell) as usize * w + ((x - b[0]) / cell) as usize];
                (0..3).for_each(|k| c[k] += (p[k] - q[k] * g[k]).clamp(-40.0, 40.0));
                c[3] += 1.0;
                break;
            }
        }
        spread(&mut v, w, h);
        Mend { x: b[0], y: b[1], cell, w, h, v }
    }
}

impl Area {
    /// Un peu plus large, et franc : une image inventée sert dans tout ce qui manque.
    fn spread(&mut self) {
        let old: Vec<bool> = self.v.iter().map(|v| *v > 0.0).collect();
        let r = 2i32;
        for n in 0..self.v.len() {
            let (x, y) = ((n % self.w) as i32, (n / self.w) as i32);
            let hit = (-r..=r).flat_map(|j| (-r..=r).map(move |i| (x + i, y + j))).any(|(x, y)| x >= 0 && y >= 0 && x < self.w as i32 && y < self.h as i32 && old[y as usize * self.w + x as usize]);
            self.v[n] = hit as u8 as f32;
        }
    }
}

/// Différences de teinte, cellule par cellule.
struct Mend {
    x: f32,
    y: f32,
    cell: f32,
    w: usize,
    h: usize,
    v: Vec<[f32; 4]>,
}

impl Mend {
    fn look(&self, x: f32, y: f32) -> [f32; 3] {
        let at = |v: f32, n: usize| {
            let v = (v / self.cell - 0.5).within(0.0, n as f32 - 1.0);
            (v as usize, (v as usize + 1).min(n - 1), v.fract())
        };
        let ((x0, x1, u), (y0, y1, v)) = (at(x - self.x, self.w), at(y - self.y, self.h));
        let p = |i: usize, j: usize, c: usize| self.v[j * self.w + i][c];
        std::array::from_fn(|c| {
            let (a, b) = (p(x0, y0, c) + (p(x1, y0, c) - p(x0, y0, c)) * u, p(x0, y1, c) + (p(x1, y1, c) - p(x0, y1, c)) * u);
            a + (b - a) * v
        })
    }
}

/// Remplit les cellules vides à partir des autres : on résume de plus en plus petit, puis on redescend.
fn spread(v: &mut [[f32; 4]], w: usize, h: usize) {
    if w * h <= 1 {
        let n = v[0][3].max(1.0);
        v[0] = [v[0][0] / n, v[0][1] / n, v[0][2] / n, 1.0];
        return;
    }
    let (sw, sh) = (w.div_ceil(2), h.div_ceil(2));
    let mut small = vec![[0.0f32; 4]; sw * sh];
    for (i, c) in v.iter().enumerate() {
        let s = &mut small[(i / w / 2) * sw + i % w / 2];
        (0..4).for_each(|k| s[k] += c[k]);
    }
    spread(&mut small, sw, sh);
    // Une cellule compte d'autant plus qu'elle a vu de points ; sinon, elle suit ce qu'en dit l'ensemble.
    let coarse = Mend { x: 0.0, y: 0.0, cell: 2.0, w: sw, h: sh, v: small };
    for (i, c) in v.iter_mut().enumerate() {
        let e = coarse.look((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
        let n = c[3];
        *c = [0, 1, 2, 3].map(|k| if k < 3 { (c[k] + e[k] * 24.0) / (n + 24.0) } else { 1.0 });
    }
}

/// Lit en grand les images demandées, chacune réduite à son rectangle.
pub fn read(path: &Path, index: &Arc<Index>, tint: Tint, first: usize, need: &HashMap<usize, [i32; 4]>, mut step: impl FnMut() -> bool) -> Result<HashMap<usize, Arc<Crop>>, String> {
    let mut out = HashMap::new();
    let ranks: BTreeSet<usize> = need.keys().map(|i| i + first).collect();
    let (Some(from), Some(to)) = (ranks.first().copied(), ranks.last().copied()) else { return Ok(out) };
    let mut reader = Reader::new(path, index.clone(), threads())?;
    reader.seek(from, SLACK)?;
    while let Some((r, p)) = reader.next()? {
        if !step() {
            return Err("abandon".into());
        }
        if ranks.contains(&r) {
            let pm = color::to_rgba(&p, tint, index.track.turn, 0).ok_or("une image est illisible")?;
            out.insert(r - first, Arc::new(Crop::cut(&pm, need[&(r - first)])));
        }
        if r >= to {
            break;
        }
        // Loin de la suivante, mieux vaut sauter.
        if let Some(n) = ranks.range(r + 1..).next() {
            reader.seek(*n, SLACK)?;
        }
    }
    Ok(out)
}

/// Peint tous les morceaux, sur tous les cœurs. `done` reçoit chacun, et répond faux pour abandonner.
pub fn paint_all(job: &Job, order: &[usize], done: impl Fn(usize, Option<Patch>) -> bool + Sync) {
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..threads() {
            s.spawn(|| {
                while let Some(i) = order.get(next.fetch_add(1, Relaxed)) {
                    if !done(*i, job.paint(*i)) {
                        next.store(order.len(), Relaxed);
                    }
                }
            });
        }
    });
}
